// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/src/settings/schema.rs at fde6d58, adapted for Hold.

//! Settings types, defaults and clamping. Disk access lives in `store`; this module is
//! pure data.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::path;
use crate::sort::SortSpec;
use crate::state::View;

/// The settings file's schema version. Bump it, and add a step to `migrate`, whenever a
/// field changes meaning or goes; a field added with a default needs no bump. Version 2
/// (lot 2) adds the second pane shown (`session.split`).
pub const SETTINGS_VERSION: u32 = 3;

/// Errors raised while reading, writing or migrating settings.
#[derive(Debug)]
pub enum SettingsError {
    /// The file could not be read, written or renamed.
    Io(std::io::Error),
    /// The content is not valid settings JSON.
    Json(serde_json::Error),
    /// No migration exists for this schema version.
    UnsupportedVersion(u32),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::Io(e) => write!(f, "settings file I/O failed: {e}"),
            SettingsError::Json(e) => write!(f, "settings JSON is invalid: {e}"),
            SettingsError::UnsupportedVersion(v) => {
                write!(f, "no migration from settings version {v}")
            }
        }
    }
}

impl std::error::Error for SettingsError {}

impl From<std::io::Error> for SettingsError {
    fn from(e: std::io::Error) -> Self {
        SettingsError::Io(e)
    }
}

impl From<serde_json::Error> for SettingsError {
    fn from(e: serde_json::Error) -> Self {
        SettingsError::Json(e)
    }
}

/// One tab as the session keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabSession {
    /// The tab's folder.
    pub path: String,
    /// Its sort.
    #[serde(default)]
    pub sort: SortSpec,
    /// Details or Icons.
    #[serde(default)]
    pub view: View,
    /// Locked (« Verrouiller l'onglet »).
    #[serde(default)]
    pub locked: bool,
    /// « Regrouper par » (lot 8); not written while « Rien ».
    #[serde(default, skip_serializing_if = "crate::groups::GroupBy::is_none")]
    pub group_by: crate::groups::GroupBy,
}

/// One pane's tabs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PaneSession {
    /// Its tabs, left to right.
    pub tabs: Vec<TabSession>,
    /// The active tab's index.
    pub active: usize,
}

/// The tabs open when Hold closed, reopened at the next launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    /// The panes, left to right; empty on the first launch. The second one is kept while
    /// hidden.
    pub panes: Vec<PaneSession>,
    /// The active pane's index.
    pub active_pane: usize,
    /// Two panes shown (Ctrl F11); one at the first launch.
    pub split: bool,
}

/// Where the window was and how big, in physical pixels of the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowPlace {
    /// Left edge of the window.
    pub x: i32,
    /// Top edge of the window.
    pub y: i32,
    /// Width of the window's inside.
    pub width: u32,
    /// Height of the window's inside.
    pub height: u32,
    /// Whether it was maximized (the rectangle is then the one it comes back to).
    #[serde(default)]
    pub maximized: bool,
}

/// Where letters typed in a pane go (`letters` in `settings.json`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Letters {
    /// To the quick filter (Ctrl S).
    #[default]
    QuickFilter,
    /// Into the command line, which takes the keyboard (Total Commander's way).
    CommandLine,
    /// To the quick jump by name.
    QuickJump,
}

/// How many commands the command line's history keeps (« les 50 dernières »).
pub const COMMAND_HISTORY: usize = 50;
/// How many actions of the command palette `paletteRecent` keeps.
pub const PALETTE_RECENT: usize = 5;

