//! SFTP's SSH session (the server's key, then signing in) against the test server of
//! `common::sshd`, which runs in the test's process; then that server's own forwarding, which
//! the tests of the bastion rest on.

mod common;

use std::sync::Arc;

use common::sshd::{self, Forward, Setup, Sshd};
use hold_core::remote::connection::SftpAuth;
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Refusal, RemoteKind, Secret,
};
use hold_core::state::KnownKey;
use hold_engine::remote::{Access, RemoteSource, Session};
use hold_remote::sftp::{Sftp, steps};
use russh::client::{self, AuthResult};
use russh::keys::PrivateKeyWithHashAlg;
use russh::{ChannelOpenFailure, Error, MethodKind};

const PASSWORD: &str = "mot-de-passe-du-test";

fn connection(port: u16) -> Connection {
    let mut c = Connection::new(ConnectionId::Typed(1), "srv", RemoteKind::Sftp);
    c.settings = ConnectionSettings::Sftp {
        host: "127.0.0.1".into(),
        port,
        user: "alice".into(),
        auth: SftpAuth::Password,
        key: String::new(),
    };
    c
}

/// A connection to `server` with `password`, and the steps it went through.
fn connect(
    server: &Sshd,
    password: &str,
    trust: Option<&str>,
) -> (Result<Arc<dyn Session>, Refusal>, Vec<String>) {
    let _known = common::known_hosts();
    let mut said = Vec::new();
    let session = Sftp.connect(
        &Access::direct(
            &connection(server.port()),
            Some(&Secret::new(password)),
            trust,
        ),
        &mut |s| said.push(s.to_string()),
    );
    (session, said)
}

/// The refusal of a connection that must not open.
fn refusal(made: (Result<Arc<dyn Session>, Refusal>, Vec<String>)) -> Refusal {
    match made.0 {
        Ok(_) => panic!("connected"),
        Err(e) => e,
    }
}

/// Writes `key` in `known_hosts` as the one trusted for `port`.
fn trust_in_file(port: u16, key: &russh::keys::PrivateKey) {
    let (path, _lock) = common::known_hosts();
    russh::keys::known_hosts::learn_known_hosts_path("127.0.0.1", port, key.public_key(), path)
        .unwrap();
}

