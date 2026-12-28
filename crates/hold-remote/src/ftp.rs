//! FTP and FTPS (spec, « Les champs de chaque type », « Certificats TLS »): [`Ftp`], the
//! [`RemoteSource`] that opens a session to an FTP server, with suppaftp's asynchronous client
//! on the runtime of the remote sources (ADR 0008).
//!
//! Connecting, in this order, within [`CONNECT_SECONDS`]: the host's name resolved, the TCP
//! connection, then by the connection's encryption:
//! - « FTPS explicite » (the default): `AUTH TLS`; a server that refuses it is refused, « Ce
//!   serveur ne propose pas le chiffrement. », and nothing is sent in the clear instead
//!   (decision 10);
//! - « FTPS implicite »: TLS from the first byte;
//! - in both, then `PBSZ 0` and `PROT P`, so the files are encrypted too: a server that refuses
//!   either is refused, « Ce serveur chiffre la connexion, mais refuse de chiffrer les
//!   fichiers », and no file is sent in the clear instead;
//! - « Aucun : FTP simple », only when the person chose it in the connection.
//!
//! Then signing in (« Anonyme », or the user and the password Hold has, else asked for), binary
//! transfers, `FEAT` read (`MLSD`, `MLST`, `MFMT`, `UTF8`), the home folder (`PWD`), and the
//! mode: passive (the default) or active.
//!
//! The session ([`session`]) keeps two control connections, opened alike: one lists and asks,
//! the other carries the files, so a folder can be browsed during a copy (spec, « Ce qui tourne
//! hors du fil de la fenêtre »). A secret is never written anywhere and never said.

use std::sync::Arc;
use std::time::Duration;

use hold_core::remote::connection::FtpTls;
use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Connection, ConnectionSettings, Refusal, Secret};
use hold_engine::remote::{RemoteSource, Session};
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::tokio_rustls::TlsConnector;
use suppaftp::types::FileType;
use suppaftp::{FtpError, Mode, Status};

mod listing;
mod session;

pub use session::FtpSession;

use crate::sftp::steps;

/// One control connection.
type Stream = AsyncRustlsFtpStream;

/// How long one request to the server may take once connected (spec, « Délais »).
const ASK_SECONDS: u64 = 20;
/// The user of « Anonyme ».
const ANONYMOUS: &str = "anonymous";
/// The password « Anonyme » gives, as browsers and FileZilla do.
const ANONYMOUS_PASSWORD: &str = "anonymous@";

/// The refusals the server's own words do not give.
mod texts {
    /// Not an FTP connection: never given by the state.
    pub const NOT_FTP: &str = "Ce n'est pas une connexion FTP.";
}

/// The FTP source: what opens an FTP session.
#[derive(Debug, Default, Clone, Copy)]
pub struct Ftp;

impl RemoteSource for Ftp {
    fn connect(
        &self,
        connection: &Connection,
        secret: Option<&Secret>,
        _trust: Option<&str>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        let params = Params::of(connection, secret)?;
        let mut step = |s: &str| on_step(s);
        let control = crate::runtime().block_on(open_within(&params, &mut step))?;
        Ok(FtpSession::start(params, control))
    }
}

/// What a session connects with, kept to connect again (its second connection, after 15 min
/// unused, or lost).
#[derive(Debug, Clone)]
struct Params {
    host: String,
    port: u16,
    /// The user signed in as; [`ANONYMOUS`] for « Anonyme ».
    user: String,
    anonymous: bool,
    password: Option<Secret>,
    tls: FtpTls,
    /// The certificate the person trusted, by its fingerprint (the connection's `trustedCert`).
    trusted: Option<String>,
    passive: bool,
}

impl Params {
    fn of(connection: &Connection, secret: Option<&Secret>) -> Result<Self, Refusal> {
        let ConnectionSettings::Ftp {
            host,
            port,
            user,
            anonymous,
            tls,
            passive,
        } = &connection.settings
        else {
            return Err(Refusal::Refused {
                why: texts::NOT_FTP.into(),
            });
        };
        // (an unwritten port is the encryption's, 21 or 990, worked out now: rule 5)
        let port = &tls.port(*port);
        // (no user is « Anonyme », as an address typed without one: decision 165)
        let anonymous = *anonymous || user.is_empty();
        Ok(Self {
            host: host.clone(),
            port: *port,
            user: if anonymous {
                ANONYMOUS.to_string()
            } else {
                user.clone()
            },
            anonymous,
            password: if anonymous { None } else { secret.cloned() },
            tls: *tls,
            trusted: connection.trusted_cert.clone(),
            passive: *passive,
        })
    }
}

/// What a signed-in control connection learnt of its server.
#[derive(Debug, Clone, Copy, Default)]
struct Features {
    mlsd: bool,
    mlst: bool,
    mfmt: bool,
}

