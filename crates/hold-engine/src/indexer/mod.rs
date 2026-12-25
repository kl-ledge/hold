// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/indexer.rs at 00303a5, adapted for Hold.

//! Keeps the name [`Index`] of each indexed drive up to date, and searches them all: the
//! [`SearchService`] behind Ctrl F.
//!
//! **One place per root.** The index saved at the last exit answers at once; a volume with a
//! change journal then catches up from it (only the changed folders are listed again), other
//! volumes are walked again once the PC is idle. With nothing saved, the first walk starts at
//! once, and what it walked answers every few seconds while it runs.
//!
//! **Following.** Once a second the journal is read (NTFS, ReFS), or the folders a watcher
//! reported are listed again (other volumes); shares and cloud drives are walked again every
//! half hour. A journal lost (recreated, wrapped, over 200 000 folders changed) means a walk
//! again once the PC is idle, the old index answering meanwhile.
//!
//! **Guards** ([`quota`]): a walk of a volume without a journal is given up after 5 minutes,
//! the root left alone 10 minutes; the position is written every 5 minutes, the whole index
//! every 30 when it changed, and at [`SearchService::stop`].
//!
//! **Threads.** One controller (`hold-indexer`) owns the roots and does all of the above; each
//! walk runs on a thread of its own (and its pool); searches run on `hold-search`, the last
//! asked winning. Every [`SearchService`] method returns at once. The disk, the journal, the
//! clock and the idle time come from an [`IndexSource`]: Windows in the app, a fake in tests.

mod quota;
mod roots;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hold_core::drive::{Drive, DriveKind};
use hold_core::search::{
    self as core_search, DriveIndex, Hit, Media, Query, Rank, RootState, fold, is_system,
};
use hold_core::state::{IndexRoots, SearchJob};

pub use quota::{
    IDLE_BEFORE_WALK, MAX_FOLDERS, POSITION_EVERY, QUIET, REWALK_EVERY, WALK_LIMIT, WHOLE_EVERY,
};
pub use roots::{VolumeFacts, default_roots, file_for, indexed_by_default, rewalked};

use crate::index::{self, Excluded, Index, IndexDirs, NameMatch, Partial, Refresh, read_refresh};
use crate::search::{IndexSink, SearchService};
use quota::{Quota, Save};

/// Where a volume's change journal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Journal {
    /// Changes when the journal is deleted and created again: older positions mean nothing.
    pub id: u64,
    /// The oldest record still kept.
    pub first: i64,
    /// Where the next record will go.
    pub next: i64,
}

/// Why the changes since a kept position cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    /// Another journal now, records dropped before they were read, or more than the most
    /// folders asked for: walk again.
    Lost,
    /// No journal, or the read failed.
    Unreadable,
}

/// Called by a watcher with the folder something changed in, or `None` when it lost track
/// (too much at once): then the root is walked again.
pub type Changed = Box<dyn Fn(Option<PathBuf>) + Send + Sync>;

/// Where the indexer reads the disk, the journal, the clock and the idle time from.
pub trait IndexSource: IndexDirs {
    /// The facts of the volume whose root is `root`; `None` when it does not answer. May
    /// block (a sleeping disk): called on the controller's thread.
    fn volume(&self, root: &Path) -> Option<VolumeFacts>;
    /// The change journal of `root`'s volume, `None` when it has none.
    fn journal(&self, root: &Path) -> Option<Journal>;
    /// The file ids of the folders changed since `from` in journal `id`, and where the journal
    /// is now; [`Gap::Lost`] past `max` folders.
    fn changed_folders(
        &self,
        root: &Path,
        id: u64,
        from: i64,
        max: usize,
    ) -> Result<(HashSet<u64>, i64), Gap>;
    /// Watches `root` and its subfolders; `None` when it cannot. Dropping what it gives lets
    /// the root go (no handle left on it).
    fn watch(&self, root: &Path, changed: Changed) -> Option<Box<dyn Send>>;
    /// How long nobody has touched the keyboard or mouse.
    fn idle_for(&self) -> Duration;
    /// The present instant.
    fn now(&self) -> Instant;
}

/// How often the indexer looks, and how long a search waits for a root being changed.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Between two rounds of the controller: the journal is read each round.
    pub tick: Duration,
    /// How long a search waits for an index held by a writer: past it, that root is left out
    /// of the answer rather than hang the search.
    pub search_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            tick: Duration::from_secs(1),
            search_wait: Duration::from_secs(2),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read<T>(l: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(l: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(PoisonError::into_inner)
}

/// The query of `hold-core`, as the index asks about names.
struct QueryMatch<'a>(&'a Query);

impl NameMatch for QueryMatch<'_> {
    fn matches(&self, name: &str) -> bool {
        self.0.matches_name(&fold(name))
    }

    fn name_rank(&self, name: &str) -> u8 {
        core_search::rank(self.0, name, false, 0, false).class
    }

    fn needs_path(&self) -> bool {
        self.0.needs_path()
    }

    fn matches_path(&self, path: &Path) -> bool {
        self.0.matches_path(&fold(&path.to_string_lossy()))
    }

    fn demoted(&self, folder: &Path) -> bool {
        is_system(folder)
    }
}

/// An index hit as the state sorts it: a demoted hit's class comes after every other one.
fn to_core(h: index::Hit) -> Hit {
    Hit {
        rank: Rank {
            class: h.rank.name + if h.rank.demoted { 3 } else { 0 },
            file: h.rank.file,
            path_len: h.rank.path_len,
        },
        path: h.path,
        is_dir: h.is_dir,
        attrs: h.attrs,
    }
}

