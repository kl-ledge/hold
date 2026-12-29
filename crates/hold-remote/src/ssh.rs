// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/sftp.rs at 00303a5, adapted for Hold.

//! One SSH session: [`dial`] reaches a server, [`sign_on`] speaks SSH to it over any stream (a
//! TCP connection, the program of a `ProxyCommand`, or a channel of another session).
//!
//! Connecting, in this order: the host's name resolved (`~/.ssh/config` read for it), the TCP
//! connection, the server's key checked against `~/.ssh/known_hosts` (unknown: the person is
//! asked; changed: refused, replaced only after the second confirmation, decision 5), then
//! signing in: the way the connection names first, its own key (with its passphrase) or a
//! password already known for it, alone; else the keys of the SSH agent (Windows' own
//! `ssh-agent`; elsewhere the one `SSH_AUTH_SOCK` names), then the keys of `~/.ssh` and of
//! `~/.ssh/config` that have no passphrase, then a password asked for. (The way named comes
//! first because a server stops after a few tries: OpenSSH's MaxAuthTries is 6.) A way the
//! server does not take is neither tried nor asked for. A secret is never written anywhere and
//! never said.
//!
//! Neither sets a time limit: the caller gives its own around them.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hold_core::remote::connection::SftpAuth;
use hold_core::remote::{ProxyCommand, Refusal, Secret, ssh_config};
use russh::MethodKind;
use russh::client::{self, AuthResult};
use russh::keys::agent::client::AgentClient;
use russh::keys::{HashAlg, PrivateKeyWithHashAlg};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use crate::program::{self, Heard, Running};
use hosts::KeyCheck;

pub(crate) mod hosts;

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

    /// « Connexion au bastion Bastion prod ».
    pub fn bastion(name: &str) -> String {
        format!("Connexion au bastion {name}")
    }

    /// « Connexion à srv-interne par Bastion prod ».
    pub fn behind(server: &str, bastion: &str) -> String {
        format!("Connexion à {server} par {bastion}")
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

    /// The server takes neither a key nor a password (keyboard-interactive alone): after
    /// « vps-prod a refusé la connexion : ».
    pub const UNKNOWN_WAY: &str = "il demande une authentification que Hold ne connaît pas.";

    /// The connection's key was refused by the server, or the server takes no key: after
    /// « vps-prod a refusé la connexion : » (text of design-ux, decision 80).
    pub fn key_refused(key: &str) -> String {
        format!("la clé {key} n'a pas suffi.")
    }
}

/// The lock, poisoned or not.
pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `hôte:port`, an IPv6 address in its brackets. The port is always there, 22 too, on purpose: it
/// says where Hold knocked. `hold_core::remote::bastion::address` leaves 22 out, for `ssh -J` and
/// the form.
pub(crate) fn address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// One SSH server to open a session to, and what to sign in with: kept by a session to connect
/// again (after 15 min unused, or lost).
#[derive(Debug, Clone)]
pub(crate) struct Endpoint {
    /// The host connected to: `HostName` of `~/.ssh/config`, else the one typed.
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The connection's key ([`SftpAuth::Key`]).
    pub key: Option<PathBuf>,
    /// The `IdentityFile`s of `~/.ssh/config`, then the usual keys of `~/.ssh`.
    pub keys: Vec<PathBuf>,
    /// The passphrase ([`SftpAuth::Key`]) or the password.
    pub secret: Option<Secret>,
    /// `~/.ssh/known_hosts`; `None` without a home folder.
    pub known_hosts: Option<PathBuf>,
    /// The program of its `ProxyCommand`; `Err`: a line Hold does not follow, never answered by
    /// a direct connection. Unused behind a bastion.
    pub proxy: Result<Option<ProxyCommand>, Refusal>,
}

