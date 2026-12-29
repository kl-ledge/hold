// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/sftp.rs at 00303a5, adapted for Hold.

//! SFTP (spec, « SFTP »): [`Sftp`], the [`RemoteSource`] that opens a session to a server over
//! SSH, with russh.
//!
//! Connecting is `ssh`'s work (its text says in which order); the two SFTP channels are then
//! opened on that connection, all within [`CONNECT_SECONDS`].
//!
//! The session ([`session`]) keeps two SFTP channels on the one SSH connection: one lists, the
//! other carries the files, so a folder can be browsed during a copy.

use std::sync::Arc;
use std::time::Duration;

use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Connection, ConnectionSettings, Refusal, Secret};
use hold_engine::remote::{RemoteSource, Session};
use russh::client;
use russh_sftp::client::RawSftpSession;

pub(crate) mod hosts;
mod session;
mod wire;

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
        let at = endpoint(connection, secret)?;
        let mut step = |s: &str| on_step(s);
        let link = crate::runtime().block_on(open_within(&at, trust, &mut step))?;
        Ok(SftpSession::start(at, link))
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
}

/// [`open`] within [`CONNECT_SECONDS`]: past it, the server is unreachable.
async fn open_within<S: FnMut(&str)>(
    at: &Endpoint,
    trust: Option<&str>,
    step: &mut S,
) -> Result<Link, Refusal> {
    tokio::time::timeout(Duration::from_secs(CONNECT_SECONDS), open(at, trust, step))
        .await
        .unwrap_or(Err(Refusal::Unreachable))
}

/// Connects, checks the server's key, signs in and opens the two SFTP channels.
async fn open<S: FnMut(&str)>(
    at: &Endpoint,
    trust: Option<&str>,
    step: &mut S,
) -> Result<Link, Refusal> {
    let (stream, address) = ssh::dial(at, step).await?;
    let shown = format!("{}:{} ({})", at.host, at.port, address.ip());
    let handle = ssh::sign_on(at, stream, shown, trust, step).await?;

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
