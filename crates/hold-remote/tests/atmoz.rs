//! SFTP against a real OpenSSH (`atmoz/sftp`, tools/remote-test), the spec's « Tests des
//! garanties » that need a real server:
//!
//! ```sh
//! tools/remote-test/up.sh
//! HOLD_REMOTE_TESTS=1 cargo test -p hold-remote -- --ignored
//! ```
//!
//! The engine's sequences (temporary names, aside, journal, restart) are tested against the
//! double in memory (`hold-engine`); these check that a real server gives what they rest on:
//! a rename that never replaces, an exclusive creation, `statvfs` and no `check-file`, a cut
//! that ends a request instead of hanging, and `known_hosts`.
//!
//! The tests run in a home folder of their own (its `.ssh/known_hosts`), without the user's
//! SSH agent.
//!
//! On a machine whose own sshd has the port 2222, set `HOLD_SFTP_PORT` to a free one for both
//! commands.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use hold_core::remote::connection::SftpAuth;
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Hop, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{Access, HopAccess, RemoteError, RemoteSource, Session};
use hold_remote::sftp::Sftp;

/// The port of compose.yaml's SFTP server, `HOLD_SFTP_PORT` as given to up.sh.
fn sftp_port() -> u16 {
    std::env::var("HOLD_SFTP_PORT").map_or(2222, |p| p.parse().unwrap())
}

/// The port of its bastion, which lets through to `sftp:22` and `sftp:23` only.
const BASTION_PORT: u16 = 2224;

/// tools/remote-test/keys, made by up.sh.
fn keys() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/remote-test/keys")
}

/// The tests' own home folder, set once before any connection; and the lock of its
/// `known_hosts`, which connections write.
fn home() -> &'static Mutex<PathBuf> {
    static HOME: OnceLock<Mutex<PathBuf>> = OnceLock::new();
    HOME.get_or_init(|| {
        assert!(
            std::env::var_os("HOLD_REMOTE_TESTS").is_some(),
            "start the servers (tools/remote-test/up.sh) and set HOLD_REMOTE_TESTS=1"
        );
        let home = std::env::temp_dir().join(format!("hold-remote-atmoz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        // SAFETY: done once, inside this `OnceLock`'s initialisation: every test waits here
        // before it reads the environment or connects, and libtest read its own before.
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::remove_var("SSH_AUTH_SOCK");
        }
        Mutex::new(home)
    })
}

fn password() -> Secret {
    let text = std::fs::read_to_string(keys().join("password")).expect("keys/password: run up.sh");
    Secret::new(text.trim())
}

fn connection(user: &str, port: u16, auth: SftpAuth) -> Connection {
    let mut c = Connection::new(ConnectionId::Typed(1), "atmoz", RemoteKind::Sftp);
    c.settings = ConnectionSettings::Sftp {
        host: "127.0.0.1".into(),
        port,
        user: user.into(),
        auth,
        key: match auth {
            SftpAuth::Key => keys().join("cle").to_string_lossy().into_owned(),
            _ => String::new(),
        },
    };
    c
}

/// A session of the password account on `port`, its host key trusted on first sight.
fn session(port: u16) -> Arc<dyn Session> {
    sign_in(
        &connection("mdp", port, SftpAuth::Password),
        Some(&password()),
    )
}

fn sign_in(c: &Connection, secret: Option<&Secret>) -> Arc<dyn Session> {
    let _known = home().lock().unwrap();
    match Sftp.connect(&Access::direct(c, secret, None), &mut |_| {}) {
        Ok(s) => s,
        Err(Refusal::UnknownHost { key, .. }) => Sftp
            .connect(&Access::direct(c, secret, Some(&key)), &mut |_| {})
            .unwrap_or_else(|e| panic!("trusted, then {e:?}")),
        Err(e) => panic!("{e:?}"),
    }
}

/// A folder of its own in the account's `depot`.
fn folder(s: &dyn Session, name: &str) -> String {
    let path = format!("/depot/{name}-{}", std::process::id());
    let _ = s.make_dir(&path);
    path
}

fn put(s: &dyn Session, path: &str, bytes: &[u8]) -> Result<u64, RemoteError> {
    s.write(path, 0, &mut &bytes[..], &|| false)
}

fn get(s: &dyn Session, path: &str) -> Vec<u8> {
    let mut out = Vec::new();
    s.read(path, 0, &mut out, &|| false).unwrap();
    out
}

