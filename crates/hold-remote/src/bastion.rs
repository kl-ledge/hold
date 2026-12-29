//! The SSH bastion a connection goes through (spec `2026-12-29-hold-bastions-design.md`, « Se
//! connecter »): [`Gate`] is a session of its own on the bastion, which gives streams to the
//! servers behind it. It knows nothing of what is spoken in them.
//!
//! The server's name is handed to the bastion as it is, which resolves it: the PC never does.
//!
//! Dropping the gate cuts its connection to the bastion at once, whatever its session is doing:
//! russh ends by itself only between two exchanges, so that one begun with a server that went
//! silent would stay for ever, and the bastion's session under it. The reverse too: the bastion's
//! session over, every stream it gave ends, even one waiting to write.
//!
//! [`Door`] is a gate that opens again: what a session made of many short connections (S3) goes
//! through.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Hop, ProxyFault, Refusal, Secret};
use hold_engine::remote::HopAccess;
#[cfg(feature = "sftp")]
use russh::ChannelMsg;
use russh::client;
use russh::{Channel, ChannelOpenFailure};
pub use tokio::io::DuplexStream;
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
#[cfg(feature = "sftp")]
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[cfg(feature = "sftp")]
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::program::Running;
pub use crate::ssh::steps;
use crate::ssh::{self, Checker, Endpoint, address, lock};

/// What a relay holds, each way, before its writer waits.
const RELAYED: usize = 64 * 1024;
/// Where a stream is said to come from (RFC 4254, 7.2): neither the PC's address nor its name.
const ORIGIN: (&str, u32) = ("127.0.0.1", 0);

/// An open session on a bastion, kept as long as what goes through it.
pub(crate) struct Gate {
    handle: client::Handle<Checker>,
    /// The bastion's name, for the refusals.
    name: String,
    /// `hôte:port`, for the refusals.
    address: String,
    line: Line,
}

/// The connection to the bastion, cut when dropped, and the program that carries it, if any.
struct Line {
    _running: Option<Running>,
    relay: AbortHandle,
    /// Its sender goes with the relay: closed once the connection has ended.
    over: watch::Receiver<()>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.relay.abort();
    }
}

impl Gate {
    /// Signs in to the bastion of `access` within `limit`.
    ///
    /// # Errors
    ///
    /// [`Refusal::AtBastion`] whatever stops it, what it needs to go on (a secret, a key to
    /// trust) included.
    pub(crate) async fn open<S: FnMut(&str)>(
        access: &HopAccess<'_>,
        limit: Duration,
        step: &mut S,
    ) -> Result<Self, Refusal> {
        let hop = access.hop;
        step(&steps::bastion(&hop.name));
        let at = Endpoint::of(
            &hop.host,
            hop.port,
            &hop.user,
            hop.auth,
            &hop.key,
            access.secret,
        );
        let address = address(&at.host, at.port);
        let signed = tokio::time::timeout(limit, sign_on(&at, access.trust))
            .await
            .unwrap_or(Err(Refusal::Unreachable));
        match signed {
            Ok((handle, line)) => Ok(Self {
                handle,
                name: hop.name.clone(),
                address,
                line,
            }),
            Err(refusal) => Err(Refusal::AtBastion {
                name: hop.name.clone(),
                address,
                refusal: Box::new(refusal),
            }),
        }
    }

    /// Whether its session is over.
    fn ended(&self) -> bool {
        self.handle.is_closed() || self.line.over.has_changed().is_err()
    }

    /// Whose fault `refusal` is, met while the server behind was being opened: the bastion's,
    /// when its session has ended meanwhile and may be what stopped it. What the bastion or the
    /// server has said or asked stays as it is.
    pub(crate) fn blame(&self, refusal: Refusal) -> Refusal {
        let cut = matches!(
            refusal,
            Refusal::Unreachable | Refusal::Refused { .. } | Refusal::BastionCannotReach { .. }
        );
        if !(cut && self.ended()) {
            return refusal;
        }
        Refusal::AtBastion {
            name: self.name.clone(),
            address: self.address.clone(),
            refusal: Box::new(Refusal::Unreachable),
        }
    }

