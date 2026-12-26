// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/duplicates.rs at 00303a5, adapted for Hold.

//! Les doublons (lot 8, PR 20), the part that reads nothing: files with the same content under
//! the folder measured by Utilisation du disque, found cheapest step first, each step only on
//! what the one before left (decision 31):
//!
//! 1. the same size, from the measured tree, without touching the disk ([`size_groups`]): a size
//!    no other file has rules a file out, and most files go there;
//! 2. the same first 64 Ko ([`HEAD`]), by a BLAKE3 hash, and the same file: two names of one
//!    file (hard links) are one file ([`merge_links`]);
//! 3. the same whole content, by a BLAKE3 hash of the whole file.
//!
//! Steps 2 and 3 read the disk: they are hold-engine's (`duplicates.rs`). Empty files and files
//! under the minimum size ([`DEFAULT_MIN`]) are left out. What Windows and the programs keep
//! ([`is_protected`]) is shown but never marked.

use std::collections::HashMap;
use std::hash::Hash;
use std::path::{Path, PathBuf};

use crate::disk_tree::DiskTree;

/// What the second step reads of each file.
pub const HEAD: u64 = 64 * 1024;

/// The minimum size by default: « 1 Mo », as the Size column counts (base 1024).
pub const DEFAULT_MIN: u64 = 1024 * 1024;

/// A file the tree lists, as the search starts with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Its full path.
    pub path: PathBuf,
    /// Its size in the tree.
    pub size: u64,
}

/// One copy of a group of identical files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dup {
    /// Its full path.
    pub path: PathBuf,
    /// Its last write time when it was read, in Unix milliseconds.
    pub modified_ms: i64,
    /// Other names (hard links) of this very file met by the search: not copies, and removing
    /// one name frees nothing.
    pub links: Vec<PathBuf>,
    /// Under a folder of Windows or of the programs ([`is_protected`]): never marked.
    pub protected: bool,
}

/// Files with the same content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The size of each copy.
    pub size: u64,
    /// The copies, the oldest first, then by path ([`order`]).
    pub files: Vec<Dup>,
}

impl Group {
    /// What sending the copies that may go to the bin would free, one copy always kept: a
    /// protected copy stays, and so does a copy with other names (removing one of its names
    /// frees nothing). When every copy may go, one of them is kept.
    pub fn wasted(&self) -> u64 {
        let free = self
            .files
            .iter()
            .filter(|d| d.links.is_empty() && !d.protected)
            .count() as u64;
        let keep = u64::from(free as usize == self.files.len());
        self.size * free.saturating_sub(keep)
    }

    /// The name of its first copy: « 4 exemplaires de IMG_2041.jpg ».
    pub fn name(&self) -> String {
        self.files
            .first()
            .and_then(|d| crate::path::file_name(&d.path))
            .unwrap_or_default()
            .to_string()
    }
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DupOutcome {
    /// The groups, the biggest waste first ([`order`]).
    pub groups: Vec<Group>,
    /// Files that shared a size with another but could not be compared: unreadable, changed
    /// or gone since the measure. OneDrive files online only are not counted: they are never
    /// read, by rule.
    pub skipped: u32,
    /// Arrêter, or the measure closed: the groups are empty.
    pub cancelled: bool,
}

/// What the search tells the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DupNews {
    /// « Lecture… 1,2 Go sur 8,4 Go ».
    Progress {
        /// Bytes read so far.
        done: u64,
        /// Bytes to read: the starts first, then the whole files that need it are added.
        total: u64,
    },
    /// It ended, always once, even stopped.
    Done(DupOutcome),
}

