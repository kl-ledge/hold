// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/search.rs at 00303a5, adapted for Hold.

//! Alt F7, the advanced search (spec lot 5, Partie 2): a [`Finder`] runs one search per tab,
//! off the window's thread, and hands what it finds to a [`FindSink`].
//!
//! **The order of the work.** A name alone, in « Tous les lecteurs indexés » or in folders
//! all on indexed drives, is asked of the name index ([`FindIndex`]): nothing is read. Anything
//! else walks the folders ([`walk`]): in parallel, at a low priority, the results by batches of
//! [`BATCH`]. For each file, the cheapest first: the name, then the size and the date, then the
//! content ([`content`]), read by blocks of [`BLOCK`]. In the archives, the names of their
//! members only ([`archives`]).
//!
//! **What is never done.** A file online only (OneDrive) is never read, nor an archive online
//! only, not even its first bytes: it is skipped and counted. A file refused or locked is
//! counted, never an error that stops the search. A link or a junction is not followed (one
//! out of the folder searched would leave it, one inside would find its files twice, or loop).
//! An expression that takes more than [`SLOW_REGEX`] on a file is cut there, and the file
//! named in [`FindEnd::slow`].
//!
//! **Threads.** Each search has a coordinator (`hold-find`), which alone talks to the sink, and
//! a walk (`hold-find-walk` and its pool), whose threads lower their priority
//! ([`FindSource::lower_thread`]). [`Finder::stop`] returns at once; the coordinator ends the
//! search within a few milliseconds, without waiting for a read that hangs (the walk ends on its
//! own, its results dropped). The disk and the clock come from a [`FindSource`]: Windows in the
//! app, a fake or a temporary folder in tests.

mod archives;
mod content;
#[cfg(test)]
mod tests;
mod walk;

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::listing::TabId;
use hold_core::search::{Advanced, ContentError, ContentMatcher, Hit, Places, Query};

pub use archives::{Member, members_of};

/// The local time zone a search counts « Ces derniers » days and months in.
pub type Tz = Arc<dyn hold_core::format::LocalOffset + Send + Sync>;

/// The most results sent at once, and the batches the walk hands over.
pub const BATCH: usize = 200;

/// The bytes of a file read at once for its content (spec lot 5, Contraintes).
pub const BLOCK: usize = 1 << 20;

/// How long the content rule may take on one file (the time spent matching, not reading):
/// past it, the file is skipped and named in [`FindEnd::slow`].
pub const SLOW_REGEX: Duration = Duration::from_secs(1);

/// The least time between two [`Progress`]: at most ten a second.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// The most results a search gives, as Shift Enter (« Les 10 000 premiers résultats :
/// précisez la recherche. »); past it, it ends with [`FindEnd::truncated`].
pub const MAX_FOUND: usize = hold_core::state::MAX_HITS;

/// How often the coordinator looks at the stop flag while it waits for the walk.
const POLL: Duration = Duration::from_millis(10);

