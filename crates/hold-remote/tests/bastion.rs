//! SFTP through a bastion (spec `2026-12-29-hold-bastions-design.md`, « Se connecter »), with two
//! servers of `common::sshd` in the test's process: the bastion, reached at `127.0.0.1`, and the
//! server behind it, whose name only the bastion's table knows.
//!
//! `known_hosts` is the process's own, and a server behind is written there under its name: each
//! test has its own names.

mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use common::sshd::{self, Forward, STUCK, Setup, Sshd};
use common::timed;
use hold_core::listing::ListError;
use hold_core::remote::connection::SftpAuth;
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Health, Hop, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{Access, HopAccess, RemoteSource, Session};
use hold_remote::ftp::Ftp;
use hold_remote::sftp::{Sftp, Within};
use russh::MethodKind;
use russh::keys::PrivateKey;

const AT_BASTION: &str = "secret-du-bastion";
const AT_SERVER: &str = "secret-du-serveur";
const BASTION: &str = "Bastion prod";

/// A limit that must be reached, and one that must not.
const SHORT: Duration = Duration::from_millis(200);
const LONG: Duration = Duration::from_secs(40);

type Opened = Result<Arc<dyn Session>, Refusal>;

/// The `~/.ssh/config` of these tests, written once: two names of its own, for one test.
fn ssh_config() {
    static WRITTEN: OnceLock<()> = OnceLock::new();
    WRITTEN.get_or_init(|| {
        let config = "Host srv-alias\n HostName vrai.exemple.lan\n Port 2200\n\
                      Host bastion-alias\n HostName 127.0.0.1\n";
        std::fs::write(common::home().join(".ssh").join("config"), config).unwrap();
    });
}

/// Writes `key` in `known_hosts` for `host`:`port`.
fn trust_in_file(host: &str, port: u16, key: &PrivateKey) {
    let (path, _lock) = common::known_hosts();
    russh::keys::known_hosts::learn_known_hosts_path(host, port, key.public_key(), path).unwrap();
}

/// The lines of `known_hosts` for `host`, as `ssh` names it.
fn lines_for(host: &str) -> usize {
    let (path, _lock) = common::known_hosts();
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let host = format!("{host} ");
    text.lines().filter(|l| l.starts_with(&host)).count()
}

/// A bastion, the server behind it, and what a connection is opened with.
struct Scene {
    bastion: Sshd,
    server: Sshd,
    connection: Connection,
    hop: Hop,
    /// The secrets Hold has, the bastion's then the server's.
    secrets: (Option<Secret>, Option<Secret>),
    /// The keys the person trusts, the bastion's then the server's.
    trust: (Option<String>, Option<String>),
    source: Box<dyn RemoteSource>,
}

impl Scene {
    /// Two servers with a password each, Hold having both; `host`:22 leads from the bastion to
    /// the server. No key is trusted yet.
    fn unknown(host: &str) -> Self {
        ssh_config();
        let server = Sshd::start(Setup::with_password(AT_SERVER));
        let bastion = Sshd::start(Setup::with_password(AT_BASTION));
        let to = Forward::To(server.address());
        bastion.set(|s| s.forwards = [(format!("{host}:22"), to)].into());
        let mut connection =
            Connection::new(ConnectionId::Saved(1), "srv-interne", RemoteKind::Sftp);
        connection.settings = settings(host, 22);
        connection.bastion = Some("b1".into());
        let hop = Hop {
            id: None,
            name: BASTION.into(),
            host: "127.0.0.1".into(),
            port: bastion.port(),
            user: "bob".into(),
            auth: SftpAuth::Password,
            key: String::new(),
            remember: false,
        };
        Self {
            bastion,
            server,
            connection,
            hop,
            secrets: (Some(Secret::new(AT_BASTION)), Some(Secret::new(AT_SERVER))),
            trust: (None, None),
            source: Box::new(Sftp),
        }
    }

    /// [`Scene::unknown`], both keys already in `known_hosts`.
    fn new(host: &str) -> Self {
        let scene = Self::unknown(host);
        let key = |of: &Sshd| of.setup().host_key;
        trust_in_file("127.0.0.1", scene.bastion.port(), &key(&scene.bastion));
        trust_in_file(host, 22, &key(&scene.server));
        scene
    }

