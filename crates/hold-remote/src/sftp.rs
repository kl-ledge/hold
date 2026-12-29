// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/sftp.rs at 00303a5, adapted for Hold.

//! SFTP (spec, « SFTP »): [`Sftp`], the [`RemoteSource`] that opens a session to a server over
//! SSH, with russh.
//!
//! Connecting, in this order: the host's name resolved (`~/.ssh/config` read for it), the TCP
//! connection, the server's key checked against `~/.ssh/known_hosts` (unknown: the person is
//! asked; changed: refused, replaced only after the second confirmation, decision 5), then
//! signing in: the way the connection names first, its own key (with its passphrase) or a
//! password already known for it, alone; else the keys of the SSH agent (Windows' own
//! `ssh-agent`; elsewhere the one `SSH_AUTH_SOCK` names), then the keys of `~/.ssh` and of
//! `~/.ssh/config` that have no passphrase, then a password asked for. (The way named comes
//! first because a server stops after a few tries: OpenSSH's MaxAuthTries is 6.) All within
//! [`CONNECT_SECONDS`]. A secret is never written anywhere and never said.
//!
//! The session ([`session`]) keeps two SFTP channels on the one SSH connection: one lists, the
//! other carries the files, so a folder can be browsed during a copy.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hold_core::remote::connection::SftpAuth;
use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Connection, ConnectionSettings, Refusal, Secret, ssh_config};
use hold_engine::remote::{RemoteSource, Session};
use russh::MethodKind;
use russh::client::{self, AuthResult};
use russh::keys::agent::client::AgentClient;
use russh::keys::{HashAlg, PrivateKeyWithHashAlg};
use russh_sftp::client::RawSftpSession;
use tokio::io::{AsyncRead, AsyncWrite};

mod hosts;
mod session;
mod wire;

use hosts::KeyCheck;
pub use session::SftpSession;
pub(crate) use session::{join, on_server, safe_name};

/// How long one request to the server may take once connected (spec, « Délais »).
const ASK_SECONDS: u64 = 20;
/// The key files tried from `~/.ssh`, in OpenSSH's order.
const KEY_FILES: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];
/// Windows' OpenSSH agent.
#[cfg(windows)]
const AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// The steps of a connection, as the spec words them (« États », « Connexion en cours »).
pub mod steps {
    /// The host's name resolved.
    pub const RESOLVING: &str = "Résolution du nom";
    /// The TCP connection.
    pub const CONNECTING: &str = "Connexion";
    /// The server's key checked.
    pub const CHECKING_HOST: &str = "Vérification de l'hôte";
    /// Signing in with the SSH agent's keys (text of design-ux, decision 80).
    pub const AGENT: &str = "Authentification par l'agent SSH";
    /// Signing in with a password (text of design-ux, decision 80).
    pub const PASSWORD: &str = "Authentification par mot de passe";

    /// « Authentification par la clé id_ed25519 ».
    pub fn key(name: &str) -> String {
        format!("Authentification par la clé {name}")
    }
}

/// The refusals the server's own words do not give (texts of design-ux, decision 80).
mod texts {
    /// « La clé id_ed25519 n'a pas suffi. » (spec, « Mot de passe demandé ou refusé »).
    pub fn key_not_enough(key: &str) -> String {
        format!("La clé {key} n'a pas suffi.")
    }

    /// The server takes only keys, and none was taken: after « vps-prod a refusé la
    /// connexion : » (text of design-ux, decision 80).
    pub const ONLY_KEYS: &str =
        "seules les clés SSH sont acceptées, et aucune des clés essayées n'a suffi.";

    /// The connection's key, opened, was refused by the server: after « vps-prod a refusé
    /// la connexion : » (text of design-ux, decision 80).
    pub fn key_refused(key: &str) -> String {
        format!("la clé {key} n'a pas suffi.")
    }