/// Everything Hold keeps between launches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Schema version the document was written at.
    pub version: u32,
    /// Hidden files shown (Ctrl H), in every tab.
    pub show_hidden: bool,
    /// The tabs to reopen.
    pub session: Session,
    /// Where the window was; `None` until it has been closed once.
    pub window: Option<WindowPlace>,
    /// The keys changed from the defaults, `{"action": "tabNew", "keys": ["Ctrl+N"]}` each
    /// (`docs/shortcuts.md`). Kept as written, so that an entry this Hold does not understand
    /// is neither an error nor lost when the file is saved again: `keymap::effective` reads it.
    /// `null` (absent) when no key is changed.
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub keymap: serde_json::Value,
    /// Where letters typed in a pane go: the quick filter (the default), the command
    /// line or the quick jump.
    /// A value this Hold does not know reads as the default ([`lenient_notes`] says so).
    #[serde(deserialize_with = "letters_or_default")]
    pub letters: Letters,
    /// The function key bar is shown (the default). Not a boolean: the default.
    #[serde(deserialize_with = "shown_or_default")]
    pub function_bar: bool,
    /// The toolbar of the shortcuts is shown (the default). Not a boolean: the default.
    #[serde(deserialize_with = "shown_or_default")]
    pub shortcut_bar: bool,
    /// Its buttons say their names. Not a boolean: icons only, the default.
    #[serde(deserialize_with = "or_default")]
    pub shortcut_names: bool,
    /// The toolbar's shortcuts, left to right (`docs/shortcuts.md`): kept as written, as
    /// `favorites` is; `shortcuts::read` takes what it can use.
    pub shortcuts: serde_json::Value,
    /// Agents may connect to this Hold (the default, when absent): off, its pipe is closed.
    /// Written, anything but `true` turns them off.
    #[serde(deserialize_with = "agents_or_default")]
    pub agents: bool,
    /// The program F4 opens files in: its path (`editor`). Absent by default: Notepad. Not a
    /// string, or a blank one: Notepad.
    #[serde(
        deserialize_with = "editor_or_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub editor: Option<String>,
    /// The commands run, the most recent first, [`COMMAND_HISTORY`] at most, never the same
    /// twice in a row. What is not a string is left out; not a list, none.
    #[serde(deserialize_with = "commands_or_none")]
    pub command_history: Vec<String>,
    /// The last actions run from the command palette (Ctrl K), the most recent first,
    /// [`PALETTE_RECENT`] at most (`multiRename`). What is not a string is left out; not a list,
    /// none.
    #[serde(deserialize_with = "commands_or_none")]
    pub palette_recent: Vec<String>,
    /// The favourites menu (Ctrl D): `{"name", "path"?, "items"?}` each, first level first
    /// (`docs/shortcuts.md`); none at the first launch. Kept as written, as `keymap` is:
    /// `favorites::read` takes what it can use, and an entry it cannot is neither an error nor
    /// lost.
    pub favorites: serde_json::Value,
    /// The searches of « Rechercher partout » that opened a result, the most recent first,
    /// [`SEARCH_HISTORY`] at most (lot 5). Not a list of searches: none.
    #[serde(deserialize_with = "or_default")]
    pub search_history: Vec<KeptSearch>,
    /// The drives added to the index by hand (« Indexer E: »), by letter, over the default
    /// ones (lot 5). Not a list of letters: none.
    #[serde(deserialize_with = "or_default")]
    pub index_drives: Vec<char>,
    /// The names Alt F7 searched for (« Rechercher »), the most recent first, never twice
    /// whatever their case, [`ADVANCED_NAMES`] at most (lot 5). Not a list of strings: none.
    #[serde(deserialize_with = "or_default")]
    pub advanced_names: Vec<String>,
    /// Where the Settings window was; `None` until it has been closed once (lot 6). Not a
    /// place: none.
    #[serde(deserialize_with = "or_default")]
    pub settings_window: Option<WindowPlace>,
    /// The folders the tabs last went to, for the sidebar's Récents: the most recent first,
    /// [`RECENT_FOLDERS`] at most, whatever `sidebar.recents` shows. Data, not a setting: no
    /// reset empties it. What is not a string is left out; not a list, none.
    #[serde(deserialize_with = "commands_or_none")]
    pub recent_folders: Vec<String>,
    /// « Comparer les dossiers »'s options, as they were left (lot 8): « Asymétrique » is not
    /// one of them, it comes back unchecked at every opening (decision 19). Absent, or not
    /// such an object: the defaults.
    #[serde(deserialize_with = "or_default")]
    pub compare: CompareOptions,
    /// The saved remote connections (sources distantes, decision 35): a list without any
    /// secret, kept as written; `remote::Book::read` takes what it can use. `null` (absent)
    /// until a connection is saved; an earlier Hold keeps the key, as every unknown one.
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub connections: serde_json::Value,
    /// The folders of the connections, as paths, in their order, empty ones included
    /// (decision 35).
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub connection_groups: serde_json::Value,
    /// Those of [`connection_groups`](Self::connection_groups) folded in the sidebar, by their
    /// paths. Always written: a key left out keeps its old value in the file.
    #[serde(deserialize_with = "commands_or_none")]
    pub connection_groups_folded: Vec<String>,
    /// The number of the next connection's identifier (`c<n>`), so that none is reused.
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub next_connection_id: serde_json::Value,
    /// The saved bastions (spec `2026-12-29-hold-bastions-design.md`): a list without any
    /// secret, kept as written; `remote::Bastions::read` takes what it can use. `null`
    /// (absent) until one is saved.
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub bastions: serde_json::Value,
    /// The number of the next bastion's identifier (`b<n>`), so that none is reused.
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub next_bastion_id: serde_json::Value,
    /// The section « Bastions » of Paramètres › Connexions is folded. Not a boolean: it is not.
    #[serde(deserialize_with = "or_default")]
    pub bastions_folded: bool,
    /// The last version whose news were seen (« Quoi de neuf »). Absent until Hold keeps one;
    /// anything but a string reads as absent.
    #[serde(
        deserialize_with = "or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_seen_version: Option<String>,
    /// The settings lot 6 adds, at the top level of the file: theme, accent, startup,
    /// display, panes, command line.
    #[serde(flatten)]
    pub prefs: super::prefs::Prefs,
}

