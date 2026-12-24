// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! A name index of a whole drive (or folder): searching it takes milliseconds where walking
//! the disk takes minutes. It holds names, parents and flags only: no content, no size, no
//! date.
//!
//! **Layout.** One node per file or folder, struct-of-arrays: parent id, name id, flags,
//! 9 bytes per entry. Names are kept once each (UTF-8, the real spelling) in a name table, as
//! most of them repeat. Node 0 is the root folder itself.
//!
//! **Building** ([`Index::build`]) walks the root in parallel through [`IndexDirs`], not
//! entering junctions and symbolic links (cloud folders are entered) nor the [`Excluded`]
//! folders, which stay listed so that they can be found by name.
//!
//! **Searching** ([`Index::search`]) asks a [`NameMatch`] about each different name once, then
//! picks the entries carrying a matching one, both on all cores. A hit counts only if no folder
//! above it was removed (and, unless hidden files are wanted, none is hidden), so removing a
//! folder never has to touch its contents.
//!
//! **Keeping up**: a changed folder is listed again and compared with its indexed entries by
//! name, in three steps so that searches go on meanwhile ([`Index::plan_refresh`] under a read
//! lock, [`read_refresh`] with no lock, [`Index::apply_refresh`] under a short write lock). A
//! folder renamed or moved keeps its node: its contents follow without being walked again.
//! [`Index::compact`] drops removed entries and their contents.
//!
//! **Saved** to a file ([`Index::save`], [`Index::load`]) with the folders' file ids and the
//! change journal position, so that a start does not walk again.

mod build;
mod ids;
mod names;
mod pattern;
mod refresh;
mod search;
mod store;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use build::Partial;
pub use pattern::Pattern;
pub use refresh::{Refresh, RefreshPlan, read_refresh};

use ids::IdTable;
use names::Names;

/// "No node": the root's parent.
const NONE: u32 = u32::MAX;
/// A node's flags: what it is, and the Windows attributes a colour rule asks for.
type Flags = u16;
const DIR: Flags = 1;
const HIDDEN: Flags = 2;
const REPARSE: Flags = 4;
/// A cloud sync folder (OneDrive…): a reparse point the walk enters.
const CLOUD: Flags = 8;
/// A folder whose contents the walk left out ([`Excluded`], `CACHEDIR.TAG`).
const LEFT_OUT: Flags = 16;
const SYSTEM: Flags = 32;
const READONLY: Flags = 64;
const REMOVED: Flags = 128;
const COMPRESSED: Flags = 256;
const ENCRYPTED: Flags = 512;

/// Windows' file attributes the index reads.
const ATTR_READONLY: u32 = 0x1;
const ATTR_HIDDEN: u32 = 0x2;
const ATTR_SYSTEM: u32 = 0x4;
const ATTR_COMPRESSED: u32 = 0x800;
const ATTR_ENCRYPTED: u32 = 0x4000;
const ATTR_DIRECTORY: u32 = 0x10;
const ATTR_REPARSE_POINT: u32 = 0x400;

/// A cache folder says so with this file (Cargo's `target/`, many tools' caches):
/// <https://bford.info/cachedir/>.
const CACHEDIR_TAG: &str = "CACHEDIR.TAG";

/// One entry of a folder, as [`IndexDirs::list`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The name, as spelled on the disk.
    pub name: String,
    /// Windows' file attributes (`FILE_ATTRIBUTE_*`).
    pub attrs: u32,
    /// The reparse tag of a reparse point (0 otherwise): a cloud folder is told from a
    /// junction by it.
    pub reparse_tag: u32,
    /// The file id the change journal names a folder by; 0 when not known.
    pub file_id: u64,
}

/// Where the index reads folders from: Windows (`hold-win`), a fake tree in tests.
pub trait IndexDirs: Send + Sync + 'static {
    /// The entries of `dir`, without `.` and `..`; `None` when it cannot be read (then its
    /// contents are left out). May block: never called on the window's thread.
    fn list(&self, dir: &Path) -> Option<Vec<Listed>>;
    /// The file id of a folder (the root's, for the change journal).
    fn file_id(&self, path: &Path) -> Option<u64>;
    /// Whether `root` is on a spinning disk: then it is walked by one thread, in the background
    /// mode, and one such walk at a time.
    fn spinning(&self, root: &Path) -> bool;
    /// Lowers the calling thread's priority (a walk's threads call it once each): below normal,
    /// or the background mode on a spinning disk. Nothing by default.
    fn lower_thread(&self, _spinning: bool) {}
}

