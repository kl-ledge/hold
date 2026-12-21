//! The hub: the one [`Core`] behind its lock, and everything that turns intents into work
//! and work back into snapshots. The app (Tauri) hands it intents and gets snapshots out
//! through [`Outside`]; nothing here knows Tauri, so it runs in the Linux tests.
//!
//! Lock rule: the state's lock is held only while the state changes or is read. Listings
//! are started and cancelled, sorts run, files open, settings are written and snapshots
//! published after it is released ([`Lister::start`] may wait for a hand-over to the sink,
//! which takes the lock).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use hold_core::drive::Drive;
use hold_core::entry::Entry;
use hold_core::listing::{ListError, TabId};
use hold_core::messages::OpenFailure;
use hold_core::rows::RowsPage;
use hold_core::settings::{self, Settings};
use hold_core::snapshot::Snapshot;
use hold_core::state::{Core, Effects, ListJob, Refusal};

use crate::drives::DrivesSink;
use crate::lister::{DirSource, Lister, ListingSink};

/// The least time between two snapshots: one a frame. Intents and batches within it share
/// one snapshot.
pub const FRAME: Duration = Duration::from_millis(16);

/// What the hub needs from the app around it.
pub trait Outside: Send + Sync + 'static {
    /// Sends a snapshot to the views. Called on the hub's publishing thread.
    fn publish(&self, snapshot: &Snapshot);
    /// Opens a file with its default program. Blocks: called on a worker thread.
    ///
    /// # Errors
    ///
    /// Why it did not open, for the alert line.
    fn open(&self, path: &Path) -> Result<(), OpenFailure>;
    /// Quits Hold (the settings are written already).
    fn quit(&self);
    /// One line of the log: `HOLD_TRACE` timings, a settings file that could not be written.
    fn log(&self, line: &str);
}

/// How the hub is set up.
pub struct HubConfig {
    /// Where the settings are written; `None` never writes them (a newer Hold's file).
    pub settings_path: Option<PathBuf>,
    /// Log the timings (`HOLD_TRACE=1`): start to the first rows, each listing's first rows
    /// and end, each intent to its snapshot.
    pub trace: bool,
    /// When Hold started, for the start's timing.
    pub started: Instant,
    /// The least time between two snapshots: [`FRAME`].
    pub frame: Duration,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The state, its workers and its publications.
pub struct Hub {
    inner: Arc<Inner>,
}

struct Inner {
    core: Mutex<Core>,
    lister: Lister,
    out: Arc<dyn Outside>,
    pacer: Arc<Pacer>,
    saver: Option<Saver>,
    trace: Option<Trace>,
    me: Weak<Inner>,
}

impl Hub {
    /// A hub over `core`, reading folders from `dirs`. Starts its publishing thread, and its
    /// settings writer when there is a path.
    pub fn new(
        core: Core,
        dirs: Arc<dyn DirSource>,
        out: Arc<dyn Outside>,
        config: HubConfig,
    ) -> Self {
        let pacer = Arc::new(Pacer {
            frame: config.frame,
            state: Mutex::default(),
            wake: Condvar::new(),
        });
        let saver = config
            .settings_path
            .map(|path| Saver::start(path, out.clone()));
        let inner = Arc::new_cyclic(|me| Inner {
            core: Mutex::new(core),
            lister: Lister::new(dirs),
            out,
            pacer: pacer.clone(),
            saver,
            trace: config.trace.then(|| Trace::new(config.started)),
            me: me.clone(),
        });
        let weak = Arc::downgrade(&inner);
        let _ = std::thread::Builder::new()
            .name("hold-publish".into())
            .spawn(move || publish_loop(&pacer, &weak));
        Self { inner }
    }

    /// Runs an intent on the state, then does what it asks once the lock is released, and
    /// publishes.
    pub fn intent(&self, f: impl FnOnce(&mut Core) -> Effects) {
        self.inner.intent(f);
    }