/// How many searches [`Settings::search_history`] keeps.
pub const SEARCH_HISTORY: usize = 8;

/// How many names [`Settings::advanced_names`] keeps (« Liste des 20 derniers »).
pub const ADVANCED_NAMES: usize = 20;

/// How many folders [`Settings::recent_folders`] keeps.
pub const RECENT_FOLDERS: usize = 15;

/// The options « Comparer les dossiers » keeps from one opening to the next (lot 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompareOptions {
    /// « Sous-dossiers »: on by default.
    pub subfolders: bool,
    /// « Par contenu (plus lent) »: off by default.
    pub contents: bool,
    /// « Ignorer la date »: off by default.
    pub ignore_date: bool,
    /// « Comparer deux fichiers »'s « Ignorer les espaces et fins de ligne » (decision 233):
    /// off by default.
    pub ignore_spaces: bool,
}

impl Default for CompareOptions {
    /// As the mockup opens: subfolders only.
    fn default() -> Self {
        Self {
            subfolders: true,
            contents: false,
            ignore_date: false,
            ignore_spaces: false,
        }
    }
}

/// A search of « Rechercher partout » kept with the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptSearch {
    /// The text typed.
    pub text: String,
    /// When a result of it was last opened, in milliseconds since 1970-01-01 UTC.
    pub at: i64,
}

/// A value that does not read as `T` reads as its default.
fn or_default<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    d: D,
) -> Result<T, D::Error> {
    Ok(T::deserialize(Value::deserialize(d)?).unwrap_or_default())
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            show_hidden: false,
            session: Session::default(),
            window: None,
            keymap: serde_json::Value::Null,
            letters: Letters::QuickFilter,
            function_bar: true,
            shortcut_bar: true,
            shortcut_names: false,
            shortcuts: serde_json::Value::Array(Vec::new()),
            agents: true,
            editor: None,
            command_history: Vec::new(),
            palette_recent: Vec::new(),
            favorites: serde_json::Value::Array(Vec::new()),
            search_history: Vec::new(),
            index_drives: Vec::new(),
            advanced_names: Vec::new(),
            settings_window: None,
            recent_folders: Vec::new(),
            compare: CompareOptions::default(),
            connections: serde_json::Value::Null,
            connection_groups: serde_json::Value::Null,
            connection_groups_folded: Vec::new(),
            next_connection_id: serde_json::Value::Null,
            bastions: serde_json::Value::Null,
            next_bastion_id: serde_json::Value::Null,
            bastions_folded: false,
            last_seen_version: None,
            prefs: super::prefs::Prefs::default(),
        }
    }
}

