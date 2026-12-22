//! The favourites (Ctrl D, the path line's star): a tree the settings keep as `favorites`, a
//! list of `{ "name", "path"?, "items"? }`. A favourite has a path, a group has items, a row
//! may have both. Lot 2 edits it only by « Ajouter le dossier courant » and « Retirer des
//! favoris »; groups are written by hand in `settings.json` (`docs/shortcuts.md`).
//!
//! Like `keymap`, the settings keep the list as written: [`read`] takes what it can use and
//! says what it skipped, and [`add`] and [`remove`] change the written list in place, so that
//! an entry this Hold cannot read is neither an error nor lost.
//!
//! Nothing here touches the disk: a favourite's path is read with the caller's `resolve`
//! (variables expanded, then [`crate::path::clean`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::path;

/// A row of the favourites menu: a favourite (`path`), a group (`items`), or both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    /// What the menu shows.
    pub name: String,
    /// The folder it opens, as written (`%USERPROFILE%\Documents` is fine).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Its submenu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Favorite>>,
}

impl Favorite {
    /// A favourite without a submenu.
    pub fn folder(name: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            path: Some(path.into()),
            items: None,
        }
    }

    /// A group without a folder of its own.
    pub fn group(name: impl Into<String>, items: Vec<Favorite>) -> Self {
        Self {
            name: name.into(),
            path: None,
            items: Some(items),
        }
    }
}

/// The settings' `favorites` for `tree`.
pub fn written(tree: &[Favorite]) -> Value {
    serde_json::to_value(tree).unwrap_or_else(|_| Value::Array(Vec::new()))
}

/// The rows of the settings' `favorites`, as written. An entry that is not an object with a
/// `name` text is skipped; a `path` that is not a text and `items` that are not a list are
/// left out of their row. `null` (absent) is no favourite.
/// # Returns
/// The tree, and one line for each thing skipped, for the log.
pub fn read(value: &Value) -> (Vec<Favorite>, Vec<String>) {
    let mut notes = Vec::new();
    let tree = match value {
        Value::Null => Vec::new(),
        Value::Array(list) => read_list(list, &mut notes),
        other => {
            notes.push(format!("favorites is not a list, left out: {other}"));
            Vec::new()
        }
    };
    (tree, notes)
}

fn read_list(list: &[Value], notes: &mut Vec<String>) -> Vec<Favorite> {
    list.iter()
        .filter_map(|entry| {
            let Some(name) = entry.get("name").and_then(Value::as_str) else {
                notes.push(format!("no name, entry skipped: {entry}"));
                return None;
            };
            let path = match entry.get("path") {
                None | Some(Value::Null) => None,
                Some(Value::String(p)) => Some(p.clone()),
                Some(other) => {
                    notes.push(format!(
                        "path of « {name} » is not a text, left out: {other}"
                    ));
                    None
                }
            };
            let items = match entry.get("items") {
                None | Some(Value::Null) => None,
                Some(Value::Array(items)) => Some(read_list(items, notes)),
                Some(other) => {
                    notes.push(format!(
                        "items of « {name} » is not a list, left out: {other}"
                    ));
                    None
                }
            };
            Some(Favorite {
                name: name.to_string(),
                path,
                items,
            })
        })
        .collect()
}

/// The letters the first level of the menu keeps for its own rows: `a` « Ajouter le dossier
/// courant », `r` « Retirer des favoris ».
pub const RESERVED: [char; 2] = ['a', 'r'];

/// The letter each name of one level of the menu underlines: its first letter that no row
/// above it took, and none of `reserved`; compared without case, digits and signs skipped.
/// `None` when every letter of the name is taken. The letter is given as its index among the
/// name's characters.
pub fn accelerators<'a>(
    names: impl IntoIterator<Item = &'a str>,
    reserved: &[char],
) -> Vec<Option<usize>> {
    let mut taken: Vec<String> = reserved
        .iter()
        .map(|c| c.to_lowercase().collect())
        .collect();
    names
        .into_iter()
        .map(|name| {
            let found = name.chars().enumerate().find_map(|(i, c)| {
                let key: String = c.to_lowercase().collect();
                (c.is_alphabetic() && !taken.contains(&key)).then_some((i, key))
            });
            found.map(|(i, key)| {
                taken.push(key);
                i
            })
        })
        .collect()
}

