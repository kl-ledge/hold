//! Hold's model and state: entries, sorting, history, French formats and paths.
//!
//! This crate depends on neither Windows nor Tauri, so everything in it is
//! testable on any platform.

#![warn(missing_docs)]

pub mod drive;
pub mod entry;
pub mod format;
pub mod history;
pub mod listing;
pub mod path;
pub mod sort;