/// Whether a value of a setting reads.
type Reads = fn(&Value) -> bool;

/// The settings written by hand that Hold reads leniently, a typo there being no reason to
/// lose the whole file: their name in the file, and whether a value reads.
const LENIENT: &[(&str, Reads)] = &[
    ("letters", |v| Letters::deserialize(v).is_ok()),
    ("functionBar", Value::is_boolean),
    ("shortcutBar", Value::is_boolean),
    ("shortcutNames", Value::is_boolean),
    ("bastionsFolded", Value::is_boolean),
    ("agents", Value::is_boolean),
    ("editor", |v| v.is_null() || v.is_string()),
    ("commandHistory", |v| {
        v.as_array().is_some_and(|l| l.iter().all(Value::is_string))
    }),
    ("recentFolders", |v| {
        v.as_array().is_some_and(|l| l.iter().all(Value::is_string))
    }),
    ("connectionGroupsFolded", |v| {
        v.as_array().is_some_and(|l| l.iter().all(Value::is_string))
    }),
];

/// What a settings document holds that Hold reads leniently and cannot use as written: one
/// note each, for the log. `letters`, `functionBar` and `editor` then take their default,
/// `agents` is off, and `commandHistory` keeps its strings.
pub fn lenient_notes(document: &Value) -> Vec<String> {
    let mut notes: Vec<String> = LENIENT
        .iter()
        .filter_map(|(name, reads)| {
            let v = document.get(*name)?;
            let used = if *name == "agents" {
                "agents turned off"
            } else {
                "default used"
            };
            (!reads(v)).then(|| format!("{name}: {v} not understood, {used}"))
        })
        .collect();
    notes.extend(super::prefs::notes(document));
    notes
}

fn letters_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<Letters, D::Error> {
    Ok(Letters::deserialize(Value::deserialize(d)?).unwrap_or_default())
}

fn shown_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)?.as_bool().unwrap_or(true))
}

/// Closed by default once written: only `true` turns the agents on, any other value written
/// (`"false"`, `0`, `"off"`, `null`) turns them off, as the person meant. Absent, the field
/// takes its default (`true`) without coming here.
fn agents_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)? == Value::Bool(true))
}

fn editor_or_none<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) if !s.trim().is_empty() => Some(s),
        _ => None,
    })
}

fn commands_or_none<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(list) => list
            .into_iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    })
}

/// The smallest window Hold keeps (the window's own minimum size).
const MIN_WIDTH: u32 = 720;
const MIN_HEIGHT: u32 = 420;

