//! The HTTPS client of the remote sources that speak HTTP (S3): Hold's own connector for the
//! AWS SDK (its public `HttpConnector`), on `hyper` with `rustls` and `ring` (choice 6), never
//! `aws-lc-rs`, which wants CMake and NASM. Its certificates are checked as [`hold_remote::tls`]
//! does: Windows' store, the reason of a refusal, the one certificate trusted. It goes through the
//! proxy of the environment ([`hold_remote::proxy`]) where there is one; or, for a service behind
//! an SSH bastion, through the bastion alone ([`client_by`]).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use aws_smithy_runtime_api::client::http::{
    HttpClient, HttpConnector, HttpConnectorFuture, HttpConnectorSettings, SharedHttpClient,
    SharedHttpConnector,
};
use aws_smithy_runtime_api::client::orchestrator::{HttpRequest, HttpResponse};
use aws_smithy_runtime_api::client::result::ConnectorError;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use aws_smithy_types::body::SdkBody;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector as Tcp;
use hyper_util::client::legacy::connect::proxy::Tunnel;
use hyper_util::client::legacy::connect::{Connected, Connection as Connects};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tower_service::Service;

use hold_core::remote::Refusal;
use hold_remote::bastion::{self, Door, DuplexStream};
use hold_remote::proxy::Proxies;
use hold_remote::tls::{self, Check};

/// The HTTPS client of an S3 session that trusts `trusted` (its connection's `trustedCert`),
/// and what the check of its certificates finds.
///
/// # Errors
///
/// The platform's store could not be read.
pub fn client(trusted: Option<&str>) -> Result<(SharedHttpClient, Check), String> {
    made(trusted, Way::Net(Proxies::from_env()))
}

/// [`client`], every connection of which goes through the bastion of `door`: never directly nor
/// through a proxy. The names of the service are the bastion's to resolve.
///
/// # Errors
///
/// As [`client`].
pub fn client_by(
    door: Arc<Door>,
    trusted: Option<&str>,
) -> Result<(SharedHttpClient, Check), String> {
    made(trusted, Way::Bastion(door))
}

fn made(trusted: Option<&str>, way: Way) -> Result<(SharedHttpClient, Check), String> {
    let (config, check) = tls::config(trusted)?;
    let config = Arc::new(config);
    Ok((SharedHttpClient::new(Https { config, way }), check))
}

/// How a client reaches its services.
#[derive(Debug, Clone)]
enum Way {
    /// From the PC, by its proxy where there is one.
    Net(Proxies),
    Bastion(Arc<Door>),
}

/// A connection the bastion did not give.
#[derive(Debug)]
pub struct Blocked(pub Refusal);

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no way through the bastion")
    }
}

impl std::error::Error for Blocked {}