impl Endpoint {
    /// The server a connection names, `~/.ssh/config` read for it.
    pub(crate) fn of(
        host: &str,
        port: u16,
        user: &str,
        auth: SftpAuth,
        key: &str,
        secret: Option<&Secret>,
    ) -> Self {
        let home = std::env::home_dir();
        let ssh = home.as_ref().map(|h| h.join(".ssh"));
        let file = home.as_deref().map(ssh_config::read).unwrap_or_default();
        let found = ssh_config::host_config(&file, host);
        let expand = |p: &str| match &home {
            Some(h) => ssh_config::expand(p, h),
            None => PathBuf::from(p),
        };
        let mut keys: Vec<PathBuf> = found.identity_files.iter().map(|p| expand(p)).collect();
        if let Some(dir) = &ssh {
            keys.extend(KEY_FILES.iter().map(|k| dir.join(k)));
        }
        let key = (auth == SftpAuth::Key && !key.is_empty()).then(|| expand(key));
        if let Some(own) = &key {
            keys.retain(|k| k != own);
        }
        keys.dedup();
        let (typed, asked) = (host, port);
        let (host, port) = found.place(typed, asked);
        let user = if user.is_empty() {
            (found.user.clone())
                .or_else(|| std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok())
                .unwrap_or_default()
        } else {
            user.to_string()
        };
        let proxy = found.proxy(typed, asked, &user);
        Self {
            host,
            port,
            user,
            key,
            keys,
            secret: secret.cloned(),
            known_hosts: ssh.map(|d| d.join("known_hosts")),
            proxy: proxy.map_err(|_| Refusal::ProxyCommandUnread),
        }
    }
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
pub(crate) struct Checker {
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

/// What SSH is spoken over.
pub(crate) trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// A server reached, before a word of SSH.
pub(crate) struct Dialed {
    pub stream: Box<dyn Stream>,
    /// What the question of an unknown key says of the host: `srv.exemple.fr:22 (203.0.113.10)`,
    /// without the address when a program reached it.
    pub shown: String,
    pub blame: Blame,
    /// The program, to keep as long as the session.
    pub running: Option<Running>,
}

/// Whose fault a refusal is: the server's, or the program's that reached it.
pub(crate) struct Blame(Option<Heard>);

impl Blame {
    /// `refusal`, met while signing in: the program's, when the connection broke before a byte
    /// came from it.
    pub(crate) fn of(&self, refusal: Refusal) -> Refusal {
        match (&self.0, &refusal) {
            (Some(heard), Refusal::Refused { .. }) if !heard.anything() => {
                Refusal::ProxyCommandEnded {
                    program: heard.program().to_string(),
                }
            }
            _ => refusal,
        }
    }
}

/// `at` reached: by the program of its `ProxyCommand`, given the name as it is, or else
/// directly. One never stands for the other.
pub(crate) async fn dial<S: FnMut(&str)>(at: &Endpoint, step: &mut S) -> Result<Dialed, Refusal> {
    let place = address(&at.host, at.port);
    if let Some(command) = at.proxy.as_ref().map_err(Clone::clone)? {
        step(steps::CONNECTING);
        // (off the runtime's two threads: a program on a dead share is slow to start. Given up
        // meanwhile, it is killed as soon as it has started)
        let command = command.clone();
        let started = tokio::task::spawn_blocking(move || program::start(&command)).await;
        let (stream, heard, running) =
            started.map_err(|e| Refusal::Refused { why: e.to_string() })??;
        return Ok(Dialed {
            stream: Box::new(stream),
            shown: place,
            blame: Blame(Some(heard)),
            running: Some(running),
        });
    }
    let (stream, reached) = direct(at, step).await?;
    Ok(Dialed {
        stream: Box::new(stream),
        shown: format!("{place} ({})", reached.ip()),
        blame: Blame(None),
        running: None,
    })
}

/// The host's name resolved, then the TCP connection to the first of its addresses that takes
/// it.
async fn direct<S: FnMut(&str)>(
    at: &Endpoint,
    step: &mut S,
) -> Result<(TcpStream, SocketAddr), Refusal> {
    step(steps::RESOLVING);
    let addresses: Vec<_> = tokio::net::lookup_host((at.host.as_str(), at.port))
        .await
        .map_err(|_| Refusal::NameNotFound)?
        .collect();
    if addresses.is_empty() {
        return Err(Refusal::NameNotFound);
    }
    step(steps::CONNECTING);
    let mut stream = None;
    for address in addresses {
        if let Ok(s) = TcpStream::connect(address).await {
            stream = Some((s, address));
            break;
        }
    }
    let Some((stream, address)) = stream else {
        return Err(Refusal::Unreachable);
    };
    let _ = stream.set_nodelay(true);
    Ok((stream, address))
}

/// SSH over `stream`, which reaches `at`: its key checked against `known_hosts`, then signing
/// in. `shown` is what the question of an unknown key says of the host, and `trust` the key the
/// person trusted.
pub(crate) async fn sign_on<R, S>(
    at: &Endpoint,
    stream: R,
    shown: String,
    trust: Option<&str>,
    step: &mut S,
) -> Result<client::Handle<Checker>, Refusal>
where
    R: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    S: FnMut(&str),
{
    step(steps::CHECKING_HOST);
    let seen = Arc::new(Mutex::new(Seen::NotYet));
    let checker = Checker {
        host: at.host.clone(),
        port: at.port,
        known_hosts: at.known_hosts.clone(),
        trust: trust.map(str::to_string),
        seen: seen.clone(),
    };
    // (spec: kept alive every 30 s; three without answer close it)
    let mut config = client::Config::default();
    // (the kinds of key known for it first, as ssh: review-qa's C6)
    if let Some(known) = &at.known_hosts {
        let order = hosts::preferred(&at.host, at.port, known, &config.preferred.key);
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
                host: shown,
                key,
                known_hosts: at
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

    sign_in(&mut handle, at, step).await?;
    Ok(handle)
}

/// How signing in goes: the ways the server still takes, as its last answer lists them (they
/// change once a first one is taken, where it wants two).
struct Ways {
    password: bool,
    key: bool,
}

impl Ways {
    /// Both, until the server says otherwise.
    fn untold() -> Self {
        Self {
            password: true,
            key: true,
        }
    }

    /// Takes in one answer of the server: `true` when signed in. The connection lost on the
    /// way (a server that stops after too many tries) is no refusal of a key or a password.
    fn take(&mut self, answer: Result<AuthResult, impl std::fmt::Debug>) -> Result<bool, Refusal> {
        match answer {
            Ok(AuthResult::Success) => Ok(true),
            Ok(AuthResult::Failure {
                remaining_methods, ..
            }) => {
                self.password = remaining_methods.contains(&MethodKind::Password);
                // (a list without a way russh knows says nothing against keys: still tried)
                self.key = remaining_methods.is_empty()
                    || remaining_methods.contains(&MethodKind::PublicKey);
                Ok(false)
            }
            Err(_) => Err(Refusal::Unreachable),
        }
    }
}

/// Signs in (see the module's text for the order).
async fn sign_in<S: FnMut(&str)>(
    handle: &mut client::Handle<Checker>,
    at: &Endpoint,
    step: &mut S,
) -> Result<(), Refusal> {
    let user = at.user.as_str();
    let mut ways = Ways::untold();
    // "none" first: its refusal lists the ways in the server takes
    if ways.take(handle.authenticate_none(user).await)? {
        return Ok(());
    }
    if !ways.key && !ways.password {
        return Err(Refusal::Refused {
            why: texts::UNKNOWN_WAY.to_string(),
        });
    }
    // the way the connection names, before any other: a server stops after a few tries
    // (OpenSSH's MaxAuthTries, 6), and the agent and ~/.ssh may hold more keys than that
    // (review-qa's C7). Its own key; else a password already known for it.
    if let Some(path) = &at.key {
        return with_own_key(handle, at, path, &ways, step).await;
    }
    if let Some(secret) = &at.secret
        && ways.password
    {
        return with_password(handle, user, secret, step).await;
    }
    let mut rsa = None;
    if ways.key {
        rsa = rsa_hash(handle).await;
        #[cfg(windows)]
        let agent = AgentClient::connect_named_pipe(AGENT_PIPE).await;
        #[cfg(not(windows))]
        let agent = AgentClient::connect_env().await;
        if let Ok(mut agent) = agent
            && with_agent(handle, user, rsa, &mut agent, &mut ways, step).await?
        {
            return Ok(());
        }
    }

    let mut tried = None;
    for path in &at.keys {
        if !ways.key {
            break;
        }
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
        let why = if ways.key {
            texts::ONLY_KEYS
        } else {
            texts::UNKNOWN_WAY
        };
        return Err(Refusal::Refused { why: why.into() });
    }
    Err(Refusal::NeedsSecret {
        tried: tried.as_deref().map(texts::key_not_enough),
    })
}

/// How the server wants its RSA signatures.
async fn rsa_hash(handle: &client::Handle<Checker>) -> Option<HashAlg> {
    let best = handle.best_supported_rsa_hash().await;
    best.ok().flatten().flatten()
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
        if !ways.key {
            break;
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

/// The connection's own key ([`SftpAuth::Key`]), opened with its passphrase when it has one;
/// neither opened nor asked for when the server takes no key.
async fn with_own_key<S: FnMut(&str)>(
    handle: &mut client::Handle<Checker>,
    at: &Endpoint,
    path: &std::path::Path,
    ways: &Ways,
    step: &mut S,
) -> Result<(), Refusal> {
    let name = file_name(path);
    if !path.is_file() {
        return Err(Refusal::KeyNotFound {
            path: path.display().to_string(),
        });
    }
    let refused = || Refusal::Refused {
        why: texts::key_refused(&name),
    };
    if !ways.key {
        return Err(refused());
    }
    let key = match russh::keys::load_secret_key(path, None) {
        Ok(key) => key,
        Err(_) => {
            let Some(secret) = &at.secret else {
                return Err(Refusal::NeedsSecret { tried: None });
            };
            russh::keys::load_secret_key(path, Some(secret.expose()))
                .map_err(|_| Refusal::SecretRefused)?
        }
    };
    step(&steps::key(&name));
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa_hash(handle).await);
    match handle.authenticate_publickey(at.user.as_str(), key).await {
        Ok(AuthResult::Success) => Ok(()),
        Ok(AuthResult::Failure { .. }) => Err(refused()),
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
        let mut ways = Ways::untold();
        let unsigned = Err(russh::AgentAuthError::Key(russh::keys::Error::AgentFailure));
        assert!(from_agent(unsigned).is_none());
        let signed = from_agent(Ok(AuthResult::Success)).expect("an answer");
        assert_eq!(ways.take(signed), Ok(true));
        let lost =
            from_agent(Err(russh::AgentAuthError::Send(russh::SendError {}))).expect("an answer");
        assert_eq!(ways.take(lost), Err(Refusal::Unreachable));
    }

    #[test]
    fn a_server_that_lists_no_way_is_still_tried_and_each_answer_says_what_is_left() {
        let mut ways = Ways::untold();
        let mut answered = |left: &[MethodKind]| {
            let answer: Result<_, russh::Error> = Ok(AuthResult::Failure {
                remaining_methods: left.into(),
                partial_success: false,
            });
            assert_eq!(ways.take(answer), Ok(false));
            (ways.key, ways.password)
        };
        // nothing Hold knows the name of: the keys are tried, as before
        assert_eq!(answered(&[]), (true, false));
        assert_eq!(answered(&[MethodKind::PublicKey]), (true, false));
        // a key taken and not enough: then the password
        assert_eq!(answered(&[MethodKind::Password]), (false, true));
        assert_eq!(answered(&[MethodKind::KeyboardInteractive]), (false, false));
    }
}