    /// The snapshot now, for a view's first paint.
    pub fn snapshot(&self) -> Snapshot {
        lock(&self.inner.core).snapshot()
    }

    /// The settings as they are now (the window's place among them).
    pub fn settings(&self) -> Settings {
        lock(&self.inner.core).settings()
    }

    /// A page of rows (see [`Core::rows`]).
    ///
    /// # Errors
    ///
    /// [`Refusal::Stale`] for a generation no longer the tab's.
    pub fn rows(
        &self,
        tab: TabId,
        generation: u64,
        start: u32,
        count: u32,
    ) -> Result<RowsPage, Refusal> {
        lock(&self.inner.core).rows(tab, generation, start, count)
    }

    /// Where the drives go: into the state, then a snapshot.
    pub fn drives_sink(&self) -> Arc<dyn DrivesSink> {
        Arc::new(DrivesTo(self.inner.me.clone()))
    }

    /// Writes the settings now if they changed since the last write, and waits for it:
    /// before Hold exits.
    pub fn flush(&self) {
        let settings = lock(&self.inner.core).settings();
        if let Some(saver) = &self.inner.saver {
            saver.offer(settings);
            saver.flush();
        }
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.inner.pacer.stop();
    }
}

impl Inner {
    fn intent(&self, f: impl FnOnce(&mut Core) -> Effects) {
        let asked = Instant::now();
        let (fx, settings) = {
            let mut core = lock(&self.core);
            let fx = f(&mut core);
            (fx, core.settings())
        };
        self.after(fx, settings, asked);
    }

    /// What follows a change of the state, off its lock: the settings offered to the
    /// writer, the effects done, a snapshot asked for.
    fn after(&self, fx: Effects, settings: Settings, asked: Instant) {
        if let Some(saver) = &self.saver {
            saver.offer(settings);
        }
        self.apply(fx);
        self.pacer.request(asked);
    }

    fn apply(&self, fx: Effects) {
        for tab in fx.cancel {
            self.lister.cancel(tab);
        }
        for job in fx.list {
            self.start(job);
        }
        for job in fx.resort {
            if !self
                .lister
                .resort(job.tab, job.from, job.generation, job.sort, job.filter)
            {
                // the listing was over already: list again with the new sort
                self.start(job.list());
            }
        }
        for job in fx.sort {
            let me = self.me.clone();
            let _ = std::thread::Builder::new()
                .name("hold-sort".into())
                .spawn(move || {
                    let order = job.order();
                    if let Some(inner) = me.upgrade() {
                        inner.progress(job.tab, job.generation, job.entries, order, true);
                    }
                });
        }
        for job in fx.open {
            let me = self.me.clone();
            let out = self.out.clone();
            let _ = std::thread::Builder::new()
                .name("hold-open".into())
                .spawn(move || {
                    if let Err(failure) = out.open(&job.path)
                        && let Some(inner) = me.upgrade()
                    {
                        inner.intent(|core| {
                            core.on_open_failed(job.tab, &job.name, &failure);
                            Effects::default()
                        });
                    }
                });
        }
        if fx.quit {
            if let Some(saver) = &self.saver {
                saver.flush();
            }
            self.out.quit();
        }
    }

    fn start(&self, job: ListJob) {
        if let Some(trace) = &self.trace {
            trace.listing(job.tab, job.generation, &job.dir);
        }
        let sink: Arc<dyn ListingSink> = Arc::new(ListingTo(self.me.clone()));
        self.lister
            .start(job.tab, job.generation, job.dir, job.sort, job.filter, sink);
    }

    fn progress(
        &self,
        tab: TabId,
        generation: u64,
        entries: Arc<[Entry]>,
        order: Arc<[u32]>,
        done: bool,
    ) {
        let received = entries.len();
        let changed = lock(&self.core).on_progress(tab, generation, entries, order, done);
        if changed {
            if let Some(trace) = &self.trace {
                trace.progress(&*self.out, tab, generation, received, done);
            }
            self.pacer.request(Instant::now());
        }
    }