/// One control connection, signed in.
struct Control {
    stream: Stream,
    features: Features,
    /// The user's home folder on the server (`PWD` after signing in).
    home: String,
}

/// [`open`] within [`CONNECT_SECONDS`]: past it, the server is unreachable.
async fn open_within<S: FnMut(&str)>(params: &Params, step: &mut S) -> Result<Control, Refusal> {
    tokio::time::timeout(Duration::from_secs(CONNECT_SECONDS), open(params, step))
        .await
        .unwrap_or(Err(Refusal::Unreachable))
}

/// What the server said, without its code: « 530 Login incorrect. » is « Login incorrect. ».
fn says(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let last = text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default();
    let words = match last.get(..3) {
        Some(code) if code.bytes().all(|b| b.is_ascii_digit()) => &last[3..],
        _ => last,
    };
    words.trim_start_matches(['-', ' ']).to_string()
}

/// The code of a server's answer, read from its words: suppaftp knows only the usual ones
/// (its `Status::Unknown` is 0), and a server may answer 534 or 536.
fn code(r: &suppaftp::types::Response) -> u32 {
    let text = String::from_utf8_lossy(&r.body);
    let last = text.lines().map(str::trim).rfind(|l| !l.is_empty());
    last.and_then(|l| l.get(..3))
        .and_then(|c| c.parse().ok())
        .unwrap_or_else(|| r.status.code())
}

/// A failure while connecting: the connection lost is unreachable, the rest the server's words.
fn refused(e: FtpError) -> Refusal {
    match e {
        FtpError::ConnectionError(_) => Refusal::Unreachable,
        FtpError::UnexpectedResponse(r) => Refusal::Refused { why: says(&r.body) },
        e => Refusal::Refused { why: e.to_string() },
    }
}

/// The TLS of one control connection and of its files' connections (choice 6): Windows' store,
/// and the certificate the connection trusts; with what its check will find. TLS 1.2, which the
/// files' connections take up as often as needed ([`crate::tls::config_tls12`]).
fn tls(params: &Params) -> Result<(AsyncRustlsConnector, crate::tls::Check), Refusal> {
    let (config, check) = crate::tls::config_tls12(params.trusted.as_deref())
        .map_err(|why| Refusal::Refused { why })?;
    let connector = AsyncRustlsConnector::from(TlsConnector::from(Arc::new(config)));
    Ok((connector, check))
}

/// A failure while securing: the certificate refused is asked about (« Le certificat de … n'est
/// pas valide »), never passed over; the rest as [`refused`].
fn secure_refused(e: FtpError, check: &crate::tls::Check) -> Refusal {
    match check.refused() {
        Some(bad) => Refusal::Certificate(Box::new(bad)),
        None => refused(e),
    }
}