    /// A stream to `host`:`port`, as the bastion reaches it. Without a time limit: the caller
    /// gives its own.
    ///
    /// Either side's end closes both ways: neither SSH nor HTTP has a use for a half-closed
    /// stream.
    ///
    /// # Errors
    ///
    /// [`Refusal::BastionForbids`] or [`Refusal::BastionCannotReach`].
    pub(crate) async fn stream_to(&self, host: &str, port: u16) -> Result<DuplexStream, Refusal> {
        let channel = self.channel_to(host, port).await?;
        let (near, far) = tokio::io::duplex(RELAYED);
        let over = self.line.over.clone();
        tokio::spawn(relay_until(far, channel.into_stream(), over));
        Ok(near)
    }

    /// [`Gate::stream_to`] as a TCP connection of the PC with itself, for a client that takes
    /// nothing else (FTP). Each way ends apart, with every byte before it; a channel cut resets
    /// the connection, so that a cut never reads as the end of a file.
    ///
    /// # Errors
    ///
    /// As [`Gate::stream_to`].
    #[cfg(feature = "sftp")]
    pub(crate) async fn tcp_to(&self, host: &str, port: u16) -> Result<TcpStream, Refusal> {
        let channel = self.channel_to(host, port).await?;
        let local = |e: std::io::Error| Refusal::Refused { why: e.to_string() };
        let (near, far) = pair().await.map_err(local)?;
        tokio::spawn(carry(far, channel, self.line.over.clone()));
        Ok(near)
    }

    async fn channel_to(&self, host: &str, port: u16) -> Result<Channel<client::Msg>, Refusal> {
        let (from, from_port) = ORIGIN;
        let opened = self
            .handle
            .channel_open_direct_tcpip(host, u32::from(port), from, from_port)
            .await;
        let (name, to) = (self.name.clone(), address(host, port));
        opened.map_err(|e| match e {
            russh::Error::ChannelOpenFailure(ChannelOpenFailure::AdministrativelyProhibited) => {
                Refusal::BastionForbids { name, to }
            }
            _ => Refusal::BastionCannotReach { name, to },
        })
    }
}

/// The bastion of a session whose connections come and go: open as long as the session, and
/// opened again, with the secrets it was opened with, by the first connection wanted after it
/// was lost. Nothing ever goes round it.
pub struct Door {
    hop: Hop,
    secret: Option<Secret>,
    /// The time given to the bastion, then to each server behind it.
    limit: Duration,
    /// Held while it opens again: those that wait then share what came of it.
    state: tokio::sync::Mutex<State>,
    /// Why the last stream asked for did not open.
    refused: Mutex<Option<Refusal>>,
    shut: AtomicBool,
}

enum State {
    Open(Arc<Gate>),
    /// Not reached, when and why.
    Lost(Instant, Refusal),
    /// The bastion said no: it is not asked again. The same secret, tried by each request, would
    /// lock the account.
    Shut(Refusal),
}

impl std::fmt::Debug for Door {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Door")
            .field("hop", &self.hop.name)
            .finish_non_exhaustive()
    }
}

impl Door {
    /// Signs in to the bastion of `access`.
    ///
    /// # Errors
    ///
    /// [`Refusal::AtBastion`], what it needs to go on (a secret, a key to trust) included.
    pub async fn open<S: FnMut(&str)>(
        access: &HopAccess<'_>,
        step: &mut S,
    ) -> Result<Self, Refusal> {
        Self::open_within(access, Duration::from_secs(CONNECT_SECONDS), step).await
    }

    async fn open_within<S: FnMut(&str)>(
        access: &HopAccess<'_>,
        limit: Duration,
        step: &mut S,
    ) -> Result<Self, Refusal> {
        let gate = Gate::open(access, limit, step).await?;
        Ok(Self {
            hop: access.hop.clone(),
            secret: access.secret.cloned(),
            limit,
            state: tokio::sync::Mutex::new(State::Open(Arc::new(gate))),
            refused: Mutex::new(None),
            shut: AtomicBool::new(false),
        })
    }

