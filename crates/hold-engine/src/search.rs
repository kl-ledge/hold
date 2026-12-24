//! « Rechercher partout » (Ctrl F, lot 5) as the hub sees it: the name index behind a narrow
//! trait ([`SearchService`]), started by the hub after the first snapshot is published
//! ([`StartSearch`]), its roots' states coming back through an [`IndexSink`]; and the size and
//! date of the rows shown, read through a [`FactSource`], each read bounded to [`FACT_LIMIT`].
//!
//! The index itself ([`crate::indexer::Indexer`], which keeps it up to date) implements
//! [`SearchService`]; [`NoSearch`] finds nothing (the hub's tests, a platform without one).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use hold_core::drive::Drive;
use hold_core::search::{DriveIndex, Hit, RootState};
use hold_core::state::{IndexRoots, SearchJob};

/// How long the size and date of one row may take to read (a slow network drive): past it,
/// its cells stay empty.
pub const FACT_LIMIT: Duration = Duration::from_secs(2);

/// The name index, as the hub uses it. Every method returns at once: the work runs on the
/// service's own threads, never on the caller's (the hub's `hold-intents` thread, with the
/// state's lock released). The hub never calls it before [`StartSearch`] made it.
pub trait SearchService: Send + Sync + 'static {
    /// Runs `job` in place of the one before (the last token wins: an older one may be
    /// dropped without an answer), and calls `reply` once, on any thread, with the job's
    /// token and the hits, the best ranked first, [`SearchJob::max`] at most.
    fn search(&self, job: SearchJob, reply: Box<dyn FnOnce(u64, Vec<Hit>) + Send>);
    /// The drives added to the defaults (« Indexer E: », Paramètres) and the defaults left out,
    /// all of them each time.
    fn set_roots(&self, roots: IndexRoots);
    /// The folders the walks leave out (`indexExcluded`), all of them each time: the drives
    /// it changes are walked again.
    fn set_excluded(&self, excluded: Vec<String>);
    /// The drives Windows has now, each time they change: a drive gone leaves the results at
    /// once and is let go (no handle kept on it).
    fn drives(&self, drives: Vec<Drive>);
    /// « Réessayer »: the failed drive `letter` is walked again.
    fn retry(&self, letter: char);
    /// Hold exits: saves what changed and stops. Called once; may block for the save, on the
    /// closing thread.
    fn stop(&self);
}

/// Where the service tells how its roots stand: into the state (`Core::on_index_state`),
/// through the hub's intents' queue.
pub trait IndexSink: Send + Sync + 'static {
    /// Every root and its state, all of them each time.
    fn state(&self, roots: Vec<(PathBuf, RootState)>);
    /// What it knows of each drive Windows has, all of them each time they change.
    fn drives(&self, _drives: Vec<DriveIndex>) {}
}

/// What the service starts with.
pub struct SearchStart {
    /// Where its files are kept (`%LOCALAPPDATA%\dev.hold.app\index\`).
    pub dir: PathBuf,
    /// The drives added and left out, from the settings.
    pub roots: IndexRoots,
    /// The folders left out, from the settings (`indexExcluded`).
    pub excluded: Vec<String>,
    /// Where its roots' states go.
    pub sink: Arc<dyn IndexSink>,
}

/// Makes the service, once: called by the hub after the first snapshot is published (the
/// index starts once the window is drawn), on its `hold-intents` thread, the state's lock
/// released. The drives known by then follow at once ([`SearchService::drives`]).
pub type StartSearch = Box<dyn FnOnce(SearchStart) -> Arc<dyn SearchService> + Send>;

/// A service that finds nothing and indexes nothing.
pub struct NoSearch;

impl SearchService for NoSearch {
    fn search(&self, job: SearchJob, reply: Box<dyn FnOnce(u64, Vec<Hit>) + Send>) {
        reply(job.token, Vec::new());
    }

    fn set_roots(&self, _roots: IndexRoots) {}

    fn set_excluded(&self, _excluded: Vec<String>) {}

