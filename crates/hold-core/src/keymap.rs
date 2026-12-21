//! The actions a key can do, and the default keys (Total Commander's), as `docs/shortcuts.md`
//! lists them. The views translate a key into an action with this table, which the
//! snapshot carries, so that lot 6 can make keys editable without touching the views.

use serde::{Deserialize, Serialize};

/// What a key, a button or a menu does to the active pane. One per line of
/// `docs/shortcuts.md` (Page précédente / suivante is two, Alt 1…9 one with its number),
/// plus the cursor's arrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Enter: into a folder, open a file, `..` goes up.
    Open,
    /// Backspace, Ctrl PgUp: the parent folder, the cursor on the folder left.
    Parent,
    /// Alt ←: back in the tab's history.
    Back,
    /// Alt →: forward in the tab's history.
    Forward,
    /// Ctrl \: the drive's root.
    DriveRoot,
    /// Ctrl L, Alt D: the path line becomes a field.
    EditPath,
    /// Ctrl R, F2: list the folder again.
    Refresh,
    /// Home: the first row.
    First,
    /// End: the last row.
    Last,
    /// PgUp: a page up.
    PageUp,
    /// PgDn: a page down.
    PageDown,
    /// ↑: the row above.
    Up,
    /// ↓: the row below.
    Down,
    /// Ctrl T: a new tab on the same folder.
    TabNew,
    /// Ctrl ↑: the folder under the cursor in a new tab.
    TabOpenUnderCursor,
    /// Ctrl W: close the tab (not the last, not a locked one).
    TabClose,
    /// Ctrl Shift W: close the other tabs but the locked ones.
    TabCloseOthers,
    /// Ctrl Shift T: reopen the last tab closed.
    TabReopen,
    /// Ctrl Tab: the next tab.
    TabNext,
    /// Ctrl Shift Tab: the previous tab.
    TabPrev,
    /// Alt 1 to Alt 9: tab n, Alt 9 the last.
    TabGo(u8),
    /// Lock or unlock the tab (no key: the tab's menu).
    TabLock,
    /// Ctrl F2: the Details view.
    ViewDetails,
    /// Ctrl F1: the Icons view.
    ViewIcons,
    /// Ctrl F3: sort by name.
    SortName,
    /// Ctrl F4: sort by extension.
    SortExt,
    /// Ctrl F5: sort by date, newest first.
    SortDate,
    /// Ctrl F6: sort by size, biggest first.
    SortSize,
    /// Ctrl F7: the disk's order.
    SortNone,
    /// Ctrl Shift F3: the other direction.
    SortReverse,
    /// Ctrl H: show or hide hidden files, in every tab.
    ToggleHidden,
    /// Alt F4: quit Hold.
    Quit,
}

/// One key of the table: a combination and what it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBinding {
    /// The combination: modifiers in the order `Ctrl+Alt+Shift+`, then the key as
    /// `KeyboardEvent.key` names it, letters in upper case (`Ctrl+Shift+F3`, `Alt+ArrowLeft`,
    /// `Ctrl+\`, `Alt+1`).
    pub keys: String,
    /// What it does.
    pub action: Action,
}