/// The files under `under` (a folder of `tree`, or its root) whose size another of them has
/// too, grouped by size. Files of `min` bytes or more count, never empty ones. Paths are made
/// only for those. `cancelled` is asked between folders: then nothing is given.
pub fn size_groups(
    tree: &DiskTree,
    under: u32,
    min: u64,
    cancelled: &dyn Fn() -> bool,
) -> Vec<Vec<Candidate>> {
    let min = min.max(1);
    let mut files = Vec::new();
    let mut stack = vec![under];
    while let Some(d) = stack.pop() {
        if cancelled() {
            return Vec::new();
        }
        if !tree.is_dir(d) {
            if tree.size(d) >= min {
                files.push(d);
            }
            continue;
        }
        for c in tree.children(d) {
            if tree.is_dir(c) {
                stack.push(c);
            } else if tree.size(c) >= min {
                files.push(c);
            }
        }
    }
    let mut by: HashMap<u64, Vec<u32>> = HashMap::new();
    for f in files {
        by.entry(tree.size(f)).or_default().push(f);
    }
    let mut groups: Vec<Vec<Candidate>> = by
        .into_iter()
        .filter(|(_, g)| g.len() > 1)
        .map(|(size, g)| {
            g.into_iter()
                .map(|f| Candidate {
                    path: tree.path(f),
                    size,
                })
                .collect()
        })
        .collect();
    // (the same order every time: the biggest first)
    groups.sort_by(|a, b| b[0].size.cmp(&a[0].size));
    groups
}

/// `group` split by `key`; keys that only one item has are dropped. The items keep their order
/// within a key.
pub fn split_by<T, K: Hash + Eq>(group: Vec<T>, key: impl Fn(&T) -> K) -> Vec<Vec<T>> {
    let mut at: HashMap<K, usize> = HashMap::new();
    let mut out: Vec<Vec<T>> = Vec::new();
    for t in group {
        let i = *at.entry(key(&t)).or_insert_with(|| {
            out.push(Vec::new());
            out.len() - 1
        });
        out[i].push(t);
    }
    out.retain(|g| g.len() > 1);
    out
}

/// Names of one file made one entry: the first name met stays, the others become its links.
/// `id` says who a file is on its volume (volume and file number).
pub fn merge_links<T, K: PartialEq>(
    group: Vec<T>,
    id: impl Fn(&T) -> K,
    path: impl Fn(T) -> PathBuf,
) -> Vec<(T, Vec<PathBuf>)> {
    let mut out: Vec<(T, Vec<PathBuf>)> = Vec::new();
    for r in group {
        match out.iter_mut().find(|(o, _)| id(o) == id(&r)) {
            Some((_, links)) => links.push(path(r)),
            None => out.push((r, Vec::new())),
        }
    }
    out
}

/// Groups by waste, biggest first; then by size and their smallest path, so that the order is
/// the same every time. The copies of a group go from the oldest to the newest (last write),
/// then by path, as the mockup draws them (scene 15).
pub fn order(groups: &mut [Group]) {
    for g in groups.iter_mut() {
        g.files.sort_by(|a, b| {
            a.modified_ms
                .cmp(&b.modified_ms)
                .then_with(|| a.path.cmp(&b.path))
        });
    }
    let smallest = |g: &Group| g.files.iter().map(|d| d.path.clone()).min();
    groups.sort_by(|a, b| {
        b.wasted()
            .cmp(&a.wasted())
            .then(b.size.cmp(&a.size))
            .then_with(|| smallest(a).cmp(&smallest(b)))
    });
}

/// A path to compare: lower case, `\` between names, no trailing one.
fn folded(p: &Path) -> String {
    p.to_string_lossy()
        .to_lowercase()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_string()
}

/// Whether `path` is in one of `roots`, the folders of Windows and of the programs as Windows
/// says where they are (`Windows`, `ProgramFiles`, `ProgramFilesX86`, decision 178): there a
/// copy is shown but never marked. Case does not matter, and `C:\WindowsApps-mine` is not in
/// `C:\Windows`. No path is written here: an empty `roots` protects nothing.
pub fn is_protected(path: &Path, roots: &[PathBuf]) -> bool {
    let p = folded(path);
    roots.iter().map(|r| folded(r)).any(|r| {
        !r.is_empty() && p.len() > r.len() && p.starts_with(&r) && p.as_bytes()[r.len()] == b'\\'
    })
}

#[cfg(test)]
#[path = "duplicates_tests.rs"]
mod tests;