impl Settings {
    /// Brings values a hand-edited or damaged file may hold back into range: tabs whose
    /// folder is not an absolute path go, empty panes go, the active indices point at a
    /// tab that exists, the window is at least the window's minimum size.
    pub fn clamped(mut self) -> Self {
        for pane in &mut self.session.panes {
            let before = pane.tabs.len();
            let active = pane.active;
            let mut kept_active = None;
            let mut tabs = Vec::with_capacity(before);
            for (i, mut tab) in std::mem::take(&mut pane.tabs).into_iter().enumerate() {
                if let Some(clean) = path::clean(&tab.path) {
                    tab.path = clean.to_string_lossy().into_owned();
                    if i == active {
                        kept_active = Some(tabs.len());
                    }
                    tabs.push(tab);
                }
            }
            pane.active = kept_active.unwrap_or(0).min(tabs.len().saturating_sub(1));
            pane.tabs = tabs;
        }
        self.session.panes.retain(|p| !p.tabs.is_empty());
        self.session.panes.truncate(2);
        let shown = if self.session.split { 2 } else { 1 };
        if self.session.active_pane >= self.session.panes.len().min(shown) {
            self.session.active_pane = 0;
        }
        if let Some(w) = &mut self.window {
            w.width = w.width.max(MIN_WIDTH);
            w.height = w.height.max(MIN_HEIGHT);
        }
        self.command_history.truncate(COMMAND_HISTORY);
        self.palette_recent.truncate(PALETTE_RECENT);
        self.search_history.truncate(SEARCH_HISTORY);
        self.advanced_names.truncate(ADVANCED_NAMES);
        self.recent_folders.truncate(RECENT_FOLDERS);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(path: &str) -> TabSession {
        TabSession {
            path: path.into(),
            sort: SortSpec::default(),
            view: View::Details,
            locked: false,
            group_by: Default::default(),
        }
    }

    #[test]
    fn the_command_line_s_settings_have_defaults() {
        let s = Settings::default();
        assert_eq!(s.letters, Letters::QuickFilter);
        assert!(s.function_bar);
        assert!(s.command_history.is_empty());
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["letters"], "quickFilter");
        assert_eq!(json["functionBar"], true);
        assert_eq!(json["commandHistory"], serde_json::json!([]));
        let read: Settings = serde_json::from_value(serde_json::json!({
            "version": 2, "letters": "quickJump", "functionBar": false
        }))
        .unwrap();
        assert_eq!(read.letters, Letters::QuickJump);
        assert!(!read.function_bar);
    }

