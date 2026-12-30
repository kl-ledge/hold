//! The favourites (Ctrl D, the path line's star): a tree the settings keep as `favorites`, a
//! list of `{ "name", "path"?, "items"?, "unfolded"? }`. A favourite has a path, a group has
//! items, a row may have both; `unfolded` is a group left unfolded in the sidebar. Lot 2 edits it only by « Ajouter le dossier courant » and « Retirer des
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
    /// A group unfolded in the sidebar. Written on the group itself, so that it goes where the
    /// group goes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unfolded: bool,
}

impl Favorite {
    /// A favourite without a submenu.
    pub fn folder(name: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            path: Some(path.into()),
            items: None,
            unfolded: false,
        }
    }

    /// A group without a folder of its own.
    pub fn group(name: impl Into<String>, items: Vec<Favorite>) -> Self {
        Self {
            name: name.into(),
            path: None,
            items: Some(items),
            unfolded: false,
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
                unfolded: entry.get("unfolded") == Some(&Value::Bool(true)),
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

/// Where a row is in the settings' `favorites` as written: its index in each list, from the
/// first level down through `items`. Entries Hold cannot read count: they stay where they are.
pub type Address = Vec<usize>;

/// A row of the Favoris section of Paramètres, with its [`Address`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteRow {
    /// Where it is written.
    pub at: Address,
    /// Its name.
    pub name: String,
    /// Its folder, as written; `None` for a group.
    pub path: Option<String>,
    /// Its folder is not there (« introuvable »): known only once looked at, off the
    /// window's thread.
    pub missing: bool,
    /// Its rows, for a group; `None` for a favourite.
    pub items: Option<Vec<FavoriteRow>>,
}

/// The rows of `written` Hold can read, as [`read`] reads them, each with its address.
pub fn rows(written: &Value) -> Vec<FavoriteRow> {
    fn of(list: &[Value], at: &[usize]) -> Vec<FavoriteRow> {
        list.iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                let name = entry.get("name").and_then(Value::as_str)?;
                let mut here = at.to_vec();
                here.push(i);
                let items = match entry.get("items") {
                    Some(Value::Array(items)) => Some(of(items, &here)),
                    _ => None,
                };
                Some(FavoriteRow {
                    at: here,
                    name: name.to_string(),
                    path: entry.get("path").and_then(Value::as_str).map(String::from),
                    missing: false,
                    items,
                })
            })
            .collect()
    }
    match written {
        Value::Array(list) => of(list, &[]),
        _ => Vec::new(),
    }
}

/// Folds the group at `at` in the sidebar (`on`), or unfolds it; `at` counts the rows [`read`]
/// gives, as the bar does, not those written. Anything but a group changes nothing.
/// # Returns
/// Whether it was folded; `None` when there is no group there.
pub fn fold(written: &mut Value, at: &[usize], on: bool) -> Option<bool> {
    let tree = rows(written);
    let (&first, inner) = at.split_first()?;
    let row = inner.iter().try_fold(tree.get(first)?, |row, &i| {
        row.items.as_deref().and_then(|items| items.get(i))
    })?;
    let group = row_at(written, &row.at).filter(|row| is_group(row))?;
    let before = if on {
        group.remove("unfolded")
    } else {
        group.insert("unfolded".into(), Value::Bool(true))
    };
    Some(before != Some(Value::Bool(true)))
}

/// A change made in Paramètres › Favoris; rows are named by their [`Address`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum FavoriteEdit {
    /// F2: the row's name.
    Rename {
        /// The row.
        at: Address,
        /// Its new name; one that is empty once trimmed changes nothing.
        name: String,
    },
    /// The card's « Dossier »: the favourite's folder, as typed.
    SetPath {
        /// The row.
        at: Address,
        /// The folder; empty changes nothing.
        path: String,
    },
    /// Dragged, or `Alt ↑` `Alt ↓` `Alt →` `Alt ←`: the row goes into the group `to` (`[]`: the
    /// first level), before the row at `index` there as the list is now (its length: last).
    Move {
        /// The row.
        at: Address,
        /// The group it goes into.
        to: Address,
        /// Its place there.
        index: usize,
    },
    /// Suppr: the row, and a group's rows with it.
    Remove {
        /// The row.
        at: Address,
    },
    /// « Nouveau groupe »: an empty group named `name`, after the row `after` in its list
    /// (`None`: last of the first level).
    NewGroup {
        /// The row selected.
        after: Option<Address>,
        /// Its name, as typed (« Nouveau groupe » when nothing was).
        name: String,
    },
    /// « Ajouter un dossier… », « Ajouter le dossier du volet »: the folder `path`, named by its
    /// last segment, after the row `after` (`None`: last of the first level). A folder that is a
    /// favourite already is not added.
    Add {
        /// The folder.
        path: String,
        /// The row selected.
        after: Option<Address>,
    },
}