/// Connects, secures as the connection says, signs in and reads what the server can do.
async fn open<S: FnMut(&str)>(params: &Params, step: &mut S) -> Result<Control, Refusal> {
    // (no password for an account: asked before anything is sent)
    if !params.anonymous && params.password.is_none() {
        return Err(Refusal::NeedsSecret { tried: None });
    }
    step(steps::RESOLVING);
    let addresses: Vec<_> = tokio::net::lookup_host((params.host.as_str(), params.port))
        .await
        .map_err(|_| Refusal::NameNotFound)?
        .collect();
    if addresses.is_empty() {
        return Err(Refusal::NameNotFound);
    }
    step(steps::CONNECTING);
    let mut tcp = None;
    for address in addresses {
        if let Ok(s) = tokio::net::TcpStream::connect(address).await {
            tcp = Some((s, address));
            break;
        }
    }
    let Some((tcp, address)) = tcp else {
        return Err(Refusal::Unreachable);
    };
    let _ = tcp.set_nodelay(true);

    let mut stream = match params.tls {
        FtpTls::None => Stream::connect_with_stream(tcp).await.map_err(refused)?,
        FtpTls::Implicit => {
            let (connector, check) = tls(params)?;
            let mut secure =
                Stream::connect_secure_implicit_with_stream(tcp, connector, &params.host)
                    .await
                    .map_err(|e| secure_refused(e, &check))?;
            // (suppaftp asks it only in explicit FTPS: the files' bytes are encrypted too, and
            // a server that refuses is refused, as in explicit FTPS)
            for command in ["PBSZ 0", "PROT P"] {
                secure
                    .custom_command(command, &[Status::CommandOk])
                    .await
                    .map_err(|e| match e {
                        FtpError::UnexpectedResponse(r) if code(&r) >= 500 => {
                            Refusal::FilesNotEncrypted
                        }
                        e => refused(e),
                    })?;
            }
            secure
        }
        FtpTls::Explicit => {
            let plain = Stream::connect_with_stream(tcp).await.map_err(refused)?;
            let (connector, check) = tls(params)?;
            // `AUTH TLS`, then `PBSZ 0` and `PROT P`: the files' bytes are encrypted too. Never
            // in the clear instead (decision 10): a server that refuses either is refused.
            // suppaftp sends the three in one call: a refusal before the handshake is of
            // `AUTH TLS`, one after it (the certificate reached, `check` new to this
            // connection) of `PBSZ` or `PROT`.
            plain
                .into_secure(connector, &params.host)
                .await
                .map_err(|e| match e {
                    FtpError::UnexpectedResponse(r) if code(&r) >= 500 => {
                        if check.reached() {
                            Refusal::FilesNotEncrypted
                        } else {
                            Refusal::NoEncryption
                        }
                    }
                    e => secure_refused(e, &check),
                })?
        }
    };

    let password = match &params.password {
        Some(secret) => {
            step(steps::PASSWORD);
            secret.expose()
        }
        None => ANONYMOUS_PASSWORD,
    };
    match stream.login(params.user.as_str(), password).await {
        Ok(()) => {}
        Err(FtpError::UnexpectedResponse(r))
            if !params.anonymous && matches!(code(&r), 430 | 530) =>
        {
            return Err(Refusal::SecretRefused);
        }
        Err(e) => return Err(refused(e)),
    }
    stream
        .transfer_type(FileType::Binary)
        .await
        .map_err(refused)?;
    let features = match stream.feat().await {
        Ok(feat) => {
            let has = |name: &str| feat.keys().any(|k| k.eq_ignore_ascii_case(name));
            if has("UTF8") {
                let _ = stream.opts("UTF8", Some("ON")).await;
            }
            Features {
                mlsd: has("MLSD") || has("MLST"),
                mlst: has("MLST"),
                mfmt: has("MFMT"),
            }
        }
        // (an old server without FEAT: LIST, no date set)
        Err(_) => Features::default(),
    };
    let home = stream
        .pwd()
        .await
        .ok()
        .filter(|h| h.starts_with('/'))
        .unwrap_or_else(|| "/".to_string());
    if params.passive {
        stream.set_mode(if address.is_ipv6() {
            Mode::ExtendedPassive
        } else {
            Mode::Passive
        });
        // (a server behind NAT gives its private address: the data goes where the control is)
        stream.set_passive_nat_workaround(true);
    } else {
        stream = stream.active_mode(Duration::from_secs(ASK_SECONDS));
    }
    Ok(Control {
        stream,
        features,
        home,
    })
}

#[cfg(test)]
mod tests {
    use hold_core::remote::{ConnectionId, RemoteKind};

    use super::*;

    #[test]
    fn a_server_says_its_words_without_its_code() {
        assert_eq!(says(b"530 Login incorrect.\r\n"), "Login incorrect.");
        assert_eq!(
            says(b"421-Too many users\r\n421 Try later\r\n"),
            "Try later"
        );
        assert_eq!(says(b"bare words"), "bare words");
    }

    fn ftp(user: &str, anonymous: bool) -> Connection {
        let mut c = Connection::new(ConnectionId::Saved(1), "ovh-perso", RemoteKind::Ftp);
        if let ConnectionSettings::Ftp {
            host,
            user: u,
            anonymous: a,
            ..
        } = &mut c.settings
        {
            *host = "ftp.exemple.fr".into();
            *u = user.into();
            *a = anonymous;
        }
        c
    }

    #[test]
    fn anonymous_never_takes_the_secret_and_no_user_is_anonymous() {
        let secret = Secret::new("hunter2");
        let p = Params::of(&ftp("jdupont", true), Some(&secret)).unwrap();
        assert_eq!(p.user, ANONYMOUS);
        assert!(p.password.is_none());
        let p = Params::of(&ftp("", false), Some(&secret)).unwrap();
        assert!(p.anonymous && p.password.is_none());
        let p = Params::of(&ftp("jdupont", false), Some(&secret)).unwrap();
        assert_eq!(p.user, "jdupont");
        assert_eq!(p.password.as_ref().map(Secret::expose), Some("hunter2"));
        // the defaults of the form: explicit FTPS, passive
        assert_eq!(p.tls, FtpTls::Explicit);
        assert!(p.passive);
    }

    #[test]
    fn an_account_without_its_password_is_asked_before_anything_is_sent() {
        let p = Params::of(&ftp("jdupont", false), None).unwrap();
        // (no server at this name: nothing was resolved, the question comes first)
        let answer = crate::runtime().block_on(open_within(&p, &mut |_: &str| {}));
        assert!(matches!(answer, Err(Refusal::NeedsSecret { tried: None })));
    }
}