    fn drives(&self, _drives: Vec<Drive>) {}

    fn retry(&self, _letter: char) {}

    fn stop(&self) {}
}

/// Where the size and the date of a search's rows are read.
pub trait FactSource: Send + Sync + 'static {
    /// The size of `path` (a file; `None` for a folder) and when it was modified, in
    /// milliseconds since 1970; `None` for what could not be read. May block (a slow share):
    /// called on a thread of its own, and left behind past [`FACT_LIMIT`].
    fn facts(&self, path: &Path) -> (Option<u64>, Option<i64>);

    /// Whether `path` is still there: `Some(false)` only when the disk says so (no such name
    /// in its folder, or the folder itself gone); `None` when it cannot tell (refused, not
    /// ready). May block, as [`facts`](Self::facts).
    fn present(&self, path: &Path) -> Option<bool>;
}

/// The facts of a row: its path, its size, its date.
pub type Fact = (PathBuf, Option<u64>, Option<i64>);

/// Reads the facts of `paths`, each on a thread of its own, all at once; waits for them until
/// `limit` has passed since the start, and gives what came in `paths`' order, `None` where the
/// read had not ended (its thread is left behind and its answer dropped). Blocks: never on
/// the window's thread nor under the state's lock.
pub fn read_facts(source: &Arc<dyn FactSource>, paths: Vec<PathBuf>, limit: Duration) -> Vec<Fact> {
    let read = read_each(source, &paths, limit, "hold-fact", (None, None), |s, p| {
        s.facts(p)
    });
    paths
        .into_iter()
        .zip(read)
        .map(|(path, (size, modified))| (path, size, modified))
        .collect()
}

/// Whether an entry is there, from what Windows said of it (`stat`, its name in its folder):
/// gone only when the name, or its folder, is said not to be there while its drive or share
/// still is. A key pulled out or a drive unmounted gets the same answer as a folder gone:
/// `drive_there` tells them apart. Anything else Windows says leaves it unknown.
pub fn presence(
    stat: Result<Option<hold_core::entry::Entry>, hold_core::listing::ListError>,
    drive_there: impl FnOnce() -> bool,
) -> Option<bool> {
    match stat {
        Ok(Some(_)) => Some(true),
        Ok(None) | Err(hold_core::listing::ListError::NotFound) => drive_there().then_some(false),
        Err(_) => None,
    }
}

/// Those of `paths` the disk says are gone, each asked on a thread of its own, all at once,
/// `limit` at most: one that does not answer in time, or cannot be told about, is not gone.
/// Blocks, as [`read_facts`].
pub fn read_gone(
    source: &Arc<dyn FactSource>,
    paths: Vec<PathBuf>,
    limit: Duration,
) -> Vec<PathBuf> {
    let read = read_each(source, &paths, limit, "hold-presence", None, |s, p| {
        s.present(p)
    });
    paths
        .into_iter()
        .zip(read)
        .filter(|(_, present)| *present == Some(false))
        .map(|(path, _)| path)
        .collect()
}

