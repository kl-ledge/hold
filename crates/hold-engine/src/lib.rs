//! Hold's background services: listing folders, walking them for their size, refreshing
//! drives, watching folders, carrying out file operations, reading previews, the clipboard,
//! the right-click menu and comparing two folders on worker threads, never on the window's
//! thread nor under the state lock; and the hub that owns the state, hands its effects to them
//! and publishes its snapshots; and, beside the window, the answers to the agents ([`agents`]).
//!
//! The services reach the disk through traits ([`lister::DirSource`],
//! [`sizes::SizeSource`], [`drives::DriveSource`], [`watcher::WatchSource`],
//! [`ops::OpSource`], [`preview::PreviewSource`], [`clip::ClipSource`], [`menu::MenuSource`],
//! [`search::SearchService`], [`search::FactSource`], [`finder::FindSource`]),
//! so that they are testable on Linux with fake sources; on Windows the real ones come from
//! `hold-win` (`windows` module).

#![warn(missing_docs)]

pub mod agents;
pub mod archives;
pub mod clip;
pub mod compare;
pub mod compare_files;
mod compare_server;
pub mod disk_usage;
pub mod drives;
pub mod duplicates;
pub mod edition;
pub mod edits;
pub mod finder;
pub mod git;
pub mod hub;
pub mod icons;
pub mod index;
pub mod indexer;
pub mod lister;
pub mod look;
pub mod menu;
pub mod multi_rename;
pub mod ops;
pub mod passwords;
pub mod preview;
pub mod remote;
pub mod remote_copy;
pub mod remote_edit;
pub mod remote_journal;
pub mod remote_ops;
pub mod remote_preview;
pub mod results;
pub mod search;
pub mod settings_file;
pub mod sizes;
pub mod temp;
pub mod watcher;
#[cfg(windows)]
pub mod windows;
