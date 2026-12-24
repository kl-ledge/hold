// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! Building: a parallel walk of the root. Workers reserve id ranges from a counter and hand
//! their listings over, laid out by id once the walk ends; or, while it runs, into a snapshot
//! of what was walked so far ([`Partial::snapshot`]), so that a first walk already answers.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::names::Names;
use super::{
    ATTR_DIRECTORY, CACHEDIR_TAG, DIR, Excluded, Flags, Index, IndexDirs, LEFT_OUT, NONE, REMOVED,
    Skip, enters, flags_of,
};

/// One folder's listing from a walk worker: entries `base..base + ids.len()`, their names
/// already in the shared name table.
#[derive(Clone)]
struct Chunk {
    base: u32,
    parent: u32,
    ids: Vec<u32>,
    flags: Vec<Flags>,
    /// (entry within the chunk, file id) of its folders
    frns: Vec<(u32, u64)>,
}

/// What a walk has found so far: filled by [`Index::build_into`], read whole by
/// [`Partial::snapshot`] while the walk goes on.
pub struct Partial {
    next: AtomicU32,
    chunks: Mutex<Vec<Chunk>>,
    names: Mutex<Names>,
    /// Folders found holding a `CACHEDIR.TAG`.
    left_out: Mutex<Vec<u32>>,
}

impl Default for Partial {
    fn default() -> Self {
        let mut table = Names::new();
        table.intern("");
        Partial {
            next: AtomicU32::new(1),
            chunks: Mutex::new(Vec::new()),
            names: Mutex::new(table),
            left_out: Mutex::new(Vec::new()),
        }
    }
}

impl Partial {
    /// An index of what was walked so far under `root`: an entry whose folder was not handed
    /// over yet is left out, as are its contents. Copies it all: for a search while a first
    /// walk runs, every few seconds, not at each folder.
    pub fn snapshot(&self, root: &Path) -> Index {
        let total = self.next.load(Ordering::Relaxed) as usize;
        let chunks = lock(&self.chunks).clone();
        let names = {
            let n = lock(&self.names);
            Names::from_parts(n.pool.clone(), n.off.clone())
        };
        let left_out = lock(&self.left_out).clone();
        assemble(root, total, chunks, names, left_out, None)
    }
}

/// Lays chunks out by id into an index of `root` (`root_id`: the root's file id).
fn assemble(
    root: &Path,
    total: usize,
    mut chunks: Vec<Chunk>,
    names: Names,
    left_out: Vec<u32>,
    root_id: Option<u64>,
) -> Index {
    chunks.sort_unstable_by_key(|c| c.base);
    let mut ix = Index::empty(root.to_path_buf());
    ix.names = names;
    ix.parent.resize(total, NONE);
    ix.name_id.resize(total, 0);
    // ids reserved by a cancelled (or running) walk but never filled stay removed
    ix.flags.resize(total, REMOVED);
    for c in chunks {
        // (a snapshot may hold a chunk past the total it read first)
        if c.base as usize + c.ids.len() > total {
            continue;
        }
        for (k, (&id, &f)) in c.ids.iter().zip(&c.flags).enumerate() {
            let i = c.base as usize + k;
            ix.parent[i] = c.parent;
            ix.name_id[i] = id;
            ix.flags[i] = f;
        }
        for (k, frn) in c.frns {
            ix.frn.insert(frn, c.base + k);
        }
    }
    for i in left_out {
        if let Some(f) = ix.flags.get_mut(i as usize) {
            *f |= LEFT_OUT;
        }
    }
    if let Some(root_id) = root_id {
        ix.frn.insert(root_id, 0);
    }
    ix.removed = ix.flags.iter().filter(|&&f| f & REMOVED != 0).count();
    ix.index_dirs();
    ix.shrink();
    ix
}

struct Build<'a> {
    dirs: &'a dyn IndexDirs,
    skip: &'a Skip,
    spinning: bool,
    /// Whether the walk's threads lower their priority (not the threads of rayon's own pool).
    lower: bool,
    next: &'a AtomicU32,
    chunks: &'a Mutex<Vec<Chunk>>,
    names: &'a Mutex<Names>,
    /// Folders found holding a `CACHEDIR.TAG`.
    left_out: &'a Mutex<Vec<u32>>,
    cancel: &'a AtomicBool,
    progress: &'a AtomicUsize,
}

thread_local! {
    /// Whether this walk thread lowered its priority already.
    static LOWERED: Cell<bool> = const { Cell::new(false) };
}

