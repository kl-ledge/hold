//! The `ProxyCommand` of `~/.ssh/config` (spec `2026-12-29-hold-proxycommand-design.md`), with the
//! servers of `common::sshd` and a program really started: this one, which `main` runs as a relay
//! when it is asked to. Hence no test harness: libtest writes on the output that would carry SSH.
//!
//! The hosts are names no one resolves, or addresses where a server counts who comes: a direct
//! connection fails, or is seen.

mod common;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use common::sshd::{Forward, Setup, Sshd};
use hold_core::remote::connection::SftpAuth;
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Hop, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{Access, HopAccess, RemoteSource, Session};
use hold_remote::sftp::{Sftp, Within};

const PASSWORD: &str = "secret-du-serveur";
const LONG: Duration = Duration::from_secs(40);

type Opened = Result<Arc<dyn Session>, Refusal>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--as-relay") => return relay(&args[1], &args[2..]),
        Some("--as-mute") => return mute(&args[1], false),
        Some("--as-polite") => return mute(&args[1], true),
        Some("--as-end") => return,
        _ => {}
    }
    let tests: [(&str, fn()); 9] = [
        ("a_server_through_a_program", a_server_through_a_program),
        (
            "an_unknown_key_is_asked_without_an_address",
            an_unknown_key_is_asked_without_an_address,
        ),
        ("a_bastion_through_a_program", a_bastion_through_a_program),
        ("a_missing_program_is_said", a_missing_program_is_said),
        ("a_program_that_ends_is_said", a_program_that_ends_is_said),
        (
            "a_line_that_does_not_read_is_refused",
            a_line_that_does_not_read_is_refused,
        ),
        ("a_silent_program_is_killed", a_silent_program_is_killed),
        (
            "a_program_silent_after_its_greeting_is_killed",
            a_program_silent_after_its_greeting_is_killed,
        ),
        (
            "what_the_server_says_stays_the_server_s",
            what_the_server_says_stays_the_server_s,
        ),
    ];
    // libtest's options, as far as they choose the tests; none here is ignored
    let (mut filters, mut skipped) = (Vec::new(), Vec::new());
    let (mut exact, mut list, mut ignored) = (false, false, false);
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--exact" => exact = true,
            "--list" => list = true,
            "--ignored" => ignored = true,
            "--skip" => skipped.extend(rest.next()),
            "--test-threads" | "--color" | "--format" | "--logfile" => drop(rest.next()),
            _ if arg.starts_with('-') => {}
            _ => filters.push(arg),
        }
    }
    let named = |name: &str, by: &[String]| {
        by.iter().any(|f| {
            if exact {
                name == f
            } else {
                name.contains(f.as_str())
            }
        })
    };
    let chosen = tests.into_iter().filter(|(name, _)| {
        !ignored && (filters.is_empty() || named(name, &filters)) && !named(name, &skipped)
    });
    let mut passed = 0;
    for (name, test) in chosen {
        if list {
            println!("{name}: test");
            continue;
        }
        common::timed(test);
        println!("test {name} ... ok");
        passed += 1;
    }
    if !list {
        println!("test result: ok. {passed} passed");
    }
}

/// Joins its input and output to `127.0.0.1:port`, told first to `told` as `arg arg`.
fn relay(port: &str, args: &[String]) {
    let (told, place) = args.split_first().unwrap();
    std::fs::write(told, place.join(" ")).unwrap();
    let server = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    let (mut to, mut from) = (server.try_clone().unwrap(), server);
    std::thread::spawn(move || {
        copy(&mut std::io::stdin().lock(), &mut to);
        let _ = to.shutdown(Shutdown::Both);
    });
    copy(&mut from, &mut std::io::stdout().lock());
}

/// Copies until either ends, each piece sent at once.
fn copy(from: &mut dyn Read, to: &mut dyn Write) {
    let mut piece = [0; 16 * 1024];
    while let Ok(n @ 1..) = from.read(&mut piece) {
        if to.write_all(&piece[..n]).and_then(|()| to.flush()).is_err() {
            return;
        }
    }
}

/// Holds a connection to `port` and never says anything, even once its input ended.
fn mute(port: &str, greets: bool) {
    if greets {
        copy(&mut &b"SSH-2.0-muet\r\n"[..], &mut std::io::stdout().lock());
    }
    let _held = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    std::thread::sleep(LONG);
}

