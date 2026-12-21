//! Hold's background services: listing folders, walking them for their size and refreshing
//! drives on worker threads, never on the window's thread nor under the state lock; and the
//! hub that owns the state, hands its effects to them and publishes its snapshots.
//!
//! The services reach the disk through traits ([`lister::DirSource`],
//! [`sizes::SizeSource`], [`drives::DriveSource`]), so that they are testable on Linux with fake sources; on
//! Windows the real ones come from `hold-win` (`windows` module).

#![warn(missing_docs)]

pub mod drives;
pub mod hub;
pub mod icons;
pub mod lister;
pub mod sizes;
pub mod watcher;
#[cfg(windows)]
pub mod windows;
