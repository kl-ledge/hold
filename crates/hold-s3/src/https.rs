//! The HTTPS client of the remote sources that speak HTTP (S3): Hold's own connector for the
//! AWS SDK (its public `HttpConnector`), on `hyper` with `rustls` and `ring` (choice 6), never
//! `aws-lc-rs`, which wants CMake and NASM. Its certificates are checked as [`hold_remote::tls`]
//! does: Windows' store, the reason of a refusal, the one certificate trusted.

use std::sync::Arc;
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
use hyper_util::rt::TokioExecutor;

use hold_remote::tls::{self, Check};

/// The HTTPS client of an S3 session that trusts `trusted` (its connection's `trustedCert`),
/// and what the check of its certificates finds.
///
/// # Errors
///
/// The platform's store could not be read.
pub fn client(trusted: Option<&str>) -> Result<(SharedHttpClient, Check), String> {
    let (config, check) = tls::config(trusted)?;
    let config = Arc::new(config);
    Ok((SharedHttpClient::new(Https { config }), check))
}

/// Gives the SDK a connector with the connect timeout it asks for.
#[derive(Debug, Clone)]
struct Https {
    config: Arc<rustls::ClientConfig>,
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
            .wrap_connector(tcp);
        let client = Client::builder(TokioExecutor::new())
            .pool_idle_timeout(Duration::from_secs(90))
            .build(https);
        SharedHttpConnector::new(Connector { client })
    }
}

/// Sends the SDK's requests.
#[derive(Debug, Clone)]
struct Connector {
    client: Client<hyper_rustls::HttpsConnector<Tcp>, SdkBody>,
}

impl HttpConnector for Connector {
    fn call(&self, request: HttpRequest) -> HttpConnectorFuture {
        let client = self.client.clone();
        HttpConnectorFuture::new(async move {
            let request = request
                .try_into_http1x()
                .map_err(|e| ConnectorError::other(e.into(), None))?;
            let response = client.request(request).await.map_err(|e| {
                if e.is_connect() {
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
