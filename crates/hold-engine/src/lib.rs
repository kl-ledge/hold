//! Hold's background services: listing folders, refreshing drives and loading
//! icons on worker threads, never on the window's thread nor under the state lock.
//!
//! The services reach the disk through traits, so that they are testable on Linux
//! with fake sources; on Windows the real ones come from `hold-win`.

#![warn(missing_docs)]
