//! The keys' export file (`hold-raccourcis.json`, lot 6): the scheme and the user's changes,
//! `keymap` in the very shape of the settings' key, readable and writable by hand. The file
//! is read and written off the window's thread; here are only its text and what it holds.
//!
//! ```json
//! { "format": "hold-keymap", "version": 1, "exportedBy": "0.6.0", "scheme": "hold",
//!   "keymap": [ { "action": "favorites", "keys": ["Ctrl+Shift+D"] } ] }
//! ```

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::edit::{changed_lines, keys_by_action};
use super::scheme::{KeyScheme, default_keymap};
use super::{Action, Skip, read_entries, shown};

/// The file's `format`.
pub const EXPORT_FORMAT: &str = "hold-keymap";
/// The file's `version` this Hold writes and reads whole.
pub const EXPORT_VERSION: u64 = 1;

/// The export file's text: `scheme` and `overrides` as written, by Hold `version`.
pub fn export_text(scheme: KeyScheme, overrides: &Value, version: &str) -> String {
    let _ = (scheme, overrides, version);
    String::new()
}

/// A change the file holds, for the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportChange {
    /// The line's action.
    pub action: Action,
    /// Its label.
    pub label: String,
    /// The line's keys in the file, as Hold writes them.
    pub keys: Vec<String>,
    /// Not one of the user's changes now.
    pub new: bool,
}

/// A key a change of the file takes from another action of its scheme (in amber).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportTaken {
    /// The key, as Hold writes it.
    pub keys: String,
    /// The action that gets it.
    pub action: Action,
    /// Its label.
    pub label: String,
    /// The action that had it.
    pub from: Action,
    /// Its label.
    pub from_label: String,
}

/// What the file holds that this Hold leaves out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportIgnored {
    /// The entry as written (JSON).
    pub entry: String,
    /// Why.
    pub reason: Skip,
    /// The key left out, for a key.
    pub keys: Option<String>,
}

/// What a file chosen in « Importer… » holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportPreview {
    /// Not a keys file of Hold's: « Ce fichier n'est pas un fichier de raccourcis de Hold. »
    NotKeymap,
    /// Total Commander's `wincmd.ini`: not read here, « Importer depuis Total Commander ».
    TotalCommander,
    /// A keys file.
    Ready {
        /// Its scheme.
        scheme: KeyScheme,
        /// Its `keymap`, as written: what « Importer » puts in the settings.
        keymap: Value,
        /// Written by a newer Hold (`version` above 1).
        newer: bool,
        /// Its changes, by line.
        changes: Vec<ImportChange>,
        /// The keys they take from other actions.
        taken: Vec<ImportTaken>,
        /// What is left out.
        ignored: Vec<ImportIgnored>,
    },
}

/// Whether `text` looks like Total Commander's settings: its sections.
fn looks_like_wincmd(name: &str, text: &str) -> bool {
    if name.eq_ignore_ascii_case("wincmd.ini") {
        return true;
    }
    const SECTIONS: [&str; 5] = [
        "[configuration]",
        "[shortcuts]",
        "[dirmenu]",
        "[lefttabs]",
        "[righttabs]",
    ];
    text.lines()
        .map(|l| l.trim().replace('\0', "").to_ascii_lowercase())
        .any(|l| SECTIONS.contains(&l.as_str()))
}

/// What `bytes`, the file `name` chosen in « Importer… », holds, against the keys now
/// (`scheme`, `overrides`): its changes and those that are new, the keys they take, what is
/// left out.
pub fn preview_import(
    name: &str,
    bytes: &[u8],
    scheme: KeyScheme,
    overrides: &Value,
) -> ImportPreview {
    let _ = (name, bytes, scheme, overrides, looks_like_wincmd);
    ImportPreview::NotKeymap
}