/// Whether `dir` is the folder of a row of `tree`, at any level.
pub fn contains(tree: &[Favorite], dir: &Path, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> bool {
    tree.iter().any(|f| {
        opens(f.path.as_deref(), dir, resolve)
            || f.items
                .as_deref()
                .is_some_and(|items| contains(items, dir, resolve))
    })
}

/// Whether a row of path `path` opens `dir`.
fn opens(path: Option<&str>, dir: &Path, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> bool {
    path.and_then(resolve).is_some_and(|p| path::same(&p, dir))
}

/// « Ajouter le dossier courant »: `dir` at the end of the first level of the written list,
/// named by its last segment (`D:` for a root). Returns whether it was added: nothing changes
/// when it is a favourite already, nor when `favorites` was written by hand as something else
/// than a list (it is kept as written; [`read`] notes it for the log at the start). No
/// `favorites` at all becomes a list.
pub fn add(written: &mut Value, dir: &Path, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> bool {
    if contains(&read(written).0, dir, resolve) {
        return false;
    }
    let row = serde_json::json!({
        "name": path::title(dir),
        "path": dir.to_string_lossy(),
    });
    match written {
        Value::Array(list) => list.push(row),
        Value::Null => *written = Value::Array(vec![row]),
        _ => return false,
    }
    true
}

/// « Retirer des favoris »: every row of the written list that opens `dir`, at any level,
/// stops opening it. A favourite goes; a row that is also a group keeps its submenu, as a
/// group. What else the rows hold is kept as written.
pub fn remove(written: &mut Value, dir: &Path, resolve: &dyn Fn(&str) -> Option<PathBuf>) {
    let Value::Array(list) = written else {
        return;
    };
    list.retain_mut(|entry| {
        let Value::Object(row) = entry else {
            return true;
        };
        if let Some(items) = row.get_mut("items") {
            remove(items, dir, resolve);
        }
        if !opens(row.get("path").and_then(Value::as_str), dir, resolve) {
            return true;
        }
        row.remove("path");
        is_group(row)
    });
}

fn is_group(row: &Map<String, Value>) -> bool {
    row.get("items").is_some_and(Value::is_array)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn resolve(text: &str) -> Option<PathBuf> {
        path::clean(text)
    }

    fn tree() -> Vec<Favorite> {
        vec![
            Favorite::group(
                "Projets",
                vec![
                    Favorite::folder("berth", r"D:\Projets\berth"),
                    Favorite::folder("hold", r"D:\Projets\hold"),
                ],
            ),
            Favorite {
                name: "Travail".into(),
                path: Some(r"W:\equipe".into()),
                items: Some(vec![Favorite::group(
                    "Recette",
                    vec![Favorite::folder("lot 2", r"X:\recette\lot-2")],
                )]),
            },
            Favorite::folder("Documents", r"C:\Users\moi\Documents"),
        ]
    }

    #[test]
    fn a_tree_reads_favourites_groups_and_rows_that_are_both() {
        let value = json!([
            {"name": "Projets", "items": [{"name": "berth", "path": "D:\\Projets\\berth"}]},
            {"name": "Travail", "path": "W:\\equipe", "items": []},
            {"name": "Documents", "path": "C:\\Users\\moi\\Documents"}
        ]);
        let (read, notes) = read(&value);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(read[0].path, None);
        assert_eq!(read[0].items.as_ref().unwrap()[0].name, "berth");
        assert_eq!(read[1].path.as_deref(), Some(r"W:\equipe"));
        assert_eq!(read[1].items, Some(vec![]));
        assert_eq!(read[2].items, None);
        // written as it was read: no `null` for what a row lacks
        assert_eq!(written(&read), value);
    }

    #[test]
    fn what_cannot_be_read_is_skipped_and_said() {
        let (tree, notes) = read(&json!([
            {"name": "ok", "path": "D:\\ok"},
            {"path": "D:\\sans-nom"},
            "texte",
            {"name": "g", "path": 3, "items": [{"name": 4}, {"name": "in", "path": "E:\\in"}]},
            {"name": "h", "items": "non"}
        ]));
        assert_eq!(
            tree,
            [
                Favorite::folder("ok", r"D:\ok"),
                Favorite::group("g", vec![Favorite::folder("in", r"E:\in")]),
                Favorite {
                    name: "h".into(),
                    path: None,
                    items: None
                },
            ]
        );
        assert_eq!(notes.len(), 5, "{notes:?}");
        let (tree, notes) = read(&json!({"name": "x"}));
        assert!(tree.is_empty());
        assert_eq!(notes.len(), 1);
        assert_eq!(read(&Value::Null), (Vec::new(), Vec::new()));
    }

    #[test]
    fn the_underlined_letter_is_the_first_free_one_a_and_r_kept() {
        let names = [
            "Projets", "Pro", "Applis", "Recettes", "Images", "pi", "2026-12",
        ];
        assert_eq!(
            accelerators(names, &RESERVED),
            [Some(0), Some(2), Some(3), Some(1), Some(0), None, None]
        );
        // a submenu keeps no letter for itself
        assert_eq!(accelerators(["Applis", "Recette"], &[]), [Some(0), Some(0)]);
        // without case; accents are letters of their own
        assert_eq!(
            accelerators(["Été", "été", "ÉTÉ"], &[]),
            [Some(0), Some(1), None]
        );
    }

    #[test]
    fn contains_looks_at_every_level_without_case() {
        let tree = tree();
        assert!(contains(&tree, Path::new(r"d:\projets\BERTH"), &resolve));
        assert!(contains(&tree, Path::new(r"W:\equipe"), &resolve));
        assert!(contains(&tree, Path::new(r"X:\recette\lot-2"), &resolve));
        assert!(!contains(&tree, Path::new(r"D:\Projets"), &resolve));
    }

    #[test]
    fn add_puts_the_folder_last_on_the_first_level_named_by_its_last_segment() {
        let mut value = written(&tree());
        add(&mut value, Path::new(r"E:\Sauvegarde\2026-12"), &resolve);
        let (tree, _) = read(&value);
        assert_eq!(
            tree.last(),
            Some(&Favorite::folder("2026-12", r"E:\Sauvegarde\2026-12"))
        );
        add(&mut value, Path::new(r"D:\"), &resolve);
        assert_eq!(read(&value).0.last(), Some(&Favorite::folder("D:", r"D:\")));
        let len = read(&value).0.len();
        add(&mut value, Path::new(r"D:\Projets\berth"), &resolve);
        assert_eq!(
            read(&value).0.len(),
            len,
            "a favourite already is not added twice"
        );
        // to nothing
        let mut value = Value::Null;
        add(&mut value, Path::new(r"D:\x"), &resolve);
        assert_eq!(value, json!([{"name": "x", "path": "D:\\x"}]));
        // to something written by hand that is not a list: refused, kept as written
        let mut value = json!({"Projets": "D:\\Projets"});
        assert!(!add(&mut value, Path::new(r"D:\x"), &resolve));
        assert_eq!(value, json!({"Projets": "D:\\Projets"}));
    }

    #[test]
    fn remove_takes_the_folder_away_and_keeps_a_group_s_items() {
        let mut value = written(&tree());
        remove(&mut value, Path::new(r"d:\projets\berth"), &resolve);
        let (tree, _) = read(&value);
        assert_eq!(
            tree[0].items.as_ref().unwrap(),
            &[Favorite::folder("hold", r"D:\Projets\hold")]
        );
        remove(&mut value, Path::new(r"W:\equipe"), &resolve);
        let (tree, _) = read(&value);
        assert_eq!(tree[1].name, "Travail");
        assert_eq!(tree[1].path, None, "the row stays, as a group");
        assert_eq!(tree[1].items.as_ref().unwrap().len(), 1);
        remove(&mut value, Path::new(r"C:\Users\moi\Documents"), &resolve);
        let (tree, _) = read(&value);
        assert_eq!(tree.len(), 2);
        assert!(!contains(
            &tree,
            Path::new(r"C:\Users\moi\Documents"),
            &resolve
        ));
    }

    #[test]
    fn add_and_remove_keep_what_hold_cannot_read() {
        let mut value = json!([
            "texte",
            {"name": "ok", "path": "D:\\ok", "couleur": "rouge"},
            {"path": "D:\\sans-nom"}
        ]);
        add(&mut value, Path::new(r"E:\neuf"), &resolve);
        assert_eq!(value[0], "texte");
        assert_eq!(value[2], json!({"path": "D:\\sans-nom"}));
        assert_eq!(value[3], json!({"name": "neuf", "path": "E:\\neuf"}));
        remove(&mut value, Path::new(r"E:\neuf"), &resolve);
        assert_eq!(value.as_array().unwrap().len(), 3);
        assert_eq!(value[1]["couleur"], "rouge");
    }
}
