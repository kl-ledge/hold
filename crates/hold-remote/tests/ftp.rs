//! FTP against real servers (tools/remote-test, ftp/Dockerfile), the spec's « Tests des
//! garanties » that need one:
//!
//! ```sh
//! tools/remote-test/up.sh
//! HOLD_REMOTE_TESTS=1 cargo test -p hold-remote -- --ignored
//! ```
//!
//! Two servers that differ where Hold must not suppose: proftpd (MLSD, MLST, MFMT; refuses to
//! rename onto a name taken) and vsftpd (LIST only, dates to the minute; renames onto a name
//! taken). Neither offers TLS: an explicit FTPS connection to them is refused, never sent in
//! the clear.
//!
//! The same two with TLS and a certificate signed by itself (`ftps.exemple.lan`): proftpd in
//! explicit FTPS, required, on 21; vsftpd in implicit FTPS on 990. Both want the files'
//! connections encrypted and taking up the control's TLS session: a file that goes and comes
//! back went encrypted.
//!
//! The engine's sequences (temporary names, aside, journal, restart) are tested against the
//! double in memory (`hold-engine`); these check that a real server gives what they rest on.

mod common;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use hold_core::entry::EntryKind;
use hold_core::remote::certificate::{BadCertificate, CertReason};
use hold_core::remote::connection::{FtpTls, SftpAuth};
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Health, Hop, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{Access, HopAccess, RemoteError, RemoteSource, Session};
use hold_remote::ftp::Ftp;

/// proftpd of compose.yaml.
const PROFTPD: &str = "10.80.16.10";
/// vsftpd of compose.yaml.
const VSFTPD: &str = "10.80.16.11";
const BOTH: [&str; 2] = [PROFTPD, VSFTPD];
/// The FTPS servers of compose.yaml: their address, port and encryption.
const FTPS: [(&str, u16, FtpTls); 2] = [
    ("10.80.16.12", 21, FtpTls::Explicit),
    ("10.80.16.13", 990, FtpTls::Implicit),
];

/// tools/remote-test/keys, made by up.sh.
fn keys() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/remote-test/keys")
}

fn password() -> Secret {
    assert!(
        std::env::var_os("HOLD_REMOTE_TESTS").is_some(),
        "start the servers (tools/remote-test/up.sh) and set HOLD_REMOTE_TESTS=1"
    );
    let text = std::fs::read_to_string(keys().join("password")).expect("keys/password: run up.sh");
    Secret::new(text.trim())
}

fn connection(host: &str, port: u16, user: &str, tls: FtpTls, passive: bool) -> Connection {
    let mut c = Connection::new(ConnectionId::Typed(1), "ovh-perso", RemoteKind::Ftp);
    c.settings = ConnectionSettings::Ftp {
        host: host.into(),
        port: Some(port),
        user: user.into(),
        anonymous: user.is_empty(),
        tls,
        passive,
        proxy: false,
    };
    c
}

/// A session of the account `mdp` on `host`, in plain FTP, passive or active.
fn session(host: &str, passive: bool) -> Arc<dyn Session> {
    let c = connection(host, 21, "mdp", FtpTls::None, passive);
    Ftp.connect(&Access::direct(&c, Some(&password()), None), &mut |_| {})
        .unwrap_or_else(|e| panic!("{host}: {e:?}"))
}

