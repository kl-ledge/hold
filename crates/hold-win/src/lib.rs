//! Everything in Hold that talks to Windows: listing folders, drives, the network probe,
//! opening a file, environment variables, the local time zone, the window's frame and
//! backdrop, the shell's icons and thumbnails.
//!
//! All of Hold's `unsafe` lives here, each block with a `// SAFETY:` comment and a link to
//! the API's documentation on Microsoft Learn. The crate is empty on other platforms, so
//! that the workspace still formats and resolves on Linux.

#![cfg(windows)]
#![warn(missing_docs)]

pub mod drives;
pub mod env;
pub mod listing;
pub mod netprobe;
pub mod open;
pub mod osver;
pub mod shell;
pub mod thumb_disk;
pub mod thumb_limit;
pub mod thumbs;
pub mod time;
pub mod wide;
pub mod window;
