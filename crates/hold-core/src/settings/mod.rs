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
pub use migrate::{migrate, upgraded};
pub use prefs::{
    Accent, Archives, COLUMN_WIDTHS, ColorAttribute, ColorRule, ColorRules, Column, ColumnId,
    CommandLine, Copies, DEFAULT_EXCLUDED, Delete, DeleteTo, Display, EnterOpens, NewTabAt,
    NewTabPath, NewTabSort, NewTabSortBy, PackLevel, Panes, Prefs, RememberPasswords, SPEED_LIMITS,
    Shell, Startup, StartupPanes, StartupTabs, Terminal, TerminalHost, ThemeChoice, UiScale,
    Viewer, ViewerEncoding, color_rules_kept, columns_kept, default_columns,
};
pub use schema::{
    ADVANCED_NAMES, COMMAND_HISTORY, KeptSearch, Letters, PaneSession, SEARCH_HISTORY,
    SETTINGS_VERSION, Session, Settings, SettingsError, TabSession, WindowPlace, lenient_notes,
};
pub use store::{
    LoadOutcome, Read, Unreadable, keep_copy, load, read, save, save_merged, write_atomic,
};