/// A root as searches see it.
struct Slot {
    root: PathBuf,
    letter: Option<char>,
    index: RwLock<Option<Index>>,
    /// Whether `index` holds the whole root: not during its first walk, nor after one given
    /// up. A search in a folder must not take a part for the whole (it walks instead), nor is a part written.
    whole: AtomicBool,
    /// The cancel flag of the walk under way, raised when the drive goes.
    walk_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

/// What the controller and the service's methods share.
struct Shared {
    /// The roots searched, in the order of the drives.
    slots: Mutex<Vec<Arc<Slot>>>,
}

enum Command {
    Drives(Vec<Drive>),
    Roots(IndexRoots),
    Excluded(Excluded),
    Retry(char),
    Release(char, Sender<()>),
    Stop,
}

type Reply = Box<dyn FnOnce(u64, Vec<Hit>) + Send>;

/// The search asked last, and the cancel flag of the one running.
struct Mailbox {
    state: Mutex<MailState>,
    wake: Condvar,
}

struct MailState {
    job: Option<(SearchJob, Reply)>,
    running: Arc<AtomicBool>,
    stopped: bool,
}

/// Keeps the name indexes of the drives up to date and searches them.
pub struct Indexer {
    shared: Arc<Shared>,
    commands: Mutex<Sender<Command>>,
    mail: Arc<Mailbox>,
    controller: Mutex<Option<JoinHandle<()>>>,
    searcher: Mutex<Option<JoinHandle<()>>>,
}

impl Indexer {
    /// Starts the controller and the search thread; nothing is indexed until the drives come
    /// ([`SearchService::drives`]). Indexes are kept in `dir`, one file per root; `roots` are
    /// the letters added and left out.
    pub fn start(
        source: Arc<dyn IndexSource>,
        sink: Arc<dyn IndexSink>,
        dir: PathBuf,
        roots: IndexRoots,
        excluded: Excluded,
        timing: Timing,
    ) -> Indexer {
        let shared = Arc::new(Shared {
            slots: Mutex::new(Vec::new()),
        });
        let (tx, rx) = mpsc::channel();
        let controller = {
            let shared = shared.clone();
            let mut c = Controller {
                source,
                sink,
                shared,
                dir,
                excluded: Arc::new(excluded),
                asked: roots,
                drives: Vec::new(),
                facts: HashMap::new(),
                roots: Vec::new(),
                sent: None,
                told_drives: None,
                grown: Cell::new(false),
                released: HashMap::new(),
                timing,
            };
            std::thread::Builder::new()
                .name("hold-indexer".into())
                .spawn(move || c.run(rx))
                .ok()
        };
        let mail = Arc::new(Mailbox {
            state: Mutex::new(MailState {
                job: None,
                running: Arc::new(AtomicBool::new(false)),
                stopped: false,
            }),
            wake: Condvar::new(),
        });
        let searcher = {
            let (shared, mail) = (shared.clone(), mail.clone());
            std::thread::Builder::new()
                .name("hold-search".into())
                .spawn(move || search_loop(&shared, &mail, timing.search_wait))
                .ok()
        };
        Indexer {
            shared,
            commands: Mutex::new(tx),
            mail,
            controller: Mutex::new(controller),
            searcher: Mutex::new(searcher),
        }
    }

    fn send(&self, c: Command) {
        let _ = lock(&self.commands).send(c);
    }

