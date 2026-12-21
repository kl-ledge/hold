//! The listing service: each folder is listed on a worker thread of its own, sorted there,
//! and handed to the state in growing snapshots, never on the window's thread nor under the
//! state's lock.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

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
}

/// Where a listing's results go: the state, in the app.
pub trait ListingSink: Send + Sync {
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
}

/// How many entries the source hands over at a time: the first ones show after this many,
/// and a cancelled listing stops within this many.
pub const BATCH: usize = 256;

/// The least time between two publications of a listing in progress (at most ten a second).
pub const PUBLISH_EVERY: Duration = Duration::from_millis(100);

/// How many folders are listed at once; more wait their turn.
pub const MAX_RUNNING: usize = 4;

/// One listing's switches, shared by the service and its thread.
#[derive(Clone)]
struct Job {
    generation: u64,
    /// Asked by the source between batches.
    cancelled: Arc<AtomicBool>,
    /// Held while the thread hands a result to the sink; set to false, under it, by a
    /// cancel. Once a cancel has it, no result of the job can reach the sink any more.
    live: Arc<Mutex<bool>>,
}

impl Job {
    fn new(generation: u64) -> Self {
        Self {
            generation,
            cancelled: Arc::new(AtomicBool::new(false)),
            live: Arc::new(Mutex::new(true)),
        }
    }

    fn same(&self, other: &Job) -> bool {
        Arc::ptr_eq(&self.live, &other.live)
    }

    /// Stops the job: the source stops at its next batch, and nothing more reaches the sink
    /// once this returns (it waits for a hand-over in progress to end).
    fn kill(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        *lock(&self.live) = false;
    }
}

/// A listing asked for and not yet running.
struct Pending {
    tab: TabId,
    job: Job,
    dir: PathBuf,
    sort: SortSpec,
    filter: Filter,
    sink: Arc<dyn ListingSink>,
}

#[derive(Default)]
struct Inner {
    /// The listing each tab has, waiting or running.
    current: HashMap<TabId, Job>,
    queue: VecDeque<Pending>,
    /// Threads alive, killed ones still reading included.
    running: usize,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The listing service: one thread per listing, at most [`MAX_RUNNING`] at once, one listing
/// per tab.
///
/// [`start`](Self::start) and [`cancel`](Self::cancel) wait for a hand-over to the sink in
/// progress, and the sink takes the state's lock: never call them while holding that lock.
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
    /// nothing more of that one reaches the sink once this returns.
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
        let job = Job::new(generation);
        let old = {
            let mut inner = lock(&self.inner);
            inner.queue.retain(|p| p.tab != tab);
            let old = inner.current.insert(tab, job.clone());
            inner.queue.push_back(Pending {
                tab,
                job,
                dir,
                sort,
                filter,
                sink,
            });
            pump(&self.inner, &mut inner, &self.source);
            old
        };
        if let Some(old) = old {
            old.kill();
        }
    }

    /// Abandons the listing of `tab`, if any: nothing more of it reaches the sink once this returns.
    pub fn cancel(&self, tab: TabId) {
        let old = {
            let mut inner = lock(&self.inner);
            inner.queue.retain(|p| p.tab != tab);
            inner.current.remove(&tab)
        };
        if let Some(old) = old {
            old.kill();
        }
    }
}

/// Starts waiting listings while threads are free.
fn pump(shared: &Arc<Mutex<Inner>>, inner: &mut Inner, source: &Arc<dyn DirSource>) {
    while inner.running < MAX_RUNNING {
        let Some(pending) = inner.queue.pop_front() else {
            return;
        };
        inner.running += 1;
        let (shared, source) = (shared.clone(), source.clone());
        let spawned = std::thread::Builder::new()
            .name("hold-list".into())
            .spawn(move || {
                let _done = Finished {
                    shared,
                    tab: pending.tab,
                    job: pending.job.clone(),
                    source: source.clone(),
                };
                run(source.as_ref(), &pending);
            });
        if spawned.is_err() {
            inner.running -= 1;
            return;
        }
    }
}

