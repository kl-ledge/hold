//! The folders of the connections (spec `2026-12-29-hold-reglages-connexions-design.md`,
//! « Les dossiers »): paths separated by `/`, what making, renaming, moving and removing one
//! does, and where each folder went, for the connections to follow. Names are compared
//! without case.

use super::connection::{Field, FieldError};

/// What a new folder is called, numbered « (2) »… when taken.
const NEW_FOLDER: &str = "Nouveau dossier";

/// The folders of the connections, as paths (`Travail/Serveurs`): every parent is in the list,
/// a parent comes before its children, siblings in the order they were made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders(Vec<String>);

/// Where each folder went. `None`: out of any folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moved(Vec<(String, Option<String>)>);

impl Moved {
    /// Where `path` went; `None` when it did not move.
    pub fn of(&self, path: &str) -> Option<Option<&str>> {
        (self.0.iter())
            .find(|(from, _)| from == path)
            .map(|(_, to)| to.as_deref())
    }
}

impl Folders {
    /// The paths, in the order they are shown.
    pub fn all(&self) -> &[String] {
        &self.0
    }

    /// Adds `path` and its missing parents; its spelling as kept. `None`: no name in it.
    pub fn add(&mut self, path: &str) -> Option<String> {
        let mut kept: Option<String> = None;
        for name in path.split('/').map(str::trim).filter(|n| !n.is_empty()) {
            let wanted = join(kept.as_deref(), name);
            kept = Some(match spelled(&self.0, &wanted) {
                Some(known) => known.clone(),
                None => {
                    // after the last one inside its parent, else last
                    let at = (kept.as_deref())
                        .and_then(|p| self.0.iter().rposition(|f| is_within(f, p)))
                        .map_or(self.0.len(), |i| i + 1);
                    self.0.insert(at, wanted.clone());
                    wanted
                }
            });
        }
        kept
    }

    /// « Nouveau dossier » in `parent`, numbered when taken. An unknown parent: at the root.
    pub fn create(&mut self, parent: Option<&str>) -> String {
        let parent = parent.filter(|p| self.has(p));
        let path = join(parent, &self.free_name(parent, NEW_FOLDER));
        self.add(&path).expect("a name in it")
    }

    /// Renames `path`, what is inside it with it. An unknown folder: nothing moves.
    ///
    /// # Errors
    ///
    /// The refusal under « Dossier ».
    pub fn rename(&mut self, path: &str, name: &str) -> Result<Moved, FieldError> {
        let name = name.trim();
        let refuse = |text: &str| FieldError {
            field: Field::Group,
            text: text.to_string(),
        };
        if name.is_empty() {
            return Err(refuse("Indiquez un nom."));
        }
        if name.contains('/') {
            return Err(refuse("Un nom de dossier ne peut pas contenir /."));
        }
        if !self.has(path) {
            return Ok(Moved::default());
        }
        let to = join(parent_of(path), name);
        if spelled(&self.0, &to).is_some_and(|f| f != path) {
            return Err(refuse("Un dossier porte déjà ce nom."));
        }
        let moved = self.carried(path, Some(&to));
        self.rebuild(self.0.clone(), &moved);
        Ok(moved)
    }

    /// Moves `path` into `parent` (`None`: the root), last there, numbered when its name is
    /// taken. `None` when refused: unknown, into itself or a folder inside it, or already
    /// there.
    pub fn move_into(&mut self, path: &str, parent: Option<&str>) -> Option<Moved> {
        let known = self.has(path) && parent.is_none_or(|p| self.has(p));
        if !known || parent == parent_of(path) || parent.is_some_and(|p| is_within(p, path)) {
            return None;
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        let to = join(parent, &self.free_name(parent, name));
        let moved = self.carried(path, Some(&to));
        // what moved comes after what was there
        let (inside, mut order): (Vec<String>, Vec<String>) =
            (self.0.iter().cloned()).partition(|f| is_within(f, path));
        order.extend(inside);
        self.rebuild(order, &moved);
        Some(moved)
    }

    /// Removes `path`. Its folders go up to its parent, merged with those of the same name
    /// there.
    pub fn remove(&mut self, path: &str) -> Moved {
        if !self.has(path) {
            return Moved::default();
        }
        let moved = self.carried(path, parent_of(path));
        self.rebuild(self.0.clone(), &moved);
        moved
    }

    fn has(&self, path: &str) -> bool {
        self.0.iter().any(|f| f == path)
    }

    /// `name`, or the first free « name (2) », « name (3) »… in `parent`.
    fn free_name(&self, parent: Option<&str>, name: &str) -> String {
        (1..)
            .map(|n| match n {
                1 => name.to_string(),
                _ => format!("{name} ({n})"),
            })
            .find(|n| spelled(&self.0, &join(parent, n)).is_none())
            .expect("a free number")
    }

    /// Where `path` and what is inside it go when `path` becomes `to` (`None`: the root,
    /// `path` itself being then gone). A folder met there keeps its spelling.
    fn carried(&self, path: &str, to: Option<&str>) -> Moved {
        let staying: Vec<String> = (self.0.iter())
            .filter(|f| !is_within(f, path))
            .cloned()
            .collect();
        let moves = self.0.iter().filter(|f| is_within(f, path)).map(|from| {
            let mut new = to.map(String::from);
            for name in from[path.len()..].split('/').filter(|n| !n.is_empty()) {
                let wanted = join(new.as_deref(), name);
                new = Some(spelled(&staying, &wanted).cloned().unwrap_or(wanted));
            }
            (from.clone(), new)
        });
        Moved(moves.collect())
    }

    /// Makes the list again from `order`, each path where `moved` sends it: [`Self::add`]
    /// keeps a parent before its children and merges namesakes.
    fn rebuild(&mut self, order: Vec<String>, moved: &Moved) {
        self.0.clear();
        for path in order {
            match moved.of(&path) {
                Some(Some(to)) => self.add(to),
                Some(None) => None,
                None => self.add(&path),
            };
        }
    }
}

fn join(parent: Option<&str>, name: &str) -> String {
    match parent {
        Some(p) => format!("{p}/{name}"),
        None => name.to_string(),
    }
}

fn parent_of(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(parent, _)| parent)
}

/// Whether `path` is `folder` or inside it.
fn is_within(path: &str, folder: &str) -> bool {
    (path.strip_prefix(folder)).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The one of `folders` that is `path`, whatever the case.
fn spelled<'a>(folders: &'a [String], path: &str) -> Option<&'a String> {
    let wanted = path.to_lowercase();
    folders.iter().find(|f| f.to_lowercase() == wanted)
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
