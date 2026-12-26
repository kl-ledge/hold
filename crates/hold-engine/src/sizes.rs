//! The folder size service: each folder asked for (Space, Alt Shift Enter) is walked on a
//! worker thread of its own, never on the window's thread nor under the state's lock. Walks
//! are given up by tab and by epoch, as listings are: a tab that lists its folder again (another
//! folder, Ctrl R) starts a new epoch, and nothing of an older one reaches the state any more.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hold_core::listing::{FolderSize, TabId};
use hold_core::sizes_cache::{self, Kept};

/// Where folders are walked: the disk on Windows (`hold-win`), a fake in tests.
pub trait SizeSource: Send + Sync + 'static {
    /// What `dir` weighs, its subfolders included; asks `cancelled` now and then and, when it
    /// says yes, stops with what it has (the service drops it).
    fn size(&self, dir: &Path, cancelled: &dyn Fn() -> bool) -> FolderSize;

    /// [`size`](Self::size), calling `waits` before a wait that is no walk of the disk (an
    /// archive being read): the walks that follow do not wait for it.
    fn size_or_wait(
        &self,
        dir: &Path,
        cancelled: &dyn Fn() -> bool,
        waits: &mut dyn FnMut(),
    ) -> FolderSize {
        let _ = waits;
        self.size(dir, cancelled)
    }
}

/// Where the sizes go: the state, in the app. Called on the walk's thread; it must not call
/// the service back (the hub queues an intent).
pub trait SizeSink: Send + Sync {
    /// Folder `index` of tab `tab`, asked at `epoch`, weighs `size`.
    fn size(&self, tab: TabId, epoch: u64, index: u32, size: FolderSize);
}

/// How many folders are walked at once; more wait their turn. A walk given up (its tab went
/// elsewhere) no longer counts, even while its thread is still stuck in the disk; nor does one
/// that waits for an archive to be read.
pub const MAX_RUNNING: usize = 4;

/// How many walk threads may live at once, given-up ones still stuck in the disk included.
pub const MAX_THREADS: usize = 16;

/// A tab's walks of one epoch: given up together.
#[derive(Clone)]
struct Batch {
    epoch: u64,
    /// Set when the walks are given up; asked by the source as it goes, and under `live`
    /// before every hand-over to the sink.
    cancelled: Arc<AtomicBool>,
    /// Held while a walk hands its size to the sink; set to false, under it, by a cancel. Once
    /// a cancel has it, no size of the batch reaches the sink any more.
    live: Arc<Mutex<bool>>,
}

