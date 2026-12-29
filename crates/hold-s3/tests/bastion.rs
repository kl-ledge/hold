//! S3 through an SSH bastion (spec `2026-12-29-hold-bastions-s3-ftp-design.md`): a bastion of
//! `common::sshd`, and behind it a service of the test's own, whose name only the bastion's table
//! knows. The service is plain HTTP and says yes to all: what is looked at is the way taken.

#[path = "../../hold-remote/tests/common/mod.rs"]
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use common::sshd::{Forward, Setup, Sshd};
use common::timed;
use hold_core::listing::ListError;
use hold_core::remote::connection::{S3Access, S3Service, SftpAuth};
use hold_core::remote::session::LOST_TRIES;
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Health, Hop, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{Access, HopAccess, RemoteSource, Session};
use hold_remote::companion::Companion;
use hold_s3::s3::S3;

const AT_BASTION: &str = "secret-du-bastion";
const HOST: &str = "s3.exemple.lan";

/// A service that answers every request with an empty listing; its address, and how many
/// connections it took.
fn service() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let taken = Arc::new(AtomicUsize::new(0));
    let count = taken.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            count.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                while let Some(first) = lines.next() {
                    lines.by_ref().take_while(|l| !l.is_empty()).for_each(drop);
                    let body =
                        "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                    let body = if first.starts_with("HEAD") { "" } else { body };
                    if write!(&stream, "{head}{body}").is_err() {
                        return;
                    }
                }
            });
        }
    });
    (address, taken)
}

struct Scene {
    bastion: Sshd,
    /// The connections the service took.
    taken: Arc<AtomicUsize>,
    connection: Connection,
    hop: Hop,
    secret: Secret,
}

impl Scene {
    /// `photos` on `endpoint`, whose `host:port` leads from the bastion to the service; the
    /// bastion's key is known.
    fn at(endpoint: &str, place: &str) -> Self {
        let bastion = Sshd::start(Setup::with_password(AT_BASTION));
        let (path, lock) = common::known_hosts();
        let key = bastion.setup().host_key;
        russh::keys::known_hosts::learn_known_hosts_path(
            "127.0.0.1",
            bastion.port(),
            key.public_key(),
            path,
        )
        .unwrap();
        drop(lock);
        let (address, taken) = service();
        bastion.set(|s| s.forwards = [(place.to_string(), Forward::To(address))].into());
        let mut connection = Connection::new(ConnectionId::Saved(1), "photos", RemoteKind::S3);
        connection.settings = ConnectionSettings::S3 {
            service: S3Service::Compatible,
            endpoint: endpoint.into(),
            region: "us-east-1".into(),
            path_style: true,
            bucket: "photos".into(),
            access: S3Access::Keys,
            profile: String::new(),
            access_key_id: "exemple".into(),
        };
        connection.bastion = Some("b1".into());
        let hop = Hop {
            id: None,
            name: "Bastion prod".into(),
            host: "127.0.0.1".into(),
            port: bastion.port(),
            user: "alice".into(),
            auth: SftpAuth::Password,
            key: String::new(),
            remember: false,
        };
        Self {
            bastion,
            taken,
            connection,
            hop,
            secret: Secret::new(AT_BASTION),
        }
    }

    fn new() -> Self {
        Self::at(&format!("http://{HOST}"), &format!("{HOST}:80"))
    }

    fn open_by(
        &self,
        source: &dyn RemoteSource,
    ) -> (Result<Arc<dyn Session>, Refusal>, Vec<String>) {
        let mut steps = Vec::new();
        let key = Secret::new("exemple");
        let access = Access {
            hop: Some(HopAccess {
                hop: &self.hop,
                secret: Some(&self.secret),
                trust: None,
            }),
            ..Access::direct(&self.connection, Some(&key), None)
        };
        let opened = source.connect(&access, &mut |s| steps.push(s.to_string()));
        (opened, steps)
    }

    fn open(&self) -> Result<Arc<dyn Session>, Refusal> {
        self.open_by(&S3).0
    }

    fn refusal(&self) -> Refusal {
        self.open().err().expect("refused")
    }

    fn taken(&self) -> usize {
        self.taken.load(Ordering::SeqCst)
    }
}

fn list(s: &Arc<dyn Session>) -> Result<usize, ListError> {
    s.list("/photos", 1000, &|| false, &mut |_| {})
}