/// A folder of its own in the account's `depot`, emptied.
fn folder(s: &dyn Session, name: &str) -> String {
    let path = format!("/depot/{name}-{}", std::process::id());
    let mut names = Vec::new();
    let _ = s.list(&path, 100, &|| false, &mut |b| {
        names.extend(b.into_iter().map(|e| e.name.to_string()));
    });
    for n in names {
        let item = format!("{path}/{n}");
        if s.remove_file(&item).is_err() {
            let _ = s.remove_dir(&item);
        }
    }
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

fn names(s: &dyn Session, path: &str) -> Vec<(String, EntryKind, u64, i64, u32)> {
    let mut all = Vec::new();
    s.list(path, 2, &|| false, &mut |b| {
        all.extend(
            b.into_iter()
                .map(|e| (e.name.to_string(), e.kind, e.size, e.modified_ms, e.attrs)),
        );
    })
    .unwrap_or_else(|e| panic!("{path}: {e:?}"));
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn signing_in_asks_the_password_refuses_a_wrong_one_and_anonymous_needs_none() {
    for host in BOTH {
        let c = connection(host, 21, "mdp", FtpTls::None, true);
        let mut said = Vec::new();
        assert!(
            matches!(
                Ftp.connect(&Access::direct(&c, None, None), &mut |s| said
                    .push(s.to_string())),
                Err(Refusal::NeedsSecret { tried: None })
            ),
            "{host}"
        );
        assert!(said.is_empty(), "asked before anything is sent");
        let wrong = Secret::new("pas le bon");
        assert!(
            matches!(
                Ftp.connect(&Access::direct(&c, Some(&wrong), None), &mut |_| {}),
                Err(Refusal::SecretRefused)
            ),
            "{host}"
        );
        let mut said = Vec::new();
        Ftp.connect(&Access::direct(&c, Some(&password()), None), &mut |s| {
            said.push(s.to_string());
        })
        .unwrap();
        assert_eq!(
            said,
            [
                "Résolution du nom",
                "Connexion",
                "Authentification par mot de passe"
            ]
        );
        // « Anonyme »: no secret, the public folder
        let anonymous = connection(host, 21, "", FtpTls::None, true);
        let s = Ftp
            .connect(&Access::direct(&anonymous, None, None), &mut |_| {})
            .unwrap();
        let pub_folder = names(s.as_ref(), "/pub");
        assert_eq!(pub_folder.len(), 1, "{host}: {pub_folder:?}");
        assert_eq!(pub_folder[0].0, "lisez-moi.txt");
        assert_eq!(get(s.as_ref(), "/pub/lisez-moi.txt"), b"bonjour\n");
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn explicit_ftps_to_a_server_without_tls_is_refused_never_sent_in_the_clear() {
    for host in BOTH {
        let c = connection(host, 21, "mdp", FtpTls::Explicit, true);
        let answer = Ftp.connect(&Access::direct(&c, Some(&password()), None), &mut |_| {});
        assert!(
            matches!(answer, Err(Refusal::NoEncryption)),
            "{host}: {:?}",
            answer.map(|_| ())
        );
    }
}

/// A server that takes TLS on its control connection but refuses `PROT P` (tools/remote-test,
/// ftps-noprot): explicit FTPS on 21, implicit on 990.
const NO_PROT: &str = "10.80.16.15";

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn ftps_to_a_server_that_refuses_to_encrypt_the_files_is_refused_never_sent_in_the_clear() {
    for (port, tls) in [(21, FtpTls::Explicit), (990, FtpTls::Implicit)] {
        let mut c = connection(NO_PROT, port, "mdp", tls, true);
        // its certificate trusted, so that what is refused next is the files' encryption
        c.trusted_cert = Some(refused_certificate(&c).fingerprint);
        let answer = Ftp.connect(&Access::direct(&c, Some(&password()), None), &mut |_| {});
        assert!(
            matches!(answer, Err(Refusal::FilesNotEncrypted)),
            "{tls:?}: {:?}",
            answer.map(|_| ())
        );
    }
}

/// The certificate an FTPS server refused shows, asked as the core asks it.
fn refused_certificate(c: &Connection) -> BadCertificate {
    match Ftp.connect(&Access::direct(c, Some(&password()), None), &mut |_| {}) {
        Err(Refusal::Certificate(bad)) => *bad,
        other => panic!("{:?}", other.map(|_| ())),
    }
}

/// A session of the account `mdp` on an FTPS server of [`FTPS`], its certificate trusted.
fn ftps_session(host: &str, port: u16, tls: FtpTls, passive: bool) -> Arc<dyn Session> {
    let mut c = connection(host, port, "mdp", tls, passive);
    c.trusted_cert = Some(refused_certificate(&c).fingerprint);
    Ftp.connect(&Access::direct(&c, Some(&password()), None), &mut |_| {})
        .unwrap_or_else(|e| panic!("{host}: {e:?}"))
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn ftps_refuses_a_certificate_signed_by_itself_then_takes_it_by_its_fingerprint() {
    for (host, port, tls) in FTPS {
        let mut c = connection(host, port, "mdp", tls, true);
        // never without asking (decision 10): what is wrong, and the fingerprint to trust
        let bad = refused_certificate(&c);
        assert_eq!(bad.reasons, [CertReason::SelfSigned], "{host}");
        assert_eq!(bad.host, host);
        // (its names, then its addresses, as main's BadCertificate gives them: each server's
        // certificate names it and its fixed address, compose.yaml and ftp/start.sh)
        assert_eq!(bad.names, ["ftps.exemple.lan", host], "{host}");
        assert_eq!(bad.name(), format!("ftps.exemple.lan, {host}"));
        assert!(!bad.trust_changed);
        assert_eq!(bad.fingerprint.len(), 32 * 3 - 1, "{}", bad.fingerprint);
        // trusted by its fingerprint, as the connection notes it (`trustedCert`): it opens
        c.trusted_cert = Some(bad.fingerprint.clone());
        let s = Ftp
            .connect(&Access::direct(&c, Some(&password()), None), &mut |_| {})
            .unwrap_or_else(|e| panic!("{host}: {e:?}"));
        assert!(
            names(s.as_ref(), "/").iter().any(|n| n.0 == "depot"),
            "{host}"
        );
        // typed by hand, in small letters and without « : », it is the same
        c.trusted_cert = Some(bad.fingerprint.replace(':', "").to_lowercase());
        assert!(
            Ftp.connect(&Access::direct(&c, Some(&password()), None), &mut |_| {})
                .is_ok()
        );
        // another certificate trusted: refused again, said as a trust that changed
        c.trusted_cert = Some(["00"; 32].join(":"));
        let changed = refused_certificate(&c);
        assert!(changed.trust_changed, "{host}");
        assert_eq!(changed.fingerprint, bad.fingerprint);
        // and « Anonyme » too is never let in past it
        let anonymous = connection(host, port, "", tls, true);
        assert!(matches!(
            Ftp.connect(&Access::direct(&anonymous, None, None), &mut |_| {}),
            Err(Refusal::Certificate(_))
        ));
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn ftps_files_go_and_come_back_encrypted_in_passive_and_active_modes() {
    for (host, port, tls) in FTPS {
        for passive in [true, false] {
            let s = ftps_session(host, port, tls, passive);
            let dir = folder(s.as_ref(), if passive { "tls-passif" } else { "tls-actif" });
            let path = format!("{dir}/gros.bin");
            let data = bytes(3 * 1024 * 1024 + 17);
            assert_eq!(put(s.as_ref(), &path, &data).unwrap(), data.len() as u64);
            assert_eq!(get(s.as_ref(), &path), data, "{host} passive={passive}");
            assert!(
                matches!(put(s.as_ref(), &path, b"autre"), Err(RemoteError::Exists)),
                "{host}"
            );
            // the rename probed over TLS too, and never onto a name there
            let other = format!("{dir}/autre.bin");
            put(s.as_ref(), &other, b"autre").unwrap();
            assert_eq!(s.rename(&path, &other), Err(RemoteError::Exists), "{host}");
            s.rename(&path, &format!("{dir}/renomme.bin")).unwrap();
            let listed = names(s.as_ref(), &dir);
            let listed: Vec<_> = listed.iter().map(|n| n.0.as_str()).collect();
            assert_eq!(listed, ["autre.bin", "renomme.bin"], "{host}");
        }
    }
    // MFMT over TLS where the server has it (proftpd)
    let (host, port, tls) = FTPS[0];
    let s = ftps_session(host, port, tls, true);
    let dir = folder(s.as_ref(), "tls-date");
    let path = format!("{dir}/a.txt");
    put(s.as_ref(), &path, b"abc").unwrap();
    s.set_modified(&path, 1_700_000_000_000).unwrap();
    assert_eq!(
        s.stat(&path).unwrap().unwrap().modified_ms,
        1_700_000_000_000
    );
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_folder_is_browsed_over_ftps_while_a_file_is_on_its_way() {
    let (host, port, tls) = FTPS[0];
    let s = ftps_session(host, port, tls, true);
    let dir = folder(s.as_ref(), "tls-pendant");
    put(s.as_ref(), &format!("{dir}/petit.txt"), b"x").unwrap();
    let path = format!("{dir}/gros.bin");
    let data = bytes(8 * 1024 * 1024);
    let sender = {
        let s = s.clone();
        let (path, data) = (path.clone(), data.clone());
        std::thread::spawn(move || put(s.as_ref(), &path, &data))
    };
    // (the second control connection, its own TLS session: the listing does not wait)
    let listed = names(s.as_ref(), &dir);
    assert!(listed.iter().any(|n| n.0 == "petit.txt"), "{listed:?}");
    assert_eq!(sender.join().unwrap().unwrap(), data.len() as u64);
    assert_eq!(get(s.as_ref(), &path), data);
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_folder_lists_its_files_folders_and_hidden_names_by_mlsd_or_list() {
    for host in BOTH {
        let s = session(host, true);
        let dir = folder(s.as_ref(), "liste");
        put(
            s.as_ref(),
            &format!("{dir}/rapport final.pdf"),
            &bytes(1234),
        )
        .unwrap();
        put(s.as_ref(), &format!("{dir}/.env"), b"A=1").unwrap();
        s.make_dir(&format!("{dir}/www")).unwrap();
        let listed = names(s.as_ref(), &dir);
        let shown: Vec<_> = listed
            .iter()
            .map(|(n, k, size, ..)| (n.as_str(), *k, *size))
            .collect();
        assert_eq!(
            shown,
            [
                (".env", EntryKind::File, 3),
                ("rapport final.pdf", EntryKind::File, 1234),
                ("www", EntryKind::Dir, 0)
            ],
            "{host}"
        );
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        for (name, _, _, modified, attrs) in &listed {
            // (dated today, to the second by MLSD, to the minute by LIST)
            assert!(
                (now - modified).abs() < 10 * 60 * 1000,
                "{host} {name} {modified}"
            );
            assert_eq!(
                name.starts_with('.'),
                attrs & hold_core::entry::attrs::HIDDEN != 0
            );
        }
        // a missing folder, and a file opened as a folder
        assert_eq!(
            s.list(&format!("{dir}/aucun"), 10, &|| false, &mut |_| {}),
            Err(hold_core::listing::ListError::NotFound),
            "{host}"
        );
        assert_eq!(
            s.list(&format!("{dir}/.env"), 10, &|| false, &mut |_| {}),
            Err(hold_core::listing::ListError::NotADirectory),
            "{host}"
        );
        // stat: a file, a folder, nothing
        let st = s
            .stat(&format!("{dir}/rapport final.pdf"))
            .unwrap()
            .unwrap();
        assert!(!st.dir && st.size == 1234, "{host}");
        assert!(
            s.stat(&format!("{dir}/www")).unwrap().unwrap().dir,
            "{host}"
        );
        assert!(s.stat(&format!("{dir}/aucun")).unwrap().is_none(), "{host}");
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn files_go_and_come_back_whole_in_passive_and_active_modes() {
    for host in BOTH {
        for passive in [true, false] {
            let s = session(host, passive);
            let dir = folder(s.as_ref(), if passive { "passif" } else { "actif" });
            let path = format!("{dir}/gros.bin");
            let data = bytes(3 * 1024 * 1024 + 17);
            assert_eq!(put(s.as_ref(), &path, &data).unwrap(), data.len() as u64);
            assert_eq!(get(s.as_ref(), &path), data, "{host} passive={passive}");
            // never over a file there, and nothing to read where nothing is
            assert!(
                matches!(put(s.as_ref(), &path, b"autre"), Err(RemoteError::Exists)),
                "{host}"
            );
            assert_eq!(get(s.as_ref(), &path).len(), data.len());
            let mut out = Vec::new();
            assert!(
                matches!(
                    s.read(&format!("{dir}/aucun"), 0, &mut out, &|| false),
                    Err(RemoteError::NotFound)
                ),
                "{host}"
            );
            // an upload is never resumed (spec: FTP restarts from the start)
            assert_eq!(
                s.write(&path, 10, &mut &b"x"[..], &|| false),
                Err(RemoteError::Unsupported)
            );
        }
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_folder_is_browsed_while_a_file_is_on_its_way() {
    for host in BOTH {
        let s = session(host, true);
        let dir = folder(s.as_ref(), "pendant");
        let path = format!("{dir}/gros.bin");
        put(s.as_ref(), &path, &bytes(2 * 1024 * 1024)).unwrap();
        // the download stops at its first bytes until the folder is listed
        let listed = Arc::new(Barrier::new(2));
        struct Held(Arc<Barrier>, bool, usize);
        impl Write for Held {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if !self.1 {
                    self.1 = true;
                    self.0.wait();
                }
                self.2 += buf.len();
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (reader, wait, p) = (s.clone(), listed.clone(), path.clone());
        let download = std::thread::spawn(move || {
            let mut out = Held(wait, false, 0);
            reader.read(&p, 0, &mut out, &|| false).map(|_| out.2)
        });
        std::thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        assert_eq!(names(s.as_ref(), &dir).len(), 1, "{host}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{host}: not behind the copy"
        );
        listed.wait();
        assert_eq!(download.join().unwrap().unwrap(), 2 * 1024 * 1024, "{host}");
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn the_rename_is_probed_and_never_takes_a_name_that_is_there() {
    for (host, refuses) in [(PROFTPD, true), (VSFTPD, false)] {
        let s = session(host, true);
        let dir = folder(s.as_ref(), "renomme");
        let (a, b) = (format!("{dir}/a.txt"), format!("{dir}/b.txt"));
        put(s.as_ref(), &a, b"nouveau").unwrap();
        put(s.as_ref(), &b, b"ancien").unwrap();
        assert!(
            matches!(s.rename(&a, &b), Err(RemoteError::Exists)),
            "{host}"
        );
        assert_eq!(s.refuses_taken_names(), refuses, "{host}");
        assert_eq!(get(s.as_ref(), &b), b"ancien", "{host}");
        assert_eq!(get(s.as_ref(), &a), b"nouveau", "{host}");
        // the probe's names are gone
        assert_eq!(names(s.as_ref(), &dir).len(), 2, "{host}");
        // a free name is taken; a missing one is said so
        s.rename(&a, &format!("{dir}/c.txt")).unwrap();
        assert_eq!(get(s.as_ref(), &format!("{dir}/c.txt")), b"nouveau");
        assert!(
            matches!(
                s.rename(&a, &format!("{dir}/d.txt")),
                Err(RemoteError::NotFound)
            ),
            "{host}"
        );
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_final_name_made_between_the_two_renames_is_not_replaced() {
    for host in BOTH {
        let (mine, other) = (session(host, true), session(host, true));
        let dir = folder(mine.as_ref(), "entre");
        let (name, temp, aside) = (
            format!("{dir}/rapport.pdf"),
            format!("{dir}/.rapport.pdf.hold-1-0"),
            format!("{dir}/.rapport.pdf.hold-1-ancien"),
        );
        put(mine.as_ref(), &name, b"ancien").unwrap();
        put(mine.as_ref(), &temp, b"nouveau").unwrap();
        mine.rename(&name, &aside).unwrap();
        // another client makes the name meanwhile
        put(other.as_ref(), &name, b"celui d'un autre").unwrap();
        assert!(
            matches!(mine.rename(&temp, &name), Err(RemoteError::Exists)),
            "{host}"
        );
        assert_eq!(get(mine.as_ref(), &name), b"celui d'un autre", "{host}");
        assert_eq!(get(mine.as_ref(), &aside), b"ancien", "{host}");
        assert_eq!(get(mine.as_ref(), &temp), b"nouveau", "{host}");
    }
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn mfmt_keeps_a_file_s_date_where_the_server_has_it() {
    let s = session(PROFTPD, true);
    let dir = folder(s.as_ref(), "date");
    let path = format!("{dir}/a.txt");
    put(s.as_ref(), &path, b"abc").unwrap();
    s.set_modified(&path, 1_700_000_000_000).unwrap();
    assert_eq!(
        s.stat(&path).unwrap().unwrap().modified_ms,
        1_700_000_000_000
    );
    let listed = names(s.as_ref(), &dir);
    assert_eq!(listed[0].3, 1_700_000_000_000);
    // vsftpd has no MFMT: the copy goes on with the server's date
    let v = session(VSFTPD, true);
    let dir = folder(v.as_ref(), "date");
    let path = format!("{dir}/a.txt");
    put(v.as_ref(), &path, b"abc").unwrap();
    assert_eq!(
        v.set_modified(&path, 1_700_000_000_000),
        Err(RemoteError::Unsupported)
    );
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn folders_are_made_and_deleted_files_and_folders_said_missing() {
    for host in BOTH {
        let s = session(host, true);
        let dir = folder(s.as_ref(), "dossiers");
        let sub = format!("{dir}/sous");
        s.make_dir(&sub).unwrap();
        let again = s.make_dir(&sub);
        assert!(
            matches!(again, Err(RemoteError::Exists)),
            "{host}: {again:?}"
        );
        put(s.as_ref(), &format!("{sub}/a.txt"), b"a").unwrap();
        assert!(s.remove_dir(&sub).is_err(), "{host}: not empty");
        s.remove_file(&format!("{sub}/a.txt")).unwrap();
        assert!(
            matches!(
                s.remove_file(&format!("{sub}/a.txt")),
                Err(RemoteError::NotFound)
            ),
            "{host}"
        );
        s.remove_dir(&sub).unwrap();
        assert!(s.stat(&sub).unwrap().is_none(), "{host}");
        assert!(!s.is_link(&format!("{dir}/aucun")).unwrap(), "{host}");
    }
}

/// A TCP relay to proftpd, its control port and its passive ports (on 127.0.0.1, where the
/// session's data connections go after the control's address), that can cut every connection
/// once a number of bytes went up.
struct Cutter {
    port: u16,
    cut_after: Arc<AtomicU64>,
    live: Arc<Mutex<Vec<TcpStream>>>,
}

impl Cutter {
    fn start() -> Self {
        let cut_after = Arc::new(AtomicU64::new(0));
        let live = Arc::new(Mutex::new(Vec::new()));
        let control = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = control.local_addr().unwrap().port();
        let forward = |listener: TcpListener, to: u16, armed: Arc<AtomicU64>, live| {
            std::thread::spawn(move || {
                for client in listener.incoming() {
                    let Ok(client) = client else { continue };
                    let Ok(server) = TcpStream::connect((PROFTPD, to)) else {
                        continue;
                    };
                    relay(client, server, armed.clone(), Arc::clone(&live));
                }
            });
        };
        forward(control, 21, cut_after.clone(), live.clone());
        for data in 30000..=30049 {
            let listener = TcpListener::bind(("127.0.0.1", data)).expect("passive port free");
            forward(listener, data, cut_after.clone(), live.clone());
        }
        Self {
            port,
            cut_after,
            live,
        }
    }

    /// The next `bytes` sent up go through; then every connection is cut.
    fn cut_after(&self, bytes: u64) {
        self.cut_after.store(bytes, Ordering::SeqCst);
    }

    /// Cuts every connection now.
    fn cut(&self) {
        for s in self.live.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}

fn relay(
    client: TcpStream,
    server: TcpStream,
    armed: Arc<AtomicU64>,
    live: Arc<Mutex<Vec<TcpStream>>>,
) {
    {
        let mut live = live.lock().unwrap();
        live.push(client.try_clone().unwrap());
        live.push(server.try_clone().unwrap());
    }
    let (c2, s2) = (client.try_clone().unwrap(), server.try_clone().unwrap());
    std::thread::spawn(move || {
        let (mut from, mut to) = (s2, c2);
        let _ = std::io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Both);
    });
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
                    for s in live.lock().unwrap().drain(..) {
                        let _ = s.shutdown(Shutdown::Both);
                    }
                    break;
                }
            }
        }
        let _ = from.shutdown(Shutdown::Both);
        let _ = to.shutdown(Shutdown::Both);
    });
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_cut_ends_a_write_leaves_a_part_and_the_session_comes_back() {
    let relay = Cutter::start();
    let c = connection("127.0.0.1", relay.port, "mdp", FtpTls::None, true);
    let s = Ftp
        .connect(&Access::direct(&c, Some(&password()), None), &mut |_| {})
        .unwrap();
    let dir = folder(s.as_ref(), "coupe");
    let path = format!("{dir}/.gros.bin.hold-1-0");
    let data = bytes(8 * 1024 * 1024);
    relay.cut_after(1024 * 1024);
    let start = Instant::now();
    let cut = put(s.as_ref(), &path, &data);
    assert!(matches!(cut, Err(RemoteError::Lost)), "{cut:?}");
    assert!(start.elapsed() < Duration::from_secs(30), "ended, not hung");
    assert!(matches!(s.health(), Health::Lost { .. }));
    // what reached the server is a part, never the whole
    let fresh = session(PROFTPD, true);
    let part = fresh.stat(&path).unwrap().map_or(0, |st| st.size);
    assert!(part < data.len() as u64, "{part}");
    // tried again on its own (2 s): open again, and the name can be taken again
    let back = Instant::now();
    while !matches!(s.health(), Health::Open) {
        assert!(back.elapsed() < Duration::from_secs(10), "{:?}", s.health());
        std::thread::sleep(Duration::from_millis(200));
    }
    s.remove_file(&path).unwrap();
    put(s.as_ref(), &path, b"entier").unwrap();
    assert_eq!(get(s.as_ref(), &path), b"entier");
    // an idle connection cut: the next request is said lost, never hangs
    relay.cut();
    let start = Instant::now();
    let after = s.stat(&path);
    assert!(start.elapsed() < Duration::from_secs(25), "{after:?}");
}

/// How much higher than vsftpd's passive ports their relay listens on 127.0.0.1 (its `PASV`
/// answer said so by [`vsftpd_relay`]): out of the way of the container of
/// `docs/recette/2026-12-28-ftps-windows.md`, which takes vsftpd's own ports there.
const RELAYED: u16 = 1000;

/// vsftpd's passive ports relayed from 127.0.0.1, [`RELAYED`] higher, where the session's
/// connections of the files go after the control's address. Started once for the tests that
/// use it (its ports can be taken once).
fn vsftpd_passive_relay() {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    STARTED.get_or_init(|| {
        for data in 31000..=31099 {
            let listener =
                TcpListener::bind(("127.0.0.1", data + RELAYED)).expect("passive port free");
            std::thread::spawn(move || {
                for client in listener.incoming() {
                    let Ok(client) = client else { continue };
                    let Ok(server) = TcpStream::connect((VSFTPD, data)) else {
                        continue;
                    };
                    relay(
                        client,
                        server,
                        Arc::new(AtomicU64::new(0)),
                        Arc::new(Mutex::new(Vec::new())),
                    );
                }
            });
        }
    });
}

/// `227 Entering Passive Mode (h1,h2,h3,h4,p1,p2).` with its port [`RELAYED`] higher; any
/// other answer as it is.
fn passive_relayed(answer: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(answer);
    let (Some(open), Some(close)) = (text.find('('), text.rfind(')')) else {
        return answer.to_vec();
    };
    if !text.starts_with("227 ") {
        return answer.to_vec();
    }
    let mut numbers: Vec<u16> = (text[open + 1..close].split(','))
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    if numbers.len() != 6 {
        return answer.to_vec();
    }
    let port = numbers[4] * 256 + numbers[5] + RELAYED;
    numbers[4] = port / 256;
    numbers[5] = port % 256;
    let numbers: Vec<String> = numbers.iter().map(u16::to_string).collect();
    format!(
        "{}({}){}",
        &text[..open],
        numbers.join(","),
        &text[close + 1..]
    )
    .into_bytes()
}

/// A relay to vsftpd's control (no `MLST`) that answers a command itself when `answer` gives
/// it the answer, as another server would; its `PASV` sent to [`vsftpd_passive_relay`].
fn vsftpd_relay(answer: fn(&str) -> Option<&'static str>) -> u16 {
    use std::io::BufRead as _;
    vsftpd_passive_relay();
    let control = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = control.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in control.incoming() {
            let Ok(client) = client else { continue };
            let Ok(server) = TcpStream::connect((VSFTPD, 21)) else {
                continue;
            };
            let (from, mut to) = (server.try_clone().unwrap(), client.try_clone().unwrap());
            std::thread::spawn(move || {
                let mut answers = std::io::BufReader::new(from);
                let mut line = Vec::new();
                while matches!(answers.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                    if to.write_all(&passive_relayed(&line)).is_err() {
                        break;
                    }
                    line.clear();
                }
                let _ = to.shutdown(Shutdown::Both);
            });
            let mut mine = client.try_clone().unwrap();
            std::thread::spawn(move || {
                let mut up = server;
                let mut commands = std::io::BufReader::new(client);
                let mut line = Vec::new();
                while matches!(commands.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                    let command = String::from_utf8_lossy(&line).to_ascii_uppercase();
                    let sent = match answer(&command) {
                        Some(said) => mine.write_all(format!("{said}\r\n").as_bytes()),
                        None => up.write_all(&line),
                    };
                    if sent.is_err() {
                        break;
                    }
                    line.clear();
                }
                let _ = up.shutdown(Shutdown::Both);
            });
        }
    });
    port
}

/// As a server without `SIZE` nor `REST`.
fn no_size_nor_rest(command: &str) -> Option<&'static str> {
    (command.starts_with("SIZE ") || command.starts_with("REST "))
        .then_some("502 Command not implemented.")
}

/// As a server that refuses `SIZE` for every file, there or not, as vsftpd does with
/// `cmds_denied=SIZE`.
fn size_denied(command: &str) -> Option<&'static str> {
    command
        .starts_with("SIZE ")
        .then_some("550 Permission denied.")
}

/// A new session of the account `mdp` through a [`vsftpd_relay`] that answers as `answer`.
fn session_through(answer: fn(&str) -> Option<&'static str>) -> Arc<dyn Session> {
    let c = connection("127.0.0.1", vsftpd_relay(answer), "mdp", FtpTls::None, true);
    Ftp.connect(&Access::direct(&c, Some(&password()), None), &mut |_| {})
        .unwrap()
}

/// [`session_through`], and a folder of its own there with `a.txt`, « 0123456789 ».
fn through(answer: fn(&str) -> Option<&'static str>, name: &str) -> (Arc<dyn Session>, String) {
    let s = session_through(answer);
    let dir = folder(s.as_ref(), name);
    let path = format!("{dir}/a.txt");
    put(s.as_ref(), &path, b"0123456789").unwrap();
    (s, path)
}

/// A file there, and another name, are never written nor renamed onto; the file stays whole.
fn never_replaced(s: &dyn Session, path: &str) {
    let dir = path.rsplit_once('/').unwrap().0;
    assert_eq!(s.stat(path).unwrap().map(|st| st.size), Some(10));
    assert!(s.stat(&format!("{dir}/aucun.txt")).unwrap().is_none());
    assert!(matches!(put(s, path, b"autre"), Err(RemoteError::Exists)));
    let other = format!("{dir}/b.txt");
    put(s, &other, b"b").unwrap();
    assert!(matches!(put(s, &other, b"c"), Err(RemoteError::Exists)));
    assert_eq!(s.rename(&other, path), Err(RemoteError::Exists));
    assert_eq!(get(s, path), b"0123456789");
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn without_size_a_file_there_is_known_and_never_replaced() {
    let (s, path) = through(no_size_nor_rest, "sans-size");
    // what is there is told by its folder's listing: never taken for absent
    never_replaced(s.as_ref(), &path);
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_size_refused_for_a_file_there_is_found_out_and_it_is_never_replaced() {
    let (s, path) = through(size_denied, "size-refuse");
    // its first question is of a.txt, there: SIZE's 550 for it, and the folder's listing that
    // finds it, make SIZE not trusted for the session (a new name asked first:
    // a_new_name_asked_first_has_size_probed_on_a_file_of_its_folder)
    never_replaced(s.as_ref(), &path);
}

static SIZES: AtomicU64 = AtomicU64::new(0);
static LISTS: AtomicU64 = AtomicU64::new(0);
static DENIED: AtomicU64 = AtomicU64::new(0);

/// As vsftpd itself, its `SIZE` and `LIST` counted.
fn counted(command: &str) -> Option<&'static str> {
    if command.starts_with("SIZE ") {
        SIZES.fetch_add(1, Ordering::SeqCst);
    }
    if command.starts_with("LIST") {
        LISTS.fetch_add(1, Ordering::SeqCst);
    }
    None
}

/// As [`size_denied`], its `SIZE` counted.
fn size_denied_counted(command: &str) -> Option<&'static str> {
    command.starts_with("SIZE ").then(|| {
        DENIED.fetch_add(1, Ordering::SeqCst);
        "550 Permission denied."
    })
}

/// The most common case: a new name asked first in a session. SIZE's 550 for it cannot tell,
/// so SIZE is asked of a file of its folder.
#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn a_new_name_asked_first_has_size_probed_on_a_file_of_its_folder() {
    // a server whose SIZE answers: a.txt's size makes it trusted, its 550 « absent » from then
    let (_, path) = through(counted, "sonde-fiable");
    let dir = path.rsplit_once('/').unwrap().0;
    let s = session_through(counted);
    let (sizes, lists) = (SIZES.load(Ordering::SeqCst), LISTS.load(Ordering::SeqCst));
    assert!(s.stat(&format!("{dir}/aucun.txt")).unwrap().is_none());
    assert_eq!(
        SIZES.load(Ordering::SeqCst) - sizes,
        2,
        "aucun.txt, then a.txt"
    );
    assert_eq!(LISTS.load(Ordering::SeqCst) - lists, 1);
    assert!(s.stat(&format!("{dir}/autre.txt")).unwrap().is_none());
    assert_eq!(
        LISTS.load(Ordering::SeqCst) - lists,
        1,
        "trusted: no listing"
    );
    assert_eq!(s.stat(&path).unwrap().map(|st| st.size), Some(10));
    // a server that refuses SIZE everywhere: a.txt's 550 makes it not trusted, and the
    // listing tells from then on, SIZE no more asked
    let (_, path) = through(size_denied_counted, "sonde-refusee");
    let dir = path.rsplit_once('/').unwrap().0;
    let s = session_through(size_denied_counted);
    let denied = DENIED.load(Ordering::SeqCst);
    assert!(s.stat(&format!("{dir}/aucun.txt")).unwrap().is_none());
    assert_eq!(
        DENIED.load(Ordering::SeqCst) - denied,
        2,
        "aucun.txt, then a.txt"
    );
    assert_eq!(s.stat(&path).unwrap().map(|st| st.size), Some(10));
    assert_eq!(
        DENIED.load(Ordering::SeqCst) - denied,
        2,
        "not trusted: no SIZE"
    );
    never_replaced(s.as_ref(), &path);
}

#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn without_rest_a_reading_from_an_offset_gives_the_rest() {
    let (s, path) = through(no_size_nor_rest, "sans-rest");
    let mut rest = Vec::new();
    s.read(&path, 4, &mut rest, &|| false).unwrap();
    // never the start again (the preview reads its first bytes, then from there)
    assert_eq!(rest, b"456789");
}

/// The four servers by the names only the bastion of compose.yaml resolves: listings and files,
/// in the clear and encrypted, whole both ways.
#[test]
#[ignore = "needs tools/remote-test/up.sh and HOLD_REMOTE_TESTS=1"]
fn servers_behind_a_bastion_take_files_whole_both_ways() {
    common::home();
    let hop = Hop {
        id: None,
        name: "Bastion prod".into(),
        host: "127.0.0.1".into(),
        port: 2224,
        user: "rebond".into(),
        auth: SftpAuth::Key,
        key: keys().join("cle").to_string_lossy().into_owned(),
        remember: false,
    };
    let secret = password();
    let connect = |c: &Connection, trust: Option<&str>| {
        let access = Access {
            hop: Some(HopAccess {
                hop: &hop,
                secret: None,
                trust,
            }),
            ..Access::direct(c, Some(&secret), None)
        };
        Ftp.connect(&access, &mut |_| {})
    };
    let mut key = None;
    for (host, port, tls) in [
        ("ftp-proftpd", 21, FtpTls::None),
        ("ftp-vsftpd", 21, FtpTls::None),
        ("ftps-proftpd", 21, FtpTls::Explicit),
        ("ftps-vsftpd", 990, FtpTls::Implicit),
    ] {
        let mut c = connection(host, port, "mdp", tls, true);
        c.bastion = Some("b1".into());
        if key.is_none() {
            key = match connect(&c, None).err() {
                Some(Refusal::AtBastion { refusal, .. }) => match *refusal {
                    Refusal::UnknownHost { key, .. } => Some(key),
                    other => panic!("{other:?}"),
                },
                other => panic!("{other:?}"),
            };
        }
        let s = match connect(&c, key.as_deref()) {
            Err(Refusal::Certificate(bad)) => {
                c.trusted_cert = Some(bad.fingerprint.clone());
                connect(&c, None)
            }
            opened => opened,
        }
        .unwrap_or_else(|e| panic!("{host}: {e:?}"));
        let dir = folder(s.as_ref(), "rebond");
        for n in [0u32, 1, 65_536, 20_000_000] {
            let data: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            let path = format!("{dir}/{n}.bin");
            assert_eq!(put(s.as_ref(), &path, &data), Ok(n.into()), "{host}");
            assert!(get(s.as_ref(), &path) == data, "{host} {n}");
        }
        let n = s.list(&dir, 1000, &|| false, &mut |_| {});
        assert_eq!(n, Ok(4), "{host}");
    }
}