/// Ends a listing's thread, even one whose source panicked: frees its place, forgets the
/// job, and starts a waiting listing.
struct Finished {
    shared: Arc<Mutex<Inner>>,
    tab: TabId,
    job: Job,
    source: Arc<dyn DirSource>,
}

impl Drop for Finished {
    fn drop(&mut self) {
        let mut inner = lock(&self.shared);
        inner.running -= 1;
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

/// One listing, on its own thread.
fn run(source: &dyn DirSource, p: &Pending) {
    let cancelled = || p.job.cancelled.load(Ordering::Relaxed);
    let mut entries: Vec<Entry> = Vec::new();
    let mut last: Option<Instant> = None;
    let result = source.list(&p.dir, BATCH, &cancelled, &mut |batch| {
        entries.extend(batch);
        if !cancelled() && last.is_none_or(|t| t.elapsed() >= PUBLISH_EVERY) {
            publish(p, &entries, false);
            last = Some(Instant::now());
        }
    });
    match result {
        Ok(_) => publish(p, &entries, true),
        Err(ListError::Cancelled) => {}
        Err(error) => {
            let live = lock(&p.job.live);
            if *live {
                p.sink.failed(p.tab, p.job.generation, error);
            }
        }
    }
}

/// Sorts what was received so far, off every lock, then hands it over if the job still lives.
fn publish(p: &Pending, entries: &[Entry], done: bool) {
    let all: Arc<[Entry]> = entries.into();
    let mut order: Vec<u32> = (0..all.len() as u32)
        .filter(|&i| p.filter.accepts(&all[i as usize]))
        .collect();
    p.sort.sort_indices(&all, &mut order);
    let live = lock(&p.job.live);
    if *live {
        p.sink
            .progress(p.tab, p.job.generation, all, order.into(), done);
    }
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
        tell: Mutex<mpsc::Sender<Seen>>,
    }

    impl Recorder {
        fn new() -> (Arc<Self>, mpsc::Receiver<Seen>) {
            let (tx, rx) = mpsc::channel();
            (
                Arc::new(Self {
                    seen: Mutex::new(Vec::new()),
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
    /// waiting `pause` before each batch; a folder whose name starts with `slow` sleeps
    /// ten seconds first (minding `cancelled`), `denied` fails.
    struct Fake {
        n: usize,
        pause: Duration,
        /// Batches handed over so far, all listings together.
        batches: Mutex<usize>,
        /// When set, the source waits on it before every batch after the first.
        gate: Mutex<Option<mpsc::Receiver<()>>>,
    }

    impl Fake {
        fn new(n: usize, pause: Duration) -> Arc<Self> {
            Arc::new(Self {
                n,
                pause,
                batches: Mutex::new(0),
                gate: Mutex::new(None),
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
                let until = Instant::now() + Duration::from_secs(10);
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
            let mut sent = 0;
            let mut first = true;
            while sent < self.n {
                if !first && let Some(gate) = self.gate.lock().unwrap().as_ref() {
                    let _ = gate.recv_timeout(Duration::from_secs(5));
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
                if cancelled() {
                    return Err(ListError::Cancelled);
                }
            }
            Ok(sent)
        }
    }

    fn wait_done(rx: &mpsc::Receiver<Seen>, tab: TabId) -> Seen {
        let until = Instant::now() + Duration::from_secs(10);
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
        let first = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("a first batch");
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
    fn late_batch_of_cancelled_listing_is_dropped() {
        let fake = Fake::new(2000, Duration::ZERO);
        let (open, gate) = mpsc::channel();
        *fake.gate.lock().unwrap() = Some(gate);
        let lister = Lister::new(fake.clone());
        let (sink, rx) = Recorder::new();
        lister.start(
            T1,
            1,
            "ancien".into(),
            SortSpec::default(),
            Filter::default(),
            sink.clone(),
        );
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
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
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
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
        let t = Instant::now();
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
        assert!(
            t.elapsed() < Duration::from_secs(2),
            "took {:?}",
            t.elapsed()
        );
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
        // 40 000 entries in 157 batches, one every 5 ms: about 0.8 s of listing
        let fake = Fake::new(40_000, Duration::from_millis(5));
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
            Filter { show_hidden: true },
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
}
