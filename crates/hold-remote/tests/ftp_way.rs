//! FTP through an SSH bastion and through the PC's HTTP proxy (spec
//! `2026-12-29-hold-bastions-s3-ftp-design.md`): a small FTP server of the test's own, whose name
//! only the bastion's table, or the proxy's, knows. A direct connection would find no such name.

mod common;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use common::sshd::{Forward, Setup, Sshd};
use common::timed;
use hold_core::listing::ListError;
use hold_core::remote::connection::{FtpTls, SftpAuth};
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Health, Hop, ProxyFault, Refusal, RemoteKind,
    Secret,
};
use hold_engine::remote::{Access, HopAccess, RemoteError, RemoteSource, Session};
use hold_remote::ftp::Ftp;

const AT_BASTION: &str = "secret-du-bastion";
const AT_SERVER: &str = "secret-du-serveur";

/// An FTP server in memory: one listener for its commands, one for its transfers.
struct Server {
    control: SocketAddr,
    data: SocketAddr,
    seen: Arc<Seen>,
}

#[derive(Default)]
struct Seen {
    files: Mutex<HashMap<String, Vec<u8>>>,
    passwords: Mutex<Vec<String>>,
    /// Stops in the middle of a download, until the connection goes.
    stuck: AtomicBool,
}

impl Server {
    fn start() -> Self {
        let bind = || TcpListener::bind("127.0.0.1:0").unwrap();
        let (control, data) = (bind(), Arc::new(bind()));
        let server = Self {
            control: control.local_addr().unwrap(),
            data: data.local_addr().unwrap(),
            seen: Arc::default(),
        };
        let seen = server.seen.clone();
        std::thread::spawn(move || {
            for stream in control.incoming().flatten() {
                let (seen, data) = (seen.clone(), data.clone());
                std::thread::spawn(move || talk(&stream, &data, &seen));
            }
        });
        server
    }

    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.seen.files.lock().unwrap().get(path).cloned()
    }

    fn put(&self, path: &str, bytes: &[u8]) {
        (self.seen.files.lock().unwrap()).insert(path.into(), bytes.to_vec());
    }
}

/// One control connection.
fn talk(stream: &TcpStream, data: &TcpListener, seen: &Seen) -> Option<()> {
    let say = |line: &str| (&*stream).write_all(format!("{line}\r\n").as_bytes()).ok();
    say("220 Bonjour")?;
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
        match command {
            "USER" => say("331 Mot de passe")?,
            "PASS" => {
                seen.passwords.lock().unwrap().push(rest.into());
                say("230 Entrez")?;
            }
            "PWD" => say("257 \"/\"")?,
            "EPSV" => {
                let port = data.local_addr().unwrap().port();
                // (a connection only opened to try the way is let go)
                data.set_nonblocking(true).unwrap();
                while data.accept().is_ok() {}
                data.set_nonblocking(false).unwrap();
                say(&format!("229 Entering Extended Passive Mode (|||{port}|)"))?;
            }
            "MLSD" => {
                let (mut to, _) = data.accept().unwrap();
                say("150 Voici")?;
                for (name, bytes) in seen.files.lock().unwrap().iter() {
                    let (n, name) = (bytes.len(), name.trim_start_matches('/'));
                    let _ = write!(to, "type=file;size={n};modify=20260101000000; {name}\r\n");
                }
                drop(to);
                say("226 Fini")?;
            }
            "RETR" => {
                let (mut to, _) = data.accept().unwrap();
                say("150 Voici")?;
                let bytes = seen.files.lock().unwrap()[rest].clone();
                if seen.stuck.load(Ordering::SeqCst) {
                    let _ = to.write_all(&bytes[..bytes.len() / 2]);
                    let _ = to.read(&mut [0]);
                    return None;
                }
                let _ = to.write_all(&bytes);
                drop(to);
                say("226 Fini")?;
            }
            "STOR" => {
                let (mut from, _) = data.accept().unwrap();
                say("150 Allez-y")?;
                let mut bytes = Vec::new();
                let whole = from.read_to_end(&mut bytes).is_ok();
                seen.files.lock().unwrap().insert(rest.into(), bytes);
                say(if whole { "226 Fini" } else { "426 Coupé" })?;
            }
            "MLST" => match seen.files.lock().unwrap().get(rest) {
                Some(bytes) => {
                    let facts = format!("type=file;size={};modify=20260101000000;", bytes.len());
                    say(&format!("250-Voici\r\n {facts} {rest}\r\n250 Fini"))?;
                }
                None => say("550 Rien")?,
            },
            "FEAT" => say("211-Voici\r\n MLST type*;size*;modify*;\r\n211 Fini")?,
            _ => say("200 Bien")?,
        }
    }
    None
}