    /// A stream to `host`:`port`, as the bastion reaches it, the bastion's session opened again
    /// if it was lost.
    ///
    /// # Errors
    ///
    /// The bastion's refusal, or that of the way to the server.
    pub async fn stream_to(&self, host: &str, port: u16) -> Result<DuplexStream, Refusal> {
        let reached = self.reach(host, port).await;
        *lock(&self.refused) = reached.as_ref().err().cloned();
        reached
    }

    /// Why the last stream asked for did not open.
    pub fn refused(&self) -> Option<Refusal> {
        lock(&self.refused).clone()
    }

    /// Whether the bastion, asked again, said no: only a new session can go through it.
    pub fn is_shut(&self) -> bool {
        self.shut.load(Ordering::Relaxed)
    }

    async fn reach(&self, host: &str, port: u16) -> Result<DuplexStream, Refusal> {
        let gate = self.gate().await?;
        tokio::time::timeout(self.limit, gate.stream_to(host, port))
            .await
            .unwrap_or(Err(Refusal::Unreachable))
            .map_err(|refusal| gate.blame(refusal))
    }

    async fn gate(&self) -> Result<Arc<Gate>, Refusal> {
        let asked = Instant::now();
        let mut state = self.state.lock().await;
        match &*state {
            State::Open(gate) if !gate.ended() => return Ok(gate.clone()),
            State::Lost(when, refusal) if *when >= asked => return Err(refusal.clone()),
            State::Shut(refusal) => return Err(refusal.clone()),
            State::Open(_) | State::Lost(..) => {}
        }
        let access = HopAccess {
            hop: &self.hop,
            secret: self.secret.as_ref(),
            trust: None,
        };
        match Gate::open(&access, self.limit, &mut |_: &str| {}).await {
            Ok(gate) => {
                let gate = Arc::new(gate);
                *state = State::Open(gate.clone());
                Ok(gate)
            }
            Err(refusal) => {
                self.shut.store(!passing(&refusal), Ordering::Relaxed);
                *state = match passing(&refusal) {
                    true => State::Lost(Instant::now(), refusal.clone()),
                    false => State::Shut(refusal.clone()),
                };
                Err(refusal)
            }
        }
    }
}

/// Whether `refusal` may pass by itself (a network cut, a server that does not answer), unlike a
/// secret or a key refused.
pub fn passing(refusal: &Refusal) -> bool {
    match refusal {
        Refusal::AtBastion { refusal, .. } => passing(refusal),
        Refusal::AtProxy { fault, .. } => {
            matches!(fault, ProxyFault::Silent | ProxyFault::CannotReach)
        }
        Refusal::Unreachable
        | Refusal::NameNotFound
        | Refusal::BastionCannotReach { .. }
        | Refusal::ProxyCommandEnded { .. } => true,
        _ => false,
    }
}

/// The connection to `at` ([`ssh::dial`]) and the SSH session on it. Dropped on the way, nothing
/// of either is left.
async fn sign_on(
    at: &Endpoint,
    trust: Option<&str>,
) -> Result<(client::Handle<Checker>, Line), Refusal> {
    // (the bastion's own steps would read as the server's: its first step stands for them)
    let mut quiet = |_: &str| {};
    let reached = ssh::dial(at, &mut quiet).await?;
    let stream = reached.stream;
    let (near, far) = tokio::io::duplex(RELAYED);
    let (running, over) = watch::channel(());
    let relay = tokio::spawn(async move {
        let _running = running;
        relay(far, stream).await;
    });
    let line = Line {
        _running: reached.running,
        relay: relay.abort_handle(),
        over,
    };
    let handle = ssh::sign_on(at, near, reached.shown, trust, &mut quiet)
        .await
        .map_err(|refusal| reached.blame.of(refusal))?;
    Ok((handle, line))
}