#[test]
fn a_service_only_the_bastion_knows_is_reached_through_it() {
    timed(|| {
        let scene = Scene::new();
        let (session, steps) = scene.open_by(&S3);
        assert_eq!(list(&session.unwrap()), Ok(0));
        assert_eq!(
            steps,
            [
                "Connexion au bastion Bastion prod",
                "Connexion à photos par Bastion prod",
                "Lecture du dossier"
            ]
        );
        assert!(scene.taken() > 0);
        let asked = scene.bastion.asked();
        assert!(
            asked.iter().all(|a| a == &format!("{HOST}:80")),
            "{asked:?}"
        );
        assert_eq!(
            scene.bastion.passwords(),
            [AT_BASTION],
            "one session for all"
        );
    });
}

#[test]
fn a_bucket_named_in_the_host_is_the_bastions_to_resolve() {
    timed(|| {
        let mut scene = Scene::at(&format!("http://{HOST}"), &format!("photos.{HOST}:80"));
        if let ConnectionSettings::S3 { path_style, .. } = &mut scene.connection.settings {
            *path_style = false;
        }
        assert_eq!(list(&scene.open().unwrap()), Ok(0));
    });
}

#[test]
fn an_ipv6_service_is_given_without_its_brackets() {
    timed(|| {
        let scene = Scene::at("http://[2001:db8::1]:9000", "2001:db8::1:9000");
        assert_eq!(list(&scene.open().unwrap()), Ok(0));
    });
}

/// The service is at an address the PC reaches: a direct connection would work, and be counted.
#[test]
fn nothing_goes_directly_when_the_bastion_says_no() {
    timed(|| {
        let mut scene = Scene::new();
        let (address, taken) = service();
        let place = address.to_string();
        if let ConnectionSettings::S3 { endpoint, .. } = &mut scene.connection.settings {
            *endpoint = format!("http://{place}");
        }
        let behind = |scene: &Scene, forward| {
            scene
                .bastion
                .set(|s| s.forwards = [(place.clone(), forward)].into());
        };
        behind(&scene, Forward::Forbidden);
        assert!(matches!(scene.refusal(), Refusal::BastionForbids { to, .. } if to == place));
        behind(&scene, Forward::Failed);
        assert!(matches!(scene.refusal(), Refusal::BastionCannotReach { to, .. } if to == place));
        scene.secret = Secret::new("mauvais");
        assert!(matches!(scene.refusal(), Refusal::AtBastion { .. }));
        scene.secret = Secret::new(AT_BASTION);
        scene.bastion.stop();
        assert!(matches!(scene.refusal(), Refusal::AtBastion { .. }));
        // and whoever calls: a bastion chosen, and none given
        let key = Secret::new("exemple");
        let refused = S3.connect(
            &Access::direct(&scene.connection, Some(&key), None),
            &mut |_| {},
        );
        assert_eq!(refused.err(), Some(Refusal::BastionGone));
        assert_eq!(taken.load(Ordering::SeqCst), 0);
    });
}

#[test]
fn a_bastion_lost_is_opened_again_once_for_all_that_wait() {
    timed(|| {
        let mut scene = Scene::new();
        let session = scene.open().unwrap();
        assert_eq!(list(&session), Ok(0));
        scene.bastion.stop();
        assert!(list(&session).is_err(), "nothing goes round it");
        scene.bastion.restart();
        let before = scene.bastion.connections();
        let start = Arc::new(Barrier::new(10));
        let all: Vec<_> = (0..10)
            .map(|_| {
                let (session, start) = (session.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    list(&session)
                })
            })
            .collect();
        for one in all {
            assert_eq!(one.join().unwrap(), Ok(0));
        }
        assert_eq!(scene.bastion.connections() - before, 1);
    });
}

#[test]
fn a_bastion_that_says_no_when_it_comes_back_is_not_asked_again() {
    timed(|| {
        let mut scene = Scene::new();
        let session = scene.open().unwrap();
        scene.bastion.stop();
        scene.bastion.set(|s| s.password = Some("changé".into()));
        scene.bastion.restart();
        let before = scene.bastion.passwords().len();
        for _ in 0..3 {
            assert!(list(&session).is_err());
            let said = session.stat("/photos/a.txt").unwrap_err().message();
            assert!(said.contains("Bastion prod"), "{said}");
            assert!(!said.contains(AT_BASTION));
        }
        // « Reconnecter », which asks for the new one
        let lost = Health::Lost { tries: LOST_TRIES };
        assert_eq!(session.health(), lost);
        assert_eq!(scene.bastion.passwords().len() - before, 1);
    });
}

