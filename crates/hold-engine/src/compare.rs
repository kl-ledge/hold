//! « Comparer les dossiers » (lot 8): the comparison of a [`CompareJob`], on the `hold-compare`
//! thread, never on the window's. The walk and its rules are [`hold_core::compare`]'s; here
//! are the two trees, of the disk or of a server ([`DirSource`] for the listings, `std::fs` or
//! [`crate::compare_server`] for a contents check), and what is handed to the state ([`run`]).

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hold_core::compare::{self, ContentPair, Line, Side, TreeItem, TreeSource};
use hold_core::listing::ListError;
use hold_core::path;
use hold_core::remote::{Dates, Health, RemoteLocation};
use hold_core::state::{
    CompareEnd, CompareJob, CompareLost, CompareProgress, FileSide, RemoteContents, ToDownload,
};

use crate::compare_server::{self, End, Stop};
use crate::lister::DirSource;
use crate::remote::{RemoteDirs, RemoteError, Session};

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
    /// A server of this side gives its dates to the minute: they are ignored from the start.
    MinuteDates(Side),
    /// What was done with a server beside reading names.
    Progress(CompareProgress),
    /// The comparison ended; nothing comes after.
    Done(CompareEnd),
}

/// The servers a comparison reads, and where a file of one passes while it is compared with
/// another's.
pub struct Servers<'a> {
    /// The open sessions.
    pub dirs: &'a RemoteDirs,
    /// A folder of this PC for what passes from one server to the other.
    pub scratch: &'a Path,
}

/// The lines not sent yet, and when to send them.
struct Batcher<'s> {
    sink: &'s mut dyn FnMut(Event),
    lines: Vec<Line>,
    seen: u64,
    sent_seen: u64,
    progress: CompareProgress,
    sent_progress: CompareProgress,
    last: Instant,
    every: Duration,
    max: usize,
}

impl Batcher<'_> {
    /// Sends what waits if it is time: enough lines, or `every` since the last batch with
    /// something new.
    fn poll(&mut self) {
        let due = self.lines.len() >= self.max
            || (self.last.elapsed() >= self.every && (!self.lines.is_empty() || self.news()));
        if due {
            self.flush();
        }
    }

    /// Whether something was counted since the last batch.
    fn news(&self) -> bool {
        self.seen != self.sent_seen || self.progress != self.sent_progress
    }

    /// Sends what waits, if anything does.
    fn flush(&mut self) {
        if self.lines.is_empty() && !self.news() {
            return;
        }
        self.last = Instant::now();
        if self.progress != self.sent_progress {
            self.sent_progress = self.progress;
            (self.sink)(Event::Progress(self.progress));
        }
        if self.lines.is_empty() && self.seen == self.sent_seen {
            return;
        }
        let lines = std::mem::take(&mut self.lines);
        self.sent_seen = self.seen;
        (self.sink)(Event::Found {
            lines,
            seen: self.seen,
        });
    }
}