impl Batch {
    fn new(epoch: u64) -> Self {
        Self {
            epoch,
            cancelled: Arc::new(AtomicBool::new(false)),
            live: Arc::new(Mutex::new(true)),
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn same(&self, other: &Batch) -> bool {
        Arc::ptr_eq(&self.live, &other.live)
    }

    /// Stops the batch: its sources stop at their next question, and nothing more of it
    /// reaches the sink once this returns (it waits for a hand-over in progress).
    fn kill(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        *lock(&self.live) = false;
    }
}

/// A walk asked for.
struct Walk {
    tab: TabId,
    index: u32,
    dir: PathBuf,
    batch: Batch,
    sink: Arc<dyn SizeSink>,
    /// Whether the walk takes one of the [`MAX_RUNNING`] places: from its start until it ends
    /// or is given up or waits for an archive, whichever comes first.
    counted: Arc<AtomicBool>,
}

#[derive(Default)]
struct Inner {
    /// Each tab's batch: the epoch its walks belong to.
    batches: HashMap<TabId, Batch>,
    queue: VecDeque<Walk>,
    /// The places of the walks running, by tab, to give back when the tab's batch goes.
    places: HashMap<TabId, Vec<Arc<AtomicBool>>>,
    /// Walks running and not given up: at most [`MAX_RUNNING`].
    running: usize,
    /// Walk threads alive, given-up ones still in the disk included: at most [`MAX_THREADS`].
    threads: usize,
}

impl Inner {
    /// Gives a place back if the walk still has it.
    fn release(&mut self, counted: &AtomicBool) {
        if counted.swap(false, Ordering::SeqCst) {
            self.running -= 1;
        }
    }

    /// Takes `tab`'s batch away, with its waiting walks and its places; the caller kills it
    /// once `Inner`'s lock is released.
    fn drop_tab(&mut self, tab: TabId) -> Option<Batch> {
        self.queue.retain(|w| w.tab != tab);
        for counted in self.places.remove(&tab).unwrap_or_default() {
            self.release(&counted);
        }
        self.batches.remove(&tab)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The size service: one thread per walk, at most [`MAX_RUNNING`] at once.
///
/// [`start`](Self::start) and [`cancel`](Self::cancel) may wait for a hand-over to the sink in
/// progress: never call them while holding the state's lock.
pub struct Sizer {
    source: Arc<dyn SizeSource>,
    inner: Arc<Mutex<Inner>>,
}

impl Sizer {
    /// A service walking with `source`.
    pub fn new(source: Arc<dyn SizeSource>) -> Self {
        Self {
            source,
            inner: Arc::new(Mutex::new(Inner::default())),
        }
    }

    /// Walks `dir`, folder `index` of tab `tab`, for its size, handed to `sink` with `epoch`.
    /// A new epoch for the tab gives up the walks of its older one first: nothing more of
    /// them reaches the sink once this returns.
    pub fn start(&self, tab: TabId, epoch: u64, index: u32, dir: PathBuf, sink: Arc<dyn SizeSink>) {
        let (batch, old) = {
            let mut inner = lock(&self.inner);
            match inner.batches.get(&tab) {
                Some(b) if b.epoch == epoch => (b.clone(), None),
                _ => {
                    let old = inner.drop_tab(tab);
                    let batch = Batch::new(epoch);
                    inner.batches.insert(tab, batch.clone());
                    (batch, old)
                }
            }
        };
        // (outside `Inner`'s lock: the old batch may be handing a size over)
        if let Some(old) = old {
            old.kill();
        }
        let mut inner = lock(&self.inner);
        // (another epoch for the tab came in meanwhile: it wins)
        if inner.batches.get(&tab).is_some_and(|b| b.same(&batch)) {
            inner.queue.push_back(Walk {
                tab,
                index,
                dir,
                batch,
                sink,
                counted: Arc::new(AtomicBool::new(false)),
            });
        }
        pump(&self.inner, &mut inner, &self.source);
    }

    /// Gives up every walk of `tab`: nothing more of them reaches the sink once this returns,
    /// and their places go to waiting walks even while their threads are still stuck.
    pub fn cancel(&self, tab: TabId) {
        let old = lock(&self.inner).drop_tab(tab);
        if let Some(old) = old {
            old.kill();
        }
        let mut inner = lock(&self.inner);
        pump(&self.inner, &mut inner, &self.source);
    }
}

/// Starts waiting walks while places and threads are free.
fn pump(shared: &Arc<Mutex<Inner>>, inner: &mut Inner, source: &Arc<dyn SizeSource>) {
    while inner.running < MAX_RUNNING && inner.threads < MAX_THREADS {
        let Some(walk) = inner.queue.pop_front() else {
            return;
        };
        if walk.batch.is_cancelled() {
            continue;
        }
        walk.counted.store(true, Ordering::SeqCst);
        inner.running += 1;
        inner.threads += 1;
        inner
            .places
            .entry(walk.tab)
            .or_default()
            .push(walk.counted.clone());
        let counted = walk.counted.clone();
        let tab = walk.tab;
        let (shared_there, source_there) = (shared.clone(), source.clone());
        let shared_run = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("hold-size".into())
            .spawn(move || {
                let _done = Finished {
                    shared: shared_there,
                    tab: walk.tab,
                    counted: walk.counted.clone(),
                    batch: walk.batch.clone(),
                    source: source_there.clone(),
                };
                run(&source_there, &shared_run, &walk);
            });
        if spawned.is_err() {
            inner.threads -= 1;
            inner.release(&counted);
            if let Some(places) = inner.places.get_mut(&tab) {
                places.retain(|c| !Arc::ptr_eq(c, &counted));
            }
            return;
        }
    }
}

/// Ends a walk's thread, even one whose source panicked: frees its thread and, if it still
/// has one, its place; forgets the tab's batch once none of its walks is left, and starts a
/// waiting walk.
struct Finished {
    shared: Arc<Mutex<Inner>>,
    tab: TabId,
    counted: Arc<AtomicBool>,
    batch: Batch,
    source: Arc<dyn SizeSource>,
}

impl Drop for Finished {
    fn drop(&mut self) {
        let mut inner = lock(&self.shared);
        inner.threads -= 1;
        inner.release(&self.counted);
        if let Some(places) = inner.places.get_mut(&self.tab) {
            places.retain(|c| !Arc::ptr_eq(c, &self.counted));
            if places.is_empty() {
                inner.places.remove(&self.tab);
            }
        }
        let tab = self.tab;
        if !inner.places.contains_key(&tab)
            && !inner.queue.iter().any(|w| w.tab == tab)
            && inner.batches.get(&tab).is_some_and(|b| b.same(&self.batch))
        {
            inner.batches.remove(&tab);
        }
        let shared = self.shared.clone();
        pump(&shared, &mut inner, &self.source);
    }
}

/// One walk, on its own thread.
fn run(source: &Arc<dyn SizeSource>, shared: &Arc<Mutex<Inner>>, walk: &Walk) {
    let cancelled = || walk.batch.is_cancelled();
    let mut waits = || {
        let mut inner = lock(shared);
        inner.release(&walk.counted);
        pump(shared, &mut inner, source);
    };
    let size = source.size_or_wait(&walk.dir, &cancelled, &mut waits);
    let live = lock(&walk.batch.live);
    if *live && !walk.batch.is_cancelled() {
        walk.sink.size(walk.tab, walk.batch.epoch, walk.index, size);
    }
}

// ---- the kept sizes' file (lot 3) ----------------------------------------------------

/// How long the writer waits after a change before writing, so that a burst of sizes (Alt
/// Shift Enter, the checks of a folder) is one write.
pub const KEPT_WRITE_AFTER: Duration = Duration::from_secs(2);

/// What writes the content of a [`LaterWriter`] to its file.
type Save<T> = Box<dyn Fn(&T) -> std::io::Result<()> + Send + Sync>;

/// A file written on a thread of its own, the latest content only, a while after a change, so
/// that a burst of changes is one write: `sizes.json` ([`KeptWriter`]) and `tags.json`.
struct LaterShared<T> {
    /// What to write, and where; what failed goes to `log`.
    save: Save<T>,
    /// The content waiting to be written.
    pending: Mutex<Option<T>>,
    wake: Condvar,
    /// Held while writing.
    writing: Mutex<()>,
    log: Box<dyn Fn(&str) + Send + Sync>,
}

impl<T> LaterShared<T> {
    fn write_pending(&self) {
        let _writing = lock(&self.writing);
        let Some(content) = lock(&self.pending).take() else {
            return;
        };
        if let Err(e) = (self.save)(&content) {
            (self.log)(&format!("save failed: {e}"));
        }
    }
}

/// Writes a file on a thread named `name`: the latest content offered only, `after` a change.
pub struct LaterWriter<T> {
    shared: Arc<LaterShared<T>>,
}

impl<T: Send + 'static> LaterWriter<T> {
    /// A writer that `save`s, waiting `after` before each write, on a thread named `name`;
    /// `log` takes what failed.
    pub fn start(
        name: &str,
        after: Duration,
        save: impl Fn(&T) -> std::io::Result<()> + Send + Sync + 'static,
        log: impl Fn(&str) + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(LaterShared {
            save: Box::new(save),
            pending: Mutex::new(None),
            wake: Condvar::new(),
            writing: Mutex::new(()),
            log: Box::new(log),
        });
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                loop {
                    let Some(shared) = weak.upgrade() else {
                        return;
                    };
                    let waiting = {
                        let pending = lock(&shared.pending);
                        if pending.is_none() {
                            // (wakes up now and then to notice the writer has gone)
                            let (pending, _) = shared
                                .wake
                                .wait_timeout(pending, Duration::from_secs(1))
                                .unwrap_or_else(PoisonError::into_inner);
                            pending.is_some()
                        } else {
                            true
                        }
                    };
                    if waiting {
                        drop(shared);
                        std::thread::sleep(after);
                        let Some(shared) = weak.upgrade() else {
                            return;
                        };
                        shared.write_pending();
                    }
                }
            });
        Self { shared }
    }

    /// Hands the content to write; returns at once.
    pub fn offer(&self, content: T) {
        *lock(&self.shared.pending) = Some(content);
        self.shared.wake.notify_one();
    }

    /// Writes what waits now, on this thread: before Hold exits.
    pub fn flush(&self) {
        self.shared.write_pending();
    }
}

/// Writes the kept folder sizes (`sizes.json`) on a `hold-sizes-file` thread: the latest
/// table only, [`KEPT_WRITE_AFTER`] after a change.
pub struct KeptWriter(LaterWriter<Vec<(PathBuf, Kept)>>);

impl KeptWriter {
    /// A writer to `path`; `log` takes what failed.
    pub fn start(path: PathBuf, log: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self::start_after(path, KEPT_WRITE_AFTER, log)
    }