/// Asks about names for [`Index::search`]: the query of `hold-core` in the app.
pub trait NameMatch: Sync {
    /// Whether a name matches; asked once for each different name.
    fn matches(&self, name: &str) -> bool;
    /// The rank of a matching name, smaller first (exact name, then the start of the name,
    /// then the rest); asked once for each different matching name. 0 by default.
    fn name_rank(&self, _name: &str) -> u8 {
        0
    }
    /// Whether a hit's whole path must also pass [`Self::matches_path`] (a word with `\`).
    fn needs_path(&self) -> bool {
        false
    }
    /// Whether a hit's whole path matches; asked only when [`Self::needs_path`].
    fn matches_path(&self, _path: &Path) -> bool {
        true
    }
    /// Whether folders can be hits; `false` leaves them out before the best `max` are kept, so
    /// that they never take the files' room (Alt F7, « Dossiers aussi » unticked).
    fn folders(&self) -> bool {
        true
    }
    /// Whether the hits under this folder of the root (`C:\Windows`, `C:\Program Files`) come
    /// after all the others. Asked for the root's own folders only, once a search.
    fn demoted(&self, _folder: &Path) -> bool {
        false
    }
}

/// The order of a hit: fields compare in turn, smaller first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rank {
    /// Under a folder [`NameMatch::demoted`] named: after the rest.
    pub demoted: bool,
    /// [`NameMatch::name_rank`] of its name.
    pub name: u8,
    /// A file (folders come first on ties).
    pub file: bool,
    /// The length of its path, in bytes (shorter first).
    pub path_len: usize,
}

/// One entry found by [`Index::search`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Its full path.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub is_dir: bool,
    /// Its place among the hits.
    pub rank: Rank,
    /// Its Windows attributes the index keeps (`FILE_ATTRIBUTE_*`): hidden, system,
    /// read-only, compressed, encrypted, and the folder's bit.
    pub attrs: u32,
}

/// The folders whose contents the index leaves out; the folder itself stays listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excluded {
    /// Folder names, wherever they are (case ignored).
    pub names: Vec<String>,
    /// Whole folders (case ignored).
    pub dirs: Vec<PathBuf>,
}

/// rustyfiles' list: app data, caches, version-control internals. They hold most of a drive's
/// entries and are rarely searched. (A folder holding a `CACHEDIR.TAG` is left out too.) The
/// settings' default (`indexExcluded`).
pub use hold_core::settings::DEFAULT_EXCLUDED;

impl Default for Excluded {
    fn default() -> Self {
        Excluded {
            names: DEFAULT_EXCLUDED.iter().map(|s| s.to_string()).collect(),
            dirs: Vec::new(),
        }
    }
}

impl Excluded {
    /// From the settings (`indexExcluded`): an entry with `\`, `/` or `:` is a folder
    /// (`D:\Projets\archives-2019`, `/` read as `\`), kept only when it is a full path (a drive
    /// or a share: `C:foo` or `Projets\x` would never match); any other is a name found
    /// anywhere (`node_modules`).
    pub fn from_list(list: &[String]) -> Excluded {
        let (mut names, mut dirs) = (Vec::new(), Vec::new());
        for e in list.iter().map(|e| e.trim()).filter(|e| !e.is_empty()) {
            if e.contains(['\\', '/', ':']) {
                // (`/` is `\` only on Windows: the tests' drives are made of Linux paths)
                let e = match cfg!(windows) {
                    true => e.replace('/', "\\"),
                    false => e.to_string(),
                };
                let b = e.as_bytes();
                let full = (b.len() >= 3
                    && b[0].is_ascii_alphabetic()
                    && b[1] == b':'
                    && matches!(b[2], b'\\' | b'/'))
                    || (b.len() > 2 && matches!(&b[..2], b"\\\\" | b"//"))
                    || (!cfg!(windows) && e.starts_with('/'));
                if full {
                    dirs.push(PathBuf::from(e));
                }
            } else {
                names.push(e.to_string());
            }
        }
        Excluded { names, dirs }
    }

    /// Whether the two leave out the same folders (case and order ignored).
    pub fn same(&self, other: &Excluded) -> bool {
        Skip::new(self).sorted() == Skip::new(other).sorted()
    }

    /// Whether going from `self` to `other` changes what the walk of `root` leaves out: any
    /// name, or a folder on it.
    pub fn touches(&self, other: &Excluded, root: &Path) -> bool {
        let (a, b) = (Skip::new(self).sorted(), Skip::new(other).sorted());
        if a.0 != b.0 {
            return true;
        }
        let root = fold_path(root);
        let on = |d: &String| d.starts_with(&root);
        a.1.iter()
            .filter(|d| on(d))
            .ne(b.1.iter().filter(|d| on(d)))
    }