    /// Not an SFTP connection: never given by the state.
    pub const NOT_SFTP: &str = "Ce n'est pas une connexion SFTP.";
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The SFTP source: what opens an SFTP session.
#[derive(Debug, Default, Clone, Copy)]
pub struct Sftp;

impl RemoteSource for Sftp {
    fn connect(
        &self,
        connection: &Connection,
        secret: Option<&Secret>,
        trust: Option<&str>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        let params = Params::of(connection, secret)?;
        let mut step = |s: &str| on_step(s);
        let link = crate::runtime().block_on(open_within(&params, trust, &mut step))?;
        Ok(SftpSession::start(params, link))
    }
}

/// What a session connects with, kept to connect again (after 15 min unused, or lost).
#[derive(Debug, Clone)]
struct Params {
    /// The host connected to: `HostName` of `~/.ssh/config`, else the one typed.
    host: String,
    port: u16,
    user: String,
    /// The connection's key ([`SftpAuth::Key`]).
    key: Option<PathBuf>,
    /// The `IdentityFile`s of `~/.ssh/config`, then the usual keys of `~/.ssh`.
    keys: Vec<PathBuf>,
    /// The passphrase ([`SftpAuth::Key`]) or the password.
    secret: Option<Secret>,
    /// `~/.ssh/known_hosts`; `None` without a home folder.
    known_hosts: Option<PathBuf>,
}

impl Params {
    fn of(connection: &Connection, secret: Option<&Secret>) -> Result<Self, Refusal> {
        let ConnectionSettings::Sftp {
            host,
            port,
            user,
            auth,
            key,
        } = &connection.settings
        else {
            return Err(Refusal::Refused {
                why: texts::NOT_SFTP.into(),
            });
        };
        let home = std::env::home_dir();
        let ssh = home.as_ref().map(|h| h.join(".ssh"));
        let file = ssh
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join("config")).ok())
            .unwrap_or_default();
        let found = ssh_config::host_config(&file, host);
        let expand = |p: &str| match &home {
            Some(h) => ssh_config::expand(p, h),
            None => PathBuf::from(p),
        };
        let mut keys: Vec<PathBuf> = found.identity_files.iter().map(|p| expand(p)).collect();
        if let Some(dir) = &ssh {
            keys.extend(KEY_FILES.iter().map(|k| dir.join(k)));
        }
        let key = (*auth == SftpAuth::Key && !key.is_empty()).then(|| expand(key));
        if let Some(own) = &key {
            keys.retain(|k| k != own);
        }
        keys.dedup();
        let user = if user.is_empty() {
            found
                .user
                .or_else(|| std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok())
                .unwrap_or_default()
        } else {
            user.clone()
        };
        Ok(Self {
            host: found.host_name.unwrap_or_else(|| host.clone()),
            port: if *port == 22 {
                found.port.unwrap_or(22)
            } else {
                *port
            },
            user,
            key,
            keys,
            secret: secret.cloned(),
            known_hosts: ssh.map(|d| d.join("known_hosts")),
        })
    }
}

/// One SSH connection and its two SFTP channels.
struct Link {
    handle: client::Handle<Checker>,
    /// The channel of the listings and of the small requests.
    list: Arc<RawSftpSession>,
    /// The channel of the files' bytes.
    transfer: Arc<RawSftpSession>,
    /// The user's home folder on the server.
    home: String,
}

/// What the server's key turned out to be, read after the handshake.
#[derive(Debug, Default)]
enum Seen {
    #[default]
    NotYet,
    Known,
    Unknown {
        key: String,
    },
    Changed {
        known: String,
        received: String,
    },
    Failed(String),
}

/// The russh handler: checks the server's key, and adds or replaces it when the person trusted
/// exactly that key.
struct Checker {
    host: String,
    port: u16,
    known_hosts: Option<PathBuf>,
    trust: Option<String>,
    seen: Arc<Mutex<Seen>>,
}

