//! The settings as the Settings window sees them (lot 6): changing one setting and undoing
//! the last change, the settings file read again while Hold runs, and what the window is
//! told about the file and about entries it could not read.

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::favorites;
use crate::keymap::effective;
use crate::settings::{
    Accent, Letters, NewTabAt, NewTabPath, NewTabSort, Prefs, Settings, StartupPanes, StartupTabs,
    Terminal, ThemeChoice, UiScale,
};
use crate::state::View;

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
    /// Thème (`theme`).
    Theme(ThemeChoice),
    /// Accent (`accent`); `None`: Berth's under « Comme Berth », else coral.
    Accent(Option<Accent>),
    /// À l'ouverture (`startup.tabs`).
    StartupTabs(StartupTabs),
    /// Volets at launch (`startup.panes`).
    StartupPanes(StartupPanes),
    /// Taille de l'interface (`display.uiScale`): `Ctrl =`, `Ctrl -` and `Ctrl 0` too.
    UiScale(UiScale),
    /// Vue d'un nouvel onglet (`panes.newTabView`).
    NewTabView(View),
    /// Tri d'un nouvel onglet (`panes.newTabSort`).
    NewTabSort(NewTabSort),
    /// Nouvel onglet, Ctrl T (`panes.newTabPath`).
    NewTabPath(NewTabPath),
    /// Position of a new tab (`panes.newTabAt`).
    NewTabAt(NewTabAt),
    /// The command line shown under the panes (`commandLine.visible`).
    CommandLine(bool),
    /// The terminal Ctrl Alt T opens (`commandLine.terminal`); `None`: the default.
    Terminal(Option<Terminal>),
    /// The command line's history (`commandHistory`): `[]` is « Effacer », and Annuler
    /// gives it back.
    CommandHistory(Vec<String>),
    /// « Rétablir cette rubrique »: every setting of the section back to its default, one
    /// change for Annuler.
    Reset(SettingsSection),
    /// Several settings at once: what a reset replaced, that Annuler puts back. Kept by the
    /// state only, never written nor sent by a view.
    #[serde(skip)]
    Several(Vec<SettingChange>),
}

/// A section of the Settings window that « Rétablir cette rubrique » resets (PR 4 adds
/// Favoris and the others).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSection {
    /// Général: theme, accent, startup tabs and panes.
    General,
    /// Affichage: the interface's size, hidden files.
    Display,
    /// Volets et onglets: the new tab's view, sort, path and position, the function key bar,
    /// a letter alone.
    Panes,
    /// Ligne de commande: shown, its terminal (not the history: « Effacer » is its own).
    CommandLine,
}

impl SettingsSection {
    /// The settings of the section, each at its default.
    fn defaults(self) -> Vec<SettingChange> {
        let d = Settings::default();
        let p = d.prefs;
        match self {
            Self::General => vec![
                SettingChange::Theme(p.theme),
                SettingChange::Accent(p.accent),
                SettingChange::StartupTabs(p.startup.tabs),
                SettingChange::StartupPanes(p.startup.panes),
            ],
            Self::Display => vec![
                SettingChange::UiScale(p.display.ui_scale),
                SettingChange::ShowHidden(d.show_hidden),
            ],
            Self::Panes => vec![
                SettingChange::NewTabView(p.panes.new_tab_view),
                SettingChange::NewTabSort(p.panes.new_tab_sort),
                SettingChange::NewTabPath(p.panes.new_tab_path),
                SettingChange::NewTabAt(p.panes.new_tab_at),
                SettingChange::FunctionBar(d.function_bar),
                SettingChange::Letters(d.letters),
            ],
            Self::CommandLine => vec![
                SettingChange::CommandLine(p.command_line.visible),
                SettingChange::Terminal(p.command_line.terminal),
            ],
        }
    }
}

/// How many settings of each section are not at their default: « Rétablir cette rubrique »
/// says it, and is greyed at 0.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotDefault {
    /// Général.
    pub general: usize,
    /// Affichage.
    pub display: usize,
    /// Volets et onglets.
    pub panes: usize,
    /// Ligne de commande.
    pub command_line: usize,
}