/// A TCP relay to the server that can cut the connection once a number of bytes went up.
struct Cutter {
    port: u16,
    cut_after: Arc<AtomicU64>,
}

impl Cutter {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let cut_after = Arc::new(AtomicU64::new(0));
        let armed = cut_after.clone();
        std::thread::spawn(move || {
            for client in listener.incoming() {
                let Ok(client) = client else { continue };
                let Ok(server) = TcpStream::connect(("127.0.0.1", sftp_port())) else {
                    continue;
                };
                relay(client, server, armed.clone());
            }
        });
        Self { port, cut_after }
    }

    /// The next `bytes` sent up go through; then both sides are cut.
    fn cut_after(&self, bytes: u64) {
        self.cut_after.store(bytes, Ordering::SeqCst);
    }
}

fn relay(client: TcpStream, server: TcpStream, armed: Arc<AtomicU64>) {
    let (c2, s2) = (client.try_clone().unwrap(), server.try_clone().unwrap());
    let (c3, s3) = (client.try_clone().unwrap(), server.try_clone().unwrap());
    // down: as it comes
    std::thread::spawn(move || {
        let (mut from, mut to) = (s2, c2);
        let _ = std::io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Both);
    });
    // up: counted, cut when armed
    std::thread::spawn(move || {
        let (mut from, mut to) = (client, server);
        let mut buf = [0u8; 16 * 1024];
        let mut sent = 0u64;
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 || to.write_all(&buf[..n]).is_err() {
                break;
            }
            let limit = armed.load(Ordering::SeqCst);
            if limit > 0 {
                sent += n as u64;
                if sent >= limit {
                    armed.store(0, Ordering::SeqCst);
                    break;
                }
            }
        }
        let _ = c3.shutdown(Shutdown::Both);
        let _ = s3.shutdown(Shutdown::Both);
    });
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn an_unknown_host_is_asked_then_learned_and_a_changed_key_is_refused() {
    let relay = Cutter::start();
    let c = connection("mdp", relay.port, SftpAuth::Password);
    let secret = password();
    let home = home().lock().unwrap().clone();
    let key = match Sftp.connect(&Access::direct(&c, Some(&secret), None), &mut |_| {}) {
        Err(Refusal::UnknownHost { key, .. }) => key,
        other => panic!("{:?}", other.map(|_| ())),
    };
    assert!(
        key.starts_with("ED25519 SHA256:") || key.contains("SHA256:"),
        "{key}"
    );
    // trusted: it is written where ssh keeps them, and known from then on
    Sftp.connect(&Access::direct(&c, Some(&secret), Some(&key)), &mut |_| {})
        .unwrap();
    Sftp.connect(&Access::direct(&c, Some(&secret), None), &mut |_| {})
        .unwrap();
    // the server shows another key than the one kept: refused, nothing written
    let known_hosts = home.join(".ssh/known_hosts");
    let text = std::fs::read_to_string(&known_hosts).unwrap();
    let other = std::fs::read_to_string(keys().join("cle.pub")).unwrap();
    let other = other
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    let mine = format!("[127.0.0.1]:{}", relay.port);
    let changed: Vec<String> = text
        .lines()
        .map(|l| match l.starts_with(&mine) {
            true => format!("{mine} {other}"),
            false => l.to_string(),
        })
        .collect();
    std::fs::write(&known_hosts, changed.join("\n") + "\n").unwrap();
    match Sftp.connect(&Access::direct(&c, Some(&secret), None), &mut |_| {}) {
        Err(Refusal::KeyChanged { known, received }) => assert_ne!(known, received),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert_eq!(
        std::fs::read_to_string(&known_hosts).unwrap(),
        changed.join("\n") + "\n"
    );
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_key_account_signs_in_with_its_key_file_and_a_wrong_password_is_refused() {
    let s = sign_in(&connection("cle", sftp_port(), SftpAuth::Key), None);
    let dir = folder(s.as_ref(), "cle");
    put(s.as_ref(), &format!("{dir}/a.txt"), b"a").unwrap();
    assert_eq!(get(s.as_ref(), &format!("{dir}/a.txt")), b"a");
    let _known = home().lock().unwrap();
    let wrong = Secret::new("pas le bon");
    match Sftp.connect(
        &Access::direct(
            &connection("mdp", sftp_port(), SftpAuth::Password),
            Some(&wrong),
            None,
        ),
        &mut |_| {},
    ) {
        Err(Refusal::SecretRefused) => {}
        other => panic!("{:?}", other.map(|_| ())),
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn the_plain_rename_never_takes_a_name_that_is_there() {
    let s = session(sftp_port());
    // (its home is not writable, as OpenSSH's chroot wants: not known before a first rename)
    assert!(!s.refuses_taken_names());
    let dir = folder(s.as_ref(), "rename");
    let (a, b) = (format!("{dir}/a.txt"), format!("{dir}/b.txt"));
    put(s.as_ref(), &a, b"nouveau").unwrap();
    put(s.as_ref(), &b, b"ancien").unwrap();
    assert!(matches!(s.rename(&a, &b), Err(RemoteError::Exists)));
    assert!(
        s.refuses_taken_names(),
        "probed in the folder of that rename"
    );
    assert_eq!(get(s.as_ref(), &b), b"ancien");
    assert_eq!(get(s.as_ref(), &a), b"nouveau");
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_final_name_made_between_the_two_renames_is_not_replaced() {
    let (mine, other) = (session(sftp_port()), session(sftp_port()));
    let dir = folder(mine.as_ref(), "between");
    let (name, temp, aside) = (
        format!("{dir}/rapport.pdf"),
        format!("{dir}/.rapport.pdf.hold-1-0"),
        format!("{dir}/.rapport.pdf.hold-1-ancien"),
    );
    put(mine.as_ref(), &name, b"ancien").unwrap();
    put(mine.as_ref(), &temp, b"nouveau").unwrap();
    // the replacement: the old one aside, then the new one to its name...
    mine.rename(&name, &aside).unwrap();
    // ...but another client made the name meanwhile
    put(other.as_ref(), &name, b"celui d'un autre").unwrap();
    assert!(matches!(
        mine.rename(&temp, &name),
        Err(RemoteError::Exists)
    ));
    assert_eq!(get(mine.as_ref(), &name), b"celui d'un autre");
    assert_eq!(get(mine.as_ref(), &aside), b"ancien", "the old one kept");
    assert_eq!(get(mine.as_ref(), &temp), b"nouveau", "the new one kept");
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_concurrent_write_never_takes_a_file_being_made() {
    let (mine, other) = (session(sftp_port()), session(sftp_port()));
    let dir = folder(mine.as_ref(), "concurrent");
    let temp = format!("{dir}/.a.txt.hold-1-0");
    put(mine.as_ref(), &temp, b"le mien").unwrap();
    // writing from 0 is an exclusive creation: the other client's is refused
    assert!(matches!(
        put(other.as_ref(), &temp, b"le sien"),
        Err(RemoteError::Exists)
    ));
    assert_eq!(get(mine.as_ref(), &temp), b"le mien");
    // and the other client writing in the file meanwhile shows in its stamp
    let before = mine.stat(&temp).unwrap().unwrap();
    other
        .write(&temp, 7, &mut &b" et plus"[..], &|| false)
        .unwrap();
    let after = mine.stat(&temp).unwrap().unwrap();
    assert!(!before.same_item(&after));
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn openssh_has_free_space_and_no_check_file_so_a_cut_send_starts_again() {
    let s = session(sftp_port());
    assert!(s.free_space("/depot").is_some_and(|n| n > 0));
    let dir = folder(s.as_ref(), "check");
    let path = format!("{dir}/a.bin");
    put(s.as_ref(), &path, &[7u8; 4096]).unwrap();
    // (no hash to compare a part sent with: the engine sends again from the start)
    assert_eq!(s.check_file(&path, 4096), None);
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_cut_in_the_middle_of_a_write_ends_it_and_leaves_a_part() {
    let relay = Cutter::start();
    let s = session(relay.port);
    let dir = folder(s.as_ref(), "cut");
    let path = format!("{dir}/.gros.bin.hold-1-0");
    let bytes: Vec<u8> = (0..4 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    relay.cut_after(512 * 1024);
    let start = Instant::now();
    let cut = put(s.as_ref(), &path, &bytes);
    assert!(matches!(cut, Err(RemoteError::Lost)), "{cut:?}");
    assert!(start.elapsed() < Duration::from_secs(30), "ended, not hung");
    // what reached the server is a part, never the whole: a resume would need check-file
    let fresh = session(sftp_port());
    let part = fresh.stat(&path).unwrap().map_or(0, |st| st.size);
    assert!(part < bytes.len() as u64, "{part}");
    // the name stays Hold's own, and the next send can take it again
    fresh.remove_file(&path).unwrap();
    put(fresh.as_ref(), &path, &bytes).unwrap();
    assert_eq!(get(fresh.as_ref(), &path), bytes);
}

/// Makes on the server, as root in its container, the link `name` to `target` in `dir` (a
/// folder of the `mdp` account): the protocol has no use for Hold to make one.
fn link_on_server(dir: &str, name: &str, target: &str) {
    let at = format!("/home/mdp{dir}");
    let made = std::process::Command::new("docker")
        .args(["exec", "hold-remote-test-sftp-1", "ln", "-sfn", target])
        .arg(format!("{at}/{name}"))
        .status()
        .expect("docker");
    assert!(made.success(), "ln -s {target} {at}/{name}");
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_link_is_told_apart_and_deleting_it_takes_the_link_only() {
    let s = session(sftp_port());
    let dir = folder(s.as_ref(), "links");
    let target = format!("{dir}/releases");
    let _ = s.make_dir(&target);
    let _ = s.remove_file(&format!("{target}/index.php"));
    put(s.as_ref(), &format!("{target}/index.php"), b"<?php").unwrap();
    link_on_server(&dir, "current", "releases");
    link_on_server(&dir, "loop", "..");
    let current = format!("{dir}/current");
    // a link to a folder opens as one, and says it is a link
    assert!(s.stat(&current).unwrap().unwrap().dir);
    assert!(s.is_link(&current).unwrap());
    assert!(s.is_link(&format!("{dir}/loop")).unwrap());
    assert!(!s.is_link(&target).unwrap());
    assert!(!s.is_link(&format!("{dir}/none")).unwrap());
    // deleting it takes the link, never what it leads to
    s.remove_file(&current).unwrap();
    assert!(s.stat(&current).unwrap().is_none());
    assert_eq!(get(s.as_ref(), &format!("{target}/index.php")), b"<?php");
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_server_behind_a_bastion_opens_and_its_refusals_are_told_apart() {
    // `sftp` is a name of the containers' network: only the bastion can resolve it
    let behind = |port| {
        let mut c = connection("mdp", port, SftpAuth::Password);
        if let ConnectionSettings::Sftp { host, .. } = &mut c.settings {
            *host = "sftp".into();
        }
        c
    };
    let hop = Hop {
        id: None,
        name: "Bastion prod".into(),
        host: "127.0.0.1".into(),
        port: BASTION_PORT,
        user: "rebond".into(),
        auth: SftpAuth::Key,
        key: keys().join("cle").to_string_lossy().into_owned(),
        remember: false,
    };
    let secret = password();
    let _known = home().lock().unwrap();
    let connect = |c: &Connection, bastion: Option<&str>, server: Option<&str>| {
        let access = Access {
            hop: Some(HopAccess {
                hop: &hop,
                secret: None,
                trust: bastion,
            }),
            ..Access::direct(c, Some(&secret), server)
        };
        Sftp.connect(&access, &mut |_| {})
    };
    let c = behind(22);
    let bastion_key = match connect(&c, None, None).map(|_| ()) {
        Err(Refusal::AtBastion { refusal, .. }) => match *refusal {
            Refusal::UnknownHost { key, .. } => key,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    let key = match connect(&c, Some(&bastion_key), None).map(|_| ()) {
        Err(Refusal::UnknownHost { host, key, .. }) if host == "sftp:22" => key,
        other => panic!("{other:?}"),
    };
    let s = connect(&c, None, Some(&key)).unwrap_or_else(|e| panic!("trusted, then {e:?}"));
    let dir = folder(s.as_ref(), "bastion");
    // (larger than what an SSH channel lets through without an answer)
    let bytes: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
    let file = format!("{dir}/a.bin");
    assert_eq!(put(s.as_ref(), &file, &bytes), Ok(bytes.len() as u64));
    assert!(get(s.as_ref(), &file) == bytes);

    let name = || hop.name.clone();
    assert_eq!(
        connect(&behind(23), None, None).err(),
        Some(Refusal::BastionCannotReach {
            name: name(),
            to: "sftp:23".into()
        })
    );
    assert_eq!(
        connect(&behind(24), None, None).err(),
        Some(Refusal::BastionForbids {
            name: name(),
            to: "sftp:24".into()
        })
    );
}