    /// Windows asks to eject or lock drive `letter`: its results leave now, its walk is
    /// cancelled and its watcher dropped, then `done` is told (nothing of Hold's is open on it
    /// any more). Taken again after [`RELEASE_GRACE`] if the drive is still there (the eject
    /// refused by another program).
    pub fn release(&self, letter: char, done: Sender<()>) {
        lock(&self.shared.slots).retain(|s| {
            let keep = !s.letter.is_some_and(|l| l.eq_ignore_ascii_case(&letter));
            if !keep && let Some(cancel) = lock(&s.walk_cancel).as_ref() {
                cancel.store(true, Ordering::Relaxed);
            }
            keep
        });
        self.send(Command::Release(letter.to_ascii_uppercase(), done));
    }
}

/// How long a drive Windows asked to eject is left alone, if it is still there after.
pub const RELEASE_GRACE: Duration = Duration::from_secs(10);

/// How long an eject waits for the index's threads on the drive to end (Windows itself waits
/// a few seconds for the answer).
const RELEASE_WAIT: Duration = Duration::from_secs(2);

/// How long a relisting may take before it is given up (a share that stops answering): the
/// index keeps what it had, the folders are listed again later.
pub const RELIST_LIMIT: Duration = Duration::from_secs(60);

/// Joins `handle` if it ends before `until`; else leaves it (it ends on its own).
fn join_until<T>(handle: JoinHandle<T>, until: Instant) {
    while !handle.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

impl SearchService for Indexer {
    fn search(&self, job: SearchJob, reply: Reply) {
        let mut s = lock(&self.mail.state);
        if s.stopped {
            return;
        }
        // the one running gives up; one waiting is dropped unanswered
        s.running.store(true, Ordering::Relaxed);
        s.job = Some((job, reply));
        self.mail.wake.notify_one();
    }

    fn set_roots(&self, roots: IndexRoots) {
        self.send(Command::Roots(roots));
    }

    fn set_excluded(&self, excluded: Vec<String>) {
        self.send(Command::Excluded(Excluded::from_list(&excluded)));
    }

    fn drives(&self, drives: Vec<Drive>) {
        // a drive gone leaves the results now, not at the controller's next round
        let present = |letter: Option<char>| {
            letter.is_none_or(|l| drives.iter().any(|d| d.letter.eq_ignore_ascii_case(&l)))
        };
        lock(&self.shared.slots).retain(|s| {
            let keep = present(s.letter);
            if !keep && let Some(cancel) = lock(&s.walk_cancel).as_ref() {
                cancel.store(true, Ordering::Relaxed);
            }
            keep
        });
        self.send(Command::Drives(drives));
    }

    fn retry(&self, letter: char) {
        self.send(Command::Retry(letter));
    }

    fn stop(&self) {
        {
            let mut s = lock(&self.mail.state);
            s.stopped = true;
            s.running.store(true, Ordering::Relaxed);
            s.job = None;
            self.mail.wake.notify_all();
        }
        self.send(Command::Stop);
        if let Some(h) = lock(&self.controller).take() {
            let _ = h.join();
        }
        if let Some(h) = lock(&self.searcher).take() {
            let _ = h.join();
        }
    }
}

/// The `hold-search` thread: runs the job asked last, answers it unless a newer one came.
fn search_loop(shared: &Shared, mail: &Mailbox, wait: Duration) {
    loop {
        let (job, reply, cancel) = {
            let mut s = lock(&mail.state);
            loop {
                if s.stopped {
                    return;
                }
                if let Some((job, reply)) = s.job.take() {
                    let cancel = Arc::new(AtomicBool::new(false));
                    s.running = cancel.clone();
                    break (job, reply, cancel);
                }
                s = mail.wake.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
        };
        if let Some(hits) = search_all(shared, &job, &cancel, wait) {
            reply(job.token, hits);
        }
    }
}

/// Alt F7's name: every name when it is empty (« tous les fichiers »); folders only with
/// « Dossiers aussi ».
struct FindMatch<'a>(&'a Query, bool);

impl NameMatch for FindMatch<'_> {
    fn matches(&self, name: &str) -> bool {
        self.0.is_empty() || QueryMatch(self.0).matches(name)
    }

    fn folders(&self) -> bool {
        self.1
    }

    fn name_rank(&self, name: &str) -> u8 {
        if self.0.is_empty() {
            0
        } else {
            QueryMatch(self.0).name_rank(name)
        }
    }

    fn needs_path(&self) -> bool {
        self.0.needs_path()
    }

    fn matches_path(&self, path: &Path) -> bool {
        QueryMatch(self.0).matches_path(path)
    }

    fn demoted(&self, folder: &Path) -> bool {
        is_system(folder)
    }
}

/// How long Alt F7 waits for an index held by a writer before walking instead.
const FIND_WAIT: Duration = Duration::from_secs(2);

impl crate::finder::FindIndex for Indexer {
    fn find(
        &self,
        query: &Query,
        under: Option<&Path>,
        hidden: bool,
        folders: bool,
        max: usize,
        cancel: &AtomicBool,
    ) -> Option<Vec<Hit>> {
        let slots = lock(&self.shared.slots).clone();
        let m = FindMatch(query, folders);
        let mut all = Vec::new();
        let mut covered = under.is_none();
        let until = Instant::now() + FIND_WAIT;
        for slot in slots {
            // (a root held by a writer past the wait is left out: it is not covered)
            let guard = loop {
                match slot.index.try_read() {
                    Ok(g) => break Some(g),
                    Err(TryLockError::Poisoned(p)) => break Some(p.into_inner()),
                    Err(TryLockError::WouldBlock) => {
                        if cancel.load(Ordering::Relaxed) {
                            return None;
                        }
                        if Instant::now() >= until {
                            break None;
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            };
            let Some(ix) = guard.as_ref().and_then(|g| g.as_ref()) else {
                continue;
            };
            // (read under the index's lock: said before a part is put)
            if under.is_some() && !slot.whole.load(Ordering::Acquire) {
                continue;
            }
            match ix.search(&m, under, hidden, max, cancel) {
                Some(hits) => {
                    covered = true;
                    // (the folder searched is not one of its results)
                    all.extend(
                        hits.into_iter()
                            .filter(|h| Some(h.path.as_path()) != under)
                            .map(to_core),
                    );
                }
                None if cancel.load(Ordering::Relaxed) => return None,
                // (`under` is not on this root)
                None => {}
            }
        }
        if !covered || cancel.load(Ordering::Relaxed) {
            return None;
        }
        all.sort_unstable();
        all.truncate(max);
        Some(all)
    }
}

/// Searches every root, the best `job.max` first; `None` when cancelled. A root whose index a
/// writer holds past `wait` (from the start) is left out.
fn search_all(
    shared: &Shared,
    job: &SearchJob,
    cancel: &AtomicBool,
    wait: Duration,
) -> Option<Vec<Hit>> {
    if job.query.is_empty() || job.max == 0 {
        return Some(Vec::new());
    }
    let slots = lock(&shared.slots).clone();
    let until = Instant::now() + wait;
    let m = QueryMatch(&job.query);
    let mut all = Vec::new();
    for slot in slots {
        let guard = loop {
            match slot.index.try_read() {
                Ok(g) => break Some(g),
                Err(TryLockError::Poisoned(p)) => break Some(p.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    if Instant::now() >= until {
                        break None;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        };
        let Some(ix) = guard.as_ref().and_then(|g| g.as_ref()) else {
            continue;
        };
        match ix.search(&m, None, job.hidden, job.max, cancel) {
            Some(hits) => all.extend(hits.into_iter().map(to_core)),
            None if cancel.load(Ordering::Relaxed) => return None,
            None => {}
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    all.sort_unstable();
    all.truncate(job.max);
    Some(all)
}

/// Puts `ix` in the slot; the index it replaces is freed after the write lock (freeing a
/// million entries takes a moment searches need not wait for).
fn put(slot: &Slot, ix: Option<Index>) {
    let old = std::mem::replace(&mut *write(&slot.index), ix);
    drop(old);
}

/// The share of a walk done, when the entries of the last full index are `known`.
fn percent(known: Option<usize>, walked: usize) -> Option<u8> {
    let known = known.filter(|&k| k > 0)?;
    Some((walked * 100 / known).min(99) as u8)
}

/// The folders a watcher reported since the last round.
#[derive(Default)]
struct Dirty {
    dirs: HashSet<PathBuf>,
    /// The watcher lost track: walk again.
    lost: bool,
}

/// What drive `kind` with `facts` is on: USB when Windows calls it removable or external, else
/// by its seek penalty; `None` for a share, a disc, a RAM disk, or a disk that did not say.
fn media(kind: DriveKind, facts: Option<&VolumeFacts>) -> Option<Media> {
    if kind == DriveKind::Removable || facts.is_some_and(|f| f.external) {
        return Some(Media::Usb);
    }
    if kind != DriveKind::Fixed {
        return None;
    }
    match facts?.spinning? {
        true => Some(Media::Hdd),
        false => Some(Media::Ssd),
    }
}

/// Where what the walk of the index kept in `file` left out is written (`d.excluded` by
/// `d.idx`).
fn excluded_file(file: &Path) -> PathBuf {
    file.with_extension("excluded")
}

/// A walk under way.
struct Walk {
    handle: JoinHandle<Index>,
    cancel: Arc<AtomicBool>,
    started: Instant,
    progress: Arc<AtomicUsize>,
    /// A first walk (nothing to search before it): what it walked is searched meanwhile.
    partial: Option<Arc<Partial>>,
    last_partial: Instant,
    /// The journal before the walk: changes from there on are caught up after it.
    journal: Option<Journal>,
    /// Given up at the limit.
    given_up: bool,
    /// What it leaves out, kept beside the index it makes.
    excluded: Arc<Excluded>,
}

/// Changed folders listed again on their own thread (a new folder is walked, a share away
/// can take its time): the controller goes on meanwhile.
struct Relist {
    handle: JoinHandle<Refresh>,
    cancel: Arc<AtomicBool>,
    dirs: Vec<PathBuf>,
    /// The journal's position once applied: (journal id, next record).
    journal: Option<(u64, i64)>,
    started: Instant,
}

/// A root, as the controller follows it.
struct Root {
    slot: Arc<Slot>,
    file: PathBuf,
    journaled: bool,
    spinning: bool,
    rewalked: bool,
    /// Its walk is given up past the limit: a volume without a journal that is a share or is
    /// not NTFS or ReFS (a key; ReFS has no journal Hold reads, its walk still goes to the end).
    /// WHY a share whatever its file system: a mounted share reports the server's, often NTFS.
    bounded: bool,
    state: RootState,
    walk: Option<Walk>,
    /// Changed folders being listed again, off the controller's thread.
    relist: Option<Relist>,
    /// Folders of a relisting given up, listed again after [`RELIST_LIMIT`] (a watcher's root:
    /// the other folders are followed meanwhile).
    late: Option<(Vec<PathBuf>, Instant)>,
    /// A walk is wanted: `Some(true)` when it can wait for the idle PC.
    wanted: Option<bool>,
    given_up: Option<Instant>,
    dirty: Arc<Mutex<Dirty>>,
    watcher: Option<Box<dyn Send>>,
    /// Changed since written whole.
    changed: bool,
    last_save: Instant,
    last_walk: Instant,
    unreadable: u32,
    /// Entries of the last full index, for the percentage of a walk.
    known: Option<usize>,
}

struct Controller {
    source: Arc<dyn IndexSource>,
    sink: Arc<dyn IndexSink>,
    shared: Arc<Shared>,
    dir: PathBuf,
    excluded: Arc<Excluded>,
    /// The drives added and left out (`indexDrives`, `indexSkipped`).
    asked: IndexRoots,
    drives: Vec<Drive>,
    /// Volume facts by root, read once while the drive stays.
    facts: HashMap<PathBuf, Option<VolumeFacts>>,
    roots: Vec<Root>,
    sent: Option<Vec<(PathBuf, RootState)>>,
    /// What was last told of the drives.
    told_drives: Option<Vec<DriveIndex>>,
    /// Drives Windows asked to eject, since then: left alone for [`RELEASE_GRACE`].
    released: HashMap<char, Instant>,
    /// A first walk published more of its index: told again even if no state changed (the
    /// state searches again, the list grows).
    grown: Cell<bool>,
    timing: Timing,
}

impl Controller {
    fn run(&mut self, rx: Receiver<Command>) {
        self.source.lower_thread(false);
        let _ = std::fs::create_dir_all(&self.dir);
        let mut next = Instant::now();
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Command::Drives(d)) => {
                    self.drives = d;
                    self.place();
                }
                Ok(Command::Roots(roots)) => {
                    self.asked = roots;
                    self.place();
                }
                Ok(Command::Excluded(e)) => self.exclude(e),
                Ok(Command::Retry(letter)) => self.retry(letter),
                Ok(Command::Release(letter, done)) => self.release(letter, &done),
                Err(RecvTimeoutError::Timeout) => {
                    self.tick();
                    next = Instant::now() + self.timing.tick;
                }
            }
            self.tell();
        }
        self.finish();
    }

    /// The roots wanted now: new ones placed, gone ones let go.
    fn place(&mut self) {
        let present: HashSet<PathBuf> = self.drives.iter().map(|d| d.root.clone()).collect();
        self.facts.retain(|root, _| present.contains(root));
        let source = self.source.clone();
        let with_facts: Vec<(Drive, Option<VolumeFacts>)> = self
            .drives
            .iter()
            .map(|d| {
                let facts = self
                    .facts
                    .entry(d.root.clone())
                    .or_insert_with(|| {
                        (d.kind != DriveKind::Wsl && !d.no_media)
                            .then(|| source.volume(&d.root))
                            .flatten()
                    })
                    .clone();
                (d.clone(), facts)
            })
            .collect();
        let mut wanted = default_roots(&with_facts, &self.asked);
        wanted.retain(|root| {
            !core_search::root_letter(root).is_some_and(|l| self.released.contains_key(&l))
        });
        let (keep, gone): (Vec<Root>, Vec<Root>) = std::mem::take(&mut self.roots)
            .into_iter()
            .partition(|r| wanted.contains(&r.slot.root));
        for r in gone {
            self.let_go(r);
        }
        self.roots = keep;
        let mut added = Vec::new();
        for root in wanted {
            if self.roots.iter().any(|r| r.slot.root == root) {
                continue;
            }
            let (kind, facts) = with_facts
                .iter()
                .find(|(d, _)| d.root == root)
                .map(|(d, f)| (d.kind, f.clone()))
                .unwrap_or((DriveKind::Unknown, None));
            let r = self.add(root, kind, facts);
            added.push(r.slot.clone());
            self.roots.push(r);
        }
        // the order of the drives
        let order: Vec<PathBuf> = self.drives.iter().map(|d| d.root.clone()).collect();
        self.roots.sort_by_key(|r| {
            order
                .iter()
                .position(|o| *o == r.slot.root)
                .unwrap_or(usize::MAX)
        });
        // (a root kept but taken out of the searches by `drives` meanwhile stays out: its
        // drive is gone, the controller hears it next)
        let mut slots = lock(&self.shared.slots);
        let searched: Vec<Arc<Slot>> = self
            .roots
            .iter()
            .map(|r| r.slot.clone())
            .filter(|s| added.iter().chain(slots.iter()).any(|o| Arc::ptr_eq(o, s)))
            .collect();
        *slots = searched;
    }

    /// A new root: its saved index answers at once, then it catches up (journal) or is walked.
    fn add(&self, root: PathBuf, kind: DriveKind, facts: Option<VolumeFacts>) -> Root {
        let now = self.source.now();
        let journaled = facts.as_ref().is_some_and(|f| f.journaled);
        let file = file_for(&self.dir, &root);
        let loaded = Index::load(&file, &root).ok();
        // (what its walk left out: an index from before Paramètres had the defaults)
        let built = std::fs::read_to_string(excluded_file(&file))
            .map_or_else(|_| Excluded::default(), |text| Excluded::read(&text));
        let known = loaded.as_ref().map(Index::live);
        let has_journal = loaded.as_ref().is_some_and(|ix| ix.journal().is_some());
        let found = loaded.is_some();
        let slot = Arc::new(Slot {
            letter: core_search::root_letter(&root),
            root,
            index: RwLock::new(loaded),
            whole: AtomicBool::new(true),
            walk_cancel: Mutex::new(None),
        });
        let mut r = Root {
            slot,
            file,
            journaled,
            spinning: facts.as_ref().is_some_and(|f| f.spinning == Some(true)),
            rewalked: facts.as_ref().is_some_and(|f| rewalked(kind, f)),
            bounded: !journaled
                && (kind == DriveKind::Network || !facts.as_ref().is_some_and(roots::local_fs)),
            state: RootState::Ready,
            walk: None,
            relist: None,
            late: None,
            wanted: None,
            given_up: None,
            dirty: Arc::new(Mutex::new(Dirty::default())),
            watcher: None,
            changed: false,
            last_save: now,
            last_walk: now,
            unreadable: 0,
            known,
        };
        if !found {
            // nothing to search until it is walked: at once, unless it is a hard drive
            r.state = RootState::Building { percent: None };
            r.wanted = Some(r.spinning);
        } else if !journaled {
            // what changed while Hold was closed is not known: walked again once idle
            r.wanted = Some(true);
        } else if !has_journal {
            r.state = RootState::Redo;
            r.wanted = Some(true);
        }
        if found && r.wanted.is_none() && built.touches(&self.excluded, &r.slot.root) {
            // (the folders left out changed while Hold was closed)
            r.wanted = Some(r.spinning);
        }
        if !journaled {
            // (collected from the start: a walk under way misses nothing)
            let dirty = r.dirty.clone();
            r.watcher = self.source.watch(
                &r.slot.root,
                Box::new(move |dir| {
                    let mut d = lock(&dirty);
                    match dir {
                        Some(dir) => {
                            d.dirs.insert(dir);
                        }
                        None => d.lost = true,
                    }
                }),
            );
        }
        r
    }

    /// Windows asks to eject drive `letter`: its roots are let go, their threads waited for
    /// (a short while: each stops at its next folder), Windows told, and only then the
    /// indexes written (a write takes a moment the eject need not wait for).
    fn release(&mut self, letter: char, done: &Sender<()>) {
        self.released.insert(letter, self.source.now());
        let (gone, keep): (Vec<Root>, Vec<Root>) = std::mem::take(&mut self.roots)
            .into_iter()
            .partition(|r| r.slot.letter == Some(letter));
        self.roots = keep;
        lock(&self.shared.slots).retain(|s| s.letter != Some(letter));
        let until = Instant::now() + RELEASE_WAIT;
        let mut kept = Vec::new();
        for mut r in gone {
            r.watcher = None;
            if let Some(w) = r.walk.take() {
                w.cancel.store(true, Ordering::Relaxed);
                join_until(w.handle, until);
            }
            if let Some(l) = r.relist.take() {
                l.cancel.store(true, Ordering::Relaxed);
                join_until(l.handle, until);
            }
            kept.push(r);
        }
        let _ = done.send(());
        for mut r in kept {
            if r.changed {
                self.save(&mut r, Save::Whole);
            }
        }
    }

    /// A root no longer wanted (its drive gone, or no longer asked for): out of the searches,
    /// its walk cancelled, its watcher dropped; nothing is kept open on it.
    fn let_go(&self, mut r: Root) {
        lock(&self.shared.slots).retain(|s| !Arc::ptr_eq(s, &r.slot));
        if let Some(w) = r.walk.take() {
            w.cancel.store(true, Ordering::Relaxed);
            // (not joined: it ends at its next folder, which fails once the drive is gone)
        }
        if let Some(l) = r.relist.take() {
            l.cancel.store(true, Ordering::Relaxed);
        }
        r.watcher = None;
        if r.changed {
            self.save(&mut r, Save::Whole);
        }
    }

    /// The folders left out changed: each drive whose walk it changes is walked again (its
    /// index answers meanwhile; one being walked starts over).
    fn exclude(&mut self, excluded: Excluded) {
        if self.excluded.same(&excluded) {
            return;
        }
        let before = std::mem::replace(&mut self.excluded, Arc::new(excluded));
        for r in &mut self.roots {
            if !before.touches(&self.excluded, &r.slot.root) {
                continue;
            }
            if let Some(w) = &r.walk {
                // (ends at its next folder, unwritten: `end_walk` drops a cancelled walk)
                w.cancel.store(true, Ordering::Relaxed);
            }
            r.given_up = None;
            r.wanted = Some(r.spinning);
        }
    }

    fn retry(&mut self, letter: char) {
        for r in &mut self.roots {
            let failed = matches!(r.state, RootState::Failed { .. } | RootState::GivenUp);
            if failed
                && r.slot
                    .letter
                    .is_some_and(|l| l.eq_ignore_ascii_case(&letter))
            {
                r.given_up = None;
                if r.walk.is_none() {
                    r.wanted = Some(false);
                }
            }
        }
    }

    /// One round: walks looked after, changes followed, indexes written when due.
    fn tick(&mut self) {
        let now = self.source.now();
        let before = self.released.len();
        self.released
            .retain(|_, at| now.saturating_duration_since(*at) < RELEASE_GRACE);
        if self.released.len() != before {
            self.place();
        }
        let idle = self.source.idle_for();
        let mut roots = std::mem::take(&mut self.roots);
        for r in &mut roots {
            self.step(r, now, idle);
        }
        self.roots = roots;
    }

    fn step(&self, r: &mut Root, now: Instant, idle: Duration) {
        if r.relist.is_some() {
            // (no walk starts meanwhile: its index would take the relisting's place)
            self.end_relist(r, now);
        } else if r.walk.is_some() {
            self.watch_walk(r, now);
        } else if let Some(can_wait) = r.wanted {
            if quota::may_start(can_wait, r.given_up, now, idle) == Quota::Go {
                self.start_walk(r, now);
            }
        } else {
            if r.journaled {
                self.follow_journal(r);
            } else {
                self.follow_watcher(r, now);
            }
            if r.rewalked
                && r.wanted.is_none()
                && now.saturating_duration_since(r.last_walk) >= REWALK_EVERY
                && quota::may_start(false, r.given_up, now, idle) == Quota::Go
            {
                self.start_walk(r, now);
            }
        }
        let since = now.saturating_duration_since(r.last_save);
        let due = quota::save_due(r.changed, since);
        if due != Save::Nothing && r.walk.is_none() && r.relist.is_none() {
            self.save(r, due);
            r.last_save = now;
        }
    }

    fn start_walk(&self, r: &mut Root, now: Instant) {
        r.wanted = None;
        let cancel = Arc::new(AtomicBool::new(false));
        *lock(&r.slot.walk_cancel) = Some(cancel.clone());
        let progress = Arc::new(AtomicUsize::new(0));
        let first = read(&r.slot.index).is_none();
        let partial = first.then(|| Arc::new(Partial::default()));
        let journal = if r.journaled {
            self.source.journal(&r.slot.root)
        } else {
            None
        };
        let excluded = self.excluded.clone();
        let handle = {
            let (source, excluded) = (self.source.clone(), excluded.clone());
            let (root, cancel, progress, partial) = (
                r.slot.root.clone(),
                cancel.clone(),
                progress.clone(),
                partial.clone(),
            );
            std::thread::Builder::new()
                .name("hold-index-walk".into())
                .spawn(move || {
                    let dirs: &dyn IndexDirs = &*source;
                    match partial {
                        Some(p) => {
                            Index::build_into(&root, dirs, &excluded, &cancel, &progress, &p)
                        }
                        None => Index::build(&root, dirs, &excluded, &cancel, &progress),
                    }
                })
        };
        let Ok(handle) = handle else {
            // no thread to be had: tried again next round
            r.wanted = Some(false);
            return;
        };
        r.last_walk = now;
        if first {
            r.state = RootState::Building {
                percent: percent(r.known, 0),
            };
        }
        r.walk = Some(Walk {
            handle,
            cancel,
            started: now,
            progress,
            partial,
            last_partial: now,
            journal,
            given_up: false,
            excluded,
        });
    }

    fn watch_walk(&self, r: &mut Root, now: Instant) {
        let Some(w) = r.walk.as_mut() else { return };
        if w.handle.is_finished() {
            if let Some(w) = r.walk.take() {
                self.end_walk(r, w, now);
            }
            return;
        }
        if !w.given_up && quota::walking(r.bounded, w.started, now) == Quota::GiveUp {
            w.given_up = true;
            w.cancel.store(true, Ordering::Relaxed);
            r.given_up = Some(now);
            r.state = RootState::GivenUp;
            return;
        }
        if let Some(p) = &w.partial
            && now.saturating_duration_since(w.last_partial) >= quota::PARTIAL_EVERY
        {
            w.last_partial = now;
            let snapshot = p.snapshot(&r.slot.root);
            r.slot.whole.store(false, Ordering::Release);
            put(&r.slot, Some(snapshot));
            self.grown.set(true);
        }
        if matches!(r.state, RootState::Building { .. }) {
            let walked = r
                .walk
                .as_ref()
                .map_or(0, |w| w.progress.load(Ordering::Relaxed));
            r.state = RootState::Building {
                percent: percent(r.known, walked),
            };
        }
    }

    fn end_walk(&self, r: &mut Root, w: Walk, now: Instant) {
        *lock(&r.slot.walk_cancel) = None;
        let Ok(mut fresh) = w.handle.join() else {
            r.wanted = Some(true);
            return;
        };
        if w.given_up {
            // what was walked answers when there was nothing else; nothing is written
            if w.partial.is_some() {
                r.slot.whole.store(false, Ordering::Release);
                put(&r.slot, Some(fresh));
            }
            r.state = RootState::GivenUp;
            r.wanted = Some(false);
            return;
        }
        if w.cancel.load(Ordering::Relaxed) {
            return;
        }
        if fresh.live() <= 1 && self.source.list(&r.slot.root).is_none() {
            // the root does not list (a share away): what was there keeps answering
            let old = read(&r.slot.index).is_some() && r.slot.whole.load(Ordering::Acquire);
            if !old {
                put(&r.slot, None);
            }
            r.state = RootState::Failed { old };
            return;
        }
        if let Some(j) = w.journal {
            fresh.set_journal(Some((j.id, j.next)));
        }
        r.known = Some(fresh.live());
        put(&r.slot, Some(fresh));
        r.slot.whole.store(true, Ordering::Release);
        r.given_up = None;
        r.unreadable = 0;
        r.state = RootState::Ready;
        r.changed = true;
        self.save(r, Save::Whole);
        r.last_save = now;
        if !r.changed {
            // (through a file of its own: one cut short would say another list)
            let (file, part) = (
                excluded_file(&r.file),
                excluded_file(&r.file).with_extension("excluded-part"),
            );
            if std::fs::write(&part, w.excluded.written()).is_ok() {
                let _ = std::fs::rename(&part, &file);
            }
        }
    }

    /// Lists again the folders the journal names since the index's position.
    fn follow_journal(&self, r: &mut Root) {
        let pos = read(&r.slot.index).as_ref().and_then(Index::journal);
        let Some((id, from)) = pos else {
            r.state = RootState::Redo;
            r.wanted = Some(true);
            return;
        };
        match self
            .source
            .changed_folders(&r.slot.root, id, from, MAX_FOLDERS)
        {
            Ok((frns, next)) => {
                r.unreadable = 0;
                if matches!(r.state, RootState::Failed { .. }) {
                    // (the journal reads again: the index is followed)
                    r.state = RootState::Ready;
                }
                let dirs = if frns.is_empty() {
                    Vec::new()
                } else {
                    read(&r.slot.index)
                        .as_ref()
                        .map(|ix| ix.journal_dirs(&frns))
                        .unwrap_or_default()
                };
                // the position moves once the folders are applied, not before
                if !self.relist(r, dirs, Some((id, next)))
                    && next != from
                    && let Some(ix) = write(&r.slot.index).as_mut()
                {
                    ix.set_journal(Some((id, next)));
                }
            }
            Err(Gap::Lost) => {
                r.state = RootState::Redo;
                r.wanted = Some(true);
            }
            Err(Gap::Unreadable) => {
                r.unreadable += 1;
                if r.unreadable >= quota::UNREADABLE_LIMIT {
                    r.state = RootState::Redo;
                    r.wanted = Some(true);
                }
            }
        }
    }

    /// Lists again the folders the watcher reported.
    fn follow_watcher(&self, r: &mut Root, now: Instant) {
        if r.late
            .as_ref()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) >= RELIST_LIMIT)
            && let Some((late, _)) = r.late.take()
        {
            lock(&r.dirty).dirs.extend(late);
        }
        let (dirs, lost) = {
            let mut d = lock(&r.dirty);
            (
                d.dirs.drain().collect::<Vec<_>>(),
                std::mem::take(&mut d.lost),
            )
        };
        if lost {
            r.wanted = Some(true);
            return;
        }
        self.relist(r, dirs, None);
    }

    /// Lists `dirs` again into the root's index: planned under a read lock, read on a thread
    /// of its own with no lock, applied by [`Self::end_relist`] under a short write lock. False
    /// when there is nothing to read.
    fn relist(&self, r: &mut Root, dirs: Vec<PathBuf>, journal: Option<(u64, i64)>) -> bool {
        if dirs.is_empty() {
            return false;
        }
        let Some(plan) = read(&r.slot.index)
            .as_ref()
            .map(|ix| ix.plan_refresh(&dirs))
        else {
            return false;
        };
        if plan.is_empty() {
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let handle = {
            let (source, excluded, cancel) =
                (self.source.clone(), self.excluded.clone(), cancel.clone());
            std::thread::Builder::new()
                .name("hold-index-relist".into())
                .spawn(move || {
                    source.lower_thread(false);
                    read_refresh(plan, &*source, &excluded, &cancel)
                })
        };
        match handle {
            Ok(handle) => {
                r.relist = Some(Relist {
                    handle,
                    cancel,
                    dirs,
                    journal,
                    started: self.source.now(),
                });
                true
            }
            Err(_) => {
                // no thread to be had: the folders are listed next round (a watcher's
                // kept; the journal read again from the same place)
                if journal.is_none() {
                    lock(&r.dirty).dirs.extend(dirs);
                }
                true
            }
        }
    }

    /// A relisting done: applied, the journal's position moved after it. Refused (the index
    /// compacted meanwhile), failed, or over [`RELIST_LIMIT`]: listed again next round.
    fn end_relist(&self, r: &mut Root, now: Instant) {
        let Some(l) = r.relist.as_ref() else { return };
        if !l.handle.is_finished() {
            if now.saturating_duration_since(l.started) >= RELIST_LIMIT
                && let Some(l) = r.relist.take()
            {
                // given up: the old index answers, the folders are listed again later (the
                // journal from the same place; a watcher's kept)
                l.cancel.store(true, Ordering::Relaxed);
                if l.journal.is_none() {
                    // added to the folders of a relisting given up before, not in their place
                    let mut dirs = r.late.take().map(|(d, _)| d).unwrap_or_default();
                    dirs.extend(l.dirs);
                    r.late = Some((dirs, now));
                }
            }
            return;
        }
        let Some(l) = r.relist.take() else { return };
        let Ok(refresh) = l.handle.join() else {
            if l.journal.is_none() {
                lock(&r.dirty).dirs.extend(l.dirs);
            }
            return;
        };
        let mut g = write(&r.slot.index);
        let applied = g.as_mut().is_some_and(|ix| ix.apply_refresh(refresh));
        if applied {
            r.changed = true;
            if let (Some(pos), Some(ix)) = (l.journal, g.as_mut()) {
                ix.set_journal(Some(pos));
            }
        } else if l.journal.is_none() {
            drop(g);
            lock(&r.dirty).dirs.extend(l.dirs);
        }
    }

    /// Writes a root's index: its position alone when nothing changed (or whole when the file
    /// is not this index's), else whole, compacted first when a fifth of it is removed.
    fn save(&self, r: &mut Root, what: Save) {
        if !r.slot.whole.load(Ordering::Acquire) || what == Save::Nothing {
            return;
        }
        if what == Save::Position && !r.changed {
            match read(&r.slot.index)
                .as_ref()
                .map(|ix| ix.save_position(&r.file))
            {
                None | Some(Ok(true)) => return,
                Some(_) => {}
            }
        }
        {
            let mut g = write(&r.slot.index);
            if let Some(ix) = g.as_mut()
                && ix.removed() > ix.live() / 5
            {
                ix.compact();
            }
        }
        if let Some(ix) = read(&r.slot.index).as_ref() {
            r.changed = ix.save(&r.file).is_err();
        }
    }

    /// Hold exits: every walk and relisting cancelled, every watcher dropped, every index
    /// written. Not waited for: a listing stuck on a share away must not hold the exit, and
    /// what they find is not written anyway.
    fn finish(&mut self) {
        for r in &mut self.roots {
            r.watcher = None;
            if let Some(w) = r.walk.take() {
                w.cancel.store(true, Ordering::Relaxed);
            }
            if let Some(l) = r.relist.take() {
                l.cancel.store(true, Ordering::Relaxed);
            }
        }
        let mut roots = std::mem::take(&mut self.roots);
        for r in &mut roots {
            let what = if r.changed {
                Save::Whole
            } else {
                Save::Position
            };
            self.save(r, what);
        }
    }

    /// Tells the state how the roots stand, when that changed or a first walk grew.
    fn tell(&mut self) {
        let now: Vec<(PathBuf, RootState)> = self
            .roots
            .iter()
            .map(|r| (r.slot.root.clone(), r.state))
            .collect();
        if self.sent.as_ref() != Some(&now) || self.grown.take() {
            self.sent = Some(now.clone());
            self.sink.state(now);
        }
        let drives = self.drive_index();
        if self.told_drives.as_ref() != Some(&drives) {
            self.told_drives = Some(drives.clone());
            self.sink.drives(drives);
        }
    }

    /// What the index knows of each drive Windows has: WSL's row and a reader without media
    /// left out.
    fn drive_index(&self) -> Vec<DriveIndex> {
        self.drives
            .iter()
            .filter(|d| d.kind != DriveKind::Wsl && d.letter != ' ' && !d.no_media)
            .map(|d| {
                let facts = self.facts.get(&d.root).cloned().flatten();
                let root = self.roots.iter().find(|r| r.slot.root == d.root);
                DriveIndex {
                    letter: d.letter.to_ascii_uppercase(),
                    fs: facts.as_ref().map(|f| f.fs.clone()).unwrap_or_default(),
                    by_default: d.kind == DriveKind::Fixed
                        && facts.as_ref().is_some_and(indexed_by_default),
                    removable: d.kind == DriveKind::Removable
                        || facts.as_ref().is_some_and(|f| f.external),
                    media: media(d.kind, facts.as_ref()),
                    names: root.and_then(|r| r.known).map(|n| n as u64),
                }
            })
            .collect()
    }
}