impl client::Handler for Checker {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = key.public_key();
        let text = hosts::key_text(&key);
        let trusted = self.trust.as_deref() == Some(text.as_str());
        let seen = match &self.known_hosts {
            None => Seen::Failed("pas de dossier personnel".into()),
            Some(path) => match hosts::check(&self.host, self.port, &key, path) {
                KeyCheck::Known => Seen::Known,
                KeyCheck::Unknown if trusted => {
                    match hosts::learn(&self.host, self.port, &key, path) {
                        Ok(()) => Seen::Known,
                        Err(e) => Seen::Failed(e.to_string()),
                    }
                }
                KeyCheck::Unknown => Seen::Unknown { key: text },
                // the second confirmation given (« Remplacer », decision 5)
                KeyCheck::Changed { .. } if trusted => {
                    match hosts::replace(&self.host, self.port, &key, path) {
                        Ok(()) => Seen::Known,
                        Err(e) => Seen::Failed(e.to_string()),
                    }
                }
                KeyCheck::Changed { known } => Seen::Changed {
                    known,
                    received: text,
                },
                KeyCheck::Unreadable(e) => Seen::Failed(e),
            },
        };
        let known = matches!(seen, Seen::Known);
        *lock(&self.seen) = seen;
        Ok(known)
    }
}

/// [`open`] within [`CONNECT_SECONDS`]: past it, the server is unreachable.
async fn open_within<S: FnMut(&str)>(
    params: &Params,
    trust: Option<&str>,
    step: &mut S,
) -> Result<Link, Refusal> {
    tokio::time::timeout(
        Duration::from_secs(CONNECT_SECONDS),
        open(params, trust, step),
    )
    .await
    .unwrap_or(Err(Refusal::Unreachable))
}

/// Connects, checks the server's key, signs in and opens the two SFTP channels.
async fn open<S: FnMut(&str)>(
    params: &Params,
    trust: Option<&str>,
    step: &mut S,
) -> Result<Link, Refusal> {
    step(steps::RESOLVING);
    let addresses: Vec<_> = tokio::net::lookup_host((params.host.as_str(), params.port))
        .await
        .map_err(|_| Refusal::NameNotFound)?
        .collect();
    if addresses.is_empty() {
        return Err(Refusal::NameNotFound);
    }
    step(steps::CONNECTING);
    let mut stream = None;
    for address in addresses {
        if let Ok(s) = tokio::net::TcpStream::connect(address).await {
            stream = Some((s, address));
            break;
        }
    }
    let Some((stream, address)) = stream else {
        return Err(Refusal::Unreachable);
    };
    let _ = stream.set_nodelay(true);

    step(steps::CHECKING_HOST);
    let seen = Arc::new(Mutex::new(Seen::NotYet));
    let checker = Checker {
        host: params.host.clone(),
        port: params.port,
        known_hosts: params.known_hosts.clone(),
        trust: trust.map(str::to_string),
        seen: seen.clone(),
    };
    // (spec: kept alive every 30 s; three without answer close it)
    let mut config = client::Config::default();
    // (the kinds of key known for it first, as ssh: review-qa's C6)
    if let Some(known) = &params.known_hosts {
        let order = hosts::preferred(&params.host, params.port, known, &config.preferred.key);
        config.preferred.key = order.into();
    }
    config.inactivity_timeout = None;
    config.keepalive_interval = Some(Duration::from_secs(30));
    config.keepalive_max = 3;
    config.nodelay = true;
    let config = Arc::new(config);
    let connected = client::connect_stream(config, stream, checker).await;
    let seen = std::mem::take(&mut *lock(&seen));
    let mut handle = match (connected, seen) {
        (Ok(handle), Seen::Known) => handle,
        (_, Seen::Unknown { key }) => {
            return Err(Refusal::UnknownHost {
                host: format!("{}:{} ({})", params.host, params.port, address.ip()),
                key,
                known_hosts: params
                    .known_hosts
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            });
        }
        (_, Seen::Changed { known, received }) => {
            return Err(Refusal::KeyChanged { known, received });
        }
        (_, Seen::Failed(why)) => {
            return Err(Refusal::Refused {
                why: format!("known_hosts : {why}"),
            });
        }
        (Err(e), _) => return Err(Refusal::Refused { why: e.to_string() }),
        (Ok(_), Seen::NotYet) => return Err(Refusal::Unreachable),
    };

    sign_in(&mut handle, params, step).await?;

    let list = channel(&handle).await?;
    let transfer = channel(&handle).await?;
    let home = list
        .realpath(".")
        .await
        .ok()
        .and_then(|n| n.files.into_iter().next())
        .map_or_else(|| "/".to_string(), |f| f.filename);
    Ok(Link {
        handle,
        list: Arc::new(list),
        transfer: Arc::new(transfer),
        home,
    })
}

