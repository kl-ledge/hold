//! The TLS check of choice 6 (ADR 0008) against one server, for its acceptance on Windows:
//! a handshake through `hold_remote::tls::config`, then what Hold would say.
//!
//! ```text
//! cargo run -p hold-remote --example tls_check -- <address:port> <name> [trusted fingerprint]
//! cargo run -p hold-remote --example tls_check -- 127.0.0.1:8443 srv.exemple.lan
//! ```
//!
//! `<address:port>` is where to connect, `<name>` the name Hold asks the certificate for, the
//! fingerprint a connection's `trustedCert`. Exits 0 when the connection opens, 1 when the
//! certificate is refused, 2 on any other failure.

use std::net::TcpStream;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use hold_core::remote::certificate::{BadCertificate, CertFor};
use rustls::ClientConnection;
use rustls::pki_types::ServerName;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(address), Some(name)) = (args.first(), args.get(1)) else {
        eprintln!("usage: tls_check <address:port> <name> [trusted fingerprint]");
        return ExitCode::from(2);
    };
    let trusted = args.get(2).map(String::as_str);
    match check(address, name, trusted) {
        Ok(None) => {
            println!("accepté : la connexion à {name} est ouverte");
            ExitCode::SUCCESS
        }
        Ok(Some(bad)) => {
            say(&bad);
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("échec : {e}");
            ExitCode::from(2)
        }
    }
}

/// `None` when the handshake ends, the refused certificate when the check refused it.
fn check(
    address: &str,
    name: &str,
    trusted: Option<&str>,
) -> Result<Option<BadCertificate>, String> {
    let (config, check) = hold_remote::tls::config(trusted)?;
    let server = ServerName::try_from(name.to_string()).map_err(|e| e.to_string())?;
    let mut conn = ClientConnection::new(Arc::new(config), server).map_err(|e| e.to_string())?;
    let mut sock = TcpStream::connect(address).map_err(|e| format!("{address} : {e}"))?;
    sock.set_read_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| e.to_string())?;
    while conn.is_handshaking() {
        if let Err(e) = conn.complete_io(&mut sock) {
            // a refusal by the check, or any other failure of the handshake
            return check.refused().map(Some).ok_or_else(|| e.to_string());
        }
    }
    Ok(None)
}

fn say(bad: &BadCertificate) {
    let [first, second] = bad.fingerprint_lines();
    println!("refusé : {}", bad.title());
    println!("{}", bad.text(CertFor::Other));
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