    /// The server is asked for at its real address: a direct connection would reach it, and be
    /// counted.
    fn reachable_directly(&mut self) {
        let port = self.server.port();
        self.connection.settings = settings("127.0.0.1", port);
        trust_in_file("127.0.0.1", port, &self.server.setup().host_key);
        let forwards = [(
            self.server.address().to_string(),
            Forward::To(self.server.address()),
        )];
        self.bastion.set(|s| s.forwards = forwards.into());
    }

    /// What the bastion does for the server behind.
    fn forward(&self, forward: Forward) {
        (self.bastion).set(|s| s.forwards.values_mut().for_each(|f| *f = forward));
    }

    /// The address of the bastion in the refusals.
    fn bastion_address(&self) -> String {
        format!("127.0.0.1:{}", self.bastion.port())
    }

    fn at_bastion(&self, refusal: Refusal) -> Refusal {
        Refusal::AtBastion {
            name: BASTION.into(),
            address: self.bastion_address(),
            refusal: Box::new(refusal),
        }
    }

    fn hop_access(&self) -> HopAccess<'_> {
        HopAccess {
            hop: &self.hop,
            secret: self.secrets.0.as_ref(),
            trust: self.trust.0.as_deref(),
        }
    }

    fn access(&self) -> Access<'_> {
        Access {
            connection: &self.connection,
            secret: self.secrets.1.as_ref(),
            trust: self.trust.1.as_deref(),
            hop: Some(self.hop_access()),
        }
    }

    /// The session, and the steps it went through.
    fn connect(&self) -> (Opened, Vec<String>) {
        let _known = common::known_hosts();
        let mut said = Vec::new();
        let made = (self.source).connect(&self.access(), &mut |s| said.push(s.to_string()));
        (made, said)
    }

    fn session(&self) -> Arc<dyn Session> {
        self.connect()
            .0
            .unwrap_or_else(|e| panic!("refused: {e:?}"))
    }

    fn refusal(&self) -> Refusal {
        refused(self.connect().0)
    }

    /// Every connection the server took came through the bastion.
    fn all_through_the_bastion(&self) {
        assert_eq!(self.server.connections(), self.bastion.asked().len());
    }
}

fn refused(made: Opened) -> Refusal {
    match made {
        Ok(_) => panic!("connected"),
        Err(e) => e,
    }
}

fn settings(host: &str, port: u16) -> ConnectionSettings {
    ConnectionSettings::Sftp {
        host: host.into(),
        port,
        user: "alice".into(),
        auth: SftpAuth::Password,
        key: String::new(),
    }
}

fn list(session: &dyn Session, path: &str) -> Result<usize, ListError> {
    session.list(path, 100, &|| false, &mut |_| panic!("an entry"))
}

#[test]
fn opens_through_the_bastion() {
    timed(|| {
        let scene = Scene::new("interne.exemple.lan");

        let (session, said) = scene.connect();
        let session = session.unwrap_or_else(|e| panic!("refused: {e:?}"));

        assert_eq!(
            said,
            [
                "Connexion au bastion Bastion prod",
                "Connexion à srv-interne par Bastion prod"
            ]
        );
        assert_eq!(list(session.as_ref(), ""), Ok(0));
        assert_eq!(scene.bastion.asked(), ["interne.exemple.lan:22"]);
        // nothing of the PC is told to the bastion
        assert_eq!(scene.bastion.origins(), ["127.0.0.1:0"]);
        assert_eq!(scene.bastion.connections(), 1);
        assert_eq!(scene.server.connections(), 1);
    });
}

#[test]
fn a_connection_without_a_name_is_said_by_its_host() {
    timed(|| {
        let mut scene = Scene::new("sans-nom.exemple.lan");
        scene.connection.name = " ".into();
        let (session, said) = scene.connect();
        assert!(session.is_ok());
        assert_eq!(said[1], "Connexion à sans-nom.exemple.lan par Bastion prod");
    });
}