/// A new SFTP channel on the connection.
async fn channel(handle: &client::Handle<Checker>) -> Result<RawSftpSession, Refusal> {
    let refused = |e: &dyn std::fmt::Display| Refusal::Refused { why: e.to_string() };
    let channel = handle
        .channel_open_session()
        .await
        .map_err(|e| refused(&e))?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|e| refused(&e))?;
    let sftp = RawSftpSession::new(channel.into_stream());
    sftp.set_timeout(ASK_SECONDS);
    sftp.init().await.map_err(|e| refused(&e))?;
    Ok(sftp)
}

/// How signing in goes: whether the server still takes a password.
struct Ways {
    password: bool,
}

impl Ways {
    /// Takes in one answer of the server: `true` when signed in. The connection lost on the
    /// way (a server that stops after too many tries) is no refusal of a key or a password.
    fn take(&mut self, answer: Result<AuthResult, impl std::fmt::Debug>) -> Result<bool, Refusal> {
        match answer {
            Ok(AuthResult::Success) => Ok(true),
            Ok(AuthResult::Failure {
                remaining_methods, ..
            }) => {
                self.password = remaining_methods.contains(&MethodKind::Password);
                Ok(false)
            }
            Err(_) => Err(Refusal::Unreachable),
        }
    }
}

/// Signs in (see the module's text for the order).
async fn sign_in<S: FnMut(&str)>(
    handle: &mut client::Handle<Checker>,
    params: &Params,
    step: &mut S,
) -> Result<(), Refusal> {
    let user = params.user.as_str();
    // (a password is taken as allowed until the server says otherwise)
    let mut ways = Ways { password: true };
    // "none" first: its refusal lists the ways in the server takes
    if ways.take(handle.authenticate_none(user).await)? {
        return Ok(());
    }
    // the way the connection names, before any other: a server stops after a few tries
    // (OpenSSH's MaxAuthTries, 6), and the agent and ~/.ssh may hold more keys than that
    // (review-qa's C7). Its own key; else a password already known for it.
    if let Some(path) = &params.key {
        let rsa = handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten();
        return with_own_key(handle, params, path, rsa, step).await;
    }
    if let Some(secret) = &params.secret
        && ways.password
    {
        return with_password(handle, user, secret, step).await;
    }
    let rsa = handle
        .best_supported_rsa_hash()
        .await
        .ok()
        .flatten()
        .flatten();

    #[cfg(windows)]
    let agent = AgentClient::connect_named_pipe(AGENT_PIPE).await;
    #[cfg(not(windows))]
    let agent = AgentClient::connect_env().await;
    if let Ok(mut agent) = agent
        && with_agent(handle, user, rsa, &mut agent, &mut ways, step).await?
    {
        return Ok(());
    }

    let mut tried = None;
    for path in &params.keys {
        // (a key with a passphrase is left to the agent, which asks for it itself)
        let Ok(key) = russh::keys::load_secret_key(path, None) else {
            continue;
        };
        let name = file_name(path);
        step(&steps::key(&name));
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa);
        if ways.take(handle.authenticate_publickey(user, key).await)? {
            return Ok(());
        }
        tried = Some(name);
    }

    if !ways.password {
        return Err(Refusal::Refused {
            why: texts::ONLY_KEYS.to_string(),
        });
    }
    Err(Refusal::NeedsSecret {
        tried: tried.as_deref().map(texts::key_not_enough),
    })
}

