//! « Comparer les dossiers » (lot 8): the comparison of a [`CompareJob`], on the `hold-compare`
//! thread, never on the window's. The walk and its rules are [`hold_core::compare`]'s; here
//! are the two trees on the disk ([`DirSource`] for the listings, `std::fs` for a contents
//! check) and the batches of lines handed to the state ([`run`]).

use std::cell::RefCell;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hold_core::compare::{self, ContentPair, Line, Side, TreeItem, TreeSource};
use hold_core::listing::ListError;
use hold_core::state::{CompareEnd, CompareJob};

use crate::lister::DirSource;

/// A batch of lines goes when it holds this many.
pub const BATCH_LINES: usize = 1_000;

/// A batch of lines, or of progress alone, goes at most this long after the last one.
pub const BATCH_EVERY: Duration = Duration::from_millis(100);

/// The listing's own batches (only gathered here: a folder is compared once listed whole).
const LIST_BATCH: usize = 1_024;

/// What [`run`] hands over, in this order: batches, then the end once.
#[derive(Debug)]
pub enum Event {
    /// More lines, in the walk's order (maybe none: progress alone); `seen`: the items read so
    /// far, both sides, for « Comparaison… 1 240 fichiers lus ».
    Found {
        /// The lines since the last batch.
        lines: Vec<Line>,
        /// The items read so far.
        seen: u64,
    },
    /// The comparison ended; nothing comes after.
    Done(CompareEnd),
}

/// The lines not sent yet, and when to send them.
struct Batcher<'s> {
    sink: &'s mut dyn FnMut(Event),
    lines: Vec<Line>,
    seen: u64,
    sent_seen: u64,
    last: Instant,
    every: Duration,
    max: usize,
}

impl Batcher<'_> {
    /// Sends what waits if it is time: enough lines, or `every` since the last batch with
    /// something new.
    fn poll(&mut self) {
        let due = self.lines.len() >= self.max
            || (self.last.elapsed() >= self.every
                && (!self.lines.is_empty() || self.seen != self.sent_seen));
        if due {
            self.flush();
        }
    }

    /// Sends what waits, if anything does.
    fn flush(&mut self) {
        if self.lines.is_empty() && self.seen == self.sent_seen {
            return;
        }
        let lines = std::mem::take(&mut self.lines);
        self.sent_seen = self.seen;
        self.last = Instant::now();
        (self.sink)(Event::Found {
            lines,
            seen: self.seen,
        });
    }
}

/// `rel` (names joined by `\`, "" for the root) under `root`.
fn under(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for name in rel.split('\\').filter(|n| !n.is_empty()) {
        path.push(name);
    }
    path
}

/// A listing's error as the walk takes it (it keeps only its words).
fn io_error(e: ListError) -> io::Error {
    match e {
        ListError::NotFound => io::Error::from(io::ErrorKind::NotFound),
        ListError::AccessDenied => io::Error::from(io::ErrorKind::PermissionDenied),
        ListError::Os(code) => io::Error::from_raw_os_error(code as i32),
        other => io::Error::other(format!("{other:?}")),
    }
}

/// The two trees on the disk.
struct DiskTree<'a, 's> {
    dirs: &'a dyn DirSource,
    left: &'a Path,
    right: &'a Path,
    cancel: &'a AtomicBool,
    batcher: &'a RefCell<Batcher<'s>>,
    /// The root that could not be listed, with its error as the state words it.
    root_error: Option<(Side, ListError)>,
    /// Listings stopped by the cancel: the walk counts them as unreadable, they are not.
    cancelled_lists: usize,
}

impl DiskTree<'_, '_> {
    fn root(&self, side: Side) -> &Path {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

impl TreeSource for DiskTree<'_, '_> {
    fn list(&mut self, side: Side, rel: &str) -> io::Result<Vec<TreeItem>> {
        let dir = under(self.root(side), rel);
        let mut items = Vec::new();
        let batcher = self.batcher;
        let listed = self
            .dirs
            .list(&dir, LIST_BATCH, &|| self.cancelled(), &mut |batch| {
                items.extend(batch.iter().map(TreeItem::of));
                let mut b = batcher.borrow_mut();
                b.seen += batch.len() as u64;
                b.poll();
            });
        match listed {
            Ok(_) => Ok(items),
            Err(e) => {
                if e == ListError::Cancelled {
                    self.cancelled_lists += 1;
                } else if rel.is_empty() && self.root_error.is_none() {
                    self.root_error = Some((side, e));
                }
                Err(io_error(e))
            }
        }
    }

    fn same_content(
        &mut self,
        left: &str,
        right: &str,
        _pair: &ContentPair,
    ) -> io::Result<Option<bool>> {
        let mut a = File::open(under(self.left, left))?;
        let mut b = File::open(under(self.right, right))?;
        // (the listing's sizes may be old: a file that changed since is told apart here)
        if a.metadata()?.len() != b.metadata()?.len() {
            return Ok(Some(false));
        }
        let batcher = self.batcher;
        // (lines found before a long read go out while it reads)
        compare::same_reader(
            &mut a,
            &mut b,
            &mut |_| batcher.borrow_mut().poll(),
            &|| self.cancelled(),
        )
    }
}

/// Compares the two folders of `job` through `dirs`, handing the lines to `sink` by batches
/// ([`BATCH_LINES`] or [`BATCH_EVERY`], whichever comes first, and the last ones before the
/// end), then [`Event::Done`]. Stops soon after `cancel` is set: what was found before goes
/// out, nothing found after. Blocks on the disk: never on the window's thread.
pub fn run(
    dirs: &dyn DirSource,
    job: &CompareJob,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(Event),
) {
    run_with(dirs, job, cancel, BATCH_EVERY, BATCH_LINES, sink);
}

fn run_with(
    dirs: &dyn DirSource,
    job: &CompareJob,
    cancel: &AtomicBool,
    every: Duration,
    max: usize,
    sink: &mut dyn FnMut(Event),
) {
    let batcher = RefCell::new(Batcher {
        sink,
        lines: Vec::new(),
        seen: 0,
        sent_seen: 0,
        last: Instant::now(),
        every,
        max,
    });
    let mut tree = DiskTree {
        dirs,
        left: &job.left,
        right: &job.right,
        cancel,
        batcher: &batcher,
        root_error: None,
        cancelled_lists: 0,
    };
    let cancelled = || cancel.load(Ordering::Relaxed);
    let out = compare::walk(&mut tree, &job.options, &cancelled, &mut |line| {
        // (a listing cut by the cancel reads as unreadable to the walk: its line is not true)
        if !cancelled() {
            let mut b = batcher.borrow_mut();
            b.lines.push(line);
            b.poll();
        }
    });
    let end = CompareEnd {
        cancelled: out.cancelled || cancelled(),
        unreadable_root: tree.root_error,
        unreadable_count: out.unreadable_count.saturating_sub(tree.cancelled_lists),
        links_not_entered: out.links_not_entered,
        too_deep: out.too_deep,
    };
    let mut batcher = batcher.into_inner();
    batcher.flush();
    (batcher.sink)(Event::Done(end));
}

#[cfg(test)]
mod tests;