    /// [`start`](Self::start), waiting `after` before each write.
    pub fn start_after(
        path: PathBuf,
        after: Duration,
        log: impl Fn(&str) + Send + Sync + 'static,
    ) -> Self {
        Self(LaterWriter::start(
            "hold-sizes-file",
            after,
            move |entries: &Vec<(PathBuf, Kept)>| sizes_cache::save(&path, entries),
            move |line| log(&format!("sizes: {line}")),
        ))
    }

    /// Hands the table to write (the most recent first); returns at once.
    pub fn offer(&self, entries: Vec<(PathBuf, Kept)>) {
        self.0.offer(entries);
    }

    /// Writes what waits now, on this thread: before Hold exits.
    pub fn flush(&self) {
        self.0.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(20);

    /// Folders weigh their name's length; `lent*` folders wait for their gate (or, without
    /// one, for being cancelled); `sourd*` ones wait for their gate whatever is asked.
    #[derive(Default)]
    struct Disk {
        gates: Mutex<HashMap<PathBuf, Receiver<()>>>,
        /// The folders whose walk saw `cancelled()` say yes.
        stopped: Mutex<Vec<PathBuf>>,
    }

    impl Disk {
        fn gate(&self, dir: &str) -> Sender<()> {
            let (tx, rx) = mpsc::channel();
            lock(&self.gates).insert(PathBuf::from(dir), rx);
            tx
        }
    }

    impl SizeSource for Disk {
        fn size(&self, dir: &Path, cancelled: &dyn Fn() -> bool) -> FolderSize {
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            let gate = lock(&self.gates).remove(dir);
            if name.starts_with("lent") || name.starts_with("sourd") {
                let deaf = name.starts_with("sourd");
                loop {
                    if !deaf && cancelled() {
                        lock(&self.stopped).push(dir.to_path_buf());
                        break;
                    }
                    if let Some(gate) = &gate
                        && gate.recv_timeout(Duration::from_millis(5)).is_ok()
                    {
                        break;
                    }
                    if gate.is_none() {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            }
            FolderSize {
                bytes: name.len() as u64,
                partial: false,
            }
        }
    }

    /// Archives, each being read until its walk is given up.
    struct Reading;

    impl SizeSource for Reading {
        fn size(&self, dir: &Path, _: &dyn Fn() -> bool) -> FolderSize {
            FolderSize {
                bytes: dir.as_os_str().len() as u64,
                partial: false,
            }
        }

        fn size_or_wait(
            &self,
            dir: &Path,
            cancelled: &dyn Fn() -> bool,
            waits: &mut dyn FnMut(),
        ) -> FolderSize {
            if dir.starts_with("/zip") {
                waits();
                while !cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            self.size(dir, cancelled)
        }
    }

    #[test]
    fn walks_that_wait_for_an_archive_hold_no_place() {
        let (tx, rx) = mpsc::channel();
        let sink: Arc<dyn SizeSink> = Arc::new(Sink(Mutex::new(tx)));
        let sizer = Sizer::new(Arc::new(Reading));
        for i in 0..MAX_RUNNING as u32 + 2 {
            sizer.start(TabId(1), 1, i, "/zip/x".into(), sink.clone());
        }
        sizer.start(TabId(2), 1, 0, "/abc".into(), sink);
        assert_eq!(rx.recv_timeout(WAIT), Ok((TabId(2), 1, 0, 4)));
        sizer.cancel(TabId(1));
        // (each place given back once)
        let end = std::time::Instant::now() + WAIT;
        while lock(&sizer.inner).threads != 0 {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(lock(&sizer.inner).running, 0);
    }

    type Got = (TabId, u64, u32, u64);

    struct Sink(Mutex<Sender<Got>>);

    impl SizeSink for Sink {
        fn size(&self, tab: TabId, epoch: u64, index: u32, size: FolderSize) {
            let _ = lock(&self.0).send((tab, epoch, index, size.bytes));
        }
    }

    fn service() -> (Arc<Disk>, Sizer, Arc<dyn SizeSink>, Receiver<Got>) {
        let disk = Arc::new(Disk::default());
        let (tx, rx) = mpsc::channel();
        let sizer = Sizer::new(disk.clone());
        (disk, sizer, Arc::new(Sink(Mutex::new(tx))), rx)
    }

    #[test]
    fn a_folder_s_size_comes_with_its_tab_epoch_and_index() {
        let (_disk, sizer, sink, rx) = service();
        sizer.start(TabId(1), 3, 7, PathBuf::from("/x/abc"), sink);
        assert_eq!(rx.recv_timeout(WAIT), Ok((TabId(1), 3, 7, 3)));
    }

    #[test]
    fn cancelled_on_folder_change() {
        let (disk, sizer, sink, rx) = service();
        sizer.start(TabId(1), 1, 0, PathBuf::from("/x/lent"), sink.clone());
        // the tab goes to another folder: its walks are given up
        sizer.cancel(TabId(1));
        sizer.start(TabId(1), 2, 0, PathBuf::from("/y/ab"), sink);
        assert_eq!(rx.recv_timeout(WAIT), Ok((TabId(1), 2, 0, 2)));
        // the walk of the old folder was told to stop, and said nothing
        let deadline = std::time::Instant::now() + WAIT;
        while lock(&disk.stopped).is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*lock(&disk.stopped), [PathBuf::from("/x/lent")]);
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn late_result_of_old_generation_dropped() {
        let (disk, sizer, sink, rx) = service();
        let gate = disk.gate("/x/sourd");
        sizer.start(TabId(1), 1, 4, PathBuf::from("/x/sourd"), sink.clone());
        // a new epoch for the tab (Ctrl R), while the old walk does not listen
        sizer.start(TabId(1), 2, 4, PathBuf::from("/x/abcd"), sink);
        assert_eq!(rx.recv_timeout(WAIT), Ok((TabId(1), 2, 4, 4)));
        // the old walk ends at last: its size is late
        gate.send(()).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn one_slow_folder_does_not_block_others() {
        let (disk, sizer, sink, rx) = service();
        let gate = disk.gate("/x/sourd");
        sizer.start(TabId(1), 1, 0, PathBuf::from("/x/sourd"), sink.clone());
        for (i, name) in ["a", "bb", "ccc", "dddd", "eeeee", "ffffff"]
            .iter()
            .enumerate()
        {
            sizer.start(
                TabId(1),
                1,
                i as u32 + 1,
                PathBuf::from("/x").join(name),
                sink.clone(),
            );
        }
        // another tab's walk too
        sizer.start(TabId(2), 9, 0, PathBuf::from("/z/zz"), sink);
        let mut got: Vec<Got> = (0..7).map(|_| rx.recv_timeout(WAIT).unwrap()).collect();
        got.sort();
        assert_eq!(got.len(), 7);
        assert!(
            !got.contains(&(TabId(1), 1, 0, 5)),
            "the slow one is not among them"
        );
        gate.send(()).unwrap();
        assert_eq!(rx.recv_timeout(WAIT), Ok((TabId(1), 1, 0, 5)));
    }

    #[test]
    fn given_up_walks_free_their_places() {
        let (_disk, sizer, sink, rx) = service();
        // more stuck walks than places, all given up: the next walk still runs
        for i in 0..MAX_RUNNING as u32 + 2 {
            sizer.start(
                TabId(1),
                1,
                i,
                PathBuf::from(format!("/x/lent{i}")),
                sink.clone(),
            );
        }
        sizer.cancel(TabId(1));
        sizer.start(TabId(2), 1, 0, PathBuf::from("/y/abc"), sink);
        assert_eq!(rx.recv_timeout(WAIT), Ok((TabId(2), 1, 0, 3)));
    }

    #[test]
    fn the_kept_sizes_are_written_once_after_a_burst_and_on_flush() {
        let dir = std::env::temp_dir().join(format!("hold-kept-writer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("sizes.json");
        let writer = KeptWriter::start_after(file.clone(), Duration::from_secs(1), |_| {});
        let kept = |b| Kept {
            bytes: b,
            partial: false,
            at: 1,
        };
        writer.offer(vec![(PathBuf::from(r"D:\a"), kept(1))]);
        writer.offer(vec![(PathBuf::from(r"D:\a"), kept(2))]);
        assert!(!file.exists(), "not at once");
        let end = std::time::Instant::now() + WAIT;
        let table = loop {
            // (a file seen before it is whole has a note)
            if file.exists()
                && let (table, None) = sizes_cache::load(&file)
            {
                break table;
            }
            assert!(std::time::Instant::now() < end, "written in time");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(
            table.get(&PathBuf::from(r"D:\a")).map(|k| k.bytes),
            Some(2),
            "the latest"
        );
        writer.offer(vec![(PathBuf::from(r"D:\b"), kept(3))]);
        writer.flush();
        assert!(
            sizes_cache::load(&file)
                .0
                .get(&PathBuf::from(r"D:\b"))
                .is_some()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