/// Adds `Host name` to `~/.ssh/config`, with `lines`.
fn host(name: &str, lines: &str) {
    let path = common::home().join(".ssh").join("config");
    let mut file = (std::fs::OpenOptions::new().create(true).append(true))
        .open(path)
        .unwrap();
    writeln!(file, "Host {name}\n{lines}").unwrap();
}

/// A `ProxyCommand` that starts this program with `args`.
fn myself(args: &str) -> String {
    let me = std::env::current_exe().unwrap();
    format!(" ProxyCommand \"{}\" {args}\n", me.display())
}

/// The file where the relay of `name` writes what it was given.
fn told(name: &str) -> String {
    let path = common::home().join(name);
    path.display().to_string()
}

fn connection(host: &str, port: u16) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(1), "srv-interne", RemoteKind::Sftp);
    c.settings = ConnectionSettings::Sftp {
        host: host.into(),
        port,
        user: "alice".into(),
        auth: SftpAuth::Password,
        key: String::new(),
    };
    c
}

fn trust(name: &str, port: u16, server: &Sshd) {
    let (path, _lock) = common::known_hosts();
    let key = server.setup().host_key;
    russh::keys::known_hosts::learn_known_hosts_path(name, port, key.public_key(), path).unwrap();
}

fn connect(source: &dyn RemoteSource, c: &Connection) -> (Opened, Vec<String>) {
    let _known = common::known_hosts();
    let mut said = Vec::new();
    let secret = Secret::new(PASSWORD);
    let made = source.connect(&Access::direct(c, Some(&secret), None), &mut |s| {
        said.push(s.to_string());
    });
    (made, said)
}

fn refusal(c: &Connection) -> Refusal {
    match connect(&Sftp, c).0 {
        Ok(_) => panic!("connected"),
        Err(refusal) => refusal,
    }
}

fn a_server_through_a_program() {
    let server = Sshd::start(Setup::with_password(PASSWORD));
    let file = told("seul");
    let command = myself(&format!(
        "--as-relay {} \"{file}\" %h %p %r %n",
        server.port()
    ));
    host(
        "seul",
        &format!(" HostName srv.exemple.lan\n Port 2200\n{command}"),
    );
    trust("srv.exemple.lan", 2200, &server);

    let (made, said) = connect(&Sftp, &connection("seul", 22));
    let session = made.unwrap_or_else(|e| panic!("refused: {e:?}"));

    // the name goes to the program as it is: the PC resolves nothing
    assert_eq!(said[..2], ["Connexion", "Vérification de l'hôte"]);
    let place = std::fs::read_to_string(file).unwrap();
    assert_eq!(place, "srv.exemple.lan 2200 alice seul");
    assert_eq!(session.list("", 100, &|| false, &mut |_| {}), Ok(0));
    assert_eq!(server.connections(), 1);
    // the program ends with the session
    drop(session);
    server.wait_until_closed();
}

fn an_unknown_key_is_asked_without_an_address() {
    let server = Sshd::start(Setup::with_password(PASSWORD));
    let command = myself(&format!(
        "--as-relay {} \"{}\"",
        server.port(),
        told("neuf")
    ));
    host("neuf", &format!(" HostName neuf.exemple.lan\n{command}"));
    match refusal(&connection("neuf", 22)) {
        Refusal::UnknownHost { host, key, .. } => {
            assert_eq!(host, "neuf.exemple.lan:22");
            assert_eq!(key, server.key_text());
        }
        other => panic!("{other:?}"),
    }
    assert!(server.passwords().is_empty());
}

fn hop(host: &str) -> Hop {
    Hop {
        id: None,
        name: "Bastion prod".into(),
        host: host.into(),
        port: 22,
        user: "bob".into(),
        auth: SftpAuth::Password,
        key: String::new(),
        remember: false,
    }
}