    /// As kept beside an index (`d.excluded` by `d.idx`): what its walk left out, a line each.
    pub fn written(&self) -> String {
        let mut s = String::new();
        for n in &self.names {
            s.push_str("name\t");
            s.push_str(n);
            s.push('\n');
        }
        for d in &self.dirs {
            s.push_str("dir\t");
            s.push_str(&d.to_string_lossy());
            s.push('\n');
        }
        s
    }

    /// Read back from [`written`](Self::written); lines it does not know are skipped.
    pub fn read(text: &str) -> Excluded {
        let (mut names, mut dirs) = (Vec::new(), Vec::new());
        for line in text.lines() {
            match line.split_once('\t') {
                Some(("name", n)) => names.push(n.to_string()),
                Some(("dir", d)) => dirs.push(PathBuf::from(d)),
                _ => {}
            }
        }
        Excluded { names, dirs }
    }
}

/// [`Excluded`], folded once for the walk.
struct Skip {
    names: Vec<String>,
    dirs: Vec<String>,
}

fn fold_path(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

impl Skip {
    fn new(e: &Excluded) -> Self {
        Skip {
            names: e.names.iter().map(|n| n.to_lowercase()).collect(),
            dirs: e.dirs.iter().map(|d| fold_path(d)).collect(),
        }
    }

    fn sorted(mut self) -> (Vec<String>, Vec<String>) {
        self.names.sort();
        self.names.dedup();
        self.dirs.sort();
        self.dirs.dedup();
        (self.names, self.dirs)
    }

    /// Whether the walk leaves the contents of `dir` (named `name`) out.
    fn skips(&self, dir: &Path, name: &str) -> bool {
        let name = name.to_lowercase();
        self.names.contains(&name) || (!self.dirs.is_empty() && self.dirs.contains(&fold_path(dir)))
    }
}

/// Whether the walk goes into a folder with these flags: any folder but a reparse point, and a
/// reparse point only when it is a cloud folder. Junctions and symbolic links stay listed.
fn enters(f: Flags) -> bool {
    f & DIR != 0 && (f & REPARSE == 0 || f & CLOUD != 0)
}

fn flags_of(attrs: u32, tag: u32) -> Flags {
    let mut f = 0;
    if attrs & ATTR_DIRECTORY != 0 {
        f |= DIR;
    }
    if attrs & ATTR_HIDDEN != 0 {
        f |= HIDDEN;
    }
    if attrs & ATTR_REPARSE_POINT != 0 {
        f |= REPARSE;
        // the Windows Cloud Files API's tags (OneDrive, Proton Drive…): 0x9000xxxx
        if tag & 0xF000_0000 == 0x9000_0000 {
            f |= CLOUD;
        }
    }
    for (attr, flag) in KEPT {
        if attrs & attr != 0 {
            f |= flag;
        }
    }
    f
}

/// The Windows attributes kept as flags for the colour rules, besides hidden.
const KEPT: [(u32, Flags); 4] = [
    (ATTR_SYSTEM, SYSTEM),
    (ATTR_READONLY, READONLY),
    (ATTR_COMPRESSED, COMPRESSED),
    (ATTR_ENCRYPTED, ENCRYPTED),
];

/// The Windows attributes of a node with these flags, as far as the index keeps them: the
/// folder's bit, hidden, and [`KEPT`].
fn attrs_of(f: Flags) -> u32 {
    let mut a = 0;
    if f & DIR != 0 {
        a |= ATTR_DIRECTORY;
    }
    if f & HIDDEN != 0 {
        a |= ATTR_HIDDEN;
    }
    for (attr, flag) in KEPT {
        if f & flag != 0 {
            a |= attr;
        }
    }
    a
}

/// A name's key in the folder table: hashed case-insensitively.
fn fold_key(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        c.hash(&mut h);
    }
    h.finish()
}

/// The name index of one root.
pub struct Index {
    root: PathBuf,
    parent: Vec<u32>,
    /// Each entry's name, an id into `names`.
    name_id: Vec<u32>,
    flags: Vec<Flags>,
    names: Names,
    /// Folders by (parent, folded name): finding a folder from a path when it changes.
    dirs: IdTable,
    removed: usize,
    /// Folders by file id, as the change journal names them.
    frn: HashMap<u64, u32>,
    /// The change journal (id, next record) this index is current with.
    journal: Option<(u64, i64)>,
    /// Changes when ids do (compaction): a refresh planned before then is not applied.
    generation: u64,
}