/// `ask` of each of `paths` on a thread of its own, in `paths`' order; `late` for those
/// whose answer had not come once `limit` has passed (their threads are left behind).
fn read_each<T: Clone + Send + 'static>(
    source: &Arc<dyn FactSource>,
    paths: &[PathBuf],
    limit: Duration,
    thread: &str,
    late: T,
    ask: fn(&dyn FactSource, &Path) -> T,
) -> Vec<T> {
    let end = Instant::now() + limit;
    let (tx, rx) = mpsc::channel();
    for (i, path) in paths.iter().enumerate() {
        let tx = tx.clone();
        let source = source.clone();
        let path = path.clone();
        let _ = std::thread::Builder::new()
            .name(thread.into())
            .spawn(move || {
                let _ = tx.send((i, ask(&*source, &path)));
            });
    }
    drop(tx);
    let mut read = vec![late; paths.len()];
    let mut left = paths.len();
    while left > 0 {
        let wait = end.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok((i, answer)) => {
                read[i] = answer;
                left -= 1;
            }
            Err(_) => break,
        }
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lent` never answers in time; anything else is a file of 7 bytes, modified at 1000.
    struct Slow;

    impl FactSource for Slow {
        fn facts(&self, path: &Path) -> (Option<u64>, Option<i64>) {
            if path.to_string_lossy().ends_with("lent") {
                std::thread::sleep(Duration::from_secs(30));
            }
            (Some(7), Some(1000))
        }

        /// `parti` is gone, `refusé` cannot be told about, `lent` never answers in time.
        fn present(&self, path: &Path) -> Option<bool> {
            let path = path.to_string_lossy();
            if path.ends_with("lent") {
                std::thread::sleep(Duration::from_secs(30));
            }
            if path.ends_with("refusé") {
                return None;
            }
            Some(!path.ends_with("parti"))
        }
    }

    #[test]
    fn only_what_the_disk_says_is_gone_is_gone_never_the_slow_or_refused() {
        let source: Arc<dyn FactSource> = Arc::new(Slow);
        let paths = vec![
            PathBuf::from(r"D:\a\parti"),
            PathBuf::from(r"\\nas\lent"),
            PathBuf::from(r"D:\b\refusé"),
            PathBuf::from(r"D:\c\là"),
        ];
        let started = Instant::now();
        let gone = read_gone(&source, paths, Duration::from_millis(300));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(gone, [PathBuf::from(r"D:\a\parti")]);
    }

    #[test]
    fn a_name_is_gone_only_while_its_drive_is_there() {
        use hold_core::listing::ListError;
        let file = hold_core::entry::Entry::new("a", hold_core::entry::EntryKind::File, 1, 0, 0);
        assert_eq!(presence(Ok(Some(file)), || panic!("not asked")), Some(true));
        assert_eq!(presence(Ok(None), || true), Some(false));
        assert_eq!(presence(Err(ListError::NotFound), || true), Some(false));
        // a key pulled out, a drive unmounted: Windows says the path is not found
        assert_eq!(presence(Ok(None), || false), None);
        assert_eq!(presence(Err(ListError::NotFound), || false), None);
        assert_eq!(presence(Err(ListError::AccessDenied), || true), None);
        assert_eq!(presence(Err(ListError::NotReady), || true), None);
    }

    #[test]
    fn facts_are_bounded_to_their_limit_and_slow_ones_stay_empty() {
        let source: Arc<dyn FactSource> = Arc::new(Slow);
        let paths = vec![
            PathBuf::from(r"D:\a.txt"),
            PathBuf::from(r"\\nas\lent"),
            PathBuf::from(r"D:\b.txt"),
        ];
        let started = Instant::now();
        let facts = read_facts(&source, paths, Duration::from_millis(300));
        let took = started.elapsed();
        assert!(took < Duration::from_secs(5), "{took:?}");
        assert!(
            took >= Duration::from_millis(300),
            "waited for the slow one: {took:?}"
        );
        assert_eq!(
            facts,
            [
                (PathBuf::from(r"D:\a.txt"), Some(7), Some(1000)),
                (PathBuf::from(r"\\nas\lent"), None, None),
                (PathBuf::from(r"D:\b.txt"), Some(7), Some(1000)),
            ]
        );
    }

    #[test]
    fn facts_all_read_come_without_waiting_for_the_limit() {
        let source: Arc<dyn FactSource> = Arc::new(Slow);
        let started = Instant::now();
        let facts = read_facts(&source, vec![PathBuf::from(r"D:\a.txt")], FACT_LIMIT);
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(facts[0].1, Some(7));
    }

    #[test]
    fn no_search_answers_its_token_with_nothing() {
        let (tx, rx) = mpsc::channel();
        NoSearch.search(
            SearchJob {
                token: 4,
                query: hold_core::search::Query::parse("x"),
                hidden: false,
                max: 10,
            },
            Box::new(move |token, hits| tx.send((token, hits.len())).unwrap()),
        );
        assert_eq!(rx.recv().unwrap(), (4, 0));
    }
}