    fn failed(&self, tab: TabId, generation: u64, error: ListError) {
        let (fx, settings) = {
            let mut core = lock(&self.core);
            let fx = core.on_failed(tab, generation, error);
            (fx, core.settings())
        };
        self.after(fx, settings, Instant::now());
    }
}

/// The listing service's results, into the state.
struct ListingTo(Weak<Inner>);

impl ListingSink for ListingTo {
    fn progress(
        &self,
        tab: TabId,
        generation: u64,
        entries: Arc<[Entry]>,
        order: Arc<[u32]>,
        done: bool,
    ) {
        if let Some(inner) = self.0.upgrade() {
            inner.progress(tab, generation, entries, order, done);
        }
    }

    fn failed(&self, tab: TabId, generation: u64, error: ListError) {
        if let Some(inner) = self.0.upgrade() {
            inner.failed(tab, generation, error);
        }
    }
}

/// The drives, into the state.
struct DrivesTo(Weak<Inner>);

impl DrivesSink for DrivesTo {
    fn drives(&self, drives: Vec<Drive>) {
        if let Some(inner) = self.0.upgrade()
            && lock(&inner.core).set_drives(drives)
        {
            inner.pacer.request(Instant::now());
        }
    }
}

// ---- publishing, a frame at a time ---------------------------------------------------

struct Pacer {
    frame: Duration,
    state: Mutex<PaceState>,
    wake: Condvar,
}

#[derive(Default)]
struct PaceState {
    /// A snapshot is wanted, since this instant (the oldest request not yet published).
    since: Option<Instant>,
    /// When the last snapshot went out.
    last: Option<Instant>,
    stop: bool,
}

impl Pacer {
    /// Asks for a snapshot; requests before it goes out share it.
    fn request(&self, at: Instant) {
        let mut s = lock(&self.state);
        s.since = Some(s.since.map_or(at, |t| t.min(at)));
        self.wake.notify_one();
    }

