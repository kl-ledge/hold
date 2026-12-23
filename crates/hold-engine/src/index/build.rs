// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! Building: a parallel walk of the root. Workers reserve id ranges from a counter and hand
//! their listings over, laid out by id once the walk ends.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::names::Names;
use super::{
    ATTR_DIRECTORY, CACHEDIR_TAG, DIR, Excluded, Index, IndexDirs, LEFT_OUT, NONE, REMOVED, Skip,
    enters, flags_of,
};

/// One folder's listing from a walk worker: entries `base..base + ids.len()`, their names
/// already in the shared name table.
struct Chunk {
    base: u32,
    parent: u32,
    ids: Vec<u32>,
    flags: Vec<u8>,
    /// (entry within the chunk, file id) of its folders
    frns: Vec<(u32, u64)>,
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
    let mut flags: Vec<u8> = list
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
        progress.store(1, Ordering::Relaxed);
        let skip = Skip::new(excluded);
        let next = AtomicU32::new(1);
        let chunks = Mutex::new(Vec::new());
        let mut table = Names::new();
        table.intern("");
        let names = Mutex::new(table);
        let left_out = Mutex::new(Vec::new());
        let spinning = dirs.spinning(root);
        let _one_at_a_time = spinning.then(|| lock(&SPINNING_WALK));
        let pool = pool(spinning);
        let b = Build {
            dirs,
            skip: &skip,
            spinning,
            lower: pool.is_some(),
            next: &next,
            chunks: &chunks,
            names: &names,
            left_out: &left_out,
            cancel,
            progress,
        };
        match pool {
            Some(p) => p.scope(|sc| walk(sc, &b, root.to_path_buf(), 0)),
            // (no thread to be had: rayon's own, their priority left alone)
            None => rayon::scope(|sc| walk(sc, &b, root.to_path_buf(), 0)),
        }
        let total = next.load(Ordering::Relaxed) as usize;
        let mut chunks = chunks.into_inner().unwrap_or_else(PoisonError::into_inner);
        chunks.sort_unstable_by_key(|c| c.base);
        let mut ix = Index::empty(root.to_path_buf());
        ix.names = names.into_inner().unwrap_or_else(PoisonError::into_inner);
        ix.parent.resize(total, NONE);
        ix.name_id.resize(total, 0);
        // ids reserved by a cancelled walk but never filled stay removed
        ix.flags.resize(total, REMOVED);
        for c in chunks {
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
        for i in left_out
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
        {
            ix.flags[i as usize] |= LEFT_OUT;
        }
        if let Some(root_id) = dirs.file_id(root) {
            ix.frn.insert(root_id, 0);
        }
        ix.removed = ix.flags.iter().filter(|&&f| f & REMOVED != 0).count();
        ix.index_dirs();
        ix.shrink();
        ix
    }
}
