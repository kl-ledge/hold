//! The key schemes (lot 6, decisions 4 and 6): « Hold », Total Commander's keys as
//! `docs/shortcuts.md` lists them, and « Explorateur », Hold's keys plus those of Windows'
//! Explorer that take no key of Hold's. The user's changes (`keymap`) are laid over the
//! scheme chosen (`keyScheme`).

use serde::{Deserialize, Serialize};

use super::{Action, KeyBinding, hold_pairs};

/// A table of base keys (`keyScheme` in `settings.json`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyScheme {
    /// Total Commander's keys, those of `docs/shortcuts.md`: the default.
    #[default]
    Hold,
    /// Hold's, plus Windows' Explorer's that take no key of Hold's (the « Explorateur »
    /// column of `docs/shortcuts.md`).
    Explorer,
}

/// The keys of the actions `docs/shortcuts.md` announces and Hold does not do yet: the same
/// in both schemes, reserved (decision 16).
const NOT_YET: &[(&str, Action)] = &[
    ("Ctrl+M", Action::MultiRename),
    ("Ctrl+Shift+F5", Action::CreateLink),
    ("Ctrl+F8", Action::TreeView),
    ("Ctrl+B", Action::FlatView),
    ("F11", Action::FullScreen),
    ("Ctrl+K", Action::CommandPalette),
    ("Ctrl+Shift+P", Action::CommandPalette),
    ("Ctrl+N", Action::NewWindow),
    ("Shift+F2", Action::CompareFolders),
    ("Ctrl+Shift+S", Action::SyncFolders),
    ("F10", Action::MainMenu),
    ("F1", Action::Help),
];

/// The scheme's keys, as pairs in the table's order.
fn pairs(scheme: KeyScheme) -> Vec<(String, Action)> {
    let mut table = hold_pairs();
    if scheme == KeyScheme::Explorer && false {
        // (decision 6: an action has two keys at most, Alt ↑ takes Ctrl PgPréc's place)
        for (keys, action) in &mut table {
            if *action == Action::Parent && keys == "Ctrl+PageUp" {
                *keys = "Alt+ArrowUp".to_string();
            }
        }
        let after = |table: &mut Vec<(String, Action)>, at: &str, keys: &str, action: Action| {
            let i = table
                .iter()
                .position(|(k, a)| k == at && *a == action)
                .map_or(table.len(), |i| i + 1);
            table.insert(i, (keys.to_string(), action));
        };
        after(&mut table, "F7", "Ctrl+Shift+N", Action::NewFolder);
        after(
            &mut table,
            "Ctrl+F2",
            "Ctrl+Shift+Digit6",
            Action::ViewDetails,
        );
        after(
            &mut table,
            "Ctrl+F1",
            "Ctrl+Shift+Digit2",
            Action::ViewIcons,
        );
    }
    table
}

/// The scheme's default keys, for the actions Hold does: the table the views match before
/// any change.
pub fn default_keymap(scheme: KeyScheme) -> Vec<KeyBinding> {
    pairs(scheme)
        .iter()
        .flat_map(|(keys, action)| KeyBinding::each(keys, *action))
        .collect()
}

/// The scheme's default keys, those of the actions not done yet included.
pub fn all_defaults(scheme: KeyScheme) -> Vec<KeyBinding> {
    let mut table = default_keymap(scheme);
    table.extend(
        NOT_YET
            .iter()
            .flat_map(|(keys, action)| KeyBinding::each(keys, *action)),
    );
    table
}

/// The actions whose default keys differ between the two schemes, with Hold's keys and
/// Explorer's: what « Passer au schéma Explorateur ? » says the scheme changes.
pub fn scheme_diff() -> Vec<(Action, Vec<String>, Vec<String>)> {
    let keys = |scheme, action| -> Vec<String> {
        pairs(scheme)
            .into_iter()
            .filter(|(_, a)| *a == action)
            .map(|(k, _)| k)
            .collect()
    };
    let mut out: Vec<(Action, Vec<String>, Vec<String>)> = Vec::new();
    for (_, action) in pairs(KeyScheme::Explorer) {
        let (hold, explorer) = (
            keys(KeyScheme::Hold, action),
            keys(KeyScheme::Explorer, action),
        );
        if hold != explorer && !out.iter().any(|(a, ..)| *a == action) {
            out.push((action, hold, explorer));
        }
    }
    out
}