/// The [`Blocked`] an error comes from.
pub fn blocked<'a>(e: &'a (dyn std::error::Error + 'static)) -> Option<&'a Refusal> {
    let mut at = Some(e);
    while let Some(e) = at {
        if let Some(Blocked(refusal)) = e.downcast_ref() {
            return Some(refusal);
        }
        at = e.source();
    }
    None
}

/// Gives the SDK a connector with the connect timeout it asks for.
#[derive(Debug, Clone)]
struct Https {
    config: Arc<rustls::ClientConfig>,
    way: Way,
}

impl HttpClient for Https {
    fn http_connector(
        &self,
        settings: &HttpConnectorSettings,
        _components: &RuntimeComponents,
    ) -> SharedHttpConnector {
        let mut tcp = Tcp::new();
        tcp.enforce_http(false);
        tcp.set_connect_timeout(settings.connect_timeout());
        tcp.set_nodelay(true);
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config((*self.config).clone())
            .https_or_http()
            .enable_http1()
            .wrap_connector(Route {
                tcp,
                way: self.way.clone(),
            });
        let client = Client::builder(TokioExecutor::new())
            .pool_idle_timeout(Duration::from_secs(90))
            .build(https);
        SharedHttpConnector::new(Connector { client })
    }
}

/// The way to a service, under TLS: direct, a tunnel its proxy opens, or a channel of its bastion.
/// The certificate checked is the service's in all three.
#[derive(Debug, Clone)]
struct Route {
    tcp: Tcp,
    way: Way,
}

/// A connection to a service, before TLS.
#[derive(Debug)]
enum Line {
    Net(TcpStream),
    Bastion(DuplexStream),
}

impl Connects for Line {
    fn connected(&self) -> Connected {
        Connected::new()
    }
}

impl AsyncRead for Line {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Net(s) => Pin::new(s).poll_read(cx, buf),
            Self::Bastion(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Line {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Self::Net(s) => Pin::new(s).poll_write(cx, buf),
            Self::Bastion(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Net(s) => Pin::new(s).poll_flush(cx),
            Self::Bastion(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Self::Net(s) => Pin::new(s).poll_shutdown(cx),
            Self::Bastion(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

/// The host of `to` as a name to resolve, an IPv6 address without its brackets, and its port.
fn place(to: &http::Uri) -> Option<(String, u16)> {
    let host = to.host()?.trim_matches(['[', ']']).to_string();
    let plain = to.scheme() == Some(&http::uri::Scheme::HTTP);
    Some((host, to.port_u16().unwrap_or(if plain { 80 } else { 443 })))
}

impl Service<http::Uri> for Route {
    type Response = TokioIo<Line>;
    type Error = Box<dyn std::error::Error + Send + Sync>;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        match self.way {
            Way::Net(_) => self.tcp.poll_ready(cx).map_err(Into::into),
            Way::Bastion(_) => Poll::Ready(Ok(())),
        }
    }

    fn call(&mut self, to: http::Uri) -> Self::Future {
        let line = |tcp: TokioIo<TcpStream>| TokioIo::new(Line::Net(tcp.into_inner()));
        let proxies = match &self.way {
            Way::Net(proxies) => proxies,
            Way::Bastion(door) => {
                let door = door.clone();
                return Box::pin(async move {
                    let (host, port) = place(&to).ok_or("an address without a host")?;
                    let stream = door.stream_to(&host, port).await.map_err(Blocked)?;
                    Ok(TokioIo::new(Line::Bastion(stream)))
                });
            }
        };
        let Some(proxy) = proxies.of(&to) else {
            let direct = self.tcp.call(to);
            return Box::pin(async move { Ok(line(direct.await?)) });
        };
        let mut tunnel = Tunnel::new(proxy.uri, self.tcp.clone());
        if let Some(auth) = proxy.auth {
            tunnel = tunnel.with_auth(auth);
        }
        let tunnel = tunnel.call(to);
        Box::pin(async move { Ok(line(tunnel.await?)) })
    }
}

/// Sends the SDK's requests.
#[derive(Debug, Clone)]
struct Connector {
    client: Client<hyper_rustls::HttpsConnector<Route>, SdkBody>,
}

impl HttpConnector for Connector {
    fn call(&self, request: HttpRequest) -> HttpConnectorFuture {
        let client = self.client.clone();
        HttpConnectorFuture::new(async move {
            let request = request
                .try_into_http1x()
                .map_err(|e| ConnectorError::other(e.into(), None))?;
            let response = client.request(request).await.map_err(|e| {
                // (a bastion that said no says it again: not worth the SDK's other attempts)
                let no = blocked(&e).is_some_and(|refusal| !bastion::passing(refusal));
                if e.is_connect() && !no {
                    ConnectorError::io(e.into())
                } else {
                    ConnectorError::other(e.into(), None)
                }
            })?;
            HttpResponse::try_from(response.map(SdkBody::from_body_1_x))
                .map_err(|e| ConnectorError::other(e.into(), None))
        })
    }
}
