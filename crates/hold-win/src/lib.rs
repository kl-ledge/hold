//! Everything in Hold that talks to Windows: listing folders, drives, the network
//! probe, opening a file, the window's frame and backdrop.
//!
//! All of Hold's `unsafe` lives here, each block with a `// SAFETY:` comment and a
//! link to the API's documentation on Microsoft Learn. The crate is empty on other
//! platforms, so that the workspace still formats and resolves on Linux.

#![cfg(windows)]
#![warn(missing_docs)]

pub mod osver;
pub mod wide;
pub mod window;
