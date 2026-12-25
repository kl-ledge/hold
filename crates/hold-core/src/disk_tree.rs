// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/diskusage.rs at 00303a5, adapted for Hold.

//! The tree of a measured folder (Utilisation du disque, Ctrl Maj U): every file and folder
//! below it, with each folder's total, in a few flat arrays (about 50 bytes an entry: a
//! million files take less than 60 Mo). It stays in memory while the pane is open, for the
//! duplicates to come.
//!
//! Hold keeps the file sizes only, as the Size column does: the size on the disk (clusters,
//! compression) is not shown in this lot, so rustyfiles' `Metric::OnDisk` and cluster sizes
//! are left out. Folders are counted too, for « 12 480 fichiers, 312 dossiers ».
//!
//! The walk (hold-engine) lists one folder at a time into a [`Chunk`]: each listing reserves a
//! run of ids, a child's id is always above its parent's, and [`DiskTree::assemble`] lays the
//! chunks out and adds the totals up in one pass backwards.

use std::ops::Range;
use std::path::{Path, PathBuf};

const DIR: u8 = 1;
/// No parent: the root, or an id a stopped walk reserved and never filled.
const NONE: u32 = u32::MAX;

/// One entry of a listing, as the walk found it. Links (symbolic, junctions) are left out by
/// the walk: neither followed nor counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Its name in the folder.
    pub name: String,
    /// What the file holds; 0 for a folder.
    pub size: u64,
    /// A folder, to be listed in turn.
    pub dir: bool,
}

/// One listed folder, waiting to be laid out: its entries take ids `base..base + len`.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// The id of its first entry.
    pub base: u32,
    /// The id of the folder listed.
    pub parent: u32,
    names: Vec<u8>,
    lens: Vec<u16>,
    sizes: Vec<u64>,
    flags: Vec<u8>,
}

impl Chunk {
    /// The listing of folder `parent`, whose entries were given ids from `base`.
    pub fn new(base: u32, parent: u32, entries: &[Listed]) -> Chunk {
        let mut c = Chunk {
            base,
            parent,
            names: Vec::new(),
            lens: Vec::with_capacity(entries.len()),
            sizes: Vec::with_capacity(entries.len()),
            flags: Vec::with_capacity(entries.len()),
        };
        for e in entries {
            // (a name is at most 255 UTF-16 units, far below u16::MAX bytes; cut on a char)
            let mut end = e.name.len().min(u16::MAX as usize);
            while !e.name.is_char_boundary(end) {
                end -= 1;
            }
            c.lens.push(end as u16);
            c.names.extend_from_slice(&e.name.as_bytes()[..end]);
            c.sizes.push(if e.dir { 0 } else { e.size });
            c.flags.push(if e.dir { DIR } else { 0 });
        }
        c
    }

    /// Its entries: the ids it takes.
    pub fn len(&self) -> usize {
        self.lens.len()
    }

    /// An empty folder.
    pub fn is_empty(&self) -> bool {
        self.lens.is_empty()
    }
}

/// What the walk could not count, said under the map.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Uncounted {
    /// Folders that could not be listed (access denied, unplugged): counted for 0.
    pub unreadable: u32,
    /// OneDrive files online only: counted by their size, never read.
    pub online_only: u32,
}

/// An entry of the folder measured, while the walk goes on: the map fills as they finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopEntry {
    /// Its name.
    pub name: String,
    /// What was found in it so far; a file's size.
    pub size: u64,
    /// Files found in it so far; 1 for a file.
    pub files: u32,
    /// A folder.
    pub dir: bool,
    /// Walked to its end (a file always is).
    pub done: bool,
}

/// Where the walk stands, at most ten times a second.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageProgress {
    /// Files found so far: « Mesure… 4 200 fichiers ».
    pub files: u64,
    /// What could not be counted so far.
    pub uncounted: Uncounted,
    /// The folder's own entries, in the listing's order.
    pub top: Vec<TopEntry>,
}

