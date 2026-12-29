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
//! The connection is direct, through the PC's HTTP proxy, or through an SSH bastion ([`way`]); in
//! passive mode only by these two, and a server whose transfers they do not let through is refused
//! at once rather than at the first folder.
//!
//! The session ([`session`]) keeps two control connections, opened alike: one lists and asks,
//! the other carries the files, so a folder can be browsed during a copy (spec, « Ce qui tourne
//! hors du fil de la fenêtre »). A secret is never written anywhere and never said.

use std::sync::Arc;
use std::time::Duration;

use hold_core::remote::connection::FtpTls;
use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Connection, ConnectionSettings, Refusal, Secret};
use hold_engine::remote::{Access, RemoteSource, Session};
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::tokio_rustls::TlsConnector;
use suppaftp::types::FileType;
use suppaftp::{FtpError, Mode, Status};

mod listing;
mod session;
mod way;

pub use session::FtpSession;

use crate::sftp::steps;
use way::{Route, Way};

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
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        let mut params = Params::of(access.connection, access.secret)?;
        if let Some(hop) = &access.hop {
            params.route = Route::Bastion(hop.hop.clone(), hop.secret.cloned());
        } else if access.connection.bastion.is_some() {
            // (whoever calls: a bastion chosen never becomes a direct connection)
            return Err(Refusal::BastionGone);
        }
        if !params.passive && !matches!(params.route, Route::Direct) {
            return Err(Refusal::PassiveOnly);
        }
        let mut step = |s: &str| on_step(s);
        let trust = access.hop.and_then(|hop| hop.trust);
        let control = crate::runtime().block_on(open_new(&params, trust, &mut step))?;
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
    /// The connection's name, for the steps; its host without one.
    name: String,
    route: Route,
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
            proxy,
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
            name: match connection.name.trim() {
                "" => host.clone(),
                name => name.to_string(),
            },
            route: match proxy {
                true => Route::Proxy,
                false => Route::Direct,
            },
        })
    }
}

impl Params {
    /// The question of a password Hold does not have.
    fn asks(&self) -> Result<(), Refusal> {
        match self.anonymous || self.password.is_some() {
            true => Ok(()),
            false => Err(Refusal::NeedsSecret { tried: None }),
        }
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
    /// The way it came by, for the session's other connections.
    way: Way,
}

/// The first control connection of a session: its way opened, within its own limit, and tried
/// for the transfers too. `trust` is the bastion's key the person trusted.
async fn open_new<S: FnMut(&str)>(
    params: &Params,
    trust: Option<&str>,
    step: &mut S,
) -> Result<Control, Refusal> {
    // (no password for an account: asked before anything is sent, but once the bastion is open,
    // which asks first)
    if matches!(params.route, Route::Direct | Route::Proxy) {
        params.asks()?;
    }
    let to = (params.host.as_str(), params.port, params.name.as_str());
    let way = params.route.open(to, trust, step).await?;
    params.asks()?;
    open_within(params, &way, true, step).await
}

/// [`open`] within [`CONNECT_SECONDS`]: past it, the server is unreachable.
async fn open_within<S: FnMut(&str)>(
    params: &Params,
    way: &Way,
    first: bool,
    step: &mut S,
) -> Result<Control, Refusal> {
    let limit = Duration::from_secs(CONNECT_SECONDS);
    tokio::time::timeout(limit, open(params, way, first, step))
        .await
        .unwrap_or(Err(Refusal::Unreachable))
        .map_err(|refusal| way.blame(refusal))
}

/// The port of the server's answer to `EPSV` (`229 … (|||50012|)`) or to `PASV`
/// (`227 … (192,0,2,7,195,92)`).
fn data_port(answer: &[u8]) -> Option<u16> {
    let text = String::from_utf8_lossy(answer);
    let inside = text.rsplit_once('(')?.1.split(')').next()?;
    if let Some(port) = inside.strip_prefix("|||") {
        return port.trim_end_matches('|').parse().ok();
    }
    let mut parts = inside.rsplit(',').map(|n| n.trim().parse::<u8>().ok());
    let (low, high) = (parts.next()??, parts.next()??);
    Some(u16::from_be_bytes([high, low]))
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
async fn open<S: FnMut(&str)>(
    params: &Params,
    way: &Way,
    first: bool,
    step: &mut S,
) -> Result<Control, Refusal> {
    let tcp = match way {
        Way::Direct => direct(params, step).await?,
        way => way.reach(&params.host, params.port).await?,
    };
    let address = tcp.peer_addr().map_err(|_| Refusal::Unreachable)?;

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
    if !way.is_direct() {
        // (the way leads to a name: whether it reaches it in IPv4 or in IPv6 is not known here)
        let (mode, answer) = match stream
            .custom_command("EPSV", &[Status::ExtendedPassiveMode])
            .await
        {
            Ok(answer) => (Mode::ExtendedPassive, answer),
            Err(FtpError::UnexpectedResponse(_)) => {
                let answer = stream.custom_command("PASV", &[Status::PassiveMode]).await;
                (Mode::Passive, answer.map_err(refused)?)
            }
            Err(e) => return Err(refused(e)),
        };
        // (a proxy, or a bastion, may let through to the control connection's port alone)
        if first && let Some(port) = data_port(&answer.body) {
            way.reach(&params.host, port).await?;
        }
        stream.set_mode(mode);
        stream.set_passive_nat_workaround(true);
        let (by, host) = (way.clone(), params.host.clone());
        stream = stream.passive_stream_builder(move |at| {
            let (by, host) = (by.clone(), host.clone());
            // (a task of its own: suppaftp wants a future that is `Sync`)
            let reached = tokio::spawn(async move { by.reach(&host, at.port()).await });
            Box::pin(async move {
                let reached = reached.await.unwrap_or(Err(Refusal::Unreachable));
                reached.map_err(way::carried)
            })
        });
    } else if params.passive {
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
        way: way.clone(),
    })
}

/// The host's name resolved, then the TCP connection to the first of its addresses that takes it.
async fn direct<S: FnMut(&str)>(
    params: &Params,
    step: &mut S,
) -> Result<tokio::net::TcpStream, Refusal> {
    step(steps::RESOLVING);
    let addresses: Vec<_> = tokio::net::lookup_host((params.host.as_str(), params.port))
        .await
        .map_err(|_| Refusal::NameNotFound)?
        .collect();
    if addresses.is_empty() {
        return Err(Refusal::NameNotFound);
    }
    step(steps::CONNECTING);
    for address in addresses {
        if let Ok(tcp) = tokio::net::TcpStream::connect(address).await {
            let _ = tcp.set_nodelay(true);
            return Ok(tcp);
        }
    }
    Err(Refusal::Unreachable)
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
    fn the_port_of_a_transfer_is_read_whatever_the_words() {
        let port = |answer: &str| data_port(answer.as_bytes());
        assert_eq!(
            port("229 Entering Extended Passive Mode (|||50012|)\r\n"),
            Some(50012)
        );
        assert_eq!(
            port("227 Entering Passive Mode (192,0,2,7,195,92).\r\n"),
            Some(50012)
        );
        assert_eq!(port("227 ok"), None);
    }

    #[test]
    fn an_account_without_its_password_is_asked_before_anything_is_sent() {
        let p = Params::of(&ftp("jdupont", false), None).unwrap();
        // (no server at this name: nothing was resolved, the question comes first)
        let answer = crate::runtime().block_on(open_new(&p, None, &mut |_: &str| {}));
        assert!(matches!(answer, Err(Refusal::NeedsSecret { tried: None })));
    }
}