/// What a [`FavoriteEdit`] did, for the bottom line of Paramètres.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteDone {
    /// What happened.
    pub kind: FavoriteDoneKind,
    /// The row's name (a removed row's, a group's new name…).
    pub name: String,
    /// The row is a group.
    pub group: bool,
    /// Where the row is now (to select it); where it was, for a row removed.
    pub at: Address,
    /// For a row moved: the name of the group it went into; `None` on the first level.
    pub into: Option<String>,
    /// For a group: the favourites it holds, at every level (« Groupe retiré : Travail, avec
    /// 3 favoris. »); 0 for a favourite.
    pub count: usize,
}

/// The favourites (rows with a folder) of `row`'s items, at every level.
fn favourites_in(row: &Map<String, Value>) -> usize {
    rows(row.get("items").unwrap_or(&Value::Null))
        .iter()
        .map(|r| {
            fn count(r: &FavoriteRow) -> usize {
                usize::from(r.path.is_some())
                    + r.items
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .map(count)
                        .sum::<usize>()
            }
            count(r)
        })
        .sum()
}

/// What a [`FavoriteEdit`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FavoriteDoneKind {
    /// A folder added.
    Added,
    /// A row renamed.
    Renamed,
    /// A favourite's folder changed.
    PathChanged,
    /// A row moved.
    Moved,
    /// A row removed.
    Removed,
    /// A group made.
    GroupCreated,
    /// The folder is a favourite already: nothing changed (`at` is its row).
    Already,
}

/// The list at `group` (`[]`: the first level): `None` when there is none there.
fn list_at<'a>(written: &'a mut Value, group: &[usize]) -> Option<&'a mut Vec<Value>> {
    let mut list = written.as_array_mut()?;
    for &i in group {
        list = list.get_mut(i)?.get_mut("items")?.as_array_mut()?;
    }
    Some(list)
}

/// The row at `at`, readable (an object with a `name` text).
fn row_at<'a>(written: &'a mut Value, at: &[usize]) -> Option<&'a mut Map<String, Value>> {
    let (&last, group) = at.split_last()?;
    let row = list_at(written, group)?.get_mut(last)?.as_object_mut()?;
    row.get("name").and_then(Value::as_str)?;
    Some(row)
}