fn known_hosts_text() -> String {
    let (path, _lock) = common::known_hosts();
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The lines of `known_hosts` for `port`.
fn lines_for(port: u16) -> Vec<String> {
    let host = format!("[127.0.0.1]:{port} ");
    known_hosts_text()
        .lines()
        .filter(|l| l.starts_with(&host))
        .map(str::to_string)
        .collect()
}

#[test]
fn connects_directly() {
    let setup = Setup::with_password(PASSWORD);
    let key = setup.host_key.clone();
    let server = Sshd::start(setup);
    trust_in_file(server.port(), &key);

    let (session, said) = connect(&server, PASSWORD, None);
    let session = session.expect("connected");

    assert_eq!(
        said,
        [
            steps::RESOLVING,
            steps::CONNECTING,
            steps::CHECKING_HOST,
            steps::PASSWORD
        ]
    );
    let listed = session.list("", 100, &|| false, &mut |_| panic!("an entry"));
    assert_eq!(listed.expect("listed"), 0);
    assert_eq!(server.connections(), 1);
    assert_eq!(server.passwords(), [PASSWORD]);
}

#[test]
fn an_unknown_key_is_asked_then_trusted() {
    let server = Sshd::start(Setup::with_password(PASSWORD));
    let port = server.port();

    let asked = refusal(connect(&server, PASSWORD, None));
    let Refusal::UnknownHost {
        host,
        key,
        known_hosts,
    } = asked
    else {
        panic!("{asked:?}");
    };
    assert_eq!(host, format!("127.0.0.1:{port} (127.0.0.1)"));
    assert_eq!(key, server.key_text());
    let path = common::home().join(".ssh").join("known_hosts");
    assert_eq!(known_hosts, path.display().to_string());
    // nothing sent nor written before the person trusts the key
    assert!(server.passwords().is_empty());
    assert!(lines_for(port).is_empty());

    connect(&server, PASSWORD, Some(&key)).0.expect("trusted");
    assert_eq!(lines_for(port).len(), 1);
    // and not asked again
    connect(&server, PASSWORD, None).0.expect("known");
    assert_eq!(lines_for(port).len(), 1);
}

#[test]
fn the_key_trusted_is_told_with_its_file() {
    let setup = Setup::with_password(PASSWORD);
    let key = setup.host_key.clone();
    let server = Sshd::start(setup);
    let told = || {
        let _known = common::known_hosts();
        hold_remote::sftp::known_key("127.0.0.1", server.port())
    };
    assert_eq!(told(), KnownKey::NotMet);
    trust_in_file(server.port(), &key);
    let path = common::home().join(".ssh").join("known_hosts");
    let trusted = KnownKey::Trusted {
        key: server.key_text(),
        file: path.display().to_string(),
    };
    assert_eq!(told(), trusted);
}

#[test]
fn a_changed_key_is_refused() {
    let server = Sshd::start(Setup::with_password(PASSWORD));
    let port = server.port();
    let old = sshd::new_key();
    trust_in_file(port, &old);
    let before = lines_for(port);

    let refused = refusal(connect(&server, PASSWORD, None));
    assert_eq!(
        refused,
        Refusal::KeyChanged {
            known: sshd::key_text(&old),
            received: server.key_text(),
        }
    );
    assert!(server.passwords().is_empty());
    assert_eq!(lines_for(port), before);

    // « Remplacer », after the second confirmation
    connect(&server, PASSWORD, Some(&server.key_text()))
        .0
        .expect("replaced");
    let after = lines_for(port);
    assert_eq!(after.len(), 1);
    assert_ne!(after, before);
}

#[test]
fn a_wrong_password_is_refused() {
    let setup = Setup::with_password(PASSWORD);
    let key = setup.host_key.clone();
    let server = Sshd::start(setup);
    trust_in_file(server.port(), &key);

    let refused = refusal(connect(&server, "un-autre", None));

    assert_eq!(refused, Refusal::SecretRefused);
    assert_eq!(server.passwords(), ["un-autre"]);
}

/// The ways in a server announces are the only ones tried, and asked for.
#[test]
fn a_way_the_server_does_not_take_is_neither_tried_nor_asked_for() {
    common::timed(|| {
        let setup = Setup::with_password(PASSWORD);
        let key = setup.host_key.clone();
        let server = Sshd::start(setup);
        trust_in_file(server.port(), &key);
        let own = sshd::new_key();
        let plain = sshd::key_file("cle-claire", &own, None);
        let closed = sshd::key_file("cle-fermee", &own, Some("phrase"));
        let with = |key: &str| {
            let mut c = connection(server.port());
            if let ConnectionSettings::Sftp { auth, key: k, .. } = &mut c.settings {
                (*auth, *k) = (SftpAuth::Key, key.into());
            }
            let _known = common::known_hosts();
            let mut said = Vec::new();
            let made = Sftp.connect(&Access::direct(&c, None, None), &mut |s| {
                said.push(s.to_string())
            });
            (made.err(), said.last().cloned().unwrap())
        };
        let refused = |why: &str| Some(Refusal::Refused { why: why.into() });
        let checked = || steps::CHECKING_HOST.to_string();

        server.set(|s| s.methods = vec![MethodKind::KeyboardInteractive]);
        let unknown = "il demande une authentification que Hold ne connaît pas.";
        for key in [&plain, &closed] {
            assert_eq!(with(key), (refused(unknown), checked()));
        }
        assert_eq!(
            refusal(connect(&server, PASSWORD, None)),
            refused(unknown).unwrap()
        );

        server.set(|s| s.methods = vec![MethodKind::Password]);
        for (key, name) in [(&plain, "cle-claire"), (&closed, "cle-fermee")] {
            let why = format!("la clé {name} n'a pas suffi.");
            assert_eq!(with(key), (refused(&why), checked()));
        }

        server.set(|s| s.methods = vec![MethodKind::PublicKey]);
        assert_eq!(with(&closed).0, Some(Refusal::NeedsSecret { tried: None }));
        assert_eq!(with(&plain).1, steps::key("cle-claire"));
        server.set(|s| s.key = Some(own.public_key().clone()));
        assert_eq!(with(&plain).0, None);
        let only_keys =
            "seules les clés SSH sont acceptées, et aucune des clés essayées n'a suffi.";
        assert_eq!(
            refusal(connect(&server, PASSWORD, None)),
            refused(only_keys).unwrap()
        );
        assert!(server.passwords().is_empty());
    });
}

#[test]
fn a_stopped_server_refuses_then_takes_connections_again() {
    let setup = Setup::with_password(PASSWORD);
    let key = setup.host_key.clone();
    let mut server = Sshd::start(setup);
    trust_in_file(server.port(), &key);
    let session = connect(&server, PASSWORD, None).0.expect("connected");

    server.stop();
    server.wait_until_closed();
    assert_eq!(
        refusal(connect(&server, PASSWORD, None)),
        Refusal::Unreachable
    );

    server.restart();
    connect(&server, PASSWORD, None).0.expect("back");
    assert_eq!(server.connections(), 2);
    drop(session);
}

/// A client of `russh` that takes any server key.
struct AnyKey;

impl client::Handler for AnyKey {
    type Error = Error;

    async fn check_server_key(
        &mut self,
        _key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

#[test]
fn the_test_server_forwards_a_channel() {
    common::timed(|| {
        let behind = Sshd::start(Setup::with_password(PASSWORD));
        let own = sshd::new_key();
        let forwards = [
            ("interne.exemple.lan:22", Forward::To(behind.address())),
            ("interdit.exemple.lan:22", Forward::Forbidden),
            ("panne.exemple.lan:22", Forward::Failed),
            ("muet.exemple.lan:22", Forward::Silent),
        ];
        let setup = Setup {
            key: Some(own.public_key().clone()),
            forwards: forwards
                .map(|(name, forward)| (name.to_string(), forward))
                .into(),
            ..Setup::default()
        };
        let bastion = Sshd::start(setup);

        sshd::runtime().block_on(async {
            let config = Arc::new(client::Config::default());
            let mut outer = client::connect(config.clone(), bastion.address(), AnyKey)
                .await
                .expect("the bastion");
            let own = PrivateKeyWithHashAlg::new(Arc::new(own), None);
            let signed = outer.authenticate_publickey("bob", own).await;
            assert!(matches!(signed, Ok(AuthResult::Success)), "{signed:?}");

            let open = async |name: &str| {
                outer
                    .channel_open_direct_tcpip(name, 22, "127.0.0.1", 0)
                    .await
            };
            for (name, expected) in [
                (
                    "interdit.exemple.lan",
                    ChannelOpenFailure::AdministrativelyProhibited,
                ),
                ("panne.exemple.lan", ChannelOpenFailure::ConnectFailed),
                ("inconnu.exemple.lan", ChannelOpenFailure::ConnectFailed),
            ] {
                match open(name).await {
                    Err(Error::ChannelOpenFailure(why)) => assert_eq!(why, expected, "{name}"),
                    other => panic!("{name}: {:?}", other.map(|_| "opened")),
                }
            }
            open("muet.exemple.lan").await.expect("opened, silent");

            let channel = open("interne.exemple.lan").await.expect("opened");
            let mut inner = client::connect_stream(config, channel.into_stream(), AnyKey)
                .await
                .expect("the server behind");
            let signed = inner.authenticate_password("alice", PASSWORD).await;
            assert!(matches!(signed, Ok(AuthResult::Success)), "{signed:?}");
        });

        assert_eq!(behind.connections(), 1);
        assert_eq!(behind.passwords(), [PASSWORD]);
        assert!(bastion.passwords().is_empty());
        assert_eq!(bastion.asked().len(), 5);
    });
}
