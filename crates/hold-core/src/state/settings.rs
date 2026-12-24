//! The settings as the Settings window sees them (lot 6): changing one setting and undoing
//! the last change, the settings file read again while Hold runs, and what the window is
//! told about the file and about entries it could not read.

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::favorites;
use crate::keymap::effective;
use crate::settings::{Letters, Settings};

/// One setting changed from the Settings window (`settings_apply`). Each lot 6 PR that
/// adds a setting adds a variant. Written `{ "key": "showHidden", "value": true }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", content = "value", rename_all = "camelCase")]
pub enum SettingChange {
    /// Hidden and system files shown (`showHidden`, Ctrl H).
    ShowHidden(bool),
    /// Where a letter typed in a pane goes (`letters`).
    Letters(Letters),
    /// The function key bar shown (`functionBar`).
    FunctionBar(bool),
    /// The program F4 opens files in (`editor`); `None` for Windows' own.
    Editor(Option<String>),
}

/// Where the settings file stands, for the Settings window's banners and bottom line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SettingsFile {
    /// Read and written as usual.
    #[default]
    Ok,
    /// Changed outside Hold and read again; `seq` grows at each reading, so that the
    /// window says it once per reading.
    Reloaded {
        /// The reading's number.
        seq: u64,
    },
    /// Changed outside Hold into something Hold cannot read: nothing is written until it
    /// reads again.
    Broken {
        /// Why, as the reader said it.
        reason: String,
    },
    /// Unreadable at launch, moved aside to `backup`; Hold started from the defaults.
    SetAside {
        /// Where the unreadable file now is.
        backup: String,
    },
    /// Not kept: no `%APPDATA%`, a newer Hold's file, or a file that could not be read.
    NotKept,
}

/// What a note is about: the section of the Settings window that shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoteTopic {
    /// An entry of `keymap` (Raccourcis clavier).
    Keymap,
    /// An entry of `favorites` (Favoris).
    Favorites,
    /// Another setting written by hand that took its default (Général).
    General,
}

/// A setting written by hand that Hold could not read as written; it stays in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsNote {
    /// Where it shows.
    pub topic: NoteTopic,
    /// What was not understood (English, for the log and a detail line).
    pub text: String,
}

/// The last change made from the Settings window: the bottom line says it, with Annuler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastChange {
    /// The change made.
    pub change: SettingChange,
    /// Grows at each change: the window shows the line again for a new one.
    pub seq: u64,
    /// Whether Annuler still has something to undo.
    pub undoable: bool,
}

/// The values the Settings window shows, one per setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsValues {
    /// `showHidden`.
    pub show_hidden: bool,
    /// `letters`.
    pub letters: Letters,
    /// `functionBar`.
    pub function_bar: bool,
    /// `editor`.
    pub editor: Option<String>,
}

/// The settings in the snapshot (`Snapshot.settings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    /// Where the file stands.
    pub file: SettingsFile,
    /// The entries written by hand that Hold could not read.
    pub notes: Vec<SettingsNote>,
    /// The last change, for the bottom line.
    pub last: Option<LastChange>,
    /// The values.
    pub values: SettingsValues,
}

/// The Settings window's part of the state.
#[derive(Debug, Default)]
pub(crate) struct SettingsState {
    pub(crate) file: SettingsFile,
    /// Notes on settings that took their default when the file was read last.
    pub(crate) read_notes: Vec<String>,
    /// Notes on `keymap`, kept from the last time it was read.
    pub(crate) keymap_notes: Vec<String>,
    pub(crate) last: Option<LastChange>,
    /// The change that puts back what the last change replaced.
    undo: Option<SettingChange>,
    seq: u64,
}

impl SettingChange {
    /// The setting's name in `settings.json`, as the change is written.
    pub fn key(&self) -> &'static str {
        match self {
            Self::ShowHidden(_) => "showHidden",
            Self::Letters(_) => "letters",
            Self::FunctionBar(_) => "functionBar",
            Self::Editor(_) => "editor",
        }
    }

    /// The change as it is kept: an editor left blank is Windows' own.
    fn kept(self) -> Self {
        match self {
            Self::Editor(e) => Self::Editor(e.filter(|p| !p.trim().is_empty())),
            other => other,
        }
    }
}

impl Core {
    /// Says where the settings file stands and the notes of its reading, at launch.
    pub fn set_settings_file(&mut self, file: SettingsFile, read_notes: Vec<String>) {
        self.settings_state.file = file;
        self.settings_state.read_notes = read_notes;
    }

    /// Applies one setting changed in the Settings window; the hub then saves the settings
    /// as after any change. Annuler puts back the value it replaced.
    pub fn apply_setting(&mut self, change: SettingChange) -> Effects {
        let mut fx = Effects::default();
        let change = change.kept();
        let before = self.set_setting(change.clone(), &mut fx);
        let s = &mut self.settings_state;
        s.seq += 1;
        s.undo = Some(before);
        s.last = Some(LastChange {
            change,
            seq: s.seq,
            undoable: true,
        });
        fx
    }

