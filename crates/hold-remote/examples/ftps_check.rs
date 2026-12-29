//! FTPS of PR 12 against one server, for its acceptance on Windows: a connection as Hold opens
//! it (`hold_remote::ftp::Ftp`, the TLS check of choice 6), anonymous and passive, then a few
//! folders listed and files read, each over its own encrypted connection of the files.
//!
//! ```text
//! cargo run -p hold-remote --example ftps_check -- <host> <port> <explicit|implicit> [trusted fingerprint]
//! cargo run -p hold-remote --example ftps_check -- 127.0.0.1 2990 implicit
//! ```
//!
//! Exits 0 when the connection opens and its files come, 1 when the certificate is refused
//! (with what Hold would say, and its fingerprint), 2 on any other failure.

use std::process::ExitCode;

use hold_core::entry::EntryKind;
use hold_core::remote::certificate::{BadCertificate, CertFor};
use hold_core::remote::connection::FtpTls;
use hold_core::remote::{Connection, ConnectionId, ConnectionSettings, Refusal, RemoteKind};
use hold_engine::remote::{Access, RemoteSource, Session};
use hold_remote::ftp::Ftp;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(host), Some(Ok(port)), Some(tls)) = (
        args.first(),
        args.get(1).map(|p| p.parse::<u16>()),
        args.get(2).and_then(|t| match t.as_str() {
            "explicit" => Some(FtpTls::Explicit),
            "implicit" => Some(FtpTls::Implicit),
            _ => None,
        }),
    ) else {
        eprintln!("usage: ftps_check <host> <port> <explicit|implicit> [trusted fingerprint]");
        return ExitCode::from(2);
    };
    let mut c = Connection::new(ConnectionId::Typed(1), "essai", RemoteKind::Ftp);
    c.settings = ConnectionSettings::Ftp {
        host: host.clone(),
        port: Some(port),
        user: String::new(),
        anonymous: true,
        tls,
        passive: true,
        proxy: false,
    };
    c.trusted_cert = args.get(3).cloned();
    let session = match Ftp.connect(&Access::direct(&c, None, None), &mut |_| {}) {
        Ok(s) => s,
        Err(Refusal::Certificate(bad)) => {
            say(&bad);
            return ExitCode::from(1);
        }
        Err(e) => {
            eprintln!("échec : {e:?}");
            return ExitCode::from(2);
        }
    };
    println!("accepté : la connexion à {host}:{port} est ouverte");
    match browse(session.as_ref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("échec : {e}");
            ExitCode::from(2)
        }
    }
}

/// `/` and each folder in it listed, and each file found read: one connection of the files
/// each, all taking up the control's TLS session.
fn browse(s: &dyn Session) -> Result<(), String> {
    let mut connections = 0;
    let mut folders = vec!["/".to_owned()];
    while let Some(dir) = folders.pop() {
        let mut entries = Vec::new();
        s.list(&dir, 2, &|| false, &mut |batch| entries.extend(batch))
            .map_err(|e| format!("{dir} : {e:?}"))?;
        connections += 1;
        println!("{dir} : {} entrée(s)", entries.len());
        for e in entries {
            let path = format!("{}/{}", dir.trim_end_matches('/'), e.name);
            if e.kind == EntryKind::Dir {
                folders.push(path);
            } else {
                let mut bytes = Vec::new();
                s.read(&path, 0, &mut bytes, &|| false)
                    .map_err(|e| format!("{path} : {e:?}"))?;
                connections += 1;
                println!("  {path} : {} octet(s) lus", bytes.len());
            }
        }
    }
    println!("{connections} connexion(s) des fichiers chiffrées, toutes ouvertes");
    Ok(())
}

fn say(bad: &BadCertificate) {
    let [first, second] = bad.fingerprint_lines();
    println!("refusé : {}", bad.title());
    println!("{}", bad.text(CertFor::Ftp));
    println!(
        "  Nom      {}{}",
        bad.name(),
        if bad.name_at_fault() {
            "  (en faute)"
        } else {
            ""
        }
    );
    println!(
        "  Valide   {}{}",
        bad.valid(),
        if bad.dates_at_fault() {
            "  (en faute)"
        } else {
            ""
        }
    );
    println!("  SHA-256  {first}");
    println!("           {second}");
    println!("raisons : {:?}", bad.reasons);
    println!("empreinte : {}", bad.fingerprint);
}