#[test]
fn never_connects_directly() {
    timed(|| {
        // the server's address answers directly too: only the bastion must be asked
        let mut scene = Scene::new("direct.exemple.lan");
        scene.reachable_directly();
        scene.forward(Forward::Forbidden);

        let to = scene.server.address().to_string();
        let forbids = Refusal::BastionForbids {
            name: BASTION.into(),
            to,
        };
        assert_eq!(scene.refusal(), forbids);
        assert_eq!(scene.server.connections(), 0);

        scene.secrets.0 = Some(Secret::new("un-autre"));
        assert_eq!(scene.refusal(), scene.at_bastion(Refusal::SecretRefused));
        assert_eq!(scene.server.connections(), 0);

        scene.bastion.stop();
        assert_eq!(scene.refusal(), scene.at_bastion(Refusal::Unreachable));
        assert_eq!(scene.server.connections(), 0);

        // it was there to be reached
        scene.connection.bastion = None;
        let _known = common::known_hosts();
        let direct = Access {
            hop: None,
            ..scene.access()
        };
        assert!(Sftp.connect(&direct, &mut |_| {}).is_ok());
        assert_eq!(scene.server.connections(), 1);
    });
}

#[test]
fn a_bastion_chosen_and_not_given_is_refused() {
    timed(|| {
        let mut scene = Scene::new("disparu.exemple.lan");
        scene.reachable_directly();
        let _known = common::known_hosts();
        let without = Access {
            hop: None,
            ..scene.access()
        };
        let mut said = 0;
        let made = Sftp.connect(&without, &mut |_| said += 1);
        assert_eq!(refused(made), Refusal::BastionGone);
        assert_eq!((said, scene.server.connections()), (0, 0));
    });
}

#[test]
fn says_who_refused() {
    timed(|| {
        let mut scene = Scene::new("refus.exemple.lan");
        let to = || "refus.exemple.lan:22".to_string();
        let name = || BASTION.to_string();

        scene.forward(Forward::Forbidden);
        let forbids = Refusal::BastionForbids {
            name: name(),
            to: to(),
        };
        assert_eq!(scene.refusal(), forbids);
        // a refused way through leaves nothing open on the bastion
        scene.bastion.wait_until_closed();

        let cannot = |to| Refusal::BastionCannotReach { name: name(), to };
        scene.forward(Forward::Failed);
        assert_eq!(scene.refusal(), cannot(to()));
        // (a name the bastion does not know)
        scene.bastion.set(|s| s.forwards.clear());
        assert_eq!(scene.refusal(), cannot(to()));
        scene.connection.settings = settings("2001:db8::1", 22);
        assert_eq!(scene.refusal(), cannot("[2001:db8::1]:22".into()));

        // the bastion takes only keys, and has none of them
        (scene.bastion).set(|s| s.methods = vec![MethodKind::PublicKey]);
        let refusal = scene.refusal();
        assert!(
            matches!(&refusal, Refusal::AtBastion { refusal, .. }
                if matches!(**refusal, Refusal::Refused { .. })),
            "{refusal:?}"
        );
        assert_eq!(scene.server.connections(), 0);

        scene.bastion.stop();
        assert_eq!(scene.refusal(), scene.at_bastion(Refusal::Unreachable));

        // (a label too long for DNS: refused without asking any server)
        scene.hop.host = format!("{}.exemple.fr", "a".repeat(64));
        scene.hop.port = 22;
        let unknown = Refusal::AtBastion {
            name: name(),
            address: format!("{}:22", scene.hop.host),
            refusal: Box::new(Refusal::NameNotFound),
        };
        assert_eq!(scene.refusal(), unknown);
        assert_eq!(scene.server.connections(), 0);
    });
}

#[test]
fn the_addresses_said_are_those_of_the_ssh_config() {
    timed(|| {
        let mut scene = Scene::new("alias.exemple.lan");
        scene.connection.settings = settings("srv-alias", 22);
        scene.hop.host = "bastion-alias".into();
        let cannot = Refusal::BastionCannotReach {
            name: BASTION.into(),
            to: "vrai.exemple.lan:2200".into(),
        };
        assert_eq!(scene.refusal(), cannot);
        assert_eq!(scene.bastion.asked(), ["vrai.exemple.lan:2200"]);
        scene.bastion.stop();
        assert_eq!(scene.refusal(), scene.at_bastion(Refusal::Unreachable));
    });
}

