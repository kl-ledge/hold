//! How an FTP session reaches its server: directly, through the PC's HTTP proxy (`CONNECT`), or
//! through an SSH bastion. The control connections and each transfer's go the same way: one never
//! stands for another, and nothing falls back to a direct connection.
//!
//! The transfers go to the connection's host, at the port the server gives, never at the address
//! it gives: that of a private network most often.

use std::sync::Arc;
use std::time::Duration;

use hold_core::remote::session::{self, CONNECT_SECONDS};
use hold_core::remote::{Hop, ProxyFault, Refusal, Secret};
use hold_engine::remote::HopAccess;
use suppaftp::FtpError;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::bastion::{self, Gate, steps};
use crate::proxy::{Proxies, Proxy, ToHost};
use crate::ssh::address;

const LIMIT: Duration = Duration::from_secs(CONNECT_SECONDS);

/// The most of a proxy's answer read.
const HEAD_MAX: usize = 16 * 1024;

/// The way a connection's settings ask for.
#[derive(Debug, Clone)]
pub(super) enum Route {
    Direct,
    /// « Celui du PC »: what `HTTPS_PROXY` and `NO_PROXY` say when the session opens.
    Proxy,
    Bastion(Hop, Option<Secret>),
}

/// The way open: shared by the connections of a session, and closed with the last of them.
#[derive(Clone)]
pub(super) enum Way {
    Direct,
    Proxy(Proxy),
    Bastion(Arc<Gate>),
}

impl Route {
    /// Opens the way to `host`, `name` its connection's; `trust` is the bastion's key the person
    /// trusted.
    pub(super) async fn open<S: FnMut(&str)>(
        &self,
        (host, port, name): (&str, u16, &str),
        trust: Option<&str>,
        step: &mut S,
    ) -> Result<Way, Refusal> {
        match self {
            Self::Direct => Ok(Way::Direct),
            Self::Proxy => match Proxies::from_env().to_host(host, port) {
                // (a host of `NO_PROXY`: the PC's own settings say directly)
                ToHost::Direct => Ok(Way::Direct),
                ToHost::By(proxy) => {
                    step(&steps::behind(name, &format!("le proxy {}", proxy.place())));
                    Ok(Way::Proxy(proxy))
                }
                ToHost::NoProxy => Err(Refusal::AtProxy {
                    proxy: String::new(),
                    to: address(host, port),
                    fault: ProxyFault::Missing,
                }),
            },
            Self::Bastion(hop, secret) => {
                let access = HopAccess {
                    hop,
                    secret: secret.as_ref(),
                    trust,
                };
                let gate = Gate::open(&access, LIMIT, step).await?;
                step(&steps::behind(name, &hop.name));
                Ok(Way::Bastion(Arc::new(gate)))
            }
        }
    }
}

impl Way {
    pub(super) fn is_direct(&self) -> bool {
        matches!(self, Self::Direct)
    }

    /// A connection to `host`:`port` by this way; not for [`Way::Direct`], whose host is resolved
    /// by the caller.
    pub(super) async fn reach(&self, host: &str, port: u16) -> Result<TcpStream, Refusal> {
        let reached = async {
            match self {
                Self::Direct => TcpStream::connect((host, port))
                    .await
                    .map_err(|_| Refusal::Unreachable),
                Self::Proxy(proxy) => tunnel(proxy, &address(host, port)).await,
                Self::Bastion(gate) => gate.tcp_to(host, port).await,
            }
        };
        let reached = tokio::time::timeout(LIMIT, reached).await;
        reached
            .unwrap_or(Err(Refusal::Unreachable))
            .map_err(|refusal| self.blame(refusal))
    }

    /// Whose fault `refusal` is ([`Gate::blame`]).
    pub(super) fn blame(&self, refusal: Refusal) -> Refusal {
        match self {
            Self::Bastion(gate) => gate.blame(refusal),
            _ => refusal,
        }
    }
}

/// A tunnel `proxy` opens to `to` (`host:port`).
async fn tunnel(proxy: &Proxy, to: &str) -> Result<TcpStream, Refusal> {
    let fault = |fault| Refusal::AtProxy {
        proxy: proxy.place(),
        to: to.to_string(),
        fault,
    };
    let silent = |_: std::io::Error| fault(ProxyFault::Silent);
    let mut tcp = TcpStream::connect(proxy.at()).await.map_err(silent)?;
    let _ = tcp.set_nodelay(true);
    let mut ask = format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n").into_bytes();
    if let Some(auth) = &proxy.auth {
        ask.extend_from_slice(b"Proxy-Authorization: ");
        ask.extend_from_slice(auth.as_bytes());
        ask.extend_from_slice(b"\r\n");
    }
    ask.extend_from_slice(b"\r\n");
    tcp.write_all(&ask).await.map_err(silent)?;
    // (byte by byte: an FTP server speaks first, and what follows the head is its own)
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= HEAD_MAX {
            return Err(fault(ProxyFault::Silent));
        }
        head.push(tcp.read_u8().await.map_err(silent)?);
    }
    let status = String::from_utf8_lossy(&head);
    match status.split(' ').nth(1).and_then(|s| s.parse::<u16>().ok()) {
        Some(200..=299) => Ok(tcp),
        Some(407) => Err(fault(ProxyFault::Account)),
        Some(400..=499) => Err(fault(ProxyFault::Forbids)),
        Some(_) => Err(fault(ProxyFault::CannotReach)),
        None => Err(fault(ProxyFault::Silent)),
    }
}

/// A transfer's connection its way did not give.
#[derive(Debug)]
struct Blocked(Refusal);

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no way to the server's transfers")
    }
}

impl std::error::Error for Blocked {}

/// `refusal` as suppaftp carries it.
pub(super) fn carried(refusal: Refusal) -> FtpError {
    FtpError::ConnectionError(std::io::Error::other(Blocked(refusal)))
}

/// What the way said no with to a transfer, in words: the session goes on, unlike after a cut.
pub(super) fn said_no(e: &FtpError) -> Option<String> {
    let FtpError::ConnectionError(e) = e else {
        return None;
    };
    let Blocked(refusal) = e.get_ref()?.downcast_ref()?;
    let port_only = matches!(
        refusal,
        Refusal::BastionCannotReach { .. }
            | Refusal::AtProxy {
                fault: ProxyFault::CannotReach,
                ..
            }
    );
    (port_only || !bastion::passing(refusal)).then(|| session::way_refused(refusal))
}
