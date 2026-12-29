//! The remote sources that speak a network protocol (sources distantes, ADR 0008): SFTP and
//! FTP, and the companion programs that carry a kind outside hold.exe: S3 runs in hold-s3.exe
//! (the owner's choice, 2026-12-27), which [`companion::Companion`] starts and speaks to. Each
//! kind is a [`RemoteSource`](hold_engine::remote::RemoteSource) whose sessions run on one
//! `tokio` runtime of two workers (choice 5), started at the first connection; `hold-engine`
//! calls them blocking, from its own threads, never the window's.
//!
//! Inert while its kinds are not offered (`OFFERED_KINDS`): [`sources`] gives them to the
//! application, which opens only those offered.

#[cfg(feature = "sftp")]
use std::sync::Arc;
use std::sync::OnceLock;

#[cfg(feature = "sftp")]
use hold_core::remote::RemoteKind;
#[cfg(feature = "sftp")]
use hold_engine::remote::KindSources;

#[cfg(feature = "ssh")]
pub mod bastion;
pub mod companion;
// (FTP shares SFTP's helpers; hold-s3.exe takes neither, but the bastions)
#[cfg(feature = "sftp")]
pub mod ftp;
#[cfg(feature = "ssh")]
mod program;
pub mod proxy;
pub mod region;
#[cfg(feature = "sftp")]
pub mod sftp;
#[cfg(feature = "ssh")]
mod ssh;
pub mod tls;

/// The sources of the kinds this crate speaks, for the application's hub: each kind's PR adds
/// its line. A kind given a source is still not shown while it is not offered.
#[cfg(feature = "sftp")]
pub fn sources() -> KindSources {
    KindSources::default()
        .with(RemoteKind::Sftp, Arc::new(sftp::Sftp))
        .with(RemoteKind::Ftp, Arc::new(ftp::Ftp))
}

/// The runtime of the remote sessions, started at the first connection (choice 5); hold-s3.exe
/// runs its S3 sessions on its own.
pub fn runtime() -> &'static tokio::runtime::Runtime {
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

#[cfg(test)]
mod tests {
    use hold_core::remote::RemoteKind;

    #[test]
    fn sftp_and_ftp_have_their_source() {
        assert_eq!(
            super::sources().kinds(),
            [RemoteKind::Sftp, RemoteKind::Ftp]
        );
    }

    /// A kind offered that speaks a network protocol has its source here: offered without one,
    /// its connections would open on a refusal (SMB is Windows', through its paths; S3 is
    /// hold-s3.exe's, which the application adds where it finds the program).
    #[test]
    fn every_offered_kind_but_smb_and_s3_has_its_source() {
        let kinds = super::sources().kinds();
        for kind in hold_core::remote::OFFERED_KINDS {
            if !matches!(kind, RemoteKind::Smb | RemoteKind::S3) {
                assert!(kinds.contains(kind), "{kind:?} offered without a source");
            }
        }
    }
}