#[test]
fn each_key_is_checked_under_its_own_host() {
    timed(|| {
        let mut scene = Scene::unknown("empreintes.exemple.lan");
        let bastion_host = format!("[127.0.0.1]:{}", scene.bastion.port());

        let known_hosts = common::home().join(".ssh").join("known_hosts");
        let unknown = |host: String, key| Refusal::UnknownHost {
            host,
            key,
            known_hosts: known_hosts.display().to_string(),
        };
        let shown = format!("{} (127.0.0.1)", scene.bastion_address());
        let asked = scene.at_bastion(unknown(shown, scene.bastion.key_text()));
        assert_eq!(scene.refusal(), asked);
        // the server's key, trusted, is not the bastion's
        scene.trust = (None, Some(scene.bastion.key_text()));
        assert_eq!(scene.refusal(), asked);
        scene.trust = (Some(scene.server.key_text()), None);
        assert_eq!(scene.refusal(), asked);
        assert!(scene.bastion.passwords().is_empty());
        assert_eq!(scene.server.connections(), 0);
        assert_eq!(lines_for(&bastion_host), 0);

        // the server's name was resolved by the bastion: no address to show
        let asked = unknown("empreintes.exemple.lan:22".into(), scene.server.key_text());
        scene.trust = (Some(scene.bastion.key_text()), None);
        assert_eq!(scene.refusal(), asked);
        // (known by now; and its key trusted is not the server's)
        assert_eq!(scene.refusal(), asked);
        assert!(scene.server.passwords().is_empty());
        assert_eq!(lines_for(&bastion_host), 1);
        assert_eq!(lines_for("empreintes.exemple.lan"), 0);

        scene.trust = (None, Some(scene.server.key_text()));
        drop(scene.session());
        scene.trust = (None, None);
        drop(scene.session());
        assert_eq!(lines_for(&bastion_host), 1);
        assert_eq!(lines_for("empreintes.exemple.lan"), 1);

        let known = scene.bastion.key_text();
        scene.bastion.set(|s| s.host_key = sshd::new_key());
        let changed = Refusal::KeyChanged {
            known,
            received: scene.bastion.key_text(),
        };
        let through = scene.bastion.asked().len();
        assert_eq!(scene.refusal(), scene.at_bastion(changed));
        assert_eq!(scene.bastion.asked().len(), through);
        scene.all_through_the_bastion();
    });
}

#[test]
fn each_secret_goes_to_its_own_server() {
    timed(|| {
        let mut scene = Scene::new("secrets.exemple.lan");
        let said = format!("{:?}", scene.access());
        assert!(
            !said.contains(AT_BASTION) && !said.contains(AT_SERVER),
            "{said}"
        );
        drop(scene.session());
        assert_eq!(scene.bastion.passwords(), [AT_BASTION]);
        assert_eq!(scene.server.passwords(), [AT_SERVER]);

        // a secret missing or wrong is asked for the one it is for, the bastion first
        let needs = |r: &Refusal| matches!(r, Refusal::NeedsSecret { .. });
        scene.secrets = (None, None);
        let refusal = scene.refusal();
        assert!(
            matches!(&refusal, Refusal::AtBastion { refusal, .. } if needs(refusal)),
            "{refusal:?}"
        );
        assert_eq!(scene.server.connections(), 1);
        scene.secrets.0 = Some(Secret::new(AT_BASTION));
        let refusal = scene.refusal();
        assert!(needs(&refusal), "{refusal:?}");
        scene.secrets.1 = Some(Secret::new("un-autre"));
        assert_eq!(scene.refusal(), Refusal::SecretRefused);
        assert_eq!(scene.bastion.passwords(), [AT_BASTION; 3]);
        assert_eq!(scene.server.passwords(), [AT_SERVER, "un-autre"]);
    });
}

#[test]
fn a_silent_server_behind_is_the_servers_fault() {
    timed(|| {
        let mut scene = Scene::new("muet.exemple.lan");
        scene.source = Box::new(Within {
            bastion: LONG,
            server: SHORT,
        });
        // a server that says who it is, then nothing: its half-made session must not keep the
        // bastion's open
        let stalled = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = stalled.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            for client in stalled.incoming() {
                let mut client = client.unwrap();
                client.write_all(b"SSH-2.0-muet\r\n").unwrap();
                kept.push(client);
            }
        });
        for silent in [Forward::Silent, Forward::Unanswered, Forward::To(address)] {
            scene.forward(silent);
            assert_eq!(scene.refusal(), Refusal::Unreachable, "{silent:?}");
            scene.bastion.wait_until_closed();
        }
        assert_eq!(scene.bastion.asked().len(), 3);
        assert_eq!(scene.server.connections(), 0);
    });
}