fn connection(host: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(1), "ftp-interne", RemoteKind::Ftp);
    c.settings = ConnectionSettings::Ftp {
        host: host.into(),
        port: None,
        user: "deploy".into(),
        anonymous: false,
        tls: FtpTls::None,
        passive: true,
        proxy: false,
    };
    c
}

fn set(c: &mut Connection, by_proxy: bool, is_passive: bool) {
    if let ConnectionSettings::Ftp { proxy, passive, .. } = &mut c.settings {
        (*proxy, *passive) = (by_proxy, is_passive);
    }
}

fn read(s: &dyn Session, path: &str) -> Result<Vec<u8>, RemoteError> {
    let mut out = Vec::new();
    s.read(path, 0, &mut out, &|| false).map(|_| out)
}

fn list(s: &dyn Session) -> Result<Vec<String>, ListError> {
    let mut names = Vec::new();
    s.list("/", 1000, &|| false, &mut |b| {
        names.extend(b.iter().map(|e| e.name.to_string()));
    })?;
    Ok(names)
}

/// Sizes that end on a buffer's edge, before and after it, nothing, and more than any buffer.
fn goes_and_comes_back(server: &Server, s: &dyn Session) {
    for n in [0, 1, 65_535, 65_536, 65_537, 5_000_000] {
        let bytes: Vec<u8> = (0..n).map(|i: u32| (i % 251) as u8).collect();
        let path = format!("/{n}.bin");
        assert_eq!(s.write(&path, 0, &mut &bytes[..], &|| false), Ok(n.into()));
        assert!(
            server.file(&path).as_deref() == Some(&bytes[..]),
            "sent {n}"
        );
        assert!(read(s, &path).unwrap() == bytes, "read {n}");
    }
    assert_eq!(list(s).unwrap().len(), 6);
}

// ---- by a bastion

struct Scene {
    bastion: Sshd,
    server: Server,
    connection: Connection,
    hop: Hop,
}

impl Scene {
    fn new(host: &str) -> Self {
        let server = Server::start();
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
        let forwards = [
            (format!("{host}:21"), Forward::To(server.control)),
            (
                format!("{host}:{}", server.data.port()),
                Forward::To(server.data),
            ),
        ];
        bastion.set(|s| s.forwards = forwards.into());
        let mut connection = connection(host);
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
            server,
            connection,
            hop,
        }
    }

    fn open(&self) -> Result<Arc<dyn Session>, Refusal> {
        let (of_bastion, of_server) = (Secret::new(AT_BASTION), Secret::new(AT_SERVER));
        let access = Access {
            hop: Some(HopAccess {
                hop: &self.hop,
                secret: Some(&of_bastion),
                trust: None,
            }),
            ..Access::direct(&self.connection, Some(&of_server), None)
        };
        Ftp.connect(&access, &mut |_| {})
    }
}

#[test]
fn files_go_and_come_back_whole_by_a_bastion() {
    timed(|| {
        let mut scene = Scene::new("ftp-entier.exemple.lan");
        // (its proxy is not asked: the bastion wins)
        set(&mut scene.connection, true, true);
        let s = scene.open().unwrap();
        goes_and_comes_back(&scene.server, s.as_ref());
        assert_eq!(scene.bastion.connections(), 1, "one session for all");
        assert_eq!(scene.bastion.passwords(), [AT_BASTION]);
        let given = scene.server.seen.passwords.lock().unwrap().clone();
        assert!(given.iter().all(|p| p == AT_SERVER), "{given:?}");
        drop(s);
        scene.bastion.wait_until_closed();
    });
}