/// `rel` (names joined by `\`, "" for the root) under `root`: a server's folders are joined
/// by `/`, the disk's as the system joins them.
fn under(root: &Path, rel: &str) -> PathBuf {
    let remote = RemoteLocation::from_path(root).is_some();
    let mut dir = root.to_path_buf();
    for name in rel.split('\\').filter(|n| !n.is_empty()) {
        match remote {
            true => dir = path::join(&dir, name),
            false => dir.push(name),
        }
    }
    dir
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

/// The two trees.
struct Trees<'a, 's> {
    dirs: &'a dyn DirSource,
    servers: Option<Servers<'a>>,
    /// Who asked, when it is not the window.
    asker: Option<&'a dyn Asker>,
    left: &'a Path,
    right: &'a Path,
    /// The options the walk runs with.
    options: compare::Options,
    remote_contents: RemoteContents,
    cancel: &'a AtomicBool,
    /// Where a server stopped answering: the walk stops there.
    lost: &'a RefCell<Option<CompareLost>>,
    batcher: &'a RefCell<Batcher<'s>>,
    /// The root that could not be listed, with its error as the state words it.
    root_error: Option<(Side, ListError)>,
    /// Listings stopped by the cancel or a lost server: the walk counts them as unreadable,
    /// they are not.
    cut_lists: usize,
    /// The files on a server a contents check has to download.
    to_download: ToDownload,
    /// Files of a pair whose server keeps no date of their own.
    undated: u64,
}

impl Trees<'_, '_> {
    fn root(&self, side: Side) -> &Path {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }

    /// Stopped by the person, or by a server that no longer answers.
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self.lost.borrow().is_some()
            || self.asker.is_some_and(|a| a.stopped())
    }

    fn lose(&self, side: Side, folder: &str) {
        self.lost.borrow_mut().get_or_insert_with(|| CompareLost {
            side,
            folder: folder.to_string(),
            more: false,
        });
    }

    /// The session and the folder of `dir`, when it is on a server.
    fn server(&self, dir: &Path) -> Option<(Arc<dyn Session>, String)> {
        let at = RemoteLocation::from_path(dir)?;
        let session = self.servers.as_ref()?.dirs.session(at.connection)?;
        Some((session, at.path))
    }

    /// Whether `dir` is on a server whose connection is gone.
    fn gone(&self, dir: &Path) -> bool {
        RemoteLocation::from_path(dir).is_some()
            && self
                .server(dir)
                .is_none_or(|(s, _)| matches!(s.health(), Health::Lost { .. }))
    }

    /// The file's own date in place of the listed one, for `items` of the folder `rel` on
    /// `side`, when its server lists when each was sent. Only for the files `other` has too:
    /// each one is a request of its own.
    fn own_dates(
        &mut self,
        side: Side,
        rel: &str,
        items: &mut [TreeItem],
        other: &HashSet<String>,
    ) -> io::Result<()> {
        let dir = under(self.root(side), rel);
        let Some((session, _)) = self.server(&dir) else {
            return Ok(());
        };
        if session.dates() != Dates::Apart {
            return Ok(());
        }
        let paired = |i: &TreeItem| !i.dir && other.contains(&compare::name_key(&i.name));
        self.batcher.borrow_mut().progress.dates_total +=
            items.iter().filter(|i| paired(i)).count() as u64;
        for item in items.iter_mut().filter(|i| paired(i)) {
            if self.stopped() {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            let Some((_, at)) = self.server(&path::join(&dir, &item.name)) else {
                self.lose(side, rel);
                return Err(io::Error::from(io::ErrorKind::NotConnected));
            };
            match session.file_date(&at) {
                Ok(Some(ms)) => item.modified_ms = ms,
                Err(RemoteError::Lost) => {
                    self.lose(side, rel);
                    return Err(io::Error::from(io::ErrorKind::NotConnected));
                }
                // (no date of its own, or not to be read: the date says nothing)
                Ok(None) | Err(_) => {
                    item.modified_ms = 0;
                    self.undated += 1;
                }
            }
            let mut b = self.batcher.borrow_mut();
            b.progress.dates += 1;
            b.poll();
        }
        Ok(())
    }
}

/// The names of the files of `items`, as two names meet.
fn file_keys(items: &[TreeItem]) -> HashSet<String> {
    items
        .iter()
        .filter(|i| !i.dir)
        .map(|i| compare::name_key(&i.name))
        .collect()
}

impl TreeSource for Trees<'_, '_> {
    fn list(&mut self, side: Side, rel: &str) -> io::Result<Vec<TreeItem>> {
        let dir = under(self.root(side), rel);
        let mut items = Vec::new();
        let batcher = self.batcher;
        let listed = self
            .dirs
            .list(&dir, LIST_BATCH, &|| self.stopped(), &mut |batch| {
                items.extend(batch.iter().map(TreeItem::of));
                let mut b = batcher.borrow_mut();
                b.seen += batch.len() as u64;
                b.poll();
            });
        match listed {
            Ok(_) => Ok(items),
            Err(e) => {
                if e == ListError::Cancelled {
                    self.cut_lists += 1;
                } else if RemoteLocation::from_path(&dir).is_some()
                    && (e == ListError::ServerSilent || self.gone(&dir))
                {
                    self.cut_lists += 1;
                    self.lose(side, rel);
                } else if rel.is_empty() && self.root_error.is_none() {
                    self.root_error = Some((side, e));
                }
                Err(io_error(e))
            }
        }
    }

    fn dates(
        &mut self,
        left_rel: &str,
        left: &mut [TreeItem],
        right_rel: &str,
        right: &mut [TreeItem],
    ) -> io::Result<()> {
        if self.options.ignore_date {
            return Ok(());
        }
        let (on_left, on_right) = (file_keys(left), file_keys(right));
        self.own_dates(Side::Left, left_rel, left, &on_right)?;
        self.own_dates(Side::Right, right_rel, right, &on_left)
    }

    fn same_content(
        &mut self,
        left: &str,
        right: &str,
        pair: &ContentPair,
    ) -> io::Result<Option<bool>> {
        let (a, b) = (under(self.left, left), under(self.right, right));
        let on_servers = [&a, &b]
            .iter()
            .filter(|p| RemoteLocation::from_path(p).is_some())
            .count() as u64;
        if on_servers == 0 {
            if let Some(asker) = self.asker
                && (asker.leaves(&a)? || asker.leaves(&b)?)
            {
                asker.left_out();
                return Ok(Some(true));
            }
            return self.same_on_disk(&a, &b);
        }
        // (nothing downloaded before the person said yes: counted, and taken as the same
        // meanwhile)
        if self.remote_contents == RemoteContents::Ask {
            self.to_download.files += on_servers;
            self.to_download.bytes += pair.size * on_servers;
            return Ok(Some(true));
        }
        let folder = left.rsplit_once('\\').map_or("", |(folder, _)| folder);
        let ends = (self.servers.as_ref())
            .ok_or((FileSide::Left, RemoteError::Lost))
            .and_then(|s| {
                let of = |p: &Path, side| End::of(s.dirs, p).map_err(|e| (side, e));
                Ok((of(&a, FileSide::Left)?, of(&b, FileSide::Right)?, s.scratch))
            });
        let batcher = self.batcher;
        let found = ends
            .map_err(|(side, e)| Stop::Failed(side, e))
            .and_then(|(a, b, scratch)| {
                compare_server::first_difference(&a, &b, scratch, &|| self.stopped(), &mut |n| {
                    let mut batcher = batcher.borrow_mut();
                    batcher.progress.downloaded += n;
                    batcher.poll();
                })
            });
        match found {
            Ok(difference) => Ok(Some(difference.is_none())),
            Err(Stop::Cancelled) => Ok(None),
            Err(Stop::Failed(side, RemoteError::Lost)) => {
                let side = match side {
                    FileSide::Left => Side::Left,
                    FileSide::Right => Side::Right,
                };
                self.lose(side, folder);
                Ok(None)
            }
            Err(Stop::Failed(_, e)) => Err(io::Error::other(e.message())),
        }
    }
}

impl Trees<'_, '_> {
    fn same_on_disk(&self, left: &Path, right: &Path) -> io::Result<Option<bool>> {
        let mut a = open(left)?;
        let mut b = open(right)?;
        // (the listing's sizes may be old: a file that changed since is told apart here)
        if a.metadata()?.len() != b.metadata()?.len() {
            return Ok(Some(false));
        }
        let batcher = self.batcher;
        // (lines found before a long read go out while it reads)
        compare::same_reader(
            &mut a,
            &mut b,
            &mut |n| {
                batcher.borrow_mut().poll();
                if let Some(asker) = self.asker {
                    asker.read(n);
                }
            },
            &|| self.stopped(),
        )
    }
}

/// Compares the two folders of `job` through `dirs` (the servers' through `servers`), handing
/// the lines to `sink` by batches ([`BATCH_LINES`] or [`BATCH_EVERY`], whichever comes first,
/// and the last ones before the end), then [`Event::Done`]. Stops soon after `cancel` is set,
/// or a server no longer answers: what was found before goes out, nothing found after. Blocks
/// on the disk and the network: never on the window's thread.
pub fn run(
    dirs: &dyn DirSource,
    servers: Option<Servers<'_>>,
    job: &CompareJob,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(Event),
) {
    run_with(dirs, servers, job, cancel, BATCH_EVERY, BATCH_LINES, sink);
}

/// Opens that very file: Windows drops the dots and the spaces at the end of a plain path, and
/// would open another.
#[cfg(windows)]
fn open(path: &Path) -> io::Result<File> {
    hold_win::read::open_shared(path)
}

#[cfg(not(windows))]
fn open(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// Who asks for a comparison without the window: asked on its thread.
pub trait Asker {
    /// Whether the contents of `file` are not to be read. Its pair is then taken as the same, and
    /// [`left_out`](Self::left_out) called. An error makes it unreadable.
    fn leaves(&self, file: &Path) -> io::Result<bool>;
    /// A pair was left unread.
    fn left_out(&self);
    /// So many more bytes were read of each side.
    fn read(&self, bytes: u64);
    /// Whether nobody waits for it any more; asked while a file is read too. It then sets the
    /// `cancel` of [`run_local`].
    fn stopped(&self) -> bool;
}

/// [`run`] between two folders of this PC, for `asker`.
pub fn run_local(
    dirs: &dyn DirSource,
    job: &CompareJob,
    cancel: &AtomicBool,
    asker: &dyn Asker,
    sink: &mut dyn FnMut(Event),
) {
    let from = Sources {
        dirs,
        servers: None,
        asker: Some(asker),
    };
    run_from(from, job, cancel, (BATCH_EVERY, BATCH_LINES), sink);
}

/// What a comparison reads.
struct Sources<'a> {
    dirs: &'a dyn DirSource,
    servers: Option<Servers<'a>>,
    asker: Option<&'a dyn Asker>,
}

fn run_with(
    dirs: &dyn DirSource,
    servers: Option<Servers<'_>>,
    job: &CompareJob,
    cancel: &AtomicBool,
    every: Duration,
    max: usize,
    sink: &mut dyn FnMut(Event),
) {
    let asker = None;
    let from = Sources {
        dirs,
        servers,
        asker,
    };
    run_from(from, job, cancel, (every, max), sink);
}

fn run_from(
    from: Sources<'_>,
    job: &CompareJob,
    cancel: &AtomicBool,
    (every, max): (Duration, usize),
    sink: &mut dyn FnMut(Event),
) {
    let batcher = RefCell::new(Batcher {
        sink,
        lines: Vec::new(),
        seen: 0,
        sent_seen: 0,
        progress: CompareProgress::default(),
        sent_progress: CompareProgress::default(),
        last: Instant::now(),
        every,
        max,
    });
    let lost = RefCell::new(None);
    let mut tree = Trees {
        dirs: from.dirs,
        servers: from.servers,
        asker: from.asker,
        left: &job.left,
        right: &job.right,
        options: job.options,
        remote_contents: job.remote_contents,
        cancel,
        lost: &lost,
        batcher: &batcher,
        root_error: None,
        cut_lists: 0,
        to_download: ToDownload::default(),
        undated: 0,
    };
    // (dates to the minute say nothing to the second: ignored, unless the person chose)
    if !job.options.ignore_date && !job.date_chosen {
        let minute = [(Side::Left, &job.left), (Side::Right, &job.right)]
            .into_iter()
            .find(|(_, root)| (tree.server(root)).is_some_and(|(s, _)| s.dates() == Dates::Minute));
        if let Some((side, _)) = minute {
            tree.options.ignore_date = true;
            (batcher.borrow_mut().sink)(Event::MinuteDates(side));
        }
    }
    let options = tree.options;
    let cancelled = || cancel.load(Ordering::Relaxed) || lost.borrow().is_some();
    let out = compare::walk(&mut tree, &options, &cancelled, &mut |line| {
        // (a listing cut by the cancel reads as unreadable to the walk: its line is not true)
        if !cancelled() {
            let mut b = batcher.borrow_mut();
            b.lines.push(line);
            b.poll();
        }
    });
    let (root_error, cut_lists) = (tree.root_error, tree.cut_lists);
    let (to_download, undated) = (tree.to_download, tree.undated);
    let by_person = cancel.load(Ordering::Relaxed);
    let lost = lost.borrow().clone().map(|l| CompareLost {
        more: out.left_out > 0,
        ..l
    });
    let end = CompareEnd {
        cancelled: by_person,
        unreadable_root: root_error,
        unreadable_count: out.unreadable_count.saturating_sub(cut_lists),
        links_not_entered: out.links_not_entered,
        too_deep: out.too_deep,
        to_download: (to_download.files > 0 && !by_person && lost.is_none()).then_some(to_download),
        lost,
        undated,
    };
    let mut batcher = batcher.into_inner();
    batcher.flush();
    (batcher.sink)(Event::Done(end));
}

#[cfg(test)]
mod tests;