fn a_bastion_through_a_program() {
    let server = Sshd::start(Setup::with_password(PASSWORD));
    let bastion = Sshd::start(Setup::with_password("secret-du-bastion"));
    let to = Forward::To(server.address());
    bastion.set(|s| s.forwards = [("derriere.exemple.lan:22".to_string(), to)].into());
    let command = myself(&format!(
        "--as-relay {} \"{}\"",
        bastion.port(),
        told("b-prog")
    ));
    host("b-prog", &format!(" HostName b.exemple.lan\n{command}"));
    // (the bastion wins over the server's own line)
    host("derriere.exemple.lan", " ProxyCommand absent.exe %h\n");
    trust("b.exemple.lan", 22, &bastion);
    trust("derriere.exemple.lan", 22, &server);

    let c = connection("derriere.exemple.lan", 22);
    let hop = hop("b-prog");
    let (at_bastion, at_server) = (Secret::new("secret-du-bastion"), Secret::new(PASSWORD));
    let access = Access {
        hop: Some(HopAccess {
            hop: &hop,
            secret: Some(&at_bastion),
            trust: None,
        }),
        ..Access::direct(&c, Some(&at_server), None)
    };
    let _known = common::known_hosts();
    let session = (Sftp.connect(&access, &mut |_| {})).unwrap_or_else(|e| panic!("refused: {e:?}"));
    assert_eq!(session.list("", 100, &|| false, &mut |_| {}), Ok(0));
    assert_eq!(bastion.asked(), ["derriere.exemple.lan:22"]);
    assert_eq!((bastion.connections(), server.connections()), (1, 1));
    drop(session);
    bastion.wait_until_closed();
}

/// Refused on both ways, a server that would answer directly never reached.
fn never_direct(name: &str, line: &str, expected: &Refusal) {
    let server = Sshd::start(Setup::with_password(PASSWORD));
    let place = format!(" HostName 127.0.0.1\n Port {}\n{line}", server.port());
    host(name, &place);
    trust("127.0.0.1", server.port(), &server);
    assert_eq!(refusal(&connection(name, 22)), *expected);

    let hop = hop(name);
    let access = HopAccess {
        hop: &hop,
        secret: None,
        trust: None,
    };
    let at_bastion = Refusal::AtBastion {
        name: "Bastion prod".into(),
        address: format!("127.0.0.1:{}", server.port()),
        refusal: Box::new(expected.clone()),
    };
    assert_eq!(Sftp.reach(&access, &mut |_| {}), Err(at_bastion));
    assert_eq!(server.connections(), 0);
}

fn a_missing_program_is_said() {
    let program = "hold-absent.exe".to_string();
    let line = " ProxyCommand hold-absent.exe %h %p\n";
    never_direct("absent", line, &Refusal::ProxyCommandMissing { program });
}

fn a_program_that_ends_is_said() {
    let me = std::env::current_exe().unwrap();
    let program = me.file_name().unwrap().to_string_lossy().into_owned();
    never_direct(
        "fini",
        &myself("--as-end"),
        &Refusal::ProxyCommandEnded { program },
    );
}

fn a_line_that_does_not_read_is_refused() {
    let line = myself("--as-relay %h | tee x");
    never_direct("tube", &line, &Refusal::ProxyCommandUnread);
}

/// The program `mode` of this file never ends by itself: killed once a server alone, then a
/// bastion, is given up.
fn killed(name: &str, mode: &str) {
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    host(name, &myself(&format!("{mode} {port}")));
    let short = Duration::from_secs(3);
    let within = Within {
        bastion: short,
        server: short,
    };
    let gone = |refused: std::thread::JoinHandle<Option<Refusal>>| {
        let (mut line, _) = held.accept().unwrap();
        let refusal = refused.join().unwrap();
        // (Windows resets the connection of a program it kills)
        line.set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        match line.read(&mut [0; 1]) {
            Ok(n) => assert_eq!(n, 0),
            Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::ConnectionReset, "still runs"),
        }
        refusal
    };
    let c = connection(name, 22);
    let alone = std::thread::spawn(move || connect(&within, &c).0.err());
    assert_eq!(gone(alone), Some(Refusal::Unreachable));
    let hop = hop(name);
    let bastion = std::thread::spawn(move || {
        let access = HopAccess {
            hop: &hop,
            secret: None,
            trust: None,
        };
        within.reach(&access, &mut |_| {}).err()
    });
    assert!(
        matches!(gone(bastion), Some(Refusal::AtBastion { refusal, .. }) if *refusal == Refusal::Unreachable)
    );
}

fn a_silent_program_is_killed() {
    killed("muet", "--as-mute");
}

fn a_program_silent_after_its_greeting_is_killed() {
    killed("poli", "--as-polite");
}

fn what_the_server_says_stays_the_server_s() {
    let server = Sshd::start(Setup::with_password("un-autre"));
    let command = myself(&format!(
        "--as-relay {} \"{}\"",
        server.port(),
        told("refus")
    ));
    host("refus", &format!(" HostName refus.exemple.lan\n{command}"));
    trust("refus.exemple.lan", 22, &server);
    assert_eq!(refusal(&connection("refus", 22)), Refusal::SecretRefused);
}
