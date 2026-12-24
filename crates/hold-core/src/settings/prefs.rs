//! The settings the Settings window adds (lot 6): Général, Volets et onglets, Ligne de
//! commande. Each has a default, and a value this Hold cannot read takes it, with a note,
//! as `letters` does: a file of 0.5.0 reads as it is, and the version stays 2.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::sort::{SortDir, SortKey, SortSpec};
use crate::state::View;

/// The Theme setting (`theme`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeChoice {
    /// Berth's theme and accent, followed as they change; Windows' when Berth is not
    /// installed (« Comme Berth »).
    #[default]
    Berth,
    /// Windows' app theme (« Comme Windows »).
    System,
    /// Always light (« Clair »).
    Light,
    /// Always dark (« Sombre »).
    Dark,
}

/// One of Hold's five accents, Berth's (`accent`); `null` in the file is Berth's under « Comme
/// Berth », else coral.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accent {
    /// Corail, Hold's own.
    Coral,
    /// Ambre.
    Amber,
    /// Sauge.
    Sage,
    /// Bleu.
    Blue,
    /// Lavande.
    Lavender,
}

/// What a launch opens (`startup.tabs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartupTabs {
    /// The tabs of last time (« Rouvrir les onglets de la dernière fois »).
    #[default]
    Restore,
    /// One tab on the personal folder (« Un onglet sur le dossier personnel »).
    Home,
}

/// How many panes a launch shows (`startup.panes`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartupPanes {
    /// One (« Un volet »).
    One,
    /// Two (« Deux volets »).
    Two,
    /// As last time (« Comme la dernière fois »).
    #[default]
    Last,
}

/// `startup`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Startup {
    /// `startup.tabs`.
    #[serde(deserialize_with = "or_default")]
    pub tabs: StartupTabs,
    /// `startup.panes`.
    #[serde(deserialize_with = "or_default")]
    pub panes: StartupPanes,
}

/// The text's size in both windows (`display.textSize`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextSize {
    /// Petite.
    Small,
    /// Normale.
    #[default]
    Normal,
    /// Grande.
    Large,
}

/// `display`. Colonnes and Couleurs come in later PRs of lot 6.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Display {
    /// `display.textSize`.
    #[serde(deserialize_with = "or_default")]
    pub text_size: TextSize,
}

/// The column a new tab sorts by (`panes.newTabSort.by`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewTabSortBy {
    /// Nom.
    #[default]
    Name,
    /// Ext.
    Ext,
    /// Date.
    Modified,
    /// Taille.
    Size,
}

/// How a new tab sorts (`panes.newTabSort`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewTabSort {
    /// The column.
    #[serde(deserialize_with = "or_default")]
    pub by: NewTabSortBy,
    /// Decreasing.
    #[serde(deserialize_with = "or_default")]
    pub desc: bool,
}

impl NewTabSort {
    /// As a tab's sort.
    pub fn spec(self) -> SortSpec {
        SortSpec {
            key: match self.by {
                NewTabSortBy::Name => SortKey::Name,
                NewTabSortBy::Ext => SortKey::Ext,
                NewTabSortBy::Modified => SortKey::Modified,
                NewTabSortBy::Size => SortKey::Size,
            },
            dir: if self.desc {
                SortDir::Desc
            } else {
                SortDir::Asc
            },
        }
    }
}

/// Where Ctrl T opens its tab (`panes.newTabPath`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewTabPath {
    /// On the same folder: a copy of the active tab (« Sur le même dossier »).
    #[default]
    Same,
    /// On the personal folder (« Sur le dossier personnel »).
    Home,
}

/// Where a new tab goes (`panes.newTabAt`), for every tab Hold opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewTabAt {
    /// Right of the active tab (« Après l'onglet actif »).
    #[default]
    AfterActive,
    /// After the last one (« À la fin »).
    End,
}

/// `panes`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Panes {
    /// The view of a new tab that is not a copy (`panes.newTabView`).
    #[serde(deserialize_with = "or_default")]
    pub new_tab_view: View,
    /// The sort of a new tab that is not a copy (`panes.newTabSort`).
    #[serde(deserialize_with = "or_default")]
    pub new_tab_sort: NewTabSort,
    /// `panes.newTabPath`.
    #[serde(deserialize_with = "or_default")]
    pub new_tab_path: NewTabPath,
    /// `panes.newTabAt`.
    #[serde(deserialize_with = "or_default")]
    pub new_tab_at: NewTabAt,
}

