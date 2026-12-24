// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/src/settings/mod.rs at fde6d58, adapted for Hold.

//! The typed, versioned settings file (`%APPDATA%\Hold\settings.json`).
//!
//! `schema` defines the data and its defaults, `migrate` upgrades old documents,
//! `document` lays them over the document read, and `store` reads and writes the file on
//! disk. Nothing here decides what to do with a
//! recovered or newer file: the caller does.

mod document;
mod migrate;
mod prefs;
mod schema;
mod store;

pub use document::merged;
pub use migrate::migrate;
pub use prefs::{
    Accent, CommandLine, Display, NewTabAt, NewTabPath, NewTabSort, NewTabSortBy, Panes, Prefs,
    Shell, Startup, StartupPanes, StartupTabs, Terminal, TerminalHost, TextSize, ThemeChoice,
};
pub use schema::{
    ADVANCED_NAMES, COMMAND_HISTORY, KeptSearch, Letters, PaneSession, SEARCH_HISTORY,
    SETTINGS_VERSION, Session, Settings, SettingsError, TabSession, WindowPlace, lenient_notes,
};
pub use store::{LoadOutcome, Read, Unreadable, load, read, save, save_merged, write_atomic};
