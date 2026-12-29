// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/tags.rs at 3350e9a5's vendor copy, adapted for Hold.

//! The colour tags (lot 8, « Étiquettes »): six named colours whose names can change, put on
//! files by path and kept in `%APPDATA%\Hold\tags.json`, never in the files, `desktop.ini` or
//! the registry. A file renamed or moved by Hold keeps its tags ([`TagStore::moved`]); renamed
//! elsewhere, its tags point at nothing: [`TagStore::orphans`] counts them and
//! [`TagStore::forget`] removes them (« Les retirer »).
//!
//! [`load`] and [`save`] touch the disk: call them on a worker thread, never on the window's
//! thread nor under the state's lock. A damaged file is set aside (`tags.json.bad-<secs>`) and
//! the store starts empty; a write goes through a temporary file.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The version of `tags.json`.
pub const FILE_VERSION: u32 = 1;

/// One of the six colours, in the order of the « Étiquette » menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TagColor {
    /// « Rouge ».
    Red,
    /// « Orange ».
    Orange,
    /// « Jaune ».
    Yellow,
    /// « Vert ».
    Green,
    /// « Bleu ».
    Blue,
    /// « Violet ».
    Purple,
}

impl TagColor {
    /// The six, in the menu's order.
    pub const ALL: [TagColor; 6] = [
        TagColor::Red,
        TagColor::Orange,
        TagColor::Yellow,
        TagColor::Green,
        TagColor::Blue,
        TagColor::Purple,
    ];

    /// Its name until the user gives another: « Rouge »…
    pub fn default_name(self) -> &'static str {
        match self {
            TagColor::Red => "Rouge",
            TagColor::Orange => "Orange",
            TagColor::Yellow => "Jaune",
            TagColor::Green => "Vert",
            TagColor::Blue => "Bleu",
            TagColor::Purple => "Violet",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// A tagged path and its colours, in the menu's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tagged {
    /// The path as Hold last saw it spelled.
    pub path: PathBuf,
    /// Its colours, one each, in the menu's order.
    pub tags: Vec<TagColor>,
}

/// The tags, by path without case.
#[derive(Debug, Clone, Default)]
pub struct TagStore {
    /// The names given, by colour; `None` keeps the default one.
    names: [Option<String>; 6],
    items: BTreeMap<String, Tagged>,
    /// Changes when a name or a tag does: the store is to be written.
    revision: u64,
}

/// The key of a path: Windows reads names without case, either separator; a trailing separator
/// does not count, nor which of its two names the server of WSL is given.
fn key(p: &Path) -> String {
    let text = p.to_string_lossy().replace('/', "\\");
    let trimmed = text.trim_end_matches('\\');
    let trimmed = if trimmed.is_empty() { &*text } else { trimmed };
    let key = trimmed.to_lowercase();
    match key.strip_prefix(r"\\wsl$\") {
        Some(rest) => format!(r"\\wsl.localhost\{rest}"),
        None => key,
    }
}

/// `k` is `root` or a path under it.
fn is_at_or_under(k: &str, root: &str) -> bool {
    k == root
        || k.strip_prefix(root)
            .is_some_and(|rest| root.ends_with('\\') || rest.starts_with('\\'))
}

impl TagStore {
    /// Changes each time the store does: compared by the writer.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The name of `color`: the one given, or « Rouge »…
    pub fn name(&self, color: TagColor) -> &str {
        self.names[color.index()]
            .as_deref()
            .unwrap_or(color.default_name())
    }

    /// The six names, in the menu's order.
    pub fn names(&self) -> [String; 6] {
        TagColor::ALL.map(|c| self.name(c).to_owned())
    }

    /// Names `color` `text` (« Rouge » becomes « À relire »); an empty text, or the default
    /// name, gives the default name back.
    pub fn rename(&mut self, color: TagColor, text: &str) {
        let text = text.trim();
        let new = (!text.is_empty() && text != color.default_name()).then(|| text.to_owned());
        if self.names[color.index()] != new {
            self.names[color.index()] = new;
            self.revision += 1;
        }
    }