fn swap<T>(at: &mut T, value: T) -> T {
    std::mem::replace(at, value)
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
    /// The change made; once undone (`undone`), the value put back, or the reset undone.
    pub change: SettingChange,
    /// Grows at each change, and at Annuler: the window shows the line again for a new one.
    pub seq: u64,
    /// Whether Annuler still has something to undo.
    pub undoable: bool,
    /// Annuler undid it: the line says « Annulé : … », without the button.
    pub undone: bool,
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
    /// `commandHistory`: how many commands it holds (« Effacer » is greyed at 0).
    pub command_history: usize,
    /// The lot 6 settings, as `settings.json` writes them: `theme`, `accent`, `startup`,
    /// `display`, `panes`, `commandLine`.
    #[serde(flatten)]
    pub prefs: Prefs,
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
    /// Each setting's default, as `values` writes it: « Rétablir cette rubrique » lists
    /// « before → after ».
    pub defaults: SettingsValues,
    /// The Settings window is open.
    pub open: bool,
    /// Berth's accent when Berth is installed (« Comme Berth » shows, and « Celui de
    /// Berth » says which); `None`: Berth is not installed.
    pub berth: Option<crate::look::BerthAccent>,
    /// The terminals and shells this PC has, for Ligne de commande's lists (one not there
    /// is shown « introuvable »); `None` until found.
    pub terminals: Option<crate::terminal::Installed>,
    /// How many settings of each section are not at their default.
    pub not_default: NotDefault,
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
            Self::Theme(_) => "theme",
            Self::Accent(_) => "accent",
            Self::StartupTabs(_) => "startupTabs",
            Self::StartupPanes(_) => "startupPanes",
            Self::UiScale(_) => "uiScale",
            Self::NewTabView(_) => "newTabView",
            Self::NewTabSort(_) => "newTabSort",
            Self::NewTabPath(_) => "newTabPath",
            Self::NewTabAt(_) => "newTabAt",
            Self::CommandLine(_) => "commandLine",
            Self::Terminal(_) => "terminal",
            Self::CommandHistory(_) => "commandHistory",
            Self::Reset(_) => "reset",
            Self::Several(_) => "several",
        }
    }

    /// The settings the change touches, by their names: several for a reset.
    fn keys(&self) -> Vec<&'static str> {
        match self {
            Self::Reset(section) => section.defaults().iter().map(Self::key).collect(),
            Self::Several(all) => all.iter().flat_map(Self::keys).collect(),
            one => vec![one.key()],
        }
    }

    /// The change as it is kept: an editor left blank is Windows' own.
    fn kept(self) -> Self {
        match self {
            Self::Editor(e) => Self::Editor(e.filter(|p| !p.trim().is_empty())),
            Self::CommandHistory(mut h) => {
                h.truncate(crate::settings::COMMAND_HISTORY);
                Self::CommandHistory(h)
            }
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
            undone: false,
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
        let reset = (self.settings_state.last.as_ref())
            .map(|l| l.change.clone())
            .filter(|c| matches!(c, SettingChange::Reset(_)));
        let put_back = undo.clone();
        self.set_setting(undo, &mut fx);
        let s = &mut self.settings_state;
        s.seq += 1;
        s.last = Some(LastChange {
            // (a reset undone says the section; another change, the value put back)
            change: reset.unwrap_or(put_back),
            seq: s.seq,
            undoable: false,
            undone: true,
        });
        fx
    }

    /// The current value of the setting `like` changes, as a change.
    fn current(&self, like: &SettingChange) -> SettingChange {
        let p = &self.prefs;
        match like {
            SettingChange::ShowHidden(_) => SettingChange::ShowHidden(self.show_hidden),
            SettingChange::Letters(_) => SettingChange::Letters(self.letters),
            SettingChange::FunctionBar(_) => SettingChange::FunctionBar(self.function_bar),
            SettingChange::Editor(_) => SettingChange::Editor(self.editor.clone()),
            SettingChange::CommandHistory(_) => {
                SettingChange::CommandHistory(self.command_history.clone())
            }
            SettingChange::Theme(_) => SettingChange::Theme(p.theme),
            SettingChange::Accent(_) => SettingChange::Accent(p.accent),
            SettingChange::StartupTabs(_) => SettingChange::StartupTabs(p.startup.tabs),
            SettingChange::StartupPanes(_) => SettingChange::StartupPanes(p.startup.panes),
            SettingChange::UiScale(_) => SettingChange::UiScale(p.display.ui_scale),
            SettingChange::NewTabView(_) => SettingChange::NewTabView(p.panes.new_tab_view),
            SettingChange::NewTabSort(_) => SettingChange::NewTabSort(p.panes.new_tab_sort),
            SettingChange::NewTabPath(_) => SettingChange::NewTabPath(p.panes.new_tab_path),
            SettingChange::NewTabAt(_) => SettingChange::NewTabAt(p.panes.new_tab_at),
            SettingChange::CommandLine(_) => SettingChange::CommandLine(p.command_line.visible),
            SettingChange::Terminal(_) => SettingChange::Terminal(p.command_line.terminal.clone()),
            other @ (SettingChange::Reset(_) | SettingChange::Several(_)) => other.clone(),
        }
    }

    /// How many settings of `section` are not at their default.
    fn not_default(&self, section: SettingsSection) -> usize {
        (section.defaults().iter())
            .filter(|d| self.current(d) != **d)
            .count()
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
            SettingChange::CommandHistory(h) => {
                SettingChange::CommandHistory(std::mem::replace(&mut self.command_history, h))
            }
            SettingChange::Reset(section) => {
                let changed: Vec<SettingChange> = (section.defaults().into_iter())
                    .filter(|d| self.current(d) != *d)
                    .collect();
                let back = changed
                    .into_iter()
                    .map(|d| self.set_setting(d, fx))
                    .collect();
                SettingChange::Several(back)
            }
            SettingChange::Several(all) => {
                SettingChange::Several(all.into_iter().map(|c| self.set_setting(c, fx)).collect())
            }
            SettingChange::Theme(v) => SettingChange::Theme(swap(&mut self.prefs.theme, v)),
            SettingChange::Accent(v) => SettingChange::Accent(swap(&mut self.prefs.accent, v)),
            SettingChange::StartupTabs(v) => {
                SettingChange::StartupTabs(swap(&mut self.prefs.startup.tabs, v))
            }
            SettingChange::StartupPanes(v) => {
                SettingChange::StartupPanes(swap(&mut self.prefs.startup.panes, v))
            }
            SettingChange::UiScale(v) => {
                SettingChange::UiScale(swap(&mut self.prefs.display.ui_scale, v))
            }
            SettingChange::NewTabView(v) => {
                SettingChange::NewTabView(swap(&mut self.prefs.panes.new_tab_view, v))
            }
            SettingChange::NewTabSort(v) => {
                SettingChange::NewTabSort(swap(&mut self.prefs.panes.new_tab_sort, v))
            }
            SettingChange::NewTabPath(v) => {
                SettingChange::NewTabPath(swap(&mut self.prefs.panes.new_tab_path, v))
            }
            SettingChange::NewTabAt(v) => {
                SettingChange::NewTabAt(swap(&mut self.prefs.panes.new_tab_at, v))
            }
            SettingChange::CommandLine(v) => {
                SettingChange::CommandLine(swap(&mut self.prefs.command_line.visible, v))
            }
            SettingChange::Terminal(v) => {
                SettingChange::Terminal(swap(&mut self.prefs.command_line.terminal, v))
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
            touched.push("commandHistory");
            self.command_history = read.command_history.clone();
        }
        if changed!(favorites) {
            self.favorites = read.favorites.clone();
        }
        if changed!(advanced_names) {
            self.advanced_names = read.advanced_names.clone();
        }
        // (the lot 6 settings, each by itself)
        macro_rules! pref {
            ($key:literal, $($field:ident).+) => {
                if before.as_ref().is_none_or(|b| b.prefs.$($field).+ != read.prefs.$($field).+) {
                    touched.push($key);
                    self.prefs.$($field).+ = read.prefs.$($field).+.clone();
                }
            };
        }
        pref!("theme", theme);
        pref!("accent", accent);
        pref!("startupTabs", startup.tabs);
        pref!("startupPanes", startup.panes);
        pref!("uiScale", display.ui_scale);
        pref!("newTabView", panes.new_tab_view);
        pref!("newTabSort", panes.new_tab_sort);
        pref!("newTabPath", panes.new_tab_path);
        pref!("newTabAt", panes.new_tab_at);
        pref!("commandLine", command_line.visible);
        pref!("terminal", command_line.terminal);
        let s = &mut self.settings_state;
        s.read_notes = read_notes;
        s.seq += 1;
        s.file = SettingsFile::Reloaded { seq: s.seq };
        // (what Annuler would put back is gone when the file changed the same setting)
        if (s.undo.as_ref()).is_some_and(|u| u.keys().iter().any(|k| touched.contains(k))) {
            s.undo = None;
            if let Some(last) = &mut s.last {
                last.undoable = false;
            }
        }
        fx
    }

    /// Berth's settings read again (`None`: Berth's file is gone or unreadable), and Windows'
    /// accent colour: what « Comme Berth » wears follows.
    pub fn set_look(
        &mut self,
        berth: Option<crate::look::BerthLook>,
        windows_accent: Option<(String, String)>,
    ) -> Effects {
        self.berth = berth;
        self.windows_accent = windows_accent;
        Effects::default()
    }

    /// The Settings window opened or closed: opened, the terminals are found again (one
    /// may have been installed meanwhile).
    pub fn settings_window_open(&mut self, open: bool) -> Effects {
        self.settings_open = open;
        Effects {
            find_terminals: open,
            ..Effects::default()
        }
    }

    /// The terminals and shells this PC has, found.
    pub fn set_terminals(&mut self, installed: crate::terminal::Installed) -> Effects {
        self.terminals = Some(installed);
        Effects::default()
    }

    /// Where the Settings window is, kept with the settings.
    pub fn set_settings_window(&mut self, place: crate::settings::WindowPlace) {
        self.settings_window = Some(place);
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
                command_history: self.command_history.len(),
                prefs: self.prefs.clone(),
            },
            defaults: {
                let d = Settings::default();
                SettingsValues {
                    show_hidden: d.show_hidden,
                    letters: d.letters,
                    function_bar: d.function_bar,
                    editor: d.editor,
                    command_history: 0,
                    prefs: d.prefs,
                }
            },
            open: self.settings_open,
            berth: self.berth.as_ref().map(|b| b.accent),
            terminals: self.terminals.clone(),
            not_default: NotDefault {
                general: self.not_default(SettingsSection::General),
                display: self.not_default(SettingsSection::Display),
                panes: self.not_default(SettingsSection::Panes),
                command_line: self.not_default(SettingsSection::CommandLine),
            },
        }
    }
}
