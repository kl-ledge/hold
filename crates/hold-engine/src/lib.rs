//! Hold's background services: listing folders and refreshing drives on worker threads,
//! never on the window's thread nor under the state lock.
//!
//! The services reach the disk through traits ([`lister::DirSource`],
//! [`drives::DriveSource`]), so that they are testable on Linux with fake sources; on
//! Windows the real ones come from `hold-win` (`windows` module).

#![warn(missing_docs)]

pub mod drives;
pub mod lister;
#[cfg(windows)]
pub mod windows;