fn name_of(row: &Map<String, Value>) -> String {
    row.get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The address of the first row of `written` whose folder is `dir`, at any level.
fn find(written: &Value, dir: &Path, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Option<Address> {
    fn walk(
        rows: &[FavoriteRow],
        dir: &Path,
        resolve: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> Option<Address> {
        rows.iter().find_map(|r| {
            if opens(r.path.as_deref(), dir, resolve) {
                return Some(r.at.clone());
            }
            walk(r.items.as_deref().unwrap_or_default(), dir, resolve)
        })
    }
    walk(&rows(written), dir, resolve)
}

/// Where a new row goes: after `after` in its list, or last of the first level. `favorites`
/// absent becomes a list; written as something else than a list, nothing goes.
fn insert(written: &mut Value, after: Option<&[usize]>, row: Value) -> Option<Address> {
    if written.is_null() {
        *written = Value::Array(Vec::new());
    }
    let (group, index) = match after.and_then(|a| a.split_last()) {
        Some((&last, group)) if list_at(written, group).is_some_and(|l| last < l.len()) => {
            (group.to_vec(), last + 1)
        }
        _ => (Vec::new(), written.as_array()?.len()),
    };
    list_at(written, &group)?.insert(index, row);
    let mut at = group;
    at.push(index);
    Some(at)
}

/// Makes `edit` on the written list in place, keeping what Hold cannot read where it is.
/// `None`: nothing changed (a row no longer there, a name left empty, a group moved into
/// itself).
pub fn edit(
    written: &mut Value,
    edit: FavoriteEdit,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<FavoriteDone> {
    let done = |kind, row: &Map<String, Value>, at: Address| FavoriteDone {
        kind,
        name: name_of(row),
        group: is_group(row),
        at,
        into: None,
        count: favourites_in(row),
    };
    match edit {
        FavoriteEdit::Rename { at, name } => {
            let name = name.trim();
            let row = row_at(written, &at)?;
            if name.is_empty() {
                return None;
            }
            row.insert("name".into(), Value::String(name.into()));
            Some(done(FavoriteDoneKind::Renamed, row, at))
        }
        FavoriteEdit::SetPath { at, path } => {
            let path = path.trim();
            let row = row_at(written, &at)?;
            if path.is_empty() {
                return None;
            }
            row.insert("path".into(), Value::String(path.into()));
            Some(done(FavoriteDoneKind::PathChanged, row, at))
        }
        FavoriteEdit::Remove { at } => {
            let row = row_at(written, &at)?.clone();
            let (&last, group) = at.split_last()?;
            list_at(written, group)?.remove(last);
            Some(done(FavoriteDoneKind::Removed, &row, at))
        }
        FavoriteEdit::Move { at, to, index } => {
            // (into itself or one of its own groups: refused)
            if to.starts_with(&at) {
                return None;
            }
            row_at(written, &at)?;
            let before = written.clone();
            let (&last, group) = at.split_last()?;
            let row = list_at(written, group)?.remove(last);
            // (the group's address, and the place, as they are once the row is out)
            let mut to = to;
            let depth = group.len();
            if to.len() > depth && to.starts_with(group) && to[depth] > last {
                to[depth] -= 1;
            }
            let index = if to == group && index > last {
                index - 1
            } else {
                index
            };
            let into = if to.is_empty() {
                None
            } else {
                row_at(written, &to).map(|g| name_of(g))
            };
            let Some(list) = list_at(written, &to) else {
                *written = before;
                return None;
            };
            let index = index.min(list.len());
            list.insert(index, row);
            let mut now = to;
            now.push(index);
            let row = row_at(written, &now)?.clone();
            Some(FavoriteDone {
                into,
                ..done(FavoriteDoneKind::Moved, &row, now)
            })
        }
        FavoriteEdit::NewGroup { after, name } => {
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            let row = serde_json::json!({ "name": name, "items": [] });
            let at = insert(written, after.as_deref(), row)?;
            let row = row_at(written, &at)?.clone();
            Some(done(FavoriteDoneKind::GroupCreated, &row, at))
        }
        FavoriteEdit::Add { path, after } => {
            let dir = resolve(&path)?;
            if let Some(at) = find(written, &dir, resolve) {
                let row = row_at(written, &at)?.clone();
                return Some(done(FavoriteDoneKind::Already, &row, at));
            }
            let row = serde_json::json!({
                "name": path::title(&dir),
                "path": dir.to_string_lossy(),
            });
            let at = insert(written, after.as_deref(), row)?;
            let row = row_at(written, &at)?.clone();
            Some(done(FavoriteDoneKind::Added, &row, at))
        }
    }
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
                unfolded: false,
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
                    items: None,
                    unfolded: false,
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

    fn kept() -> Value {
        json!([
            "texte",
            {"name": "Projets", "items": [
                {"name": "berth", "path": "D:\\Projets\\berth"},
                {"path": "D:\\sans-nom"},
                {"name": "hold", "path": "D:\\Projets\\hold", "couleur": "rouge"}
            ]},
            {"name": "Documents", "path": "C:\\Users\\moi\\Documents"}
        ])
    }

    #[test]
    fn rows_carry_their_written_address() {
        let rows = rows(&kept());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].at, [1]);
        let items = rows[0].items.as_ref().unwrap();
        assert_eq!(
            items.iter().map(|r| r.at.clone()).collect::<Vec<_>>(),
            [vec![1, 0], vec![1, 2]]
        );
        assert_eq!(rows[1].at, [2]);
        assert_eq!(rows[1].items, None);
    }

    #[test]
    fn edits_keep_what_hold_cannot_read() {
        let mut value = kept();
        let renamed = edit(
            &mut value,
            FavoriteEdit::Rename {
                at: vec![1, 2],
                name: " Hold ".into(),
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(
            (renamed.kind, renamed.name.as_str()),
            (FavoriteDoneKind::Renamed, "Hold")
        );
        assert_eq!(
            value[1]["items"][2]["couleur"], "rouge",
            "its other keys stay"
        );
        assert_eq!(
            edit(
                &mut value,
                FavoriteEdit::Rename {
                    at: vec![1, 1],
                    name: "x".into()
                },
                &resolve
            ),
            None,
            "an entry not read is not a row"
        );
        assert_eq!(
            edit(
                &mut value,
                FavoriteEdit::Rename {
                    at: vec![2],
                    name: "  ".into()
                },
                &resolve
            ),
            None
        );
        let removed = edit(
            &mut value,
            FavoriteEdit::Remove { at: vec![1, 0] },
            &resolve,
        )
        .unwrap();
        assert_eq!(removed.name, "berth");
        assert_eq!(value[0], "texte");
        assert_eq!(value[1]["items"][0], json!({"path": "D:\\sans-nom"}));
        let set = edit(
            &mut value,
            FavoriteEdit::SetPath {
                at: vec![2],
                path: "%USERPROFILE%\\Docs".into(),
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(set.kind, FavoriteDoneKind::PathChanged);
        assert_eq!(value[2]["path"], "%USERPROFILE%\\Docs");
    }

    #[test]
    fn a_row_moves_into_a_group_and_out_of_it() {
        let mut value = kept();
        // Documents into Projets, last
        let moved = edit(
            &mut value,
            FavoriteEdit::Move {
                at: vec![2],
                to: vec![1],
                index: 3,
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(
            (moved.at.clone(), moved.into.as_deref()),
            (vec![1, 3], Some("Projets"))
        );
        assert_eq!(value[1]["items"][3]["name"], "Documents");
        assert_eq!(value.as_array().unwrap().len(), 2);
        // out of it, first of the first level
        let moved = edit(
            &mut value,
            FavoriteEdit::Move {
                at: vec![1, 3],
                to: vec![],
                index: 0,
            },
            &resolve,
        )
        .unwrap();
        assert_eq!((moved.at.clone(), moved.into), (vec![0], None));
        assert_eq!(value[0]["name"], "Documents");
        assert_eq!(value[1], "texte");
        // down one in its own list (Alt ↓): before the row after the next
        let moved = edit(
            &mut value,
            FavoriteEdit::Move {
                at: vec![0],
                to: vec![],
                index: 2,
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(moved.at, [1]);
        assert_eq!(value[0], "texte");
        // a group into itself: refused, nothing changed
        let before = value.clone();
        assert_eq!(
            edit(
                &mut value,
                FavoriteEdit::Move {
                    at: vec![2],
                    to: vec![2],
                    index: 0
                },
                &resolve
            ),
            None
        );
        assert_eq!(value, before);
        // a row of an earlier list moved into a later group: the group's address follows
        let mut value = json!([{"name": "a", "path": "D:\\a"}, {"name": "g", "items": []}]);
        let moved = edit(
            &mut value,
            FavoriteEdit::Move {
                at: vec![0],
                to: vec![1],
                index: 0,
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(moved.at, [0, 0]);
        assert_eq!(
            value,
            json!([{"name": "g", "items": [{"name": "a", "path": "D:\\a"}]}])
        );
    }

    #[test]
    fn new_groups_and_folders_go_after_the_selection() {
        let mut value = kept();
        let made = edit(
            &mut value,
            FavoriteEdit::NewGroup {
                after: Some(vec![1, 0]),
                name: "Nouveau groupe".into(),
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(
            (made.kind, made.at.clone(), made.group),
            (FavoriteDoneKind::GroupCreated, vec![1, 1], true)
        );
        assert_eq!(
            value[1]["items"][1],
            json!({"name": "Nouveau groupe", "items": []})
        );
        let added = edit(
            &mut value,
            FavoriteEdit::Add {
                path: r"E:\Sauvegarde\2026-12".into(),
                after: None,
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(
            (added.kind, added.name.as_str(), added.at.clone()),
            (FavoriteDoneKind::Added, "2026-12", vec![3])
        );
        let already = edit(
            &mut value,
            FavoriteEdit::Add {
                path: r"d:\projets\HOLD".into(),
                after: None,
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(
            (already.kind, already.name.as_str(), already.at.clone()),
            (FavoriteDoneKind::Already, "hold", vec![1, 3])
        );
        let mut value = Value::Null;
        let added = edit(
            &mut value,
            FavoriteEdit::Add {
                path: r"D:\x".into(),
                after: Some(vec![4]),
            },
            &resolve,
        )
        .unwrap();
        assert_eq!(added.at, [0]);
        assert_eq!(value, json!([{"name": "x", "path": "D:\\x"}]));
        let mut value = json!({"à la main": 1});
        assert_eq!(
            edit(
                &mut value,
                FavoriteEdit::NewGroup {
                    after: None,
                    name: "g".into()
                },
                &resolve
            ),
            None
        );
    }

    #[test]
    fn a_group_removed_says_how_many_favourites_went_with_it() {
        let mut value = json!([{"name": "Travail", "items": [
            {"name": "a", "path": "D:\\a"},
            {"name": "g", "items": [{"name": "b", "path": "D:\\b"}, {"name": "c", "path": "D:\\c"}]},
            "illisible"
        ]}]);
        let done = edit(&mut value, FavoriteEdit::Remove { at: vec![0] }, &resolve).unwrap();
        assert_eq!((done.group, done.count), (true, 3));
        let mut value = json!([{"name": "a", "path": "D:\\a"}]);
        let done = edit(&mut value, FavoriteEdit::Remove { at: vec![0] }, &resolve).unwrap();
        assert_eq!((done.group, done.count), (false, 0));
    }
}
