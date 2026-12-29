//! Utilisation du disque (Ctrl Maj U): the folder measured is walked on a thread of its own, at
//! a low priority, never on the window's thread nor under the state's lock. The panes stay
//! free; the map fills as the folder's own entries are walked, one after the other.
//!
//! It reads the disk through Alt F7's [`FindSource`]: the same listings (links told by
//! `hold-win`, online-only files by their attributes), the same lowered threads. Links
//! (symbolic, junctions) are neither followed nor counted; a folder that cannot be listed
//! counts for 0 and is said; a OneDrive file online only is counted by its size and never
//! read (nothing here reads a file).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use hold_core::disk_tree::{
    Chunk, DiskTree, Listed, TopEntry, Uncounted, UsageNews, UsageProgress,
};
use hold_core::entry::{Entry, EntryKind};

use crate::finder::{FindSkip, FindSource, PROGRESS_EVERY, is_online_only};

/// Where the news go: the state, in the app. Called on the walk's thread; it must not call the
/// service back (the hub queues an intent).
pub trait UsageSink: Send + Sync {
    /// News of the measure `token`: progress, then one [`UsageNews::Done`], always, even
    /// for a measure stopped or replaced.
    fn news(&self, token: u64, news: UsageNews);
}

/// Whether the measure's entry at `path` is still on the disk. One that cannot be looked at (a
/// folder refused, a drive that fails) counts as there: opening it says what is wrong.
pub fn still_there(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The walk under way.
struct Walk<'a> {
    source: &'a dyn FindSource,
    root: &'a Path,
    stopped: &'a dyn Fn() -> bool,
    chunks: Vec<Chunk>,
    /// The next id to give out; 0 is the root.
    next: usize,
    uncounted: Uncounted,
    files: u64,
    bytes: u64,
    halted: bool,
    gone: bool,
}

impl Walk<'_> {
    /// Lists `dir` (id `id`) into a chunk; gives its entries, links left out.
    fn list(&mut self, id: u32, dir: &Path) -> Option<(u32, Vec<Listed>)> {
        let entries = match self.source.list(dir) {
            Ok(entries) => entries,
            Err(FindSkip::Gone) => {
                // a folder deleted meanwhile, or the whole drive unplugged: the root tells
                if !matches!(self.source.list(self.root), Err(FindSkip::Gone)) {
                    return None;
                }
                self.gone = true;
                self.halted = true;
                return None;
            }
            Err(FindSkip::Refused | FindSkip::Locked | FindSkip::OnlineOnly) => {
                self.uncounted.unreadable += 1;
                return None;
            }
        };
        let kept: Vec<Listed> = entries
            .iter()
            .filter(|e| !e.link)
            .map(|e| self.keep(e))
            .collect();
        if self.next + kept.len() > u32::MAX as usize {
            self.halted = true;
            return None;
        }
        let base = self.next as u32;
        self.next += kept.len();
        self.chunks.push(Chunk::new(base, id, &kept));
        Some((base, kept))
    }

    fn keep(&mut self, e: &Entry) -> Listed {
        let dir = e.kind == EntryKind::Dir;
        if !dir {
            self.files += 1;
            self.bytes += e.size;
            if is_online_only(e.attrs) {
                self.uncounted.online_only += 1;
            }
        }
        Listed {
            name: e.name.to_string(),
            size: if dir { 0 } else { e.size },
            dir,
        }
    }

    /// Walks the folder `id` at `dir` and everything below it; `tick` after each listing.
    fn below(&mut self, id: u32, dir: PathBuf, tick: &mut dyn FnMut(&Walk)) {
        let mut stack = vec![(id, dir)];
        while let Some((id, dir)) = stack.pop() {
            if (self.stopped)() {
                self.halted = true;
            }
            if self.halted {
                return;
            }
            if let Some((base, kept)) = self.list(id, &dir) {
                for (k, e) in kept.iter().enumerate().rev() {
                    if e.dir {
                        stack.push((base + k as u32, dir.join(&e.name)));
                    }
                }
            }
            tick(self);
        }
    }
}