/// `FILE_ATTRIBUTE_OFFLINE`, `FILE_ATTRIBUTE_RECALL_ON_OPEN`,
/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`: what `hold_win::read::is_online_only` reads.
const ONLINE_ONLY: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

/// Whether a file's attributes say its content lives only in the cloud: reading it, even its
/// first bytes, would download it.
pub fn is_online_only(attrs: u32) -> bool {
    attrs & ONLINE_ONLY != 0
}

/// Why a folder, a file or an archive was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindSkip {
    /// Its content lives only in the cloud: counted in [`Progress::online`].
    OnlineOnly,
    /// Windows refused it: counted in [`Progress::refused`].
    Refused,
    /// Another program holds it: counted in [`Progress::refused`] too.
    Locked,
    /// It is no longer there: not counted.
    Gone,
}

/// Where the finder reads the disk and the clock.
pub trait FindSource: Send + Sync + 'static {
    /// The entries of `dir` (size, dates, attributes, [`Entry::link`]), without `.` and `..`.
    /// May block: called on the walk's threads.
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, FindSkip>;
    /// Opens `file` for reading, shared for reading, writing and deleting (nobody is stopped
    /// by the search). Never called for a file [`is_online_only`].
    fn open_read(&self, file: &Path) -> Result<Box<dyn Read + Send>, FindSkip>;
    /// The members of the archive `file` ([`members_of`]); `None` when it is not one (its first
    /// bytes say), [`FindSkip::Refused`] when its table cannot be read. Never called for a file
    /// [`is_online_only`]. `cancelled` is asked between members.
    fn members(
        &self,
        file: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<Member>>, FindSkip>;
    /// Whether `root` is on a spinning disk: then it is walked by one thread, in the
    /// background mode.
    fn spinning(&self, _root: &Path) -> bool {
        false
    }
    /// Lowers the calling thread's priority (each thread of a search calls it once): below
    /// normal, or the background mode on a spinning disk. Nothing by default.
    fn lower_thread(&self, _spinning: bool) {}
    /// The present instant: the durations, the progress' pace, the expressions' time.
    fn now(&self) -> Instant {
        Instant::now()
    }
    /// The present time in Unix milliseconds: « Ces derniers 3 mois ».
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64)
    }
}

/// The name index, as Alt F7 asks it ([`crate::indexer::Indexer`] in the app).
pub trait FindIndex: Send + Sync + 'static {
    /// The entries whose name `query` accepts (all of them when it is empty) under `under` (on
    /// every indexed drive when `None`), the best `max` first. Hidden ones only with `hidden`;
    /// folders only with `folders` (« Dossiers aussi »), so that they never take the files'
    /// room. `None` when `under` is on no indexed drive, or its index is not ready, or when
    /// `cancel` was raised. Blocks: called on the search's coordinator.
    fn find(
        &self,
        query: &Query,
        under: Option<&Path>,
        hidden: bool,
        folders: bool,
        max: usize,
        cancel: &AtomicBool,
    ) -> Option<Vec<Hit>>;
}

/// No index: nothing is found on « Tous les lecteurs indexés », every folder is walked.
pub struct NoIndex;

impl FindIndex for NoIndex {
    fn find(
        &self,
        _query: &Query,
        under: Option<&Path>,
        _hidden: bool,
        _folders: bool,
        _max: usize,
        _cancel: &AtomicBool,
    ) -> Option<Vec<Hit>> {
        under.is_none().then(Vec::new)
    }
}

/// An index known later: the name index starts after the first snapshot
/// ([`crate::hub::SearchConfig`]), the finder before. Until it is [`set`](Self::set), it
/// answers as [`NoIndex`].
#[derive(Default)]
pub struct LateIndex(std::sync::OnceLock<Arc<dyn FindIndex>>);

impl LateIndex {
    /// The index, from now on; a second one is ignored.
    pub fn set(&self, index: Arc<dyn FindIndex>) {
        let _ = self.0.set(index);
    }
}

impl FindIndex for LateIndex {
    fn find(
        &self,
        query: &Query,
        under: Option<&Path>,
        hidden: bool,
        folders: bool,
        max: usize,
        cancel: &AtomicBool,
    ) -> Option<Vec<Hit>> {
        match self.0.get() {
            Some(index) => index.find(query, under, hidden, folders, max, cancel),
            None => NoIndex.find(query, under, hidden, folders, max, cancel),
        }
    }
}

/// One result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The file or folder; for a member of an archive, the archive.
    pub path: PathBuf,
    /// What it is. Found through the index, its size and date are not known (0).
    pub entry: Entry,
    /// The member's path in the archive (`/` separated): the result opens as a folder of the
    /// archive.
    pub inside: Option<String>,
}

/// How a search goes, at most ten times a second ([`PROGRESS_EVERY`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// The files looked at so far (« 12 430 fichiers lus »).
    pub read: u64,
    /// The results sent so far.
    pub found: u64,
    /// The folder being walked.
    pub at: PathBuf,
    /// The files not read because they are online only (« 12 en ligne non lus »).
    pub online: u64,
    /// The files refused or locked (« 3 refusés »).
    pub refused: u64,
    /// The folders listed so far, those asked for among them.
    pub dirs: u64,
}

/// How a search ended: the state writes its line from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindEnd {
    /// Stopped by [`Finder::stop`] (Échap): « Arrêtée : 37 trouvés ».
    pub stopped: bool,
    /// Answered by the index, nothing read: « 37 trouvés dans l'index, en 0,1 s ».
    pub by_index: bool,
    /// The files looked at.
    pub read: u64,
    /// The results sent.
    pub found: u64,
    /// The files not read because they are online only.
    pub online: u64,
    /// The files refused or locked.
    pub refused: u64,
    /// From the start to the end.
    pub took: Duration,
    /// The files where the content rule took more than [`SLOW_REGEX`] (« Expression trop
    /// lente sur facture.pdf : sautée. »), in the order met.
    pub slow: Vec<PathBuf>,
    /// The content rule could not be compiled: nothing was searched (the window checks it
    /// first, so this is not expected).
    pub rule_error: Option<ContentError>,
    /// [`MAX_FOUND`] results were sent, and the search ended there.
    pub truncated: bool,
    /// A folder asked for could not be listed (gone, refused, its share cut).
    pub unread: bool,
    /// The folders listed, those asked for among them.
    pub dirs: u64,
    /// The folders that could not be listed, and why, in the order met; not those gone since
    /// (a flat view names them: « 2 dossiers illisibles, sautés »).
    pub unreadable: Vec<(PathBuf, FindSkip)>,
}

impl FindEnd {
    /// A search whose thread could not start: stopped, nothing found.
    fn unstarted() -> FindEnd {
        FindEnd {
            stopped: true,
            by_index: false,
            read: 0,
            found: 0,
            online: 0,
            refused: 0,
            took: Duration::ZERO,
            slow: Vec::new(),
            rule_error: None,
            truncated: false,
            unread: false,
            dirs: 0,
            unreadable: Vec::new(),
        }
    }
}

/// Where a search's results, progress and end go: into the state, through the hub's intents'
/// queue. Called on the search's coordinator thread (on [`Finder::start`]'s caller when that
/// thread could not start: then only [`ended`](Self::ended)), one call at a time, never after
/// [`ended`](Self::ended), and nothing at all after a search was replaced by another on its tab.
pub trait FindSink: Send + Sync + 'static {
    /// Results, [`BATCH`] at most.
    fn found(&self, tab: TabId, generation: u64, batch: Vec<Found>);
    /// How the search goes.
    fn progress(&self, tab: TabId, generation: u64, progress: Progress);
    /// Ten times a second while a walk goes on, whether or not it moves (it may wait on a slow
    /// folder): for a sink that holds results back.
    fn tick(&self, _tab: TabId, _generation: u64) {}
    /// The search ended: stopped or to its end.
    fn ended(&self, tab: TabId, generation: u64, end: FindEnd);
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A search running, as its tab knows it.
struct Running {
    generation: u64,
    /// Raised by [`Finder::stop`]: the search ends, saying it was stopped.
    cancel: Arc<AtomicBool>,
    /// Raised when another search takes its tab: it ends without a word.
    quiet: Arc<AtomicBool>,
}

/// Runs the advanced searches, one per tab.
pub struct Finder {
    source: Arc<dyn FindSource>,
    index: Arc<dyn FindIndex>,
    running: Arc<Mutex<HashMap<TabId, Running>>>,
}

impl Finder {
    /// A finder reading through `source`, asking `index` for a name alone.
    pub fn new(source: Arc<dyn FindSource>, index: Arc<dyn FindIndex>) -> Finder {
        Finder {
            source,
            index,
            running: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Starts searching `rule` for `tab`, in place of the tab's search before (which ends
    /// without a word); « Ces derniers » days and months are counted in `tz`, the local time.
    /// Returns at once: everything comes to `sink` tagged with `tab` and `generation`.
    pub fn start(
        &self,
        tab: TabId,
        generation: u64,
        rule: Advanced,
        tz: Tz,
        sink: Arc<dyn FindSink>,
    ) {
        self.start_with(tab, generation, rule, tz, sink, false);
    }

    /// Starts reading a flat view for `tab` (spec of the flat view, decision 10): `rule`'s
    /// folders walked as [`start`](Self::start) does, every file sent, without the cap of a
    /// search's results nor the index (which is capped and knows no folder it could not read).
    pub fn start_flat(
        &self,
        tab: TabId,
        generation: u64,
        rule: Advanced,
        tz: Tz,
        sink: Arc<dyn FindSink>,
    ) {
        self.start_with(tab, generation, rule, tz, sink, true);
    }

    fn start_with(
        &self,
        tab: TabId,
        generation: u64,
        rule: Advanced,
        tz: Tz,
        sink: Arc<dyn FindSink>,
        flat: bool,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        let quiet = Arc::new(AtomicBool::new(false));
        if let Some(old) = lock(&self.running).insert(
            tab,
            Running {
                generation,
                cancel: cancel.clone(),
                quiet: quiet.clone(),
            },
        ) {
            old.quiet.store(true, Ordering::Relaxed);
            old.cancel.store(true, Ordering::Relaxed);
        }
        let search = Search {
            tab,
            generation,
            rule,
            tz,
            flat,
            sink: sink.clone(),
            source: self.source.clone(),
            index: self.index.clone(),
            cancel,
            quiet,
            running: self.running.clone(),
        };
        let spawned = std::thread::Builder::new()
            .name("hold-find".into())
            .spawn(move || search.run());
        if spawned.is_err() {
            // (nothing was searched: the tab must not stay on « Recherche… », nor say all was
            // looked at; this once, the sink is told on the caller's thread)
            lock(&self.running).remove(&tab);
            sink.ended(tab, generation, FindEnd::unstarted());
        }
    }

    /// Stops the tab's search (Échap): it ends at once, [`FindEnd::stopped`]. Returns at once.
    pub fn stop(&self, tab: TabId) {
        if let Some(r) = lock(&self.running).get(&tab) {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// One search, on its coordinator thread.
struct Search {
    tab: TabId,
    generation: u64,
    rule: Advanced,
    tz: Tz,
    /// A flat view's reading: no cap, no index.
    flat: bool,
    sink: Arc<dyn FindSink>,
    source: Arc<dyn FindSource>,
    index: Arc<dyn FindIndex>,
    cancel: Arc<AtomicBool>,
    quiet: Arc<AtomicBool>,
    running: Arc<Mutex<HashMap<TabId, Running>>>,
}

/// What the coordinator sends and counts.
struct Out<'a> {
    search: &'a Search,
    pending: Vec<Found>,
    sent: u64,
    /// More than [`MAX_FOUND`] were found: the rest was dropped.
    truncated: bool,
}

impl Out<'_> {
    fn quiet(&self) -> bool {
        self.search.quiet.load(Ordering::Relaxed)
    }

    /// Keeps `batch` to send, up to [`MAX_FOUND`] in all (all of it for a flat view).
    fn add(&mut self, batch: Vec<Found>) {
        let room = if self.search.flat {
            usize::MAX
        } else {
            MAX_FOUND - (self.sent as usize + self.pending.len())
        };
        if batch.len() > room {
            self.truncated = true;
        }
        self.pending.extend(batch.into_iter().take(room));
        if self.pending.len() >= BATCH {
            self.flush();
        }
    }

    fn flush(&mut self) {
        while !self.pending.is_empty() {
            let rest = self.pending.split_off(self.pending.len().min(BATCH));
            let batch = std::mem::replace(&mut self.pending, rest);
            self.sent += batch.len() as u64;
            if !self.quiet() {
                let s = self.search;
                s.sink.found(s.tab, s.generation, batch);
            }
        }
    }
}

impl Search {
    fn run(self) {
        self.source.lower_thread(false);
        let started = self.source.now();
        let mut out = Out {
            search: &self,
            pending: Vec::new(),
            sent: 0,
            truncated: false,
        };
        let mut end = FindEnd {
            stopped: false,
            by_index: false,
            read: 0,
            found: 0,
            online: 0,
            refused: 0,
            took: Duration::ZERO,
            slow: Vec::new(),
            rule_error: None,
            truncated: false,
            unread: false,
            dirs: 0,
            unreadable: Vec::new(),
        };
        // (compiled once: every file and thread of the walk share it)
        let compiled = self
            .rule
            .content
            .as_ref()
            .map(ContentMatcher::new)
            .transpose();
        // a walk that could not start did not search: it ends as stopped, never as complete
        let mut cut = false;
        match compiled {
            Err(e) => end.rule_error = Some(e),
            Ok(content) => {
                if let Some(hits) = self.by_index() {
                    end.by_index = true;
                    out.add(hits);
                } else if !self.cancel.load(Ordering::Relaxed) {
                    cut = !self.walk(content, &mut out, &mut end);
                }
            }
        }
        out.flush();
        end.stopped = (cut || self.cancel.load(Ordering::Relaxed)) && !out.truncated;
        end.truncated = out.truncated;
        end.found = out.sent;
        end.took = self.source.now().saturating_duration_since(started);
        {
            let mut running = lock(&self.running);
            if running.get(&self.tab).is_some_and(|r| {
                r.generation == self.generation && Arc::ptr_eq(&r.quiet, &self.quiet)
            }) {
                running.remove(&self.tab);
            }
        }
        if !self.quiet.load(Ordering::Relaxed) {
            self.sink.ended(self.tab, self.generation, end);
        }
    }

    /// The results of a name alone through the index; `None` when the folders must be
    /// walked. « Tous les lecteurs indexés » always goes through the index; a flat view never.
    fn by_index(&self) -> Option<Vec<Found>> {
        if self.flat {
            return None;
        }
        let r = &self.rule;
        let name_alone = r.content.is_none() && r.size.is_none() && r.modified.is_none();
        let unders: Vec<Option<PathBuf>> = match &r.places {
            Places::Indexed => vec![None],
            // (the index knows neither the members of archives nor where a folder's top ends)
            Places::Folders(paths) if name_alone && r.subfolders && !r.in_archives => {
                walk::roots(paths, true).into_iter().map(Some).collect()
            }
            Places::Folders(_) => return None,
        };
        // one more than kept, to know there are more; the folders left out by the index itself,
        // or they would take the files' room
        let max = MAX_FOUND + 1;
        let mut found = Vec::new();
        for under in unders {
            let hits = self.index.find(
                &r.name,
                under.as_deref(),
                r.hidden,
                r.folders,
                max,
                &self.cancel,
            )?;
            found.extend(
                hits.into_iter()
                    .filter(|h| r.folders || !h.is_dir)
                    .map(from_hit),
            );
        }
        Some(found)
    }

    /// Walks the folders, sending their results as they come, until the walk ends, the
    /// search is stopped or [`MAX_FOUND`] is reached; `content` is the content rule compiled.
    /// `false` when the walk's thread could not start: nothing was searched.
    fn walk(&self, content: Option<ContentMatcher>, out: &mut Out<'_>, end: &mut FindEnd) -> bool {
        let Places::Folders(paths) = &self.rule.places else {
            return true;
        };
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(walk::Shared::new(
            self.source.clone(),
            self.rule.clone(),
            &*self.tz,
            content,
            self.cancel.clone(),
            self.flat,
            tx,
        ));
        let roots = walk::roots(paths, self.rule.subfolders);
        {
            let shared = shared.clone();
            let spawned = std::thread::Builder::new()
                .name("hold-find-walk".into())
                .spawn(move || walk::run(&shared, roots));
            if spawned.is_err() {
                return false;
            }
        }
        let mut last = self.source.now();
        let mut said = None;
        loop {
            if self.cancel.load(Ordering::Relaxed) || out.truncated {
                break;
            }
            match rx.recv_timeout(POLL) {
                Ok(batch) => out.add(batch),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let now = self.source.now();
            if now.saturating_duration_since(last) >= PROGRESS_EVERY {
                out.flush();
                let p = shared.progress(out.sent);
                if said.as_ref() != Some(&p) && !out.quiet() {
                    self.sink.progress(self.tab, self.generation, p.clone());
                }
                if !out.quiet() {
                    self.sink.tick(self.tab, self.generation);
                }
                said = Some(p);
                last = now;
            }
        }
        // the walk sees it and ends on its own; what it still finds is dropped
        shared.halt();
        let p = shared.progress(out.sent);
        end.read = p.read;
        end.online = p.online;
        end.refused = p.refused;
        end.slow = shared.slow();
        end.unread = shared.unread();
        end.dirs = p.dirs;
        end.unreadable = shared.unreadable();
        true
    }
}

/// A hit of the index as a result: its size and date are not known; its attributes are the
/// index's.
fn from_hit(h: Hit) -> Found {
    let name = h
        .path
        .file_name()
        .map_or_else(|| h.path.to_string_lossy(), |n| n.to_string_lossy())
        .into_owned();
    let entry = if h.is_dir {
        Entry::new(&name, EntryKind::Dir, 0, 0, h.attrs | attrs::DIRECTORY)
    } else {
        Entry::new(&name, EntryKind::File, 0, 0, h.attrs)
    };
    Found {
        path: h.path,
        entry,
        inside: None,
    }
}