/// Hold's default keys, Total Commander's, for the actions of lot 1.
pub fn default_keymap() -> Vec<KeyBinding> {
    use Action::*;
    let mut table: Vec<(String, Action)> = [
        ("Enter", Open),
        ("Backspace", Parent),
        ("Ctrl+PageUp", Parent),
        ("Alt+ArrowLeft", Back),
        ("Alt+ArrowRight", Forward),
        ("Ctrl+\\", DriveRoot),
        ("Ctrl+L", EditPath),
        ("Alt+D", EditPath),
        ("Home", First),
        ("End", Last),
        ("PageUp", PageUp),
        ("PageDown", PageDown),
        ("ArrowUp", Up),
        ("ArrowDown", Down),
        ("Ctrl+T", TabNew),
        ("Ctrl+ArrowUp", TabOpenUnderCursor),
        ("Ctrl+W", TabClose),
        ("Ctrl+Shift+W", TabCloseOthers),
        ("Ctrl+Shift+T", TabReopen),
        ("Ctrl+Tab", TabNext),
        ("Ctrl+Shift+Tab", TabPrev),
        ("Ctrl+F2", ViewDetails),
        ("Ctrl+F1", ViewIcons),
        ("Ctrl+F3", SortName),
        ("Ctrl+F4", SortExt),
        ("Ctrl+F5", SortDate),
        ("Ctrl+F6", SortSize),
        ("Ctrl+F7", SortNone),
        ("Ctrl+Shift+F3", SortReverse),
        ("Ctrl+H", ToggleHidden),
        ("Ctrl+R", Refresh),
        ("F2", Refresh),
        ("Alt+F4", Quit),
    ]
    .into_iter()
    .map(|(k, a)| (k.to_string(), a))
    .collect();
    table.extend((1..=9).map(|n| (format!("Alt+{n}"), TabGo(n))));
    table
        .into_iter()
        .map(|(keys, action)| KeyBinding { keys, action })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// The lines of `docs/shortcuts.md` lot 1 does, by their label, and their action.
    /// `PageUp` stands for the line « Page précédente / suivante » (its second key is
    /// `PageDown`'s); `TabGo(1)` for « Aller à l'onglet 1 à 9 ».
    const LOT_1: &[(&str, Action)] = &[
        ("Ouvrir le fichier ou entrer dans le dossier", Action::Open),
        ("Dossier parent", Action::Parent),
        ("Précédent dans l’historique", Action::Back),
        ("Suivant dans l’historique", Action::Forward),
        ("Racine du lecteur", Action::DriveRoot),
        ("Aller à la barre d’adresse", Action::EditPath),
        ("Première entrée", Action::First),
        ("Dernière entrée", Action::Last),
        ("Page précédente / suivante", Action::PageUp),
        ("Nouvel onglet", Action::TabNew),
        (
            "Ouvrir le dossier sous le curseur dans un onglet",
            Action::TabOpenUnderCursor,
        ),
        ("Fermer l’onglet", Action::TabClose),
        ("Fermer les autres onglets", Action::TabCloseOthers),
        ("Rouvrir l’onglet fermé", Action::TabReopen),
        ("Onglet suivant", Action::TabNext),
        ("Onglet précédent", Action::TabPrev),
        ("Aller à l’onglet 1 à 9", Action::TabGo(1)),
        ("Verrouiller l’onglet", Action::TabLock),
        ("Vue détails", Action::ViewDetails),
        ("Vue icônes", Action::ViewIcons),
        ("Trier par nom", Action::SortName),
        ("Trier par extension", Action::SortExt),
        ("Trier par date", Action::SortDate),
        ("Trier par taille", Action::SortSize),
        ("Sans tri", Action::SortNone),
        ("Inverser l’ordre du tri", Action::SortReverse),
        ("Afficher les fichiers cachés", Action::ToggleHidden),
        ("Actualiser", Action::Refresh),
        ("Quitter", Action::Quit),
    ];

    /// A key of `docs/shortcuts.md` (`Ctrl Maj F3`, `Retour arrière`) in the table's form.
    fn from_md(md: &str) -> String {
        let md = md.replace("Retour arrière", "Backspace");
        let mut mods = Vec::new();
        let mut key = String::new();
        for word in md.split(' ') {
            match word {
                "Ctrl" => mods.push("Ctrl"),
                "Alt" => mods.push("Alt"),
                "Maj" => mods.push("Shift"),
                other => {
                    key = match other {
                        "Entrée" => "Enter",
                        "PgPréc" => "PageUp",
                        "PgSuiv" => "PageDown",
                        "Début" => "Home",
                        "Fin" => "End",
                        "←" => "ArrowLeft",
                        "→" => "ArrowRight",
                        "↑" => "ArrowUp",
                        "↓" => "ArrowDown",
                        k => k,
                    }
                    .to_string()
                }
            }
        }
        let order = |m: &&str| ["Ctrl", "Alt", "Shift"].iter().position(|x| x == m);
        mods.sort_by_key(order);
        mods.iter().map(|m| format!("{m}+")).collect::<String>() + &key
    }

    /// The label and the keys of every line of the tables of `docs/shortcuts.md`.
    fn shortcuts_md() -> BTreeMap<String, Vec<String>> {
        let text = include_str!("../../../docs/shortcuts.md");
        let mut lines = BTreeMap::new();
        for line in text.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if cells.len() < 5 || cells[1] == "Action" || cells[1].starts_with("---") {
                continue;
            }
            let keys = cells[2..4]
                .iter()
                .filter(|c| !c.is_empty())
                .map(|c| c.trim_matches('`').to_string())
                .collect();
            lines.insert(cells[1].to_string(), keys);
        }
        lines
    }

    #[test]
    fn keymap_matches_shortcuts_md() {
        let md = shortcuts_md();
        let table = default_keymap();
        let keys_of = |a: Action| -> BTreeSet<String> {
            table
                .iter()
                .filter(|b| b.action == a)
                .map(|b| b.keys.clone())
                .collect()
        };
        let mut covered = BTreeSet::new();
        for &(label, action) in LOT_1 {
            let md_keys = md
                .get(label)
                .unwrap_or_else(|| panic!("« {label} » is not a line of docs/shortcuts.md"));
            let (actions, want): (Vec<Action>, Vec<BTreeSet<String>>) = match action {
                Action::PageUp => (
                    vec![Action::PageUp, Action::PageDown],
                    md_keys
                        .iter()
                        .map(|k| BTreeSet::from([from_md(k)]))
                        .collect(),
                ),
                Action::TabGo(_) => {
                    assert_eq!(md_keys, &["Alt 1…9"]);
                    (
                        (1..=9).map(Action::TabGo).collect(),
                        (1..=9)
                            .map(|n| BTreeSet::from([format!("Alt+{n}")]))
                            .collect(),
                    )
                }
                _ => (
                    vec![action],
                    vec![md_keys.iter().map(|k| from_md(k)).collect()],
                ),
            };
            for (a, want) in actions.into_iter().zip(want) {
                assert_eq!(keys_of(a), want, "{a:?}, « {label} »");
                covered.insert(format!("{a:?}"));
            }
        }
        // the cursor's arrows have no line: they are not an action one rebinds
        covered.extend(["Up".to_string(), "Down".to_string()]);
        for b in &table {
            assert!(
                covered.contains(&format!("{:?}", b.action)),
                "{b:?} has no line in docs/shortcuts.md"
            );
        }
    }

    #[test]
    fn no_combination_is_bound_twice() {
        let table = default_keymap();
        let keys: BTreeSet<_> = table.iter().map(|b| b.keys.as_str()).collect();
        assert_eq!(keys.len(), table.len());
    }

    #[test]
    fn actions_serialize_for_the_views() {
        assert_eq!(
            serde_json::to_string(&Action::SortReverse).unwrap(),
            r#""sortReverse""#
        );
        assert_eq!(
            serde_json::to_string(&Action::TabGo(3)).unwrap(),
            r#"{"tabGo":3}"#
        );
        let a: Action = serde_json::from_str(r#""tabOpenUnderCursor""#).unwrap();
        assert_eq!(a, Action::TabOpenUnderCursor);
    }
}
