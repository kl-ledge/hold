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
use super::scheme::{KeyScheme, all_defaults};
use super::{Action, Skip, read_entries, shown};

/// The file's `format`.
pub const EXPORT_FORMAT: &str = "hold-keymap";
/// The file's `version` this Hold writes and reads whole.
pub const EXPORT_VERSION: u64 = 1;

/// The export file's text: `scheme` and `overrides` as written, by Hold `version`.
pub fn export_text(scheme: KeyScheme, overrides: &Value, version: &str) -> String {
    let keymap = match overrides {
        Value::Null => Value::Array(Vec::new()),
        v => v.clone(),
    };
    let doc = serde_json::json!({
        "format": EXPORT_FORMAT,
        "version": EXPORT_VERSION,
        "exportedBy": version,
        "scheme": scheme,
        "keymap": keymap,
    });
    let mut text = serde_json::to_string_pretty(&doc).unwrap_or_default();
    text.push('\n');
    text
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
    /// Total Commander's `wincmd.ini`: recognised so it is not read as a keys file; Hold does
    /// not read it.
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
    let text = match bytes {
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(
            &rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect::<Vec<u16>>(),
        ),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    };
    let text = text.trim_start_matches('\u{feff}');
    let doc: Option<Value> = serde_json::from_str(text).ok();
    let Some(doc) = doc.filter(|d| d.get("format").and_then(Value::as_str) == Some(EXPORT_FORMAT))
    else {
        // (UTF-16 reads with a zero between letters: dropped to look for the sections)
        return if looks_like_wincmd(name, &text.replace('\0', "")) {
            ImportPreview::TotalCommander
        } else {
            ImportPreview::NotKeymap
        };
    };
    // (a file written by hand without `version` is version 1; one that does not read is
    // taken for newer)
    let newer = doc
        .get("version")
        .is_some_and(|v| v.as_u64().is_none_or(|v| v > EXPORT_VERSION));
    let mut ignored = Vec::new();
    let file_scheme = match doc.get("scheme") {
        None => KeyScheme::Hold,
        Some(v) => serde_json::from_value::<KeyScheme>(v.clone()).unwrap_or_else(|_| {
            ignored.push(ImportIgnored {
                entry: format!("\"scheme\": {v}"),
                reason: Skip::UnknownScheme,
                keys: None,
            });
            KeyScheme::Hold
        }),
    };
    let keymap = doc
        .get("keymap")
        .cloned()
        .unwrap_or(Value::Array(Vec::new()));
    ignored.extend(read_entries(&keymap).1.into_iter().map(|s| ImportIgnored {
        entry: s.entry,
        reason: s.reason,
        keys: s.keys,
    }));
    let file_keys = keys_by_action(file_scheme, &keymap);
    let now_keys = keys_by_action(scheme, overrides);
    // (the keys of the actions not yet in Hold are reserved: one taken is said too)
    let defaults = all_defaults(file_scheme);
    let line_keys = |table: &[(Action, Vec<String>)], line: &super::CatalogLine| -> Vec<String> {
        table
            .iter()
            .filter(|(a, _)| line.has(*a))
            .flat_map(|(_, k)| k.clone())
            .collect()
    };
    let mut changes = Vec::new();
    let mut taken = Vec::new();
    for line in changed_lines(file_scheme, &keymap) {
        let keys = line_keys(&file_keys, line);
        changes.push(ImportChange {
            action: line.action,
            label: line.label.to_string(),
            keys: keys.iter().map(|k| shown(k)).collect(),
            new: keys != line_keys(&now_keys, line),
        });
        for (a, ks) in file_keys.iter().filter(|(a, _)| line.has(*a)) {
            for k in ks {
                for b in defaults.iter().filter(|b| {
                    b.keys == *k && b.action != *a && !line.has(b.action) && a.works_in(b.context)
                }) {
                    if !taken
                        .iter()
                        .any(|t: &ImportTaken| t.keys == shown(k) && t.from == b.action)
                    {
                        taken.push(ImportTaken {
                            keys: shown(k),
                            action: *a,
                            label: line.label.to_string(),
                            from: b.action,
                            from_label: b.action.label().to_string(),
                        });
                    }
                }
            }
        }
    }
    ImportPreview::Ready {
        scheme: file_scheme,
        keymap,
        newer,
        changes,
        taken,
        ignored,
    }
}
