//! The remote sources that speak a network protocol (sources distantes, ADR 0008): SFTP and
//! S3 now, FTP later. Each kind is a [`RemoteSource`](hold_engine::remote::RemoteSource) whose
//! sessions run on one `tokio` runtime of two workers (choice 5), started at the first
//! connection; `hold-engine` calls them blocking, from its own threads, never the window's.
//!
//! Inert while no kind is offered (`OFFERED_KINDS` is empty).

use std::sync::OnceLock;

mod https;
pub mod s3;
pub mod sftp;
pub mod tls;

/// The runtime of the remote sessions, started at the first connection (choice 5).
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("hold-remote")
            .enable_all()
            .build()
            // (without its two threads no remote source can work: nothing else to do)
            .expect("the runtime of the remote sources")
    })
}