/// Two ends of a TCP connection of the PC with itself. The port is open for that connection only,
/// and another program that would take it first is turned away.
#[cfg(feature = "sftp")]
async fn pair() -> std::io::Result<(TcpStream, TcpStream)> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let near = TcpStream::connect(listener.local_addr()?).await?;
    let me = near.local_addr()?;
    loop {
        let (far, from) = listener.accept().await?;
        if from == me {
            let _ = (near.set_nodelay(true), far.set_nodelay(true));
            return Ok((near, far));
        }
    }
}

/// Carries what `tcp` and `channel` say to each other, each way to its own end, until both came to
/// it. A cut, `over` included, resets `tcp`.
#[cfg(feature = "sftp")]
async fn carry(tcp: TcpStream, channel: Channel<client::Msg>, mut over: watch::Receiver<()>) {
    let (mut heard, says) = channel.split();
    let (mut from_tcp, mut to_tcp) = tokio::io::split(tcp);
    let down = async {
        loop {
            match heard.wait().await {
                Some(ChannelMsg::Data { data }) => to_tcp.write_all(&data).await.map_err(drop)?,
                // (`Close` alone: a server that does not say its end first)
                Some(ChannelMsg::Eof | ChannelMsg::Close) => {
                    return to_tcp.shutdown().await.map_err(drop);
                }
                Some(_) => {}
                None => return Err(()),
            }
        }
    };
    let up = async {
        let mut buffer = vec![0; RELAYED];
        loop {
            match from_tcp.read(&mut buffer).await.map_err(drop)? {
                0 => return says.eof().await.map_err(drop),
                n => (says.data_bytes(buffer[..n].to_vec()).await).map_err(drop)?,
            }
        }
    };
    let whole = tokio::select! {
        ended = async { tokio::try_join!(down, up) } => ended.is_ok(),
        _ = over.changed() => false,
    };
    let _ = says.close().await;
    if !whole {
        let _ = from_tcp.unsplit(to_tcp).set_zero_linger();
    }
}

/// Carries what `a` and `b` say to each other until one of them ends, then drops both: in SSH
/// neither side goes on alone.
async fn relay<A, B>(a: A, b: B)
where
    A: AsyncRead + AsyncWrite,
    B: AsyncRead + AsyncWrite,
{
    let (from_a, mut to_a) = tokio::io::split(a);
    let (from_b, mut to_b) = tokio::io::split(b);
    let mut from_a = BufReader::with_capacity(RELAYED, from_a);
    let mut from_b = BufReader::with_capacity(RELAYED, from_b);
    tokio::select! {
        _ = tokio::io::copy_buf(&mut from_a, &mut to_b) => {}
        _ = tokio::io::copy_buf(&mut from_b, &mut to_a) => {}
    }
}

/// [`relay`], ended with the sender of `over`, even while a write waits.
async fn relay_until<A, B>(a: A, b: B, mut over: watch::Receiver<()>)
where
    A: AsyncRead + AsyncWrite,
    B: AsyncRead + AsyncWrite,
{
    tokio::select! {
        () = relay(a, b) => {}
        _ = over.changed() => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn a_stream_waiting_to_write_ends_with_the_bastions_session() {
        crate::runtime().block_on(async {
            let (mut near, far) = tokio::io::duplex(16);
            // (`_stuck` reads nothing: the relay fills up)
            let (channel, _stuck) = tokio::io::duplex(16);
            let (running, over) = watch::channel(());
            tokio::spawn(relay_until(far, channel, over));
            let writing = tokio::spawn(async move {
                let written = near.write_all(&[0; 4 * RELAYED]).await;
                (written, near.read(&mut [0]).await)
            });
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(!writing.is_finished());
            drop(running);
            let ended = tokio::time::timeout(Duration::from_secs(10), writing).await;
            let (written, read) = ended.expect("still waiting").unwrap();
            assert!(written.is_err());
            assert_eq!(read.unwrap(), 0);
        });
    }
}