/// The program that shows the terminal (`commandLine.terminal.host`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminalHost {
    /// Terminal Windows (`wt.exe`).
    #[default]
    Wt,
    /// The Windows console.
    Console,
}

/// The shell the terminal runs (`commandLine.terminal.shell`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shell {
    /// PowerShell 7 (`pwsh.exe`).
    #[default]
    Pwsh,
    /// Windows PowerShell (`powershell.exe`).
    Powershell,
    /// Invite de commandes (`cmd.exe`).
    Cmd,
    /// A WSL distribution, named by `distro`.
    Wsl,
}

/// The terminal Ctrl Alt T opens (`commandLine.terminal`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Terminal {
    /// `host`.
    #[serde(deserialize_with = "or_default")]
    pub host: TerminalHost,
    /// `shell`.
    #[serde(deserialize_with = "or_default")]
    pub shell: Shell,
    /// The WSL distribution, with `shell: "wsl"`; none: WSL's default one, written `null`
    /// (left out, the merge would keep the one written before).
    #[serde(deserialize_with = "or_default")]
    pub distro: Option<String>,
}

/// `commandLine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommandLine {
    /// The command line shown under the panes (`commandLine.visible`).
    #[serde(deserialize_with = "true_or_default")]
    pub visible: bool,
    /// `commandLine.terminal`; `None` (`null`) until one is chosen: the default that is
    /// there then, Windows Terminal and PowerShell 7, else the console and Windows
    /// PowerShell, without any alert.
    #[serde(deserialize_with = "or_default")]
    pub terminal: Option<Terminal>,
}

impl Default for CommandLine {
    fn default() -> Self {
        Self {
            visible: true,
            terminal: None,
        }
    }
}

/// The lot 6 settings, written at the top level of `settings.json` beside the others.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    /// `theme`.
    #[serde(deserialize_with = "or_default")]
    pub theme: ThemeChoice,
    /// `accent`: `null` for Berth's under « Comme Berth », else coral.
    #[serde(deserialize_with = "or_default")]
    pub accent: Option<Accent>,
    /// `startup`.
    #[serde(deserialize_with = "or_default")]
    pub startup: Startup,
    /// `display`.
    #[serde(deserialize_with = "or_default")]
    pub display: Display,
    /// `panes`.
    #[serde(deserialize_with = "or_default")]
    pub panes: Panes,
    /// `commandLine`.
    #[serde(deserialize_with = "or_default")]
    pub command_line: CommandLine,
}

/// A value that does not read as `T` reads as its default.
fn or_default<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    d: D,
) -> Result<T, D::Error> {
    Ok(T::deserialize(Value::deserialize(d)?).unwrap_or_default())
}

fn true_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)?.as_bool().unwrap_or(true))
}

/// Whether `v` reads as `T` as written.
fn reads<T: serde::de::DeserializeOwned>(v: &Value) -> bool {
    T::deserialize(v).is_ok()
}

/// Whether a value reads as a setting's type.
type Reads = fn(&Value) -> bool;

/// The lot 6 settings a document holds and Hold cannot use as written: their path in the
/// file, and whether a value reads. An object read leniently is looked into: a typo in one
/// of its keys is noted by that key.
const LENIENT: &[(&str, Reads)] = &[
    ("theme", reads::<ThemeChoice>),
    ("accent", reads::<Option<Accent>>),
    ("startup", Value::is_object),
    ("startup.tabs", reads::<StartupTabs>),
    ("startup.panes", reads::<StartupPanes>),
    ("display", Value::is_object),
    ("display.textSize", reads::<TextSize>),
    ("panes", Value::is_object),
    ("panes.newTabView", reads::<View>),
    ("panes.newTabSort", Value::is_object),
    ("panes.newTabSort.by", reads::<NewTabSortBy>),
    ("panes.newTabSort.desc", Value::is_boolean),
    ("panes.newTabPath", reads::<NewTabPath>),
    ("panes.newTabAt", reads::<NewTabAt>),
    ("commandLine", Value::is_object),
    ("commandLine.visible", Value::is_boolean),
    ("commandLine.terminal", |v| v.is_null() || v.is_object()),
    ("commandLine.terminal.host", reads::<TerminalHost>),
    ("commandLine.terminal.shell", reads::<Shell>),
    ("commandLine.terminal.distro", |v| {
        v.is_null() || v.is_string()
    }),
    ("settingsWindow", |v| {
        v.is_null() || reads::<super::WindowPlace>(v)
    }),
];