    fn stop(&self) {
        lock(&self.state).stop = true;
        self.wake.notify_one();
    }
}

/// The publishing thread: waits for a request, waits for the next frame, reads the latest
/// snapshot and sends it. Ends when the hub goes.
fn publish_loop(pacer: &Pacer, inner: &Weak<Inner>) {
    loop {
        let since = {
            let mut s = lock(&pacer.state);
            loop {
                if s.stop {
                    return;
                }
                if s.since.is_some() {
                    let due = s.last.map(|last| last + pacer.frame);
                    match due {
                        Some(due) if Instant::now() < due => {
                            let wait = due - Instant::now();
                            s = pacer
                                .wake
                                .wait_timeout(s, wait)
                                .unwrap_or_else(PoisonError::into_inner)
                                .0;
                            continue;
                        }
                        _ => break,
                    }
                }
                s = pacer.wake.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
            s.last = Some(Instant::now());
            s.since.take()
        };
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let snapshot = lock(&inner.core).snapshot();
        inner.out.publish(&snapshot);
        if let (Some(trace), Some(since)) = (&inner.trace, since) {
            trace.published(&*inner.out, since);
        }
    }
}

// ---- writing the settings ------------------------------------------------------------

/// Writes the settings on a thread of its own, the latest only, and only when they changed.
struct Saver {
    shared: Arc<SaverShared>,
}

struct SaverShared {
    path: PathBuf,
    out: Arc<dyn Outside>,
    /// The settings waiting to be written.
    pending: Mutex<Option<Settings>>,
    wake: Condvar,
    /// The settings last offered: equal ones are not offered again.
    offered: Mutex<Option<Settings>>,
    /// The settings on disk; held while writing.
    written: Mutex<Option<Settings>>,
}

impl SaverShared {
    /// Writes what waits, if it differs from what is on disk.
    fn write_pending(&self) {
        let mut written = lock(&self.written);
        let Some(settings) = lock(&self.pending).take() else {
            return;
        };
        if written.as_ref() == Some(&settings) {
            return;
        }
        match settings::save(&self.path, &settings) {
            Ok(()) => *written = Some(settings),
            Err(e) => self.out.log(&format!("settings: save failed: {e}")),
        }
    }
}

impl Saver {
    fn start(path: PathBuf, out: Arc<dyn Outside>) -> Self {
        let shared = Arc::new(SaverShared {
            path,
            out,
            pending: Mutex::new(None),
            wake: Condvar::new(),
            offered: Mutex::new(None),
            written: Mutex::new(None),
        });
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new()
            .name("hold-settings".into())
            .spawn(move || {
                loop {
                    let Some(shared) = weak.upgrade() else {
                        return;
                    };
                    {
                        let pending = lock(&shared.pending);
                        if pending.is_none() {
                            // (wakes up now and then to notice the hub has gone)
                            drop(
                                shared
                                    .wake
                                    .wait_timeout(pending, Duration::from_secs(1))
                                    .unwrap_or_else(PoisonError::into_inner),
                            );
                        }
                    }
                    shared.write_pending();
                }
            });
        Self { shared }
    }

    /// Hands `settings` to the writer, unless they are the ones offered last.
    fn offer(&self, settings: Settings) {
        {
            let mut offered = lock(&self.shared.offered);
            if offered.as_ref() == Some(&settings) {
                return;
            }
            *offered = Some(settings.clone());
        }
        *lock(&self.shared.pending) = Some(settings);
        self.shared.wake.notify_one();
    }

    /// Writes what waits now, on this thread, and waits for a write in progress.
    fn flush(&self) {
        self.shared.write_pending();
    }
}

// ---- HOLD_TRACE ----------------------------------------------------------------------

struct Trace {
    started: Instant,
    /// Whether the first rows of the launch were logged.
    first: Mutex<bool>,
    /// Listings in progress, by tab and generation.
    listings: Mutex<HashMap<(TabId, u64), Traced>>,
}

/// A listing in progress, as the trace follows it.
struct Traced {
    started: Instant,
    dir: PathBuf,
    /// Its first rows were logged.
    seen: bool,
}

impl Trace {
    fn new(started: Instant) -> Self {
        Self {
            started,
            first: Mutex::new(false),
            listings: Mutex::new(HashMap::new()),
        }
    }

    fn listing(&self, tab: TabId, generation: u64, dir: &Path) {
        lock(&self.listings).insert(
            (tab, generation),
            Traced {
                started: Instant::now(),
                dir: dir.to_path_buf(),
                seen: false,
            },
        );
    }

    fn progress(
        &self,
        out: &dyn Outside,
        tab: TabId,
        generation: u64,
        received: usize,
        done: bool,
    ) {
        {
            let mut first = lock(&self.first);
            if !*first {
                *first = true;
                out.log(&format!(
                    "trace: start to first rows {} ms",
                    self.started.elapsed().as_millis()
                ));
            }
        }
        let mut listings = lock(&self.listings);
        let Some(t) = listings.get_mut(&(tab, generation)) else {
            return;
        };
        let ms = t.started.elapsed().as_millis();
        if !t.seen {
            t.seen = true;
            out.log(&format!(
                "trace: first rows {ms} ms, {received} entries: {}",
                t.dir.display()
            ));
        }
        if done {
            out.log(&format!(
                "trace: listed {ms} ms, {received} entries: {}",
                t.dir.display()
            ));
            listings.remove(&(tab, generation));
        }
    }

    fn published(&self, out: &dyn Outside, since: Instant) {
        out.log(&format!(
            "trace: intent to snapshot {} µs",
            since.elapsed().as_micros()
        ));
    }
}

#[cfg(test)]
mod tests;