/// What the walk tells the state.
#[derive(Debug, Clone)]
pub enum UsageNews {
    /// It goes on.
    Progress(UsageProgress),
    /// It ended, finished or stopped ([`DiskTree::stopped`]). `gone`: the drive went away
    /// (« F: a été débranché. »), and the tree holds what was found before.
    Done {
        /// The tree, kept while the pane is open.
        tree: std::sync::Arc<DiskTree>,
        /// The drive was unplugged during the walk.
        gone: bool,
    },
}

/// The measured tree. Id 0 is the folder measured.
#[derive(Debug, Clone)]
pub struct DiskTree {
    root: PathBuf,
    parent: Vec<u32>,
    name_off: Vec<u32>,
    name_len: Vec<u16>,
    size: Vec<u64>,
    /// A folder's place in the folder-only arrays below; `NONE` for files, which need
    /// neither totals nor a child range.
    slot: Vec<u32>,
    /// Per folder (by slot): files and folders below, children `first..first + count`.
    dir_files: Vec<u32>,
    dir_dirs: Vec<u32>,
    dir_first: Vec<u32>,
    dir_count: Vec<u32>,
    flags: Vec<u8>,
    names: Vec<u8>,
    uncounted: Uncounted,
    stopped: bool,
}

impl DiskTree {
    /// Lays the listed folders out. `total` is the number of ids reserved, the root's
    /// included; `stopped`: the walk was stopped, and the tree holds what it had found.
    pub fn assemble(
        root: &Path,
        total: usize,
        mut chunks: Vec<Chunk>,
        uncounted: Uncounted,
        stopped: bool,
    ) -> DiskTree {
        let total = total.max(1);
        chunks.sort_unstable_by_key(|c| c.base);
        let dirs = 1 + chunks
            .iter()
            .map(|c| c.flags.iter().filter(|&&f| f & DIR != 0).count())
            .sum::<usize>();
        let mut t = DiskTree {
            root: root.to_path_buf(),
            parent: vec![NONE; total],
            name_off: vec![0; total],
            name_len: vec![0; total],
            size: vec![0; total],
            slot: vec![NONE; total],
            dir_files: Vec::with_capacity(dirs),
            dir_dirs: Vec::with_capacity(dirs),
            dir_first: Vec::with_capacity(dirs),
            dir_count: Vec::with_capacity(dirs),
            flags: vec![0; total],
            names: Vec::with_capacity(chunks.iter().map(|c| c.names.len()).sum()),
            uncounted,
            stopped,
        };
        t.flags[0] = DIR;
        t.new_slot(0);
        // chunks in id order: a folder's own entry (in its parent's listing) is laid out, and
        // gets its slot, before its own listing comes
        for c in chunks {
            let Some(&ps) = t.slot.get(c.parent as usize) else {
                continue;
            };
            if ps == NONE || c.base as usize + c.len() > total {
                continue;
            }
            let ps = ps as usize;
            t.dir_count[ps] = c.len() as u32;
            t.dir_first[ps] = c.base;
            let mut off = 0usize;
            for (k, (&len, &f)) in c.lens.iter().zip(&c.flags).enumerate() {
                let i = c.base as usize + k;
                t.parent[i] = c.parent;
                t.name_off[i] = t.names.len() as u32;
                t.name_len[i] = len;
                t.flags[i] = f;
                t.names.extend_from_slice(&c.names[off..off + len as usize]);
                off += len as usize;
                if f & DIR == 0 {
                    t.size[i] = c.sizes[k];
                } else {
                    t.new_slot(i as u32);
                }
            }
        }
        // a child's id is always above its parent's: one pass backwards adds everything up
        for i in (1..total).rev() {
            let p = t.parent[i];
            if p == NONE {
                continue;
            }
            let ps = t.slot[p as usize] as usize;
            let (size, files, dirs) = (t.size[i], t.files(i as u32), t.folders(i as u32));
            let is_dir = u32::from(t.flags[i] & DIR != 0);
            t.size[p as usize] += size;
            t.dir_files[ps] = t.dir_files[ps].saturating_add(files);
            t.dir_dirs[ps] = t.dir_dirs[ps].saturating_add(dirs + is_dir);
        }
        t
    }