#[test]
fn a_silent_bastion_is_the_bastions_fault() {
    timed(|| {
        let mut scene = Scene::new("derriere-un-muet.exemple.lan");
        scene.source = Box::new(Within {
            bastion: SHORT,
            server: LONG,
        });
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        scene.hop.port = silent.local_addr().unwrap().port();
        for greeting in ["", "SSH-2.0-muet\r\n"] {
            let accepted = std::thread::scope(|s| {
                let accepted = s.spawn(|| {
                    let (mut client, _) = silent.accept().unwrap();
                    client.write_all(greeting.as_bytes()).unwrap();
                    client
                });
                let refusal = Refusal::AtBastion {
                    name: BASTION.into(),
                    address: format!("127.0.0.1:{}", scene.hop.port),
                    refusal: Box::new(Refusal::Unreachable),
                };
                assert_eq!(scene.refusal(), refusal);
                accepted.join().unwrap()
            });
            // and its connection is closed, not left behind
            let mut accepted = accepted;
            accepted.set_read_timeout(Some(LONG)).unwrap();
            let ended = accepted.read_to_end(&mut Vec::new());
            assert!(
                !matches!(&ended, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut),
                "{ended:?}"
            );
        }
        assert_eq!(scene.server.connections(), 0);
    });
}

#[test]
fn a_bastion_with_only_unknown_ways_is_refused() {
    timed(|| {
        let mut scene = Scene::new("inconnu.exemple.lan");
        (scene.bastion).set(|s| s.methods = vec![MethodKind::KeyboardInteractive]);
        scene.hop.key = sshd::key_file("cle-bastion", &sshd::new_key(), Some("phrase"));
        let why = "il demande une authentification que Hold ne connaît pas.".to_string();
        let refusal = scene.at_bastion(Refusal::Refused { why });
        for auth in [SftpAuth::Password, SftpAuth::Agent, SftpAuth::Key] {
            scene.hop.auth = auth;
            for secret in [None, Some(Secret::new(AT_BASTION))] {
                scene.secrets.0 = secret;
                assert_eq!(scene.refusal(), refusal, "{auth:?}");
            }
        }
        assert!(scene.bastion.passwords().is_empty());
        assert_eq!(scene.server.connections(), 0);
    });
}

#[test]
fn a_bastion_lost_while_the_server_opens_is_the_bastions_fault() {
    timed(|| {
        let mut scene = Scene::new("perdu.exemple.lan");
        let refusal = scene.at_bastion(Refusal::Unreachable);
        for silent in [Forward::Silent, Forward::Unanswered] {
            scene.forward(silent);
            let through = scene.bastion.asked().len();
            let Scene {
                bastion,
                connection,
                hop,
                secrets,
                ..
            } = &mut scene;
            let _known = common::known_hosts();
            std::thread::scope(|s| {
                let opening = s.spawn(|| {
                    let access = Access {
                        hop: Some(HopAccess {
                            hop,
                            secret: secrets.0.as_ref(),
                            trust: None,
                        }),
                        ..Access::direct(connection, secrets.1.as_ref(), None)
                    };
                    refused(Sftp.connect(&access, &mut |_| {}))
                });
                while bastion.asked().len() == through {
                    std::thread::sleep(Duration::from_millis(10));
                }
                bastion.stop();
                let since = Instant::now();
                assert_eq!(opening.join().unwrap(), refusal, "{silent:?}");
                // (its end was seen, not the limit reached)
                assert!(since.elapsed() < Duration::from_secs(10));
            });
            bastion.restart();
        }
        assert_eq!(scene.server.connections(), 0);
    });
}