/// The program itself, with a proxy in its environment as Windows gives it: the service is asked
/// of the bastion, never of the proxy.
#[test]
fn the_program_goes_by_the_bastion_and_not_by_the_proxy() {
    timed(|| {
        let scene = Scene::at(&format!("https://{HOST}"), &format!("{HOST}:443"));
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", proxy.local_addr().unwrap());
        let companion = Companion::started_by(move || {
            let mut child = Command::new(env!("CARGO_BIN_EXE_hold-s3"))
                .env("HTTPS_PROXY", &at)
                .env("ALL_PROXY", &at)
                .env_remove("NO_PROXY")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let (out, stdin) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
            Ok((
                Box::new(out) as Box<dyn Read + Send>,
                Box::new(stdin),
                Some(child),
            ))
        });
        // (the service speaks no TLS: it does not open, the way there is what counts)
        let (opened, steps) = scene.open_by(&companion);
        assert!(opened.is_err());
        assert_eq!(steps[0], "Connexion au bastion Bastion prod");
        assert!(scene.bastion.asked().contains(&format!("{HOST}:443")));
        proxy.set_nonblocking(true).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(proxy.accept().is_err(), "asked of the proxy");
    });
}

/// A profile whose keys come from STS: STS is reached from the PC, the bucket by the bastion.
#[test]
fn the_account_is_not_reached_by_the_bastion() {
    timed(|| {
        let mut scene = Scene::new();
        if let ConnectionSettings::S3 {
            access, profile, ..
        } = &mut scene.connection.settings
        {
            *access = S3Access::Profile;
            *profile = "equipe".into();
        }
        let sts = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", sts.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        std::thread::spawn(move || {
            for mut stream in sts.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                let mut head = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    head.read_line(&mut line).unwrap();
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                head.read_exact(&mut vec![0; length]).unwrap();
                let body = "<AssumeRoleResponse><AssumeRoleResult><Credentials>\
                    <AccessKeyId>EXEMPLE</AccessKeyId><SecretAccessKey>exemple</SecretAccessKey>\
                    <SessionToken>exemple</SessionToken><Expiration>2099-01-01T00:00:00Z</Expiration>\
                    </Credentials></AssumeRoleResult></AssumeRoleResponse>";
                let n = body.len();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {n}\r\n\r\n{body}"
                );
            }
        });
        let config = common::home().join("aws-config");
        std::fs::write(
            &config,
            "[profile base]\naws_access_key_id = EXEMPLE\naws_secret_access_key = exemple\n\
             [profile equipe]\nregion = us-east-1\nsource_profile = base\n\
             role_arn = arn:aws:iam::123456789012:role/exemple\n",
        )
        .unwrap();
        let companion = Companion::started_by(move || {
            let mut child = Command::new(env!("CARGO_BIN_EXE_hold-s3"))
                .env("AWS_CONFIG_FILE", &config)
                .env("AWS_SHARED_CREDENTIALS_FILE", config.with_file_name("none"))
                .env("AWS_ENDPOINT_URL_STS", &at)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let (out, stdin) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
            Ok((
                Box::new(out) as Box<dyn Read + Send>,
                Box::new(stdin),
                Some(child),
            ))
        });
        let (opened, _) = scene.open_by(&companion);
        assert_eq!(list(&opened.unwrap()), Ok(0));
        assert!(asked.load(Ordering::SeqCst) > 0, "STS was not asked");
        let by_bastion = scene.bastion.asked();
        assert!(
            by_bastion.iter().all(|a| a == &format!("{HOST}:80")),
            "{by_bastion:?}"
        );
    });
}

/// A bastion that only the program of its `ProxyCommand` reaches (a company's proxy, by
/// `connect.exe`): its port is one nobody listens on, the program knows the real one.
#[cfg(unix)]
#[test]
fn the_bastion_is_reached_by_its_proxy_command() {
    timed(|| {
        let mut scene = Scene::new();
        let script = common::home().join("connect.sh");
        let noted = common::home().join("connect.asked");
        std::fs::write(
            &script,
            format!(
                "echo \"$1 $2\" >> {}\nexec 3<>/dev/tcp/127.0.0.1/{}\ncat <&3 &\ncat >&3\n",
                noted.display(),
                scene.bastion.port()
            ),
        )
        .unwrap();
        std::fs::write(
            common::home().join(".ssh").join("config"),
            format!(
                "Host bastion-loin\n ProxyCommand bash {} %h %p\n",
                script.display()
            ),
        )
        .unwrap();
        let (path, lock) = common::known_hosts();
        let key = scene.bastion.setup().host_key;
        russh::keys::known_hosts::learn_known_hosts_path(
            "bastion-loin",
            22,
            key.public_key(),
            path,
        )
        .unwrap();
        drop(lock);
        scene.hop.host = "bastion-loin".into();
        scene.hop.port = 22;
        assert_eq!(list(&scene.open().unwrap()), Ok(0));
        assert_eq!(std::fs::read_to_string(noted).unwrap(), "bastion-loin 22\n");
        // the program gone, never directly
        std::fs::remove_file(&script).unwrap();
        assert!(matches!(scene.refusal(), Refusal::AtBastion { .. }));
    });
}
