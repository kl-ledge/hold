//! Hold's model and state: entries, sorting, history, French formats and paths; the state
//! with its intents, the snapshot and rows the views render, the keys, the settings, and
//! where Hold's own update stands.
//!
//! This crate depends on neither Windows nor Tauri, so everything in it is
//! testable on any platform.

#![warn(missing_docs)]

pub mod agents;
pub mod archive;
pub mod command;
pub mod compare;
pub mod compare_files;
pub mod ctxmenu;
pub mod disk_tree;
pub mod dnd;
pub mod drive;
pub mod duplicates;
pub mod entry;
pub mod favorites;
pub mod format;
pub mod git;
pub mod groups;
pub mod history;
pub mod icons;
pub mod jump;
pub mod kept_olds;
pub mod keymap;
pub mod links;
pub mod listing;
pub mod look;
pub mod mask;
pub mod messages;
pub mod multi_rename;
pub mod open_request;
pub mod ops;
pub mod paste;
pub mod path;
pub mod plain;
pub mod preview;
pub mod programs;
pub mod recents;
pub mod remote;
pub mod rows;
pub mod search;
pub mod settings;
pub mod shortcuts;
pub mod sizes_cache;
pub mod snapshot;
pub mod sort;
pub mod state;
pub mod tags;
pub mod terminal;
pub mod treemap;
pub mod update;
pub mod whats_new;