/// Waits until `session` is open again.
fn wait_until_open(session: &dyn Session) {
    let since = Instant::now();
    while session.health() != Health::Open {
        assert!(since.elapsed() < LONG, "{:?}", session.health());
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn comes_back_through_the_bastion() {
    timed(|| {
        let mut scene = Scene::new("retour.exemple.lan");
        scene.reachable_directly();
        let session = scene.session();
        // (held to the end: the session reads known_hosts on its own when it comes back)
        let _known = common::known_hosts();

        scene.bastion.stop();
        let since = Instant::now();
        assert_eq!(list(session.as_ref(), ""), Err(ListError::ServerSilent));
        assert!(since.elapsed() < Duration::from_secs(10));
        assert!(matches!(session.health(), Health::Lost { .. }));
        assert_eq!(scene.server.connections(), 1);

        scene.bastion.restart();
        wait_until_open(session.as_ref());
        assert_eq!(list(session.as_ref(), ""), Ok(0));
        assert_eq!(scene.bastion.connections(), 2);
        assert_eq!(scene.server.connections(), 2);
        scene.all_through_the_bastion();
        assert_eq!(scene.bastion.passwords(), [AT_BASTION; 2]);
        assert_eq!(scene.server.passwords(), [AT_SERVER; 2]);
    });
}

#[test]
fn a_bastion_that_dies_loses_the_request_under_way() {
    timed(|| {
        let mut scene = Scene::new("coupure.exemple.lan");
        let session = scene.session();
        let _known = common::known_hosts();
        std::thread::scope(|s| {
            let listing = s.spawn(|| list(session.as_ref(), STUCK));
            while !scene.server.listed().iter().any(|l| l == STUCK) {
                std::thread::sleep(Duration::from_millis(10));
            }
            scene.bastion.stop();
            let since = Instant::now();
            assert_eq!(listing.join().unwrap(), Err(ListError::ServerSilent));
            // (well before the 20 s of a request)
            assert!(since.elapsed() < Duration::from_secs(10));
        });
        assert!(matches!(session.health(), Health::Lost { .. }));
        scene.all_through_the_bastion();
    });
}

/// A listing goes on with the connection it began on: what it finds once that one is replaced
/// says nothing of the new one.
#[test]
fn a_late_failure_leaves_the_new_connection_alone() {
    timed(|| {
        let mut scene = Scene::new("tardif.exemple.lan");
        let session = scene.session();
        let session = session.as_ref();
        let _known = common::known_hosts();
        let bastion = Mutex::new(&mut scene.bastion);
        let replaced = AtomicBool::new(false);
        // (asked between two requests of the listing, inside the session's runtime: on a thread
        // apart)
        let between = || {
            if !replaced.swap(true, Ordering::SeqCst) {
                std::thread::scope(|s| {
                    s.spawn(|| {
                        let mut bastion = bastion.lock().unwrap();
                        bastion.stop();
                        bastion.restart();
                        // (found closed and opened again now, or lost and coming back)
                        let _ = list(session, "");
                        wait_until_open(session);
                        assert_eq!(list(session, ""), Ok(0));
                    });
                });
            }
            false
        };
        let late = session.list("", 100, &between, &mut |_| panic!("an entry"));
        assert_eq!(late, Err(ListError::ServerSilent));
        assert_eq!(session.health(), Health::Open);
        assert_eq!(list(session, ""), Ok(0));
        assert_eq!(scene.bastion.connections(), 2);
        scene.all_through_the_bastion();
    });
}

#[test]
fn closing_closes_both() {
    timed(|| {
        let scene = Scene::new("fermer.exemple.lan");
        let session = scene.session();
        drop(session);
        scene.server.wait_until_closed();
        scene.bastion.wait_until_closed();
    });
}

#[test]
fn reach_stops_at_the_bastion() {
    timed(|| {
        let mut scene = Scene::new("tester.exemple.lan");
        let reach = |scene: &Scene| {
            let _known = common::known_hosts();
            let mut said = Vec::new();
            let reached = hold_remote::sources()
                .reach(&scene.hop_access(), &mut |s| said.push(s.to_string()));
            (reached, said)
        };
        let said = vec!["Connexion au bastion Bastion prod".to_string()];
        assert_eq!(reach(&scene), (Ok(()), said));
        scene.bastion.wait_until_closed();

        scene.secrets.0 = Some(Secret::new("un-autre"));
        let refusal = scene.at_bastion(Refusal::SecretRefused);
        assert_eq!(reach(&scene).0, Err(refusal));
        assert!(scene.bastion.asked().is_empty());
        assert_eq!(scene.server.connections(), 0);
    });
}

#[test]
fn ftp_goes_through_no_bastion() {
    timed(|| {
        let mut scene = Scene::new("ftp.exemple.lan");
        scene.connection.settings = ConnectionSettings::new(RemoteKind::Ftp);
        if let ConnectionSettings::Ftp { host, port, .. } = &mut scene.connection.settings {
            *host = "127.0.0.1".into();
            *port = Some(scene.server.port());
        }
        let refusal = Refusal::Refused {
            why: "pas de bastion pour ce type".into(),
        };
        assert_eq!(refused(Ftp.connect(&scene.access(), &mut |_| {})), refusal);
        assert_eq!(scene.server.connections(), 0);
        assert_eq!(scene.bastion.connections(), 0);
    });
}
