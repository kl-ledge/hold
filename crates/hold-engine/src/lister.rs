//! The listing service: each folder is listed on a worker thread of its own, sorted there,
//! and handed to the state in growing snapshots, never on the window's thread nor under the
//! state's lock.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use hold_core::archive::Place;
use hold_core::entry::{Entry, Filter};
use hold_core::listing::{ListError, TabId};
use hold_core::sort::SortSpec;

/// Where folders are read from: the disk on Windows (`hold-win`), a fake in tests.
pub trait DirSource: Send + Sync + 'static {
    /// Lists `dir`, handing its entries to `on_batch` in batches of `batch`; asks
    /// `cancelled` between batches and stops with [`ListError::Cancelled`] when it says yes.
    /// Returns how many entries were listed.
    fn list(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError>;

    /// [`list`](Self::list), telling `on_place` where `dir` is before the first batch: on the
    /// disk unless it is told otherwise. It may be told again as more is known.
    fn list_placed(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let _ = on_place;
        self.list(dir, batch, cancelled, on_batch)
    }

    /// [`list_placed`](Self::list_placed), telling `on_step` each step on its way to a server
    /// (« Sonde du serveur », « Lecture des partages »): nothing by default.
    fn list_stepped(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_step: &mut dyn FnMut(&'static str),
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let _ = on_step;
        self.list_placed(dir, batch, cancelled, on_place, on_batch)
    }
}

/// Where a listing's results go: the state, in the app.
pub trait ListingSink: Send + Sync {
    /// Where the folder `tab` lists at `generation` is: before its first progress, and again
    /// when more is known or the generation changed.
    fn place(&self, tab: TabId, generation: u64, place: Place);
    /// The listing of `tab` at `generation` so far: every entry received, and the order of
    /// the ones the filter shows (indices into `entries`), fully sorted. `done` on the last.
    fn progress(
        &self,
        tab: TabId,
        generation: u64,
        entries: Arc<[Entry]>,
        order: Arc<[u32]>,
        done: bool,
    );
    /// The listing of `tab` at `generation` failed.
    fn failed(&self, tab: TabId, generation: u64, error: ListError);
    /// The listing of `tab` at `generation` reached `step` on its way to a server.
    fn step(&self, tab: TabId, generation: u64, step: &'static str) {
        let _ = (tab, generation, step);
    }
}

/// How many entries the source hands over at a time: the first ones show after this many,
/// and a cancelled listing stops within this many.
pub const BATCH: usize = 256;

/// The least time between two publications of a listing in progress (at most ten a second).
pub const PUBLISH_EVERY: Duration = Duration::from_millis(100);

/// How many folders are listed at once; more wait their turn. A listing given up (its tab
/// went elsewhere) no longer counts, even while its thread is still stuck in the disk; nor does
/// one that turned out to be inside an archive, which may take long to read.
pub const MAX_RUNNING: usize = 4;

/// How many listing threads may live at once, given-up ones still stuck in the disk
/// included: a hard cap, so that a dead drive clicked again and again cannot pile up threads.
pub const MAX_THREADS: usize = 16;

/// What a listing's results are sorted by and handed over under; a resort changes it while
/// the listing runs.
struct Spec {
    generation: u64,
    sort: SortSpec,
    filter: Filter,
    /// The last result (done or failed) is on its way: too late to change.
    over: bool,
}

/// One listing's switches, shared by the service and its thread.
#[derive(Clone)]
struct Job {
    /// Read at each publication.
    spec: Arc<Mutex<Spec>>,
    /// Set when the listing is given up. Asked by the source between batches, and under
    /// `live` before every hand-over to the sink.
    cancelled: Arc<AtomicBool>,
    /// Held while the thread hands a result to the sink; set to false, under it, by a
    /// cancel from another thread. Once a cancel has it, no result of the job can reach the
    /// sink any more.
    live: Arc<Mutex<bool>>,
    /// The thread running the listing, once it runs: a cancel from that very thread (the
    /// sink starting the tab again from inside `failed` or `progress`) must not wait on
    /// `live`, which that thread holds.
    thread: Arc<OnceLock<ThreadId>>,
    /// Whether the job takes one of the [`MAX_RUNNING`] places: from its start until it ends,
    /// is given up or is known to be inside an archive, whichever comes first (the flag makes sure only one of them gives the
    /// place back).
    counted: Arc<AtomicBool>,
}

impl Job {
    fn new(generation: u64, sort: SortSpec, filter: Filter) -> Self {
        Self {
            spec: Arc::new(Mutex::new(Spec {
                generation,
                sort,
                filter,
                over: false,
            })),
            cancelled: Arc::new(AtomicBool::new(false)),
            live: Arc::new(Mutex::new(true)),
            thread: Arc::new(OnceLock::new()),
            counted: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The generation, sort and filter of the next result; for the last one, marks the job
    /// over, so that no resort comes after it.
    fn spec(&self, last: bool) -> (u64, SortSpec, Filter) {
        let mut spec = lock(&self.spec);
        spec.over |= last;
        (spec.generation, spec.sort, spec.filter.clone())
    }

    fn same(&self, other: &Job) -> bool {
        Arc::ptr_eq(&self.live, &other.live)
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Gives the job's place back if it still has it; true when it did. Under `Inner`'s lock.
    fn release(&self, inner: &mut Inner) -> bool {
        let had = self.counted.swap(false, Ordering::SeqCst);
        if had {
            inner.running -= 1;
        }
        had
    }

    /// Stops the job: the source stops at its next batch, and nothing more reaches the sink
    /// once this returns. From another thread it waits for a hand-over in progress to end;
    /// from the job's own thread (inside the sink) the hand-over in progress is this call's
    /// caller, and every later one sees the flag.
    fn kill(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if self.thread.get() != Some(&std::thread::current().id()) {
            *lock(&self.live) = false;
        }
    }

    /// Hands something to the sink unless the job was given up: under `live`, so that a
    /// cancel from another thread waits for it to end.
    fn deliver(&self, hand_over: impl FnOnce()) {
        let live = lock(&self.live);
        if *live && !self.is_cancelled() {
            hand_over();
        }
    }
}

/// A listing asked for and not yet running.
struct Pending {
    tab: TabId,
    job: Job,
    dir: PathBuf,
    sink: Arc<dyn ListingSink>,
}

#[derive(Default)]
struct Inner {
    /// The listing each tab has, waiting or running.
    current: HashMap<TabId, Job>,
    queue: VecDeque<Pending>,
    /// Listings running and not given up: at most [`MAX_RUNNING`].
    running: usize,
    /// Listing threads alive, given-up ones still in the disk included: at most [`MAX_THREADS`].
    threads: usize,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The listing service: one thread per listing, at most [`MAX_RUNNING`] at once, one listing
/// per tab.
///
/// [`start`](Self::start) and [`cancel`](Self::cancel) wait for a hand-over to the sink in
/// progress on another thread, and the sink takes the state's lock: never call them while
/// holding that lock. The sink itself may call them (from inside `failed` or `progress`).
pub struct Lister {
    source: Arc<dyn DirSource>,
    inner: Arc<Mutex<Inner>>,
}

impl Lister {
    /// A service reading from `source`.
    pub fn new(source: Arc<dyn DirSource>) -> Self {
        Self {
            source,
            inner: Arc::new(Mutex::new(Inner::default())),
        }
    }

    /// Lists `dir` for `tab` at `generation`, replacing the tab's listing in progress, if any:
    /// nothing more of that one reaches the sink once this returns, and it is stopped before
    /// the new one starts.
    ///
    /// The entries come to `sink` as they are read: the first batch at once, then at most every
    /// [`PUBLISH_EVERY`], each time with the order of every entry received so far sorted by
    /// `sort` (on the listing's thread), and once more when the listing ends.
    pub fn start(
        &self,
        tab: TabId,
        generation: u64,
        dir: PathBuf,
        sort: SortSpec,
        filter: Filter,
        sink: Arc<dyn ListingSink>,
    ) {
        let job = Job::new(generation, sort, filter);
        let old = {
            let mut inner = lock(&self.inner);
            inner.queue.retain(|p| p.tab != tab);
            let old = inner.current.insert(tab, job.clone());
            if let Some(old) = &old {
                old.release(&mut inner);
            }
            old
        };
        // (outside `Inner`'s lock: the old job may be in its sink, which may call the service)
        if let Some(old) = old {
            old.kill();
        }
        let mut inner = lock(&self.inner);
        // (another start for the tab came in meanwhile: it wins)
        if inner.current.get(&tab).is_some_and(|j| j.same(&job)) {
            inner.queue.push_back(Pending {
                tab,
                job,
                dir,
                sink,
            });
        }
        pump(&self.inner, &mut inner, &self.source);
    }

    /// The listing of `tab` at generation `from`, waiting or running, takes `sort` and `filter`
    /// from its next publication on, and hands its results over under `generation`; the folder
    /// is not read again. False when the tab has no such listing, or when its last result is
    /// on its way already: the caller then [`start`](Self::start)s a new one.
    ///
    /// Never waits: it may be called anywhere but under the state's lock, like the others.
    pub fn resort(
        &self,
        tab: TabId,
        from: u64,
        generation: u64,
        sort: SortSpec,
        filter: Filter,
    ) -> bool {
        let inner = lock(&self.inner);
        let Some(job) = inner.current.get(&tab) else {
            return false;
        };
        let mut spec = lock(&job.spec);
        if spec.over || spec.generation != from || job.is_cancelled() {
            return false;
        }
        spec.generation = generation;
        spec.sort = sort;
        spec.filter = filter;
        true
    }

    /// Abandons the listing of `tab`, if any: nothing more of it reaches the sink once this
    /// returns, and its place goes to a waiting listing even while its thread is still stuck.
    pub fn cancel(&self, tab: TabId) {
        let old = {
            let mut inner = lock(&self.inner);
            inner.queue.retain(|p| p.tab != tab);
            let old = inner.current.remove(&tab);
            if let Some(old) = &old {
                old.release(&mut inner);
            }
            old
        };
        if let Some(old) = old {
            old.kill();
        }
        let mut inner = lock(&self.inner);
        pump(&self.inner, &mut inner, &self.source);
    }
}

/// Starts waiting listings while places and threads are free.
fn pump(shared: &Arc<Mutex<Inner>>, inner: &mut Inner, source: &Arc<dyn DirSource>) {
    while inner.running < MAX_RUNNING && inner.threads < MAX_THREADS {
        let Some(pending) = inner.queue.pop_front() else {
            return;
        };
        if pending.job.is_cancelled() {
            continue;
        }
        pending.job.counted.store(true, Ordering::SeqCst);
        inner.running += 1;
        inner.threads += 1;
        let (shared_there, source_there) = (shared.clone(), source.clone());
        let shared_run = shared.clone();
        let job = pending.job.clone();
        let spawned = std::thread::Builder::new()
            .name("hold-list".into())
            .spawn(move || {
                let _ = pending.job.thread.set(std::thread::current().id());
                let _done = Finished {
                    shared: shared_there,
                    tab: pending.tab,
                    job: pending.job.clone(),
                    source: source_there.clone(),
                };
                run(&source_there, &shared_run, &pending);
            });
        if spawned.is_err() {
            inner.threads -= 1;
            job.release(inner);
            return;
        }
    }
}

/// Ends a listing's thread, even one whose source panicked: frees its thread and, if it
/// still has one, its place; forgets the job, and starts a waiting listing.
struct Finished {
    shared: Arc<Mutex<Inner>>,
    tab: TabId,
    job: Job,
    source: Arc<dyn DirSource>,
}

impl Drop for Finished {
    fn drop(&mut self) {
        let mut inner = lock(&self.shared);
        inner.threads -= 1;
        self.job.release(&mut inner);
        if inner
            .current
            .get(&self.tab)
            .is_some_and(|j| j.same(&self.job))
        {
            inner.current.remove(&self.tab);
        }
        let shared = self.shared.clone();
        pump(&shared, &mut inner, &self.source);
    }
}

/// What a listing has received, and whether some of it waits for the throttle.
struct Received {
    entries: Vec<Entry>,
    /// When the last publication went out.
    last: Option<Instant>,
    /// Entries came in since the last publication.
    held: bool,
}

/// Where a listing's folder is, and the generation the sink was told it under.
#[derive(Default)]
struct Told {
    place: RefCell<Place>,
    at: Cell<Option<u64>>,
}

impl Told {
    /// Tells the sink, if it was not at this generation. Inside [`Job::deliver`].
    fn tell(&self, p: &Pending, generation: u64) {
        if self.at.replace(Some(generation)) != Some(generation) {
            p.sink.place(p.tab, generation, self.place.borrow().clone());
        }
    }
}

/// One listing, on its own thread.
fn run(source: &Arc<dyn DirSource>, shared: &Arc<Mutex<Inner>>, p: &Pending) {
    let told = Told::default();
    let received = RefCell::new(Received {
        entries: Vec::new(),
        last: None,
        held: false,
    });
    // Publishes what the throttle held back once its time has come; called after each batch
    // and at each `cancelled()` the source asks, so that a source stalled after a batch still
    // shows it.
    let catch_up = || {
        let mut r = received.borrow_mut();
        if r.held && !p.job.is_cancelled() && r.last.is_none_or(|t| t.elapsed() >= PUBLISH_EVERY) {
            publish(p, &told, &r.entries, false);
            r.last = Some(Instant::now());
            r.held = false;
        }
    };
    let cancelled = || {
        catch_up();
        p.job.is_cancelled()
    };
    let mut on_place = |place: Place| {
        // (an archive may take long to read: it leaves its place to another folder)
        if place != Place::Disk {
            let mut inner = lock(shared);
            if p.job.release(&mut inner) {
                pump(shared, &mut inner, source);
            }
        }
        let (generation, _, _) = p.job.spec(false);
        *told.place.borrow_mut() = place;
        told.at.set(None);
        p.job.deliver(|| told.tell(p, generation));
    };
    let mut on_batch = |batch| {
        {
            let mut r = received.borrow_mut();
            r.entries.extend(batch);
            r.held = true;
        }
        catch_up();
    };
    let mut on_step = |step: &'static str| {
        let (generation, _, _) = p.job.spec(false);
        p.job.deliver(|| p.sink.step(p.tab, generation, step));
    };
    let result = source.list_stepped(
        &p.dir,
        BATCH,
        &cancelled,
        &mut on_step,
        &mut on_place,
        &mut on_batch,
    );
    match result {
        Ok(_) => publish(p, &told, &received.borrow().entries, true),
        Err(ListError::Cancelled) => {}
        Err(error) => {
            let (generation, _, _) = p.job.spec(true);
            p.job.deliver(|| p.sink.failed(p.tab, generation, error));
        }
    }
}

/// Sorts what was received so far, off every lock, with the sort the job has now, then hands
/// it over if the job still lives. A resort between the two makes this result late: the
/// state drops it, and the next one, the last at least, comes with the new sort.
fn publish(p: &Pending, told: &Told, entries: &[Entry], done: bool) {
    let (generation, sort, filter) = p.job.spec(done);
    let all: Arc<[Entry]> = entries.into();
    let mut order: Vec<u32> = (0..all.len() as u32)
        .filter(|&i| filter.accepts(&all[i as usize]))
        .collect();
    sort.sort_indices(&all, &mut order);
    p.job.deliver(|| {
        told.tell(p, generation);
        p.sink.progress(p.tab, generation, all, order.into(), done);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use hold_core::entry::{EntryKind, attrs};
    use hold_core::sort::SortKey;
    use std::sync::mpsc;

    /// What the sink saw, in order.
    #[derive(Debug, Clone)]
    enum Seen {
        Progress {
            tab: TabId,
            generation: u64,
            names: Vec<String>,
            entries: usize,
            done: bool,
            at: Instant,
        },
        Failed {
            tab: TabId,
            generation: u64,
            error: ListError,
        },
    }

    /// A sink that records everything and tells a channel.
    struct Recorder {
        seen: Mutex<Vec<Seen>>,
        /// Where each listing was told to be, and how many results came before that.
        places: Mutex<Vec<(TabId, u64, Place, usize)>>,
        tell: Mutex<mpsc::Sender<Seen>>,
    }

    impl Recorder {
        fn new() -> (Arc<Self>, mpsc::Receiver<Seen>) {
            let (tx, rx) = mpsc::channel();
            (
                Arc::new(Self {
                    seen: Mutex::new(Vec::new()),
                    places: Mutex::default(),
                    tell: Mutex::new(tx),
                }),
                rx,
            )
        }

        fn seen(&self) -> Vec<Seen> {
            self.seen.lock().unwrap().clone()
        }

        fn record(&self, s: Seen) {
            self.seen.lock().unwrap().push(s.clone());
            let _ = self.tell.lock().unwrap().send(s);
        }
    }

    impl ListingSink for Recorder {
        fn place(&self, tab: TabId, generation: u64, place: Place) {
            let before = self.seen().len();
            self.places
                .lock()
                .unwrap()
                .push((tab, generation, place, before));
        }

        fn progress(
            &self,
            tab: TabId,
            generation: u64,
            entries: Arc<[Entry]>,
            order: Arc<[u32]>,
            done: bool,
        ) {
            let names = order
                .iter()
                .map(|&i| entries[i as usize].name.to_string())
                .collect();
            self.record(Seen::Progress {
                tab,
                generation,
                names,
                entries: entries.len(),
                done,
                at: Instant::now(),
            });
        }

        fn failed(&self, tab: TabId, generation: u64, error: ListError) {
            self.record(Seen::Failed {
                tab,
                generation,
                error,
            });
        }
    }

    /// A folder of `n` files named `f0`… in a scrambled order, handed over in batches,
    /// waiting `pause` before each batch; a folder whose name starts with `slow` never comes
    /// (minding `cancelled`), `denied` fails, `stuck` and `stall` wait for `free`.
    struct Fake {
        n: usize,
        pause: Duration,
        /// Batches handed over so far, all listings together.
        batches: Mutex<usize>,
        /// When set, the source waits on it before every batch after the first.
        gate: Mutex<Option<mpsc::Receiver<()>>>,
        /// Lets go what is stuck or stalled.
        free: AtomicBool,
    }

    /// What another thread has at most to answer: a busy machine may keep it waiting.
    const SOON: Duration = Duration::from_secs(20);

    impl Fake {
        fn new(n: usize, pause: Duration) -> Arc<Self> {
            Arc::new(Self {
                n,
                pause,
                batches: Mutex::new(0),
                gate: Mutex::new(None),
                free: AtomicBool::new(false),
            })
        }
    }

    fn name_at(i: usize) -> String {
        format!("f{}", (i * 7919) % 100_003)
    }

    impl DirSource for Fake {
        fn list(
            &self,
            dir: &Path,
            batch: usize,
            cancelled: &dyn Fn() -> bool,
            on_batch: &mut dyn FnMut(Vec<Entry>),
        ) -> Result<usize, ListError> {
            let name = dir.to_string_lossy();
            if name.starts_with("slow") {
                let until = Instant::now() + SOON * 3;
                while Instant::now() < until {
                    if cancelled() {
                        return Err(ListError::Cancelled);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            if name.starts_with("denied") {
                return Err(ListError::AccessDenied);
            }
            if name.starts_with("stuck") {
                // a drive that does not answer: deaf to `cancelled` until it gives up
                let until = Instant::now() + SOON * 3;
                while !self.free.load(Ordering::SeqCst) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                return Err(ListError::NotReady);
            }
            let deaf = name.starts_with("deaf");
            let stall = name.starts_with("stall");
            let mut sent = 0;
            let mut first = true;
            while sent < self.n {
                if !first && let Some(gate) = self.gate.lock().unwrap().as_ref() {
                    let _ = gate.recv_timeout(SOON);
                }
                first = false;
                std::thread::sleep(self.pause);
                let end = (sent + batch).min(self.n);
                let kind = |i: usize| {
                    if i.is_multiple_of(10) {
                        EntryKind::Dir
                    } else {
                        EntryKind::File
                    }
                };
                let attr = |i: usize| if i % 50 == 1 { attrs::HIDDEN } else { 0 };
                *self.batches.lock().unwrap() += 1;
                on_batch(
                    (sent..end)
                        .map(|i| Entry::new(&name_at(i), kind(i), i as u64, i as i64, attr(i)))
                        .collect(),
                );
                sent = end;
                if stall && sent == 2 * batch {
                    // two batches at once, then nothing until freed, asking `cancelled` meanwhile
                    let until = Instant::now() + SOON * 3;
                    while !self.free.load(Ordering::SeqCst) && Instant::now() < until {
                        if cancelled() {
                            return Err(ListError::Cancelled);
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
                if !deaf && cancelled() {
                    return Err(ListError::Cancelled);
                }
            }
            Ok(sent)
        }
    }

    fn wait_done(rx: &mpsc::Receiver<Seen>, tab: TabId) -> Seen {
        let until = Instant::now() + SOON;
        loop {
            let s = rx
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .expect("the listing ends");
            match &s {
                Seen::Progress {
                    tab: t, done: true, ..
                }
                | Seen::Failed { tab: t, .. }
                    if *t == tab =>
                {
                    return s;
                }
                _ => {}
            }
        }
    }

    const T1: TabId = TabId(1);
    const T2: TabId = TabId(2);

    #[test]
    fn first_batch_published_before_listing_ends() {
        let fake = Fake::new(1000, Duration::ZERO);
        let (open, gate) = mpsc::channel();
        *fake.gate.lock().unwrap() = Some(gate);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            1,
            "dossier".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        let first = rx.recv_timeout(SOON).expect("a first batch");
        match first {
            Seen::Progress {
                generation: 1,
                entries,
                done: false,
                ..
            } => assert_eq!(entries, 256),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            *fake.batches.lock().unwrap(),
            1,
            "the rest is still on the disk"
        );
        for _ in 0..10 {
            let _ = open.send(());
        }
        match wait_done(&rx, T1) {
            Seen::Progress { entries, .. } => assert_eq!(entries, 1000),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn resort_sorts_the_listing_under_way_without_reading_again() {
        let fake = Fake::new(1000, Duration::ZERO);
        let (open, gate) = mpsc::channel();
        *fake.gate.lock().unwrap() = Some(gate);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            1,
            "dossier".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        assert!(matches!(
            rx.recv_timeout(SOON),
            Ok(Seen::Progress { generation: 1, .. })
        ));
        let by_size = SortSpec::default().with_key(SortKey::Size);
        let shown = Filter {
            show_hidden: true,
            ..Filter::default()
        };
        assert!(lister.resort(T1, 1, 2, by_size, shown.clone()), "taken");
        assert!(
            !lister.resort(T1, 1, 3, by_size, shown),
            "not the generation any more"
        );
        for _ in 0..10 {
            let _ = open.send(());
        }
        match wait_done(&rx, T1) {
            Seen::Progress {
                generation,
                names,
                entries,
                ..
            } => {
                assert_eq!(generation, 2);
                assert_eq!(entries, 1000, "every entry, the first batches kept");
                assert_eq!(names.len(), 1000, "the hidden ones shown");
                assert_eq!(
                    names[100],
                    name_at(999),
                    "the biggest file first, after the 100 folders"
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(*fake.batches.lock().unwrap(), 4, "the folder was read once");
        assert!(
            !lister.resort(T1, 2, 4, SortSpec::default(), Filter::default()),
            "over: the caller lists again"
        );
    }

    #[test]
    fn late_batch_of_cancelled_listing_is_dropped() {
        late_batch_is_dropped("ancien");
    }

    #[test]
    fn late_batch_of_a_listing_deaf_to_cancel_is_dropped() {
        late_batch_is_dropped("deaf-ancien");
    }

    fn late_batch_is_dropped(old: &str) {
        let fake = Fake::new(2000, Duration::ZERO);
        let (open, gate) = mpsc::channel();
        *fake.gate.lock().unwrap() = Some(gate);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            1,
            old.into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        assert!(matches!(
            rx.recv_timeout(SOON),
            Ok(Seen::Progress { generation: 1, .. })
        ));
        // another folder is asked for while the first one's next batch is held back
        lister.start(
            T1,
            2,
            "nouveau".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        let cut = sink.seen().len();
        for _ in 0..40 {
            let _ = open.send(());
        }
        wait_done(&rx, T1);
        std::thread::sleep(Duration::from_millis(100));
        let late: Vec<_> = sink.seen()[cut..]
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    Seen::Progress { generation: 1, .. } | Seen::Failed { generation: 1, .. }
                )
            })
            .cloned()
            .collect();
        assert!(
            late.is_empty(),
            "nothing of generation 1 after the new start: {late:?}"
        );
        assert!(matches!(
            sink.seen().last(),
            Some(Seen::Progress {
                generation: 2,
                done: true,
                ..
            })
        ));
    }

    #[test]
    fn cancel_stops_a_listing_and_drops_what_comes_after() {
        let fake = Fake::new(100_000, Duration::from_millis(2));
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            1,
            "gros".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        assert!(rx.recv_timeout(SOON).is_ok());
        lister.cancel(T1);
        let cut = sink.seen().len();
        let batches = *fake.batches.lock().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            sink.seen().len(),
            cut,
            "nothing reaches the sink after cancel"
        );
        assert!(
            *fake.batches.lock().unwrap() <= batches + 1,
            "the source stopped at its next batch"
        );
    }

    #[test]
    fn slow_listing_does_not_block_other_tab() {
        let fake = Fake::new(300, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            1,
            "slow-nas".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        lister.start(
            T2,
            1,
            "local".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        match wait_done(&rx, T2) {
            Seen::Progress {
                tab, entries: 300, ..
            } => assert_eq!(tab, T2),
            other => panic!("{other:?}"),
        }
        // (the slow one would have come much later than `wait_done` waits)
        lister.cancel(T1);
    }

    #[test]
    fn at_most_four_listings_run_at_once_and_the_others_wait() {
        let fake = Fake::new(10, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        for tab in 1..=4 {
            lister.start(
                TabId(tab),
                1,
                format!("slow-{tab}").into(),
                SortSpec::default(),
                Filter::default(),
                sink.clone(),
            );
        }
        lister.start(
            TabId(5),
            1,
            "local".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "the fifth waits for a free thread"
        );
        lister.cancel(TabId(1));
        assert!(matches!(
            wait_done(&rx, TabId(5)),
            Seen::Progress { done: true, .. }
        ));
        for tab in 2..=4 {
            lister.cancel(TabId(tab));
        }
    }

    #[test]
    fn publishes_at_most_ten_times_a_second() {
        // 5 000 entries in 20 batches, one every 40 ms: 0.8 s of listing at least
        let fake = Fake::new(5_000, Duration::from_millis(40));
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        let t = Instant::now();
        lister.start(
            T1,
            1,
            "dossier".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        wait_done(&rx, T1);
        let took = t.elapsed();
        let seen = sink.seen();
        let times: Vec<Instant> = seen
            .iter()
            .map(|s| {
                if let Seen::Progress { at, .. } = s {
                    *at
                } else {
                    unreachable!()
                }
            })
            .collect();
        assert!(
            times.len() <= (took.as_millis() / 100) as usize + 2,
            "{} publications in {took:?}",
            times.len()
        );
        assert!(
            times.len() >= 3,
            "it does publish while listing: {}",
            times.len()
        );
        // between two publications before the last, at least 100 ms
        let middle = &times[1..times.len() - 1];
        for w in middle.windows(2) {
            assert!(
                w[1] - w[0] >= Duration::from_millis(95),
                "{:?}",
                w[1] - w[0]
            );
        }
    }

    #[test]
    fn final_order_is_fully_sorted() {
        let fake = Fake::new(20_000, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        let spec = SortSpec {
            key: SortKey::Name,
            ..SortSpec::default()
        };
        lister.start(
            T1,
            7,
            "dossier".into(),
            spec,
            Filter {
                show_hidden: true,
                ..Filter::default()
            },
            sink.clone(),
        );
        let Seen::Progress {
            generation,
            names,
            entries,
            ..
        } = wait_done(&rx, T1)
        else {
            panic!()
        };
        assert_eq!((generation, entries, names.len()), (7, 20_000, 20_000));
        let mut expected: Vec<Entry> = (0..20_000)
            .map(|i| {
                Entry::new(
                    &name_at(i),
                    if i.is_multiple_of(10) {
                        EntryKind::Dir
                    } else {
                        EntryKind::File
                    },
                    i as u64,
                    i as i64,
                    0,
                )
            })
            .collect();
        expected.sort_by(|a, b| spec.compare(a, b));
        assert_eq!(
            names,
            expected
                .iter()
                .map(|e| e.name.to_string())
                .collect::<Vec<_>>()
        );
        // every publication's order is sorted, not only the last
        for s in sink.seen() {
            if let Seen::Progress { names, .. } = s {
                let dirs = names
                    .iter()
                    .take_while(|n| {
                        expected
                            .iter()
                            .any(|e| &*e.name == n.as_str() && e.is_dir())
                    })
                    .count();
                assert!(
                    names[..dirs]
                        .windows(2)
                        .all(|w| hold_core::sort::natural_cmp(&w[0], &w[1]).is_lt())
                );
                assert!(
                    names[dirs..]
                        .windows(2)
                        .all(|w| hold_core::sort::natural_cmp(&w[0], &w[1]).is_lt())
                );
            }
        }
    }

    #[test]
    fn hidden_entries_are_left_out_of_the_order_but_kept() {
        let fake = Fake::new(500, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            1,
            "dossier".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        let Seen::Progress { names, entries, .. } = wait_done(&rx, T1) else {
            panic!()
        };
        assert_eq!(entries, 500);
        assert_eq!(names.len(), 490, "one in fifty is hidden");
    }

    #[test]
    fn a_failed_listing_is_told_with_its_generation() {
        let fake = Fake::new(10, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            3,
            "denied".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        match wait_done(&rx, T1) {
            Seen::Failed {
                tab,
                generation,
                error,
            } => assert_eq!((tab, generation, error), (T1, 3, ListError::AccessDenied)),
            other => panic!("{other:?}"),
        }
        assert_eq!(sink.seen().len(), 1);
    }

    /// A sink that starts the tab again from inside `failed` or `progress`, as the state does
    /// when a folder has gone (it lists the parent instead).
    struct Restarter {
        lister: std::sync::OnceLock<Arc<Lister>>,
        inner: Arc<Recorder>,
        /// Restart from the first progress of generation 1 instead of from `failed`.
        from_progress: bool,
    }

    impl ListingSink for Restarter {
        fn place(&self, _: TabId, _: u64, _: Place) {}

        fn progress(
            &self,
            tab: TabId,
            generation: u64,
            entries: Arc<[Entry]>,
            order: Arc<[u32]>,
            done: bool,
        ) {
            self.inner.progress(tab, generation, entries, order, done);
            if self.from_progress && generation == 1 {
                self.restart(tab);
            }
        }

        fn failed(&self, tab: TabId, generation: u64, error: ListError) {
            self.inner.failed(tab, generation, error);
            if generation == 1 {
                self.restart(tab);
            }
        }
    }

    impl Restarter {
        /// Lists the tab's parent folder at generation 2, into the plain recorder.
        fn restart(&self, tab: TabId) {
            let sink: Arc<dyn ListingSink> = self.inner.clone();
            self.lister.get().unwrap().start(
                tab,
                2,
                "parent".into(),
                SortSpec::default(),
                Filter::default(),
                sink,
            );
        }
    }

    fn restarts_from_inside_the_sink(first: &str, from_progress: bool) {
        let fake = Fake::new(1000, Duration::from_millis(1));
        let lister = Arc::new(Lister::new(fake.clone()));
        let (recorder, rx) = Recorder::new();
        let sink = Arc::new(Restarter {
            lister: std::sync::OnceLock::new(),
            inner: recorder.clone(),
            from_progress,
        });
        let _ = sink.lister.set(lister.clone());
        lister.start(
            T1,
            1,
            first.into(),
            SortSpec::default(),
            Filter::default(),
            sink,
        );
        let until = Instant::now() + SOON;
        loop {
            let seen = rx
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .expect("generation 2 ends");
            if let Seen::Progress {
                generation: 2,
                done: true,
                entries,
                ..
            } = seen
            {
                assert_eq!(entries, 1000);
                break;
            }
        }
        // the first listing's thread ended and gave its place back
        let deadline = Instant::now() + SOON;
        while lock(&lister.inner).threads > 0 {
            assert!(Instant::now() < deadline, "a listing thread hangs");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        let after_two = recorder
            .seen()
            .iter()
            .skip_while(|s| !matches!(s, Seen::Progress { generation: 2, .. }))
            .any(|s| {
                matches!(
                    s,
                    Seen::Progress { generation: 1, .. } | Seen::Failed { generation: 1, .. }
                )
            });
        assert!(
            !after_two,
            "nothing of generation 1 after generation 2 began"
        );
    }

    #[test]
    fn a_sink_that_starts_again_from_failed_does_not_hang() {
        restarts_from_inside_the_sink("denied", false);
    }

    #[test]
    fn a_sink_that_starts_again_from_progress_does_not_hang() {
        restarts_from_inside_the_sink("dossier", true);
    }

    #[test]
    fn abandoned_stuck_listings_do_not_block_other_tabs() {
        let fake = Fake::new(300, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        for tab in 10..14 {
            lister.start(
                TabId(tab),
                1,
                "stuck".into(),
                SortSpec::default(),
                Filter::default(),
                sink.clone(),
            );
            lister.cancel(TabId(tab));
        }
        lister.start(
            T2,
            1,
            "local".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        match wait_done(&rx, T2) {
            Seen::Progress { entries: 300, .. } => {}
            other => panic!("{other:?}"),
        }
        // (while the four were still stuck)
        fake.free.store(true, Ordering::SeqCst);
        let end = Instant::now() + SOON;
        while lock(&lister.inner).threads > 0 {
            assert!(Instant::now() < end, "a listing thread hangs");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            sink.seen()
                .iter()
                .all(|s| matches!(s, Seen::Progress { tab: T2, .. })),
            "nothing of the abandoned ones"
        );
    }

    #[test]
    fn abandoned_threads_are_capped() {
        let fake = Fake::new(10, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        for tab in 100..100 + MAX_THREADS as u64 {
            lister.start(
                TabId(tab),
                1,
                "stuck".into(),
                SortSpec::default(),
                Filter::default(),
                sink.clone(),
            );
            lister.cancel(TabId(tab));
        }
        assert_eq!(lock(&lister.inner).threads, MAX_THREADS);
        lister.start(
            T2,
            1,
            "local".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "no thread left until a stuck one ends"
        );
        fake.free.store(true, Ordering::SeqCst);
        assert!(matches!(
            wait_done(&rx, T2),
            Seen::Progress { done: true, .. }
        ));
    }

    #[test]
    fn held_back_entries_are_published_when_the_source_stalls() {
        let fake = Fake::new(1000, Duration::ZERO);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        let end = Instant::now() + SOON;
        lister.start(
            T1,
            1,
            "stall".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        // the first batch at once; the second, held back by the throttle, once 100 ms have passed
        let mut got = Vec::new();
        while got.last() != Some(&512) && Instant::now() < end {
            if let Ok(Seen::Progress {
                entries,
                done: false,
                ..
            }) = rx.recv_timeout(Duration::from_millis(50))
            {
                got.push(entries);
            }
        }
        assert_eq!(
            got,
            [256, 512],
            "the held-back batch shows while the source is still stalled"
        );
        fake.free.store(true, Ordering::SeqCst);
        assert!(matches!(
            wait_done(&rx, T1),
            Seen::Progress { entries: 1000, .. }
        ));
    }

    fn in_zip(kind: &str) -> Place {
        Place::Archive(hold_core::archive::ArchivePlace {
            file: "a.zip".into(),
            inner: String::new(),
            kind: kind.into(),
            editable: true,
        })
    }

    /// Archives, by the names that start with `zip`: told to be, then read until the gate
    /// opens, then two batches with the gate between them. The rest is `Fake`'s.
    struct Zips {
        gate: Mutex<mpsc::Receiver<()>>,
        disk: Arc<Fake>,
    }

    impl DirSource for Zips {
        fn list(
            &self,
            dir: &Path,
            batch: usize,
            cancelled: &dyn Fn() -> bool,
            on_batch: &mut dyn FnMut(Vec<Entry>),
        ) -> Result<usize, ListError> {
            self.disk.list(dir, batch, cancelled, on_batch)
        }

        fn list_placed(
            &self,
            dir: &Path,
            batch: usize,
            cancelled: &dyn Fn() -> bool,
            on_place: &mut dyn FnMut(Place),
            on_batch: &mut dyn FnMut(Vec<Entry>),
        ) -> Result<usize, ListError> {
            if !dir.to_string_lossy().starts_with("zip") {
                return self.list(dir, batch, cancelled, on_batch);
            }
            let wait = || {
                let gate = self.gate.lock().unwrap();
                while gate.recv_timeout(Duration::from_millis(5)).is_err() {
                    if cancelled() {
                        return Err(ListError::Cancelled);
                    }
                }
                Ok(())
            };
            on_place(in_zip(""));
            wait()?;
            on_place(in_zip("zip"));
            let one = |n: &str| vec![Entry::new(n, EntryKind::File, 1, 0, 0)];
            on_batch(one("a"));
            wait()?;
            on_batch(one("b"));
            Ok(2)
        }
    }

    fn zips(n: usize) -> (Lister, mpsc::Sender<()>) {
        let (open, gate) = mpsc::channel();
        let disk = Fake::new(n, Duration::ZERO);
        let gate = Mutex::new(gate);
        (Lister::new(Arc::new(Zips { gate, disk })), open)
    }

    fn start(lister: &Lister, tab: TabId, dir: &str, sink: &Arc<Recorder>) {
        let (sort, filter) = (SortSpec::default(), Filter::default());
        lister.start(tab, 1, dir.into(), sort, filter, sink.clone());
    }

    #[test]
    fn a_folder_is_told_to_be_on_the_disk_before_its_entries() {
        let lister = Lister::new(Fake::new(10, Duration::ZERO));
        let (sink, rx) = Recorder::new();
        start(&lister, T1, "dossier", &sink);
        wait_done(&rx, T1);
        assert_eq!(*sink.places.lock().unwrap(), [(T1, 1, Place::Disk, 0)]);
    }

    #[test]
    fn an_archive_is_told_before_it_is_read_and_again_after_a_resort() {
        let (lister, open) = zips(10);
        let (sink, rx) = Recorder::new();
        start(&lister, T1, "zip", &sink);
        open.send(()).unwrap();
        assert!(rx.recv_timeout(SOON).is_ok());
        assert!(lister.resort(T1, 1, 2, SortSpec::default(), Filter::default()));
        open.send(()).unwrap();
        wait_done(&rx, T1);
        let places = sink.places.lock().unwrap().clone();
        assert_eq!(
            places[..2],
            [(T1, 1, in_zip(""), 0), (T1, 1, in_zip("zip"), 0)]
        );
        let (tab, generation, place, _) = places.last().unwrap();
        assert_eq!((*tab, *generation, place), (T1, 2, &in_zip("zip")));
    }

    #[test]
    fn archives_being_read_hold_no_folder_back() {
        let (lister, _open) = zips(10);
        let (sink, rx) = Recorder::new();
        for i in 0..MAX_RUNNING as u64 + 2 {
            start(&lister, TabId(100 + i), "zip", &sink);
        }
        start(&lister, T1, "dossier", &sink);
        assert!(matches!(
            wait_done(&rx, T1),
            Seen::Progress { done: true, .. }
        ));
        for i in 0..MAX_RUNNING as u64 + 2 {
            lister.cancel(TabId(100 + i));
        }
        // (every place given back once: as many listings as before run at once)
        let until = Instant::now() + Duration::from_secs(10);
        while lock(&lister.inner).running != 0 {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
