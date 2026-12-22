//! Everything in Hold that talks to Windows: listing folders, walking them for their size,
//! drives, the network probe, opening a file, launching a program, environment variables, the local time zone,
//! the window's frame, the shell's icons and thumbnails.
//!
//! All of Hold's `unsafe` lives here, each block with a `// SAFETY:` comment and a link to
//! the API's documentation on Microsoft Learn. The crate is empty on other platforms, so
//! that the workspace still formats and resolves on Linux.

#![cfg(windows)]
#![warn(missing_docs)]

pub mod dirsize;
pub mod drives;
pub mod env;
pub mod launch;
pub mod listing;
pub mod netprobe;
pub mod open;
pub mod shell;
pub mod thumb_disk;
pub mod thumb_limit;
pub mod thumbs;
pub mod time;
pub mod wide;
pub mod window;