    /// On when the key is absent (the default said); when it is there, only `true` turns
    /// them on: a person who wrote `"false"`, `0` or `"off"` meant to turn them off, and
    /// the pipe must not stay open behind their back. Each value not a boolean is noted.
    #[test]
    fn agents_are_on_unless_said() {
        let read = |doc: Value| {
            let notes = lenient_notes(&doc).len();
            let s: Settings = serde_json::from_value(doc).unwrap();
            (s.agents, notes)
        };
        assert_eq!(read(serde_json::json!({})), (true, 0));
        assert_eq!(read(serde_json::json!({"agents": true})), (true, 0));
        assert_eq!(read(serde_json::json!({"agents": false})), (false, 0));
        for written in [
            serde_json::json!("false"),
            serde_json::json!(0),
            serde_json::json!("off"),
            serde_json::json!("non"),
            serde_json::json!("true"),
            serde_json::json!(1),
            Value::Null,
        ] {
            assert_eq!(
                read(serde_json::json!({ "agents": written.clone() })),
                (false, 1),
                "{written}"
            );
        }
        assert_eq!(
            lenient_notes(&serde_json::json!({"agents": "off"})),
            [r#"agents: "off" not understood, agents turned off"#]
        );
        // the file read while Hold runs (`reload_settings`, then the pipe closed) reads the
        // same way
        let file = serde_json::json!({"version": SETTINGS_VERSION, "agents": "false"});
        let read = crate::settings::read(&serde_json::to_vec(&file).unwrap()).unwrap();
        assert!(!read.settings.agents);
        assert_eq!(read.notes.len(), 1, "{:?}", read.notes);
        for agents in [true, false] {
            let kept = Settings {
                agents,
                ..Settings::default()
            };
            let written = serde_json::to_value(&kept).unwrap();
            assert_eq!(written["agents"], agents);
            assert_eq!(serde_json::from_value::<Settings>(written).unwrap(), kept);
        }
    }

    #[test]
    fn the_editor_is_absent_by_default_and_read_leniently() {
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert!(json.get("editor").is_none());
        let read = |v: serde_json::Value| {
            let doc = serde_json::json!({"version": 2, "editor": v});
            let notes = lenient_notes(&doc).len();
            let s: Settings = serde_json::from_value(doc).unwrap();
            (s.editor, notes)
        };
        let path = r"C:\Program Files\Notepad++\notepad++.exe";
        assert_eq!(read(path.into()), (Some(path.into()), 0));
        assert_eq!(read(" ".into()), (None, 0));
        assert_eq!(read(serde_json::Value::Null), (None, 0));
        assert_eq!(read(3.into()), (None, 1));
    }

    #[test]
    fn favourites_default_to_none_and_read_nested_groups() {
        let s = Settings::default();
        assert_eq!(s.favorites, serde_json::json!([]));
        assert_eq!(
            serde_json::to_value(&s).unwrap()["favorites"],
            serde_json::json!([])
        );
        let read: Settings = serde_json::from_value(serde_json::json!({
            "version": 2,
            "favorites": [
                {"name": "Projets", "items": [
                    {"name": "berth", "path": "D:\\Projets\\berth"},
                    {"name": "Clients", "items": [{"name": "Acme", "path": "E:\\Acme"}]}
                ]},
                {"name": "Documents", "path": "%USERPROFILE%\\Documents"}
            ]
        }))
        .unwrap();
        let (tree, notes) = crate::favorites::read(&read.favorites);
        assert!(notes.is_empty());
        assert_eq!(tree.len(), 2);
        let projets = tree[0].items.as_ref().unwrap();
        assert_eq!(projets[1].items.as_ref().unwrap()[0].name, "Acme");
        assert_eq!(tree[1].path.as_deref(), Some(r"%USERPROFILE%\Documents"));
        // an entry this Hold cannot read is no error, and kept
        let odd = serde_json::json!([{"nom": "x"}, 3]);
        let read: Settings =
            serde_json::from_value(serde_json::json!({"version": 2, "favorites": odd})).unwrap();
        assert_eq!(read.favorites, odd);
    }

    #[test]
    fn clamping_keeps_the_last_50_commands() {
        let s = Settings {
            command_history: (0..60).map(|n| format!("c{n}")).collect(),
            ..Settings::default()
        }
        .clamped();
        assert_eq!(s.command_history.len(), 50);
        assert_eq!(s.command_history[0], "c0");
    }

    /// The sidebar's recent folders: none by default, written `[]`; the strings of a list kept,
    /// the rest left out; not a list, none and noted; 15 at most.
    #[test]
    fn recent_folders_default_to_none_and_keep_15() {
        let s = Settings::default();
        assert!(s.recent_folders.is_empty());
        assert_eq!(
            serde_json::to_value(&s).unwrap()["recentFolders"],
            serde_json::json!([])
        );
        let read = |v: Value| {
            let doc = serde_json::json!({"version": 2, "recentFolders": v});
            let notes = lenient_notes(&doc).len();
            let s: Settings = serde_json::from_value(doc).unwrap();
            (s.recent_folders, notes)
        };
        assert_eq!(
            read(serde_json::json!([r"C:\a", r"D:\b"])),
            (vec![r"C:\a".to_owned(), r"D:\b".to_owned()], 0)
        );
        assert_eq!(
            read(serde_json::json!([r"C:\a", 3])),
            (vec![r"C:\a".to_owned()], 1)
        );
        assert_eq!(read(serde_json::json!("C:\\a")), (Vec::new(), 1));
        let s = Settings {
            recent_folders: (0..20).map(|n| format!(r"C:\d{n}")).collect(),
            ..Settings::default()
        }
        .clamped();
        assert_eq!(s.recent_folders.len(), RECENT_FOLDERS);
        assert_eq!(s.recent_folders[0], r"C:\d0");
    }

    #[test]
    fn clamping_drops_bad_paths_and_keeps_the_active_tab() {
        let s = Settings {
            session: Session {
                panes: vec![
                    PaneSession {
                        tabs: vec![tab("relatif"), tab(r"d:/Projets/"), tab(r"C:\")],
                        active: 2,
                    },
                    PaneSession {
                        tabs: vec![tab("")],
                        active: 0,
                    },
                ],
                active_pane: 1,
                split: true,
            },
            window: Some(WindowPlace {
                x: -8,
                y: 0,
                width: 10,
                height: 10,
                maximized: false,
            }),
            ..Settings::default()
        }
        .clamped();
        assert_eq!(s.session.panes.len(), 1);
        let pane = &s.session.panes[0];
        assert_eq!(
            pane.tabs
                .iter()
                .map(|t| t.path.as_str())
                .collect::<Vec<_>>(),
            [r"D:\Projets", r"C:\"]
        );
        assert_eq!(pane.active, 1);
        assert_eq!(s.session.active_pane, 0);
        let w = s.window.unwrap();
        assert_eq!((w.x, w.width, w.height), (-8, 720, 420));
    }

    #[test]
    fn alt_f7_s_names_are_none_in_an_older_file_and_read_leniently() {
        let older: Settings = serde_json::from_value(serde_json::json!({"version": 2})).unwrap();
        assert!(older.advanced_names.is_empty());
        let odd: Settings =
            serde_json::from_value(serde_json::json!({"version": 2, "advancedNames": "x"}))
                .unwrap();
        assert!(odd.advanced_names.is_empty());
        let names: Vec<String> = (0..25).map(|i| format!("n{i}")).collect();
        let kept: Settings =
            serde_json::from_value(serde_json::json!({"version": 2, "advancedNames": names}))
                .unwrap();
        assert_eq!(kept.advanced_names.len(), 25);
        let clamped = kept.clamped();
        assert_eq!(clamped.advanced_names.len(), ADVANCED_NAMES);
        assert_eq!(clamped.advanced_names[0], "n0");
        let written = serde_json::to_value(&clamped).unwrap();
        assert_eq!(written["advancedNames"][19], "n19");
    }

    #[test]
    fn the_last_seen_version_is_absent_by_default_and_read_leniently() {
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert!(json.get("lastSeenVersion").is_none());
        assert_eq!(json["version"], 3);
        let read = |doc: Value| {
            serde_json::from_value::<Settings>(doc)
                .unwrap()
                .last_seen_version
        };
        assert_eq!(read(serde_json::json!({"version": 3})), None);
        for written in [Value::Null, serde_json::json!(12)] {
            let doc = serde_json::json!({"version": 3, "lastSeenVersion": written});
            assert_eq!(read(doc), None);
        }
        let kept = Settings {
            last_seen_version: Some("0.13.0".to_owned()),
            ..Settings::default()
        };
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written["lastSeenVersion"], "0.13.0");
        assert_eq!(read(written).as_deref(), Some("0.13.0"));
    }

    #[test]
    fn compare_s_options_default_in_an_older_file_and_read_leniently() {
        let older: Settings = serde_json::from_value(serde_json::json!({"version": 3})).unwrap();
        assert_eq!(older.compare, CompareOptions::default());
        assert!(older.compare.subfolders);
        assert!(!older.compare.contents && !older.compare.ignore_date);
        let odd: Settings =
            serde_json::from_value(serde_json::json!({"version": 3, "compare": "x"})).unwrap();
        assert_eq!(odd.compare, CompareOptions::default());
        // a key left out is its default, the others as written
        let some: Settings = serde_json::from_value(
            serde_json::json!({"version": 3, "compare": {"contents": true}}),
        )
        .unwrap();
        assert_eq!(
            some.compare,
            CompareOptions {
                subfolders: true,
                contents: true,
                ignore_date: false,
                ignore_spaces: false,
            }
        );
        let kept = CompareOptions {
            subfolders: false,
            contents: true,
            ignore_date: true,
            ignore_spaces: true,
        };
        let written = serde_json::to_value(Settings {
            compare: kept,
            ..Settings::default()
        })
        .unwrap();
        assert_eq!(
            written["compare"],
            serde_json::json!({
                "subfolders": false,
                "contents": true,
                "ignoreDate": true,
                "ignoreSpaces": true
            })
        );
        let read: Settings = serde_json::from_value(written).unwrap();
        assert_eq!(read.compare, kept);
    }
}