/// The half that came is never taken for the file.
#[test]
fn a_bastion_cut_during_a_copy_is_no_end_of_file() {
    timed(|| {
        let mut scene = Scene::new("ftp-coupe.exemple.lan");
        scene.server.put("/gros.bin", &vec![7; 4_000_000]);
        let s = scene.open().unwrap();
        scene.server.seen.stuck.store(true, Ordering::SeqCst);
        let copy = {
            let s = s.clone();
            std::thread::spawn(move || read(s.as_ref(), "/gros.bin").map(|b| b.len()))
        };
        std::thread::sleep(Duration::from_millis(500));
        assert!(!copy.is_finished());
        scene.bastion.stop();
        assert_eq!(copy.join().unwrap(), Err(RemoteError::Lost));
        assert!(matches!(s.health(), Health::Lost { .. }));
        // and back by the bastion, as it was
        scene.server.seen.stuck.store(false, Ordering::SeqCst);
        scene.bastion.restart();
        while s.health() != Health::Open {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(read(s.as_ref(), "/gros.bin").unwrap().len(), 4_000_000);
    });
}

#[test]
fn transfers_the_bastion_forbids_are_said_as_it_opens() {
    timed(|| {
        let host = "ftp-ports.exemple.lan";
        let scene = Scene::new(host);
        let port = format!("{host}:{}", scene.server.data.port());
        scene.bastion.set(|s| {
            s.forwards.insert(port.clone(), Forward::Forbidden);
        });
        let forbids = Refusal::BastionForbids {
            name: "Bastion prod".into(),
            to: port,
        };
        assert_eq!(scene.open().err(), Some(forbids));
    });
}

#[test]
fn nothing_is_tried_without_the_bastion_chosen_or_in_active_mode() {
    let mut c = connection("127.0.0.1");
    let secret = Secret::new(AT_SERVER);
    let refused = |c: &Connection| {
        let access = Access::direct(c, Some(&secret), None);
        Ftp.connect(&access, &mut |_| panic!("a step")).err()
    };
    set(&mut c, true, false);
    assert_eq!(refused(&c), Some(Refusal::PassiveOnly));
    set(&mut c, false, true);
    c.bastion = Some("b1".into());
    assert_eq!(refused(&c), Some(Refusal::BastionGone));
}

// ---- by a proxy

/// The proxy of this process's environment, and where the names it knows lead; a name it does not
/// know is refused as the status its first label says.
fn names() -> &'static Mutex<HashMap<String, SocketAddr>> {
    static NAMES: OnceLock<Mutex<HashMap<String, SocketAddr>>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://alice:compte@{}", listener.local_addr().unwrap());
        // SAFETY: once, before any session of this process by a proxy reads it.
        unsafe {
            for name in [
                "https_proxy",
                "ALL_PROXY",
                "all_proxy",
                "NO_PROXY",
                "no_proxy",
            ] {
                std::env::remove_var(name);
            }
            std::env::set_var("HTTPS_PROXY", at);
        }
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || pass(stream));
            }
        });
        Mutex::default()
    })
}

/// One tunnel asked of the proxy.
fn pass(mut stream: TcpStream) -> Option<()> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).ok()?;
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    assert!(head.contains("Proxy-Authorization: Basic YWxpY2U6Y29tcHRl\r\n"));
    let place = head
        .strip_prefix("CONNECT ")?
        .split(' ')
        .next()?
        .to_string();
    let to = names().lock().unwrap().get(&place).copied();
    let Some(to) = to else {
        let status = place.split('.').next().filter(|s| s.parse::<u16>().is_ok());
        let _ = write!(stream, "HTTP/1.1 {} Non\r\n\r\n", status.unwrap_or("503"));
        return None;
    };
    let to = TcpStream::connect(to).ok()?;
    stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").ok()?;
    let way = |mut from: TcpStream, mut to: TcpStream| {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut from, &mut to);
            let _ = to.shutdown(std::net::Shutdown::Write);
        })
    };
    way(stream.try_clone().ok()?, to.try_clone().ok()?);
    way(to, stream);
    Some(())
}

fn open_by_proxy(host: &str) -> Result<Arc<dyn Session>, Refusal> {
    names();
    let mut c = connection(host);
    set(&mut c, true, true);
    let secret = Secret::new(AT_SERVER);
    Ftp.connect(&Access::direct(&c, Some(&secret), None), &mut |_| {})
}

#[test]
fn files_go_and_come_back_whole_by_the_proxy() {
    timed(|| {
        let (server, host) = (Server::start(), "ftp.exemple.net");
        let mut known = names().lock().unwrap();
        known.insert(format!("{host}:21"), server.control);
        known.insert(format!("{host}:{}", server.data.port()), server.data);
        drop(known);
        let s = open_by_proxy(host).unwrap();
        goes_and_comes_back(&server, s.as_ref());
    });
}

/// What the company's proxies do most: the control connection goes through, the transfers do not.
#[test]
fn a_proxy_that_lets_no_transfer_through_is_said_as_it_opens() {
    timed(|| {
        let (server, host) = (Server::start(), "ftp-seul.exemple.net");
        (names().lock().unwrap()).insert(format!("{host}:21"), server.control);
        let to = format!("{host}:{}", server.data.port());
        match open_by_proxy(host).err() {
            Some(Refusal::AtProxy {
                proxy,
                to: refused,
                fault: ProxyFault::CannotReach,
            }) if refused == to => assert!(!proxy.contains("compte"), "{proxy}"),
            other => panic!("{other:?}"),
        }
    });
}

#[test]
fn what_the_proxy_says_no_with_is_told_apart() {
    timed(|| {
        let fault = |host: &str| match open_by_proxy(host).err() {
            Some(Refusal::AtProxy { fault, .. }) => fault,
            other => panic!("{other:?}"),
        };
        assert_eq!(fault("403.exemple.net"), ProxyFault::Forbids);
        assert_eq!(fault("407.exemple.net"), ProxyFault::Account);
        assert_eq!(fault("502.exemple.net"), ProxyFault::CannotReach);
    });
}
