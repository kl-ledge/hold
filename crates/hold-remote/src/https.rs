//! The HTTPS client of the remote sources that speak HTTP (S3): `rustls` on `ring` (choice 6),
//! never `aws-lc-rs`, which wants CMake and NASM.
//!
//! For now the certificates are checked against the usual roots; the check by Windows' own
//! store, with the reason of a refusal and a certificate trusted by its fingerprint, comes with
//! its own commit of PR 10 (shared with FTP).

use aws_smithy_http_client::tls::{Provider, rustls_provider::CryptoMode};
use aws_smithy_runtime_api::client::http::SharedHttpClient;

/// The HTTPS client of an S3 session.
pub fn client() -> SharedHttpClient {
    aws_smithy_http_client::Builder::new()
        .tls_provider(Provider::Rustls(CryptoMode::Ring))
        .build_https()
}