/// Walks of spinning disks go one at a time: two at once are twice the noise, and two
/// volumes of one disk would make its head jump between them.
static SPINNING_WALK: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn walk<'s>(sc: &rayon::Scope<'s>, b: &'s Build<'s>, dir: PathBuf, id: u32) {
    if b.cancel.load(Ordering::Relaxed) {
        return;
    }
    if b.lower && !LOWERED.get() {
        LOWERED.set(true);
        b.dirs.lower_thread(b.spinning);
    }
    let Some(mut list) = b.dirs.list(&dir) else {
        return;
    };
    list.retain(|e| e.name != "." && e.name != ".." && !e.name.is_empty());
    // a cache says so: listed by its parent, its contents left out
    if list
        .iter()
        .any(|e| e.attrs & ATTR_DIRECTORY == 0 && e.name.eq_ignore_ascii_case(CACHEDIR_TAG))
    {
        lock(b.left_out).push(id);
        return;
    }
    if list.is_empty() {
        return;
    }
    let base = b.next.fetch_add(list.len() as u32, Ordering::Relaxed);
    b.progress.fetch_add(list.len(), Ordering::Relaxed);
    let ids: Vec<u32> = {
        // one lock per folder
        let mut table = lock(b.names);
        list.iter().map(|e| table.intern(&e.name)).collect()
    };
    let mut flags: Vec<Flags> = list
        .iter()
        .map(|e| flags_of(e.attrs, e.reparse_tag))
        .collect();
    let mut frns = Vec::new();
    for (i, e) in list.iter().enumerate() {
        if flags[i] & DIR != 0 && e.file_id != 0 {
            frns.push((i as u32, e.file_id));
        }
        if enters(flags[i]) {
            let sub = dir.join(&e.name);
            // the folder itself is listed (it can be found by name), its contents aren't
            if b.skip.skips(&sub, &e.name) {
                flags[i] |= LEFT_OUT;
            } else {
                let child = base + i as u32;
                sc.spawn(move |sc| walk(sc, b, sub, child));
            }
        }
    }
    lock(b.chunks).push(Chunk {
        base,
        parent: id,
        ids,
        flags,
        frns,
    });
}

/// The threads of a walk: on a spinning disk ONE thread (the head reads one folder after
/// another instead of jumping between the folders of 8 threads), else 4 to 8.
fn pool(spinning: bool) -> Option<rayon::ThreadPool> {
    let threads = if spinning {
        1
    } else {
        std::thread::available_parallelism().map_or(4, |n| n.get().clamp(4, 8))
    };
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("hold-index-{i}"))
        .build()
        .ok()
}

impl Index {
    /// Walks `root` through `dirs` (blocking; `cancel` stops it, returning what was found so
    /// far). `progress` counts the entries listed so far, the root first.
    pub fn build(
        root: &Path,
        dirs: &dyn IndexDirs,
        excluded: &Excluded,
        cancel: &AtomicBool,
        progress: &AtomicUsize,
    ) -> Index {
        Self::build_into(root, dirs, excluded, cancel, progress, &Partial::default())
    }

    /// [`Self::build`], handing what it finds over to `partial` as it goes (searched meanwhile
    /// through [`Partial::snapshot`]). `partial` must be new.
    pub fn build_into(
        root: &Path,
        dirs: &dyn IndexDirs,
        excluded: &Excluded,
        cancel: &AtomicBool,
        progress: &AtomicUsize,
        partial: &Partial,
    ) -> Index {
        Self::walk_into(root, dirs, excluded, cancel, progress, partial, true)
    }

    /// A folder new since the index was made, walked to be grafted in: as [`Self::build`],
    /// without waiting for another drive's walk of a spinning disk (it is short, and the
    /// changes of its drive wait for it).
    pub fn build_new_folder(
        root: &Path,
        dirs: &dyn IndexDirs,
        excluded: &Excluded,
        cancel: &AtomicBool,
    ) -> Index {
        let progress = AtomicUsize::new(0);
        Self::walk_into(
            root,
            dirs,
            excluded,
            cancel,
            &progress,
            &Partial::default(),
            false,
        )
    }

    fn walk_into(
        root: &Path,
        dirs: &dyn IndexDirs,
        excluded: &Excluded,
        cancel: &AtomicBool,
        progress: &AtomicUsize,
        partial: &Partial,
        one_at_a_time: bool,
    ) -> Index {
        progress.store(1, Ordering::Relaxed);
        let skip = Skip::new(excluded);
        let spinning = dirs.spinning(root);
        let _one_at_a_time = (spinning && one_at_a_time).then(|| lock(&SPINNING_WALK));
        let pool = pool(spinning);
        let b = Build {
            dirs,
            skip: &skip,
            spinning,
            lower: pool.is_some(),
            next: &partial.next,
            chunks: &partial.chunks,
            names: &partial.names,
            left_out: &partial.left_out,
            cancel,
            progress,
        };
        match pool {
            Some(p) => p.scope(|sc| walk(sc, &b, root.to_path_buf(), 0)),
            // (no thread to be had: rayon's own, their priority left alone)
            None => rayon::scope(|sc| walk(sc, &b, root.to_path_buf(), 0)),
        }
        let total = partial.next.load(Ordering::Relaxed) as usize;
        let chunks = std::mem::take(&mut *lock(&partial.chunks));
        let names = std::mem::replace(&mut *lock(&partial.names), Names::new());
        let left_out = std::mem::take(&mut *lock(&partial.left_out));
        assemble(root, total, chunks, names, left_out, dirs.file_id(root))
    }
}