/// Walks `root` and gives its tree, and whether its drive went away during the walk.
/// `stopped` is asked before each listing: when it says yes, the tree holds what was found.
/// `progress` is called at once with the folder's own entries, then at most ten times a
/// second, and once more when the walk is stopped: its `done` says which folders are whole.
pub fn measure(
    source: &dyn FindSource,
    root: &Path,
    stopped: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(UsageProgress),
) -> (DiskTree, bool) {
    let mut w = Walk {
        source,
        root,
        stopped,
        chunks: Vec::new(),
        next: 1,
        uncounted: Uncounted::default(),
        files: 0,
        bytes: 0,
        halted: false,
        gone: false,
    };
    let top_listed = if stopped() {
        w.halted = true;
        None
    } else {
        w.list(0, root)
    };
    if let Some((base, kept)) = top_listed {
        let mut top: Vec<TopEntry> = kept
            .iter()
            .map(|e| TopEntry {
                name: e.name.clone(),
                size: e.size,
                files: u32::from(!e.dir),
                dir: e.dir,
                done: !e.dir,
            })
            .collect();
        let say = |w: &Walk, top: &[TopEntry]| UsageProgress {
            files: w.files,
            uncounted: w.uncounted,
            top: top.to_vec(),
        };
        progress(say(&w, &top));
        let mut told = Instant::now();
        for (k, e) in kept.iter().enumerate() {
            if !e.dir {
                continue;
            }
            let (files, bytes) = (w.files, w.bytes);
            let mut tick = |w: &Walk| {
                if told.elapsed() >= PROGRESS_EVERY {
                    told = Instant::now();
                    let mut now = top.clone();
                    now[k].size = w.bytes - bytes;
                    now[k].files = (w.files - files).min(u32::MAX as u64) as u32;
                    progress(say(w, &now));
                }
            };
            w.below(base + k as u32, root.join(&e.name), &mut tick);
            top[k].size = w.bytes - bytes;
            top[k].files = (w.files - files).min(u32::MAX as u64) as u32;
            top[k].done = !w.halted;
            if w.halted {
                // (which folders are whole)
                progress(say(&w, &top));
                break;
            }
        }
    }
    let tree = DiskTree::assemble(root, w.next, w.chunks, w.uncounted, w.halted);
    (tree, w.gone)
}

/// The measure service: one measure at a time, as there is one pane.
pub struct Measurer {
    source: Arc<dyn FindSource>,
    current: Mutex<Option<(u64, Arc<AtomicBool>)>>,
    /// Where the doublons read the files (PR 20, [`crate::duplicates`]); `None` finds none.
    pub(crate) dups: Option<Arc<dyn crate::duplicates::DupSource>>,
    /// The doublons' search under way: its token and its stop.
    pub(crate) dup_current: Mutex<Option<(u64, Arc<AtomicBool>)>>,
}

impl Measurer {
    /// A service reading the disk through `source`.
    pub fn new(source: Arc<dyn FindSource>) -> Self {
        Measurer {
            source,
            current: Mutex::new(None),
            dups: None,
            dup_current: Mutex::new(None),
        }
    }

    /// The same service, reading the doublons' files through `source`.
    pub fn with_duplicates(mut self, source: Arc<dyn crate::duplicates::DupSource>) -> Self {
        self.dups = Some(source);
        self
    }

    /// Measures `root` as `token`, on a new thread; stops the measure under way.
    pub fn start(&self, token: u64, root: PathBuf, sink: Arc<dyn UsageSink>) {
        let halt = Arc::new(AtomicBool::new(false));
        let last = self
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace((token, halt.clone()));
        if let Some((_, last)) = last {
            last.store(true, Ordering::Relaxed);
        }
        let source = self.source.clone();
        let (back, at) = (sink.clone(), root.clone());
        let spawned = std::thread::Builder::new()
            .name("hold-disk-usage".into())
            .spawn(move || {
                source.lower_thread(source.spinning(&root));
                let (tree, gone) = measure(
                    &*source,
                    &root,
                    &|| halt.load(Ordering::Relaxed),
                    &mut |p| sink.news(token, UsageNews::Progress(p)),
                );
                let tree = Arc::new(tree);
                sink.news(token, UsageNews::Done { tree, gone });
            });
        // no thread: nothing is measured, and the pane ends stopped rather than « Mesure… »
        if spawned.is_err() {
            let tree = DiskTree::assemble(&at, 1, Vec::new(), Uncounted::default(), true);
            let tree = Arc::new(tree);
            back.news(token, UsageNews::Done { tree, gone: false });
        }
    }

    /// Stops the measure `token`, if it is the one under way: it ends with what it found.
    pub fn stop(&self, token: u64) {
        let current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((t, halt)) = current.as_ref()
            && *t == token
        {
            halt.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests;