/// The notes on the lot 6 settings of `document`, one per value not understood.
pub(super) fn notes(document: &Value) -> Vec<String> {
    LENIENT
        .iter()
        .filter_map(|(path, reads)| {
            let v = path.split('.').try_fold(document, |v, key| v.get(key))?;
            (!reads(v)).then(|| format!("{path}: {v} not understood, default used"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Rose is gone (jde, PR 5's additions): one written before takes the default, with a
    /// note.
    #[test]
    fn a_rose_accent_written_before_takes_the_default_with_a_note() {
        let v = json!({ "accent": "rose" });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.accent, None);
        assert_eq!(notes(&v), ["accent: \"rose\" not understood, default used"]);
    }

    #[test]
    fn every_setting_has_its_default() {
        let p: Prefs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(p, Prefs::default());
        assert_eq!(p.theme, ThemeChoice::Berth);
        assert_eq!(p.accent, None);
        assert_eq!(p.startup.tabs, StartupTabs::Restore);
        assert_eq!(p.startup.panes, StartupPanes::Last);
        assert_eq!(p.display.text_size, TextSize::Normal);
        assert_eq!(p.panes.new_tab_view, View::Details);
        assert_eq!(p.panes.new_tab_sort.spec(), SortSpec::default());
        assert_eq!(p.panes.new_tab_path, NewTabPath::Same);
        assert_eq!(p.panes.new_tab_at, NewTabAt::AfterActive);
        assert!(p.command_line.visible);
        assert_eq!(p.command_line.terminal, None, "the default that is there");
    }

    #[test]
    fn every_setting_reads_as_written() {
        let v = json!({
            "theme": "dark", "accent": "sage",
            "startup": { "tabs": "home", "panes": "two" },
            "display": { "textSize": "large" },
            "panes": { "newTabView": "icons", "newTabSort": { "by": "size", "desc": true },
                       "newTabPath": "home", "newTabAt": "end" },
            "commandLine": { "visible": false,
                             "terminal": { "host": "console", "shell": "wsl", "distro": "Ubuntu" } }
        });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.theme, ThemeChoice::Dark);
        assert_eq!(p.accent, Some(Accent::Sage));
        assert_eq!(p.startup.panes, StartupPanes::Two);
        assert_eq!(p.display.text_size, TextSize::Large);
        assert_eq!(
            p.panes.new_tab_sort.spec(),
            SortSpec {
                key: SortKey::Size,
                dir: SortDir::Desc
            }
        );
        assert_eq!(p.panes.new_tab_at, NewTabAt::End);
        assert!(!p.command_line.visible);
        assert_eq!(
            p.command_line.terminal.as_ref().unwrap().distro.as_deref(),
            Some("Ubuntu")
        );
        assert_eq!(serde_json::to_value(&p).unwrap(), v, "written back as read");
        assert!(notes(&v).is_empty());
    }

    #[test]
    fn a_value_not_understood_takes_its_default_with_a_note() {
        let v = json!({
            "theme": "sepia", "accent": "#ff0000",
            "startup": { "tabs": 3, "panes": "two" },
            "display": "big",
            "panes": { "newTabSort": { "by": "colour" } },
            "commandLine": { "visible": "yes", "terminal": { "shell": "fish" } }
        });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.theme, ThemeChoice::Berth);
        assert_eq!(p.accent, None);
        assert_eq!(p.startup.tabs, StartupTabs::Restore);
        assert_eq!(p.startup.panes, StartupPanes::Two, "its neighbour kept");
        assert_eq!(p.display.text_size, TextSize::Normal);
        assert_eq!(p.panes.new_tab_sort.by, NewTabSortBy::Name);
        assert!(p.command_line.visible);
        // (a terminal written, its shell not understood: that part takes its default)
        assert_eq!(p.command_line.terminal, Some(Terminal::default()));
        let notes = notes(&v);
        for path in [
            "theme",
            "accent",
            "startup.tabs",
            "display",
            "panes.newTabSort.by",
            "commandLine.visible",
            "commandLine.terminal.shell",
        ] {
            assert!(
                notes.iter().any(|n| n.starts_with(&format!("{path}:"))),
                "{path}: {notes:?}"
            );
        }
        assert_eq!(notes.len(), 7, "{notes:?}");
    }
}