    /// `p`'s colours, in the menu's order; empty when it has none.
    pub fn tags_of(&self, p: &Path) -> &[TagColor] {
        self.items.get(&key(p)).map_or(&[], |t| &t.tags)
    }

    /// How many paths have a tag.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether no path has a tag.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// « Étiquette › <colour> » on `paths`: when every one has it already, it comes off them;
    /// otherwise every one gets it.
    pub fn toggle(&mut self, paths: &[PathBuf], color: TagColor) {
        if paths.is_empty() {
            return;
        }
        let all = paths.iter().all(|p| self.tags_of(p).contains(&color));
        for p in paths {
            let k = key(p);
            if all {
                if let Some(t) = self.items.get_mut(&k) {
                    t.tags.retain(|c| *c != color);
                    if t.tags.is_empty() {
                        self.items.remove(&k);
                    }
                }
            } else {
                let t = self.items.entry(k).or_insert_with(|| Tagged {
                    path: p.clone(),
                    tags: Vec::new(),
                });
                t.path.clone_from(p);
                if !t.tags.contains(&color) {
                    t.tags.push(color);
                    t.tags.sort();
                }
            }
        }
        self.revision += 1;
    }

    /// `paths` get the colours `add` and lose those of `remove`, the others stay. Gives how many
    /// it changed, and all those that had a colour, changed or not, as they were.
    pub fn change(
        &mut self,
        paths: &[PathBuf],
        add: &[TagColor],
        remove: &[TagColor],
    ) -> (usize, Vec<Tagged>) {
        let (mut changed, mut before) = (0, Vec::new());
        for p in paths {
            let had = self.tags_of(p).to_vec();
            let kept = |c: &TagColor| (had.contains(c) || add.contains(c)) && !remove.contains(c);
            let tags: Vec<TagColor> = TagColor::ALL.into_iter().filter(kept).collect();
            let path = p.clone();
            if tags != had {
                changed += 1;
                match tags.is_empty() {
                    true => self.items.remove(&key(p)),
                    false => self.items.insert(key(p), Tagged { path, tags }),
                };
            }
            if !had.is_empty() {
                before.push(Tagged {
                    path: p.clone(),
                    tags: had,
                });
            }
        }
        self.revision += u64::from(changed > 0);
        (changed, before)
    }