    /// Puts back the value the last change replaced, and only it: a change made since in
    /// another way (Ctrl H in the files window) is not undone. A second time does nothing.
    pub fn undo_setting(&mut self) -> Effects {
        let mut fx = Effects::default();
        let Some(undo) = self.settings_state.undo.take() else {
            return fx;
        };
        self.set_setting(undo, &mut fx);
        if let Some(last) = &mut self.settings_state.last {
            last.undoable = false;
        }
        fx
    }

    /// Sets one setting; gives the change that puts the old value back.
    fn set_setting(&mut self, change: SettingChange, fx: &mut Effects) -> SettingChange {
        match change {
            SettingChange::ShowHidden(on) => {
                let before = SettingChange::ShowHidden(self.show_hidden);
                if self.show_hidden != on {
                    self.toggle_hidden(fx);
                }
                before
            }
            SettingChange::Letters(l) => {
                SettingChange::Letters(std::mem::replace(&mut self.letters, l))
            }
            SettingChange::FunctionBar(on) => {
                SettingChange::FunctionBar(std::mem::replace(&mut self.function_bar, on))
            }
            SettingChange::Editor(e) => {
                SettingChange::Editor(std::mem::replace(&mut self.editor, e))
            }
        }
    }

    /// The settings file was changed outside Hold and read again: applies the settings
    /// the file changed from `before` (what it held as Hold last wrote or read it; `None`,
    /// all of them), and only those: a change made in the window and not yet written, or
    /// made while the file did not read, stays for the others, and is written next (plan,
    /// point 3). The tabs and the window's place are not read again: those of the window
    /// open prevail.
    pub fn reload_settings(
        &mut self,
        before: Option<Settings>,
        read: Settings,
        read_notes: Vec<String>,
    ) -> Effects {
        let mut fx = Effects::default();
        let read = read.clamped();
        // (the file changed this setting: it held another value before, or nothing)
        macro_rules! changed {
            ($field:ident) => {
                before.as_ref().is_none_or(|b| b.$field != read.$field)
            };
        }
        let mut touched: Vec<&str> = Vec::new();
        if changed!(show_hidden) {
            touched.push("showHidden");
            if self.show_hidden != read.show_hidden {
                self.toggle_hidden(&mut fx);
            }
        }
        if changed!(keymap) {
            self.set_keymap(read.keymap.clone());
        }
        if changed!(letters) {
            touched.push("letters");
            self.letters = read.letters;
        }
        if changed!(function_bar) {
            touched.push("functionBar");
            self.function_bar = read.function_bar;
        }
        if changed!(editor) {
            touched.push("editor");
            self.editor = read.editor.clone();
        }
        if changed!(command_history) {
            self.command_history = read.command_history.clone();
        }
        if changed!(favorites) {
            self.favorites = read.favorites.clone();
        }
        if changed!(advanced_names) {
            self.advanced_names = read.advanced_names.clone();
        }
        let s = &mut self.settings_state;
        s.read_notes = read_notes;
        s.seq += 1;
        s.file = SettingsFile::Reloaded { seq: s.seq };
        // (what Annuler would put back is gone when the file changed the same setting)
        if s.undo.as_ref().is_some_and(|u| touched.contains(&u.key())) {
            s.undo = None;
            if let Some(last) = &mut s.last {
                last.undoable = false;
            }
        }
        fx
    }

    /// The settings file no longer reads (`Broken`), or reads again after it was (`Ok`).
    pub fn settings_file_changed(&mut self, file: SettingsFile) {
        self.settings_state.file = file;
    }

    /// The keys changed from the defaults, as written; the table follows at once.
    pub(crate) fn set_keymap(&mut self, overrides: serde_json::Value) {
        let (table, notes) = effective(&overrides);
        self.keymap = table;
        self.keymap_overrides = overrides;
        self.settings_state.keymap_notes = notes;
    }

    /// The settings as the Settings window shows them.
    pub(crate) fn settings_view(&self) -> SettingsView {
        let s = &self.settings_state;
        let mut notes: Vec<SettingsNote> = Vec::new();
        let mut note = |topic, text: &String| {
            notes.push(SettingsNote {
                topic,
                text: text.clone(),
            });
        };
        for n in &s.keymap_notes {
            note(NoteTopic::Keymap, n);
        }
        for n in &favorites::read(&self.favorites).1 {
            note(NoteTopic::Favorites, n);
        }
        for n in &s.read_notes {
            note(NoteTopic::General, n);
        }
        SettingsView {
            file: s.file.clone(),
            notes,
            last: s.last.clone(),
            values: SettingsValues {
                show_hidden: self.show_hidden,
                letters: self.letters,
                function_bar: self.function_bar,
                editor: self.editor.clone(),
            },
        }
    }
}