/// The password `secret`: refused only when the server says so.
async fn with_password<S: FnMut(&str)>(
    handle: &mut client::Handle<Checker>,
    user: &str,
    secret: &Secret,
    step: &mut S,
) -> Result<(), Refusal> {
    step(steps::PASSWORD);
    match handle.authenticate_password(user, secret.expose()).await {
        Ok(AuthResult::Success) => Ok(()),
        Ok(AuthResult::Failure { .. }) => Err(Refusal::SecretRefused),
        Err(_) => Err(Refusal::Unreachable),
    }
}

/// The SSH agent's keys; `true` when one was taken.
async fn with_agent<R, S>(
    handle: &mut client::Handle<Checker>,
    user: &str,
    rsa: Option<HashAlg>,
    agent: &mut AgentClient<R>,
    ways: &mut Ways,
    step: &mut S,
) -> Result<bool, Refusal>
where
    R: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    S: FnMut(&str),
{
    let Ok(identities) = agent.request_identities().await else {
        return Ok(false);
    };
    let mut told = false;
    for identity in identities {
        let russh::keys::agent::AgentIdentity::PublicKey { key, .. } = identity else {
            continue;
        };
        if !told {
            step(steps::AGENT);
            told = true;
        }
        let answer = handle
            .authenticate_publickey_with(user, key, rsa, agent)
            .await;
        let Some(answer) = from_agent(answer) else {
            continue;
        };
        if ways.take(answer)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// One answer for a key of the agent, `None` when the agent did not sign: a FIDO key not
/// touched, a confirmation refused (`ssh-add -c`), a locked agent. That key is passed and the
/// next one tried, as `ssh` does; only the connection lost on the way stops signing in
/// (review-qa's N1).
fn from_agent(
    answer: Result<AuthResult, russh::AgentAuthError>,
) -> Option<Result<AuthResult, russh::AgentAuthError>> {
    match answer {
        Err(russh::AgentAuthError::Key(_)) => None,
        answer => Some(answer),
    }
}

/// The connection's own key ([`SftpAuth::Key`]), opened with its passphrase when it has one.
async fn with_own_key<S: FnMut(&str)>(
    handle: &mut client::Handle<Checker>,
    params: &Params,
    path: &std::path::Path,
    rsa: Option<HashAlg>,
    step: &mut S,
) -> Result<(), Refusal> {
    let name = file_name(path);
    if !path.is_file() {
        return Err(Refusal::KeyNotFound {
            path: path.display().to_string(),
        });
    }
    let key = match russh::keys::load_secret_key(path, None) {
        Ok(key) => key,
        Err(_) => {
            let Some(secret) = &params.secret else {
                return Err(Refusal::NeedsSecret { tried: None });
            };
            russh::keys::load_secret_key(path, Some(secret.expose()))
                .map_err(|_| Refusal::SecretRefused)?
        }
    };
    step(&steps::key(&name));
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa);
    match handle
        .authenticate_publickey(params.user.as_str(), key)
        .await
    {
        Ok(AuthResult::Success) => Ok(()),
        Ok(AuthResult::Failure { .. }) => Err(Refusal::Refused {
            why: texts::key_refused(&name),
        }),
        Err(_) => Err(Refusal::Unreachable),
    }
}

/// `id_ed25519`: a key file's name.
fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_the_agent_does_not_sign_passes_to_the_next_and_only_a_lost_connection_stops() {
        // (review-qa's N1: an agent that would not sign stopped everything on « injoignable »)
        let mut ways = Ways { password: true };
        let unsigned = Err(russh::AgentAuthError::Key(russh::keys::Error::AgentFailure));
        assert!(from_agent(unsigned).is_none());
        let signed = from_agent(Ok(AuthResult::Success)).expect("an answer");
        assert_eq!(ways.take(signed), Ok(true));
        let lost =
            from_agent(Err(russh::AgentAuthError::Send(russh::SendError {}))).expect("an answer");
        assert_eq!(ways.take(lost), Err(Refusal::Unreachable));
    }
}