impl Index {
    /// The folder this index is of.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Live entries (not removed), the root included.
    pub fn live(&self) -> usize {
        self.parent.len() - self.removed
    }

    /// Entries removed since the last compaction.
    pub fn removed(&self) -> usize {
        self.removed
    }

    /// Different names held (each stored once).
    pub fn distinct_names(&self) -> usize {
        self.names.len()
    }

    /// Bytes held (arrays, names and lookups).
    pub fn memory(&self) -> usize {
        self.parent.capacity() * 4
            + self.name_id.capacity() * 4
            + self.flags.capacity()
            + self.names.memory()
            + self.dirs.memory()
            + self.frn.capacity() * 13
    }

    /// The change journal (id, next record) this index is current with.
    pub fn journal(&self) -> Option<(u64, i64)> {
        self.journal
    }

    /// Sets the change journal position: taken before a walk, moved on while changes are
    /// followed.
    pub fn set_journal(&mut self, journal: Option<(u64, i64)>) {
        self.journal = journal;
    }

    /// Changes with each compaction.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn name(&self, i: u32) -> &str {
        self.names.str(self.name_id[i as usize])
    }

    fn empty(root: PathBuf) -> Index {
        let mut names = Names::new();
        names.intern("");
        Index {
            root,
            parent: vec![NONE],
            name_id: vec![0],
            flags: vec![DIR],
            names,
            dirs: IdTable::new(),
            removed: 0,
            frn: HashMap::new(),
            journal: None,
            generation: 0,
        }
    }

    /// Gives back what the arrays reserved for growing.
    fn shrink(&mut self) {
        self.parent.shrink_to_fit();
        self.name_id.shrink_to_fit();
        self.flags.shrink_to_fit();
        self.names.shrink();
    }

    /// The full path of node `i`.
    fn path(&self, i: u32) -> PathBuf {
        let mut parts = Vec::new();
        let mut j = i;
        while j != 0 && j != NONE {
            parts.push(self.name(j));
            j = self.parent[j as usize];
        }
        let mut p = self.root.clone();
        for part in parts.iter().rev() {
            p.push(part);
        }
        p
    }

    /// The key a folder is found by: its parent and its folded name.
    fn dir_hash(parent: u32, folded: u64) -> u64 {
        (folded ^ (parent as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)).rotate_left(17)
    }

    fn dir_hash_of(&self, i: u32) -> u64 {
        Self::dir_hash(self.parent[i as usize], fold_key(self.name(i)))
    }

    /// The folder table, made again (after a build, a load or a compaction).
    fn index_dirs(&mut self) {
        let dirs: Vec<u32> = (1..self.parent.len() as u32)
            .filter(|&i| self.flags[i as usize] & (DIR | REMOVED) == DIR)
            .collect();
        let mut t = IdTable::new();
        t.grow(dirs.len(), &|i| self.dir_hash_of(i));
        for &i in &dirs {
            let h = self.dir_hash_of(i);
            t.insert(h, i, |j| self.dir_hash_of(j));
        }
        self.dirs = t;
    }

    fn dir_table_insert(&mut self, id: u32) {
        let h = self.dir_hash_of(id);
        let (parent, names, name_id) = (&self.parent, &self.names, &self.name_id);
        self.dirs.insert(h, id, |i| {
            Self::dir_hash(parent[i as usize], fold_key(names.str(name_id[i as usize])))
        });
    }

    fn dir_table_remove(&mut self, id: u32) {
        let h = self.dir_hash_of(id);
        let (parent, names, name_id) = (&self.parent, &self.names, &self.name_id);
        self.dirs.remove(h, id, |i| {
            Self::dir_hash(parent[i as usize], fold_key(names.str(name_id[i as usize])))
        });
    }

    /// The folder named `name` (folded `key`) directly in `parent`.
    fn child_dir(&self, parent: u32, key: u64) -> Option<u32> {
        self.dirs.find(Self::dir_hash(parent, key), |i| {
            self.parent[i as usize] == parent && fold_key(self.name(i)) == key
        })
    }

    /// The node of `path` (a folder at or under the root), if indexed.
    fn node_of(&self, path: &Path) -> Option<u32> {
        let rel = path.strip_prefix(&self.root).ok().or_else(|| {
            // case differences ("c:\Users" against "C:\Users")
            let (r, p) = (self.root.to_str()?, path.to_str()?);
            (p.len() >= r.len()
                && p.is_char_boundary(r.len())
                && p[..r.len()].to_lowercase() == r.to_lowercase())
            .then(|| Path::new(&p[r.len()..]))
        })?;
        let mut id = 0u32;
        for c in rel.components() {
            let std::path::Component::Normal(n) = c else {
                continue;
            };
            id = self.child_dir(id, fold_key(&n.to_string_lossy()))?;
        }
        Some(id)
    }

    /// Whether node `i` or a folder above it had its contents left out.
    fn left_out_at(&self, mut i: u32) -> bool {
        while i != NONE {
            if self.flags[i as usize] & LEFT_OUT != 0 {
                return true;
            }
            i = self.parent[i as usize];
        }
        false
    }

    /// Whether `a` is `b` or a folder above it.
    fn is_ancestor(&self, a: u32, mut b: u32) -> bool {
        while b != NONE {
            if a == b {
                return true;
            }
            b = self.parent[b as usize];
        }
        false
    }

    fn push(&mut self, parent: u32, name: &str, f: Flags) -> u32 {
        let k = self.names.intern(name);
        self.push_id(parent, k, f)
    }

    /// [`Self::push`] with a name already in this index's table.
    fn push_id(&mut self, parent: u32, k: u32, f: Flags) -> u32 {
        let id = self.parent.len() as u32;
        self.parent.push(parent);
        self.name_id.push(k);
        self.flags.push(f);
        if f & (DIR | REMOVED) == DIR {
            self.dir_table_insert(id);
        }
        id
    }

    fn mark_removed(&mut self, k: u32) {
        if self.flags[k as usize] & REMOVED != 0 {
            return;
        }
        if self.flags[k as usize] & DIR != 0 {
            self.dir_table_remove(k);
        }
        self.flags[k as usize] |= REMOVED;
        self.removed += 1;
    }

    /// The folders (alive, as paths) the change journal names by file id.
    pub fn journal_dirs(&self, frns: &std::collections::HashSet<u64>) -> Vec<PathBuf> {
        frns.iter()
            .filter_map(|f| self.frn.get(f).copied())
            .filter(|&n| self.alive(n))
            .map(|n| self.path(n))
            .collect()
    }

    /// Whether `i` and every folder above it are present.
    fn alive(&self, mut i: u32) -> bool {
        while i != 0 && i != NONE {
            if self.flags[i as usize] & REMOVED != 0 {
                return false;
            }
            i = self.parent[i as usize];
        }
        i == 0
    }

    /// Drops removed entries and everything below them; ids change, and a refresh planned
    /// before is refused.
    pub fn compact(&mut self) {
        let n = self.parent.len();
        // children of each node (a moved folder may sit under a newer one: ids alone don't
        // give the order), laid out as one array
        let mut start = vec![0u32; n + 1];
        for &p in &self.parent[1..] {
            if p != NONE && (p as usize) < n {
                start[p as usize + 1] += 1;
            }
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut kids = vec![0u32; start[n] as usize];
        for (i, &p) in self.parent.iter().enumerate().skip(1) {
            if p != NONE && (p as usize) < n {
                kids[fill[p as usize] as usize] = i as u32;
                fill[p as usize] += 1;
            }
        }
        drop(fill);
        let names = std::mem::replace(&mut self.names, Names::new());
        let mut out = Index {
            root: self.root.clone(),
            parent: vec![NONE],
            name_id: vec![0],
            flags: vec![self.flags[0]],
            names,
            dirs: IdTable::new(),
            removed: 0,
            frn: HashMap::new(),
            journal: self.journal,
            generation: self.generation + 1,
        };
        let mut map = vec![NONE; n];
        map[0] = 0;
        let mut queue = std::collections::VecDeque::from([0u32]);
        while let Some(p) = queue.pop_front() {
            let (lo, hi) = (start[p as usize] as usize, start[p as usize + 1] as usize);
            for &c in &kids[lo..hi] {
                if self.flags[c as usize] & REMOVED != 0 {
                    continue;
                }
                map[c as usize] = out.push_id(
                    map[p as usize],
                    self.name_id[c as usize],
                    self.flags[c as usize],
                );
                queue.push_back(c);
            }
        }
        out.frn = self
            .frn
            .iter()
            .filter(|(_, n)| map.get(**n as usize).is_some_and(|&m| m != NONE))
            .map(|(f, n)| (*f, map[*n as usize]))
            .collect();
        out.shrink();
        *self = out;
    }
}