    fn new_slot(&mut self, i: u32) {
        self.slot[i as usize] = self.dir_files.len() as u32;
        self.dir_files.push(0);
        self.dir_dirs.push(0);
        self.dir_first.push(0);
        self.dir_count.push(0);
    }

    fn folder(&self, i: u32) -> Option<usize> {
        match self.slot.get(i as usize) {
            Some(&s) if s != NONE => Some(s as usize),
            _ => None,
        }
    }

    /// The folder measured, id 0.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The ids reserved, unfilled ones of a stopped walk included.
    pub fn len(&self) -> usize {
        self.parent.len()
    }

    /// Nothing below the folder measured.
    pub fn is_empty(&self) -> bool {
        self.len() <= 1
    }

    /// What the walk could not count.
    pub fn uncounted(&self) -> Uncounted {
        self.uncounted
    }

    /// The walk was stopped: the totals are what it had found.
    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// An entry's name; empty for the root and for an id never filled.
    pub fn name(&self, i: u32) -> &str {
        let (Some(&off), Some(&len)) =
            (self.name_off.get(i as usize), self.name_len.get(i as usize))
        else {
            return "";
        };
        let (off, len) = (off as usize, len as usize);
        std::str::from_utf8(&self.names[off..off + len]).unwrap_or("")
    }

    /// A folder (the root is one).
    pub fn is_dir(&self, i: u32) -> bool {
        self.flags.get(i as usize).is_some_and(|f| f & DIR != 0)
    }

    /// The folder holding an entry; `None` for the root and for an id never filled.
    pub fn parent(&self, i: u32) -> Option<u32> {
        match self.parent.get(i as usize) {
            Some(&p) if p != NONE => Some(p),
            _ => None,
        }
    }

    /// A file's size, a folder's total.
    pub fn size(&self, i: u32) -> u64 {
        self.size.get(i as usize).copied().unwrap_or(0)
    }

    /// Files below a folder; 1 for a file.
    pub fn files(&self, i: u32) -> u32 {
        match self.folder(i) {
            Some(s) => self.dir_files[s],
            None => 1,
        }
    }

    /// Folders below a folder, at every depth; 0 for a file.
    pub fn folders(&self, i: u32) -> u32 {
        self.folder(i).map_or(0, |s| self.dir_dirs[s])
    }

    /// The ids of a folder's entries; empty for a file or a folder not listed.
    pub fn children(&self, i: u32) -> Range<u32> {
        match self.folder(i) {
            Some(s) => self.dir_first[s]..self.dir_first[s] + self.dir_count[s],
            None => 0..0,
        }
    }

    /// A folder's entries, the biggest first; same size: by name, as the list shows them.
    pub fn sorted_children(&self, i: u32) -> Vec<u32> {
        let mut c: Vec<u32> = self.children(i).collect();
        c.sort_by(|&a, &b| {
            (self.size(b).cmp(&self.size(a)))
                .then_with(|| crate::sort::natural_cmp(self.name(a), self.name(b)))
        });
        c
    }

    /// The full path of an entry.
    pub fn path(&self, i: u32) -> PathBuf {
        let mut names = Vec::new();
        let mut at = i;
        while let Some(p) = self.parent(at) {
            names.push(self.name(at));
            at = p;
        }
        let mut path = self.root.clone();
        for n in names.into_iter().rev() {
            path.push(n);
        }
        path
    }

    /// The id of the entry at `path`, below or at the root; `None` elsewhere. Names are
    /// compared without case, as Windows does.
    pub fn find(&self, path: &Path) -> Option<u32> {
        let rest = path.strip_prefix(&self.root).ok()?;
        let mut at = 0u32;
        for part in rest.components() {
            let name = part.as_os_str().to_str()?.to_lowercase();
            at = self
                .children(at)
                .find(|&c| self.name(c).to_lowercase() == name)?;
        }
        Some(at)
    }
}

#[cfg(test)]
#[path = "disk_tree_tests.rs"]
mod tests;