    /// What is tagged at `under` or in it (everywhere without it), with one of `colors` (any
    /// without one), by path.
    pub fn tagged<'a>(
        &'a self,
        under: Option<&Path>,
        colors: &'a [TagColor],
    ) -> impl Iterator<Item = &'a Tagged> {
        let root = under.map(key);
        (self.items.iter())
            .filter(move |(k, _)| root.as_ref().is_none_or(|root| is_at_or_under(k, root)))
            .map(|(_, t)| t)
            .filter(|t| colors.is_empty() || t.tags.iter().any(|c| colors.contains(c)))
    }

    /// « Étiquette › Sans étiquette » on `paths`: their colours come off.
    pub fn clear(&mut self, paths: &[PathBuf]) {
        let before = self.items.len();
        for p in paths {
            self.items.remove(&key(p));
        }
        if self.items.len() != before {
            self.revision += 1;
        }
    }

    /// Forgets `paths` and what is tagged under them: « Les retirer », or what was deleted.
    pub fn forget(&mut self, paths: &[PathBuf]) {
        let before = self.items.len();
        for p in paths {
            let root = key(p);
            self.items.retain(|k, _| !is_at_or_under(k, &root));
        }
        if self.items.len() != before {
            self.revision += 1;
        }
    }

    /// Hold renamed or moved `from` to `to`: its tags go along, and so do those of what is
    /// inside it, each keeping its own spelling below the new name. A stale item already at
    /// the new place keeps its colours too.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let from_key = key(from);
        let depth = from_key.split('\\').filter(|c| !c.is_empty()).count();
        let keys: Vec<String> = self
            .items
            .keys()
            .filter(|k| is_at_or_under(k, &from_key))
            .cloned()
            .collect();
        if keys.is_empty() {
            return;
        }
        let base = to
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_owned();
        for k in keys {
            let Some(mut v) = self.items.remove(&k) else {
                continue;
            };
            let spelled = v.path.to_string_lossy().into_owned();
            let inside: Vec<&str> = spelled
                .split(['\\', '/'])
                .filter(|c| !c.is_empty())
                .skip(depth)
                .collect();
            v.path = if inside.is_empty() {
                to.to_path_buf()
            } else {
                PathBuf::from(format!("{base}\\{}", inside.join("\\")))
            };
            let e = self.items.entry(key(&v.path)).or_insert_with(|| Tagged {
                path: v.path.clone(),
                tags: Vec::new(),
            });
            e.path = v.path;
            for t in v.tags {
                if !e.tags.contains(&t) {
                    e.tags.push(t);
                }
            }
            e.tags.sort();
        }
        self.revision += 1;
    }

    /// Every tagged path, as last spelled: what the orphan count checks.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.values().map(|t| t.path.clone()).collect()
    }

    /// The tagged paths `exists` does not find: « N étiquettes sur des fichiers introuvables ».
    /// `exists` touches the disk: call this on a worker thread.
    pub fn orphans(&self, exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
        self.items
            .values()
            .filter(|t| !exists(&t.path))
            .map(|t| t.path.clone())
            .collect()
    }

    /// What [`save`] writes.
    pub fn to_json(&self) -> Vec<u8> {
        let file = File {
            version: FILE_VERSION,
            names: TagColor::ALL
                .iter()
                .filter_map(|c| self.names[c.index()].clone().map(|n| (*c, n)))
                .collect(),
            items: self.items.values().cloned().collect(),
        };
        let mut out = serde_json::to_vec_pretty(&file).unwrap_or_default();
        out.push(b'\n');
        out
    }

    /// Reads [`Self::to_json`]'s form; `None` when damaged or of a newer version.
    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        let file: File = serde_json::from_slice(bytes).ok()?;
        if file.version > FILE_VERSION {
            return None;
        }
        let mut store = TagStore::default();
        for (c, n) in file.names {
            store.rename(c, &n);
        }
        for t in file.items {
            if t.tags.is_empty() {
                continue;
            }
            // (two spellings of one path join their colours)
            let e = store.items.entry(key(&t.path)).or_insert_with(|| Tagged {
                path: t.path.clone(),
                tags: Vec::new(),
            });
            for c in t.tags {
                if !e.tags.contains(&c) {
                    e.tags.push(c);
                }
            }
            e.tags.sort();
        }
        store.revision = 0;
        Some(store)
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    #[serde(default)]
    names: BTreeMap<TagColor, String>,
    #[serde(default)]
    items: Vec<Tagged>,
}

/// Reads the store at `path`: empty when there is no file; a damaged file is set aside beside it
/// (`<name>.bad-<secs>`), never written over, and the store starts empty. The note says what
/// happened, for the log.
pub fn load(path: &Path) -> (TagStore, Option<String>) {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return (TagStore::default(), None),
        Err(e) => {
            return (
                TagStore::default(),
                Some(format!("tags: {} unreadable: {e}", path.display())),
            );
        }
    };
    if let Some(store) = TagStore::from_json(&bytes) {
        return (store, None);
    }
    let note = match set_aside(path) {
        Ok(backup) => format!("tags: damaged, moved to {}", backup.display()),
        Err(e) => format!("tags: damaged and could not be moved aside: {e}"),
    };
    (TagStore::default(), Some(note))
}

/// Writes `json` ([`TagStore::to_json`]) to `path` through a temporary file.
///
/// # Errors
///
/// When the folder, the temporary file or the rename fails.
pub fn save(path: &Path, json: &[u8]) -> io::Result<()> {
    crate::settings::write_atomic(path, json)
}

/// Moves `path` to `<name>.bad-<secs>` beside it (another number if taken).
fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".bad-{}", crate::sizes_cache::now_secs()));
    let base = PathBuf::from(name);
    let mut backup = base.clone();
    let mut n = 1;
    while backup.exists() {
        let mut name = base.as_os_str().to_owned();
        name.push(format!("-{n}"));
        backup = PathBuf::from(name);
        n += 1;
    }
    std::fs::rename(path, &backup)?;
    Ok(backup)
}

#[cfg(test)]
#[path = "tags_tests.rs"]
mod tests;
