// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/sftp.rs at 00303a5, adapted for Hold.

//! SFTP (spec, « SFTP »): [`Sftp`], the [`RemoteSource`] that opens a session to a server over
//! SSH, with russh.
//!
//! Connecting is `ssh`'s work (its text says in which order); the two SFTP channels are then
//! opened on that connection, all within [`CONNECT_SECONDS`]. Through a bastion, signing in to it
//! (`bastion`) comes first, within as much again; the server is then reached by it only.
//!
//! The session ([`session`]) keeps two SFTP channels on the one SSH connection: one lists, the
//! other carries the files, so a folder can be browsed during a copy.

use std::sync::Arc;
use std::time::Duration;

use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Connection, ConnectionSettings, Hop, Refusal, Secret};
use hold_core::state::KnownKey;
use hold_engine::remote::{Access, HopAccess, RemoteSource, Session};
use russh::client;
use russh_sftp::client::RawSftpSession;

mod session;
mod wire;

use crate::bastion::Gate;
use crate::program::Running;
use crate::ssh::hosts;
pub use crate::ssh::steps;
use crate::ssh::{self, Checker, Endpoint};
pub use session::SftpSession;
pub(crate) use session::{join, on_server, safe_name};

/// How long one request to the server may take once connected (spec, « Délais »).
const ASK_SECONDS: u64 = 20;

/// The refusals the server's own words do not give (texts of design-ux, decision 80).
mod texts {
    /// Not an SFTP connection: never given by the state.
    pub const NOT_SFTP: &str = "Ce n'est pas une connexion SFTP.";
}

/// What `~/.ssh/known_hosts` says of `host`:`port` (after `~/.ssh/config`: what a session
/// connects to). Reads the disk.
pub fn known_key(host: &str, port: u16) -> KnownKey {
    let Some(home) = std::env::home_dir() else {
        return KnownKey::NotMet;
    };
    let path = home.join(".ssh").join("known_hosts");
    match hosts::known(host, port, &path) {
        Ok(Some(key)) => KnownKey::Trusted {
            key,
            file: path.display().to_string(),
        },
        Ok(None) => KnownKey::NotMet,
        Err(_) => KnownKey::Unreadable,
    }
}

/// The SFTP source: what opens an SFTP session.
#[derive(Debug, Default, Clone, Copy)]
pub struct Sftp;

impl RemoteSource for Sftp {
    fn connect(
        &self,
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        Within::default().connect(access, on_step)
    }

    fn reach(&self, hop: &HopAccess<'_>, on_step: &mut dyn FnMut(&str)) -> Result<(), Refusal> {
        Within::default().reach(hop, on_step)
    }
}

/// [`Sftp`] with other time limits than [`CONNECT_SECONDS`], for the tests only.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct Within {
    /// To sign in to the bastion.
    pub bastion: Duration,
    /// To open the session, once the bastion has let in.
    pub server: Duration,
}

impl Default for Within {
    fn default() -> Self {
        let each = Duration::from_secs(CONNECT_SECONDS);
        Self {
            bastion: each,
            server: each,
        }
    }
}

impl RemoteSource for Within {
    fn connect(
        &self,
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        let params = Params::of(access, *self)?;
        let hop_trust = access.hop.and_then(|hop| hop.trust);
        let mut step = |s: &str| on_step(s);
        let link =
            crate::runtime().block_on(open_within(&params, access.trust, hop_trust, &mut step))?;
        Ok(SftpSession::start(params, link))
    }

    fn reach(&self, hop: &HopAccess<'_>, on_step: &mut dyn FnMut(&str)) -> Result<(), Refusal> {
        let mut step = |s: &str| on_step(s);
        crate::runtime()
            .block_on(Gate::open(hop, self.bastion, &mut step))
            .map(drop)
    }
}

/// What a session connects with, kept to connect again (after 15 min unused, or lost): by the
/// same way, with the same secrets.
#[derive(Debug, Clone)]
struct Params {
    at: Endpoint,
    /// The connection's name, for the steps; its host without one.
    name: String,
    /// The bastion passed through, and its secret. `None`: the connection has none.
    hop: Option<(Hop, Option<Secret>)>,
    within: Within,
}

impl Params {
    fn of(access: &Access<'_>, within: Within) -> Result<Self, Refusal> {
        let connection = access.connection;
        let at = endpoint(connection, access.secret)?;
        // (whoever calls: a bastion chosen never becomes a direct connection)
        if connection.bastion.is_some() && access.hop.is_none() {
            return Err(Refusal::BastionGone);
        }
        let name = if connection.name.trim().is_empty() {
            connection.host()
        } else {
            connection.name.clone()
        };
        Ok(Self {
            at,
            name,
            hop: access.hop.map(|h| (h.hop.clone(), h.secret.cloned())),
            within,
        })
    }
}

/// The server of an SFTP connection.
fn endpoint(connection: &Connection, secret: Option<&Secret>) -> Result<Endpoint, Refusal> {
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
    Ok(Endpoint::of(host, *port, user, *auth, key, secret))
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
    /// The bastion's session, which lives and ends with this one.
    _gate: Option<Gate>,
    /// The program of a `ProxyCommand`, killed with this session.
    _running: Option<Running>,
}

/// Opens the session of `params`, through its bastion if it has one: the bastion within its
/// limit, then the server within its own. Past its limit, each is unreachable. `trust` and
/// `hop_trust` are the server's and the bastion's keys the person trusted.
async fn open_within<S: FnMut(&str)>(
    params: &Params,
    trust: Option<&str>,
    hop_trust: Option<&str>,
    step: &mut S,
) -> Result<Link, Refusal> {
    let gate = match &params.hop {
        Some((hop, secret)) => {
            let access = HopAccess {
                hop,
                secret: secret.as_ref(),
                trust: hop_trust,
            };
            let gate = Gate::open(&access, params.within.bastion, step).await?;
            step(&steps::behind(&params.name, &hop.name));
            Some(gate)
        }
        None => None,
    };
    let opening = open(&params.at, gate.as_ref(), trust, step);
    let opened = tokio::time::timeout(params.within.server, opening)
        .await
        .unwrap_or(Err(Refusal::Unreachable));
    match opened {
        Ok(link) => Ok(Link {
            _gate: gate,
            ..link
        }),
        Err(refusal) => Err(match &gate {
            Some(gate) => gate.blame(refusal),
            None => refusal,
        }),
    }
}

/// Connects (by `gate`, or directly without one), checks the server's key, signs in and opens
/// the two SFTP channels.
async fn open<S: FnMut(&str)>(
    at: &Endpoint,
    gate: Option<&Gate>,
    trust: Option<&str>,
    step: &mut S,
) -> Result<Link, Refusal> {
    let mut running = None;
    let handle = match gate {
        Some(gate) => {
            let stream = gate.stream_to(&at.host, at.port).await?;
            // (no address: only the bastion knows the one it took. And the steps of the server
            // alone would no longer say which way it goes)
            let shown = ssh::address(&at.host, at.port);
            ssh::sign_on(at, stream, shown, trust, &mut |_: &str| {}).await?
        }
        None => {
            let reached = ssh::dial(at, step).await?;
            running = reached.running;
            ssh::sign_on(at, reached.stream, reached.shown, trust, step)
                .await
                .map_err(|refusal| reached.blame.of(refusal))?
        }
    };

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
        // (the caller's, who puts it here)
        _gate: None,
        _running: running,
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
