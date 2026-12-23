//! The watch service with a fake source: notifications sent by hand, names read from a table.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::{Changed, Changes, ListError, TabId};
use hold_core::state::WatchJob;

use super::{WatchEvent, WatchSink, WatchSource, Watcher};

type OnEvent = Box<dyn Fn(WatchEvent) + Send>;

/// Folders watched by hand: `D:\muet` cannot be watched; names ending in `parti` are gone;
/// `D:\interdit` cannot be read.
#[derive(Default)]
struct Fake {
    live: Arc<Mutex<HashMap<PathBuf, OnEvent>>>,
    watched: AtomicUsize,
    stats: AtomicUsize,
}

/// Drops its folder's callback when the watch goes.
struct Handle(Arc<Mutex<HashMap<PathBuf, OnEvent>>>, PathBuf);

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(&self.1);
    }
}

impl WatchSource for Fake {
    fn watch(&self, dir: &Path, on_event: OnEvent) -> Option<Box<dyn Send>> {
        self.watched.fetch_add(1, Ordering::SeqCst);
        if dir == Path::new(r"D:\muet") {
            return None;
        }
        self.live
            .lock()
            .unwrap()
            .insert(dir.to_path_buf(), on_event);
        Some(Box::new(Handle(self.live.clone(), dir.to_path_buf())))
    }

    fn stat(&self, dir: &Path, names: &[Arc<str>]) -> Result<Vec<Changed>, ListError> {
        self.stats.fetch_add(1, Ordering::SeqCst);
        if dir == Path::new(r"D:\interdit") {
            return Err(ListError::AccessDenied);
        }
        Ok(names
            .iter()
            .map(|n| Changed {
                name: n.clone(),
                entry: (!n.ends_with("parti")).then(|| Entry::new(n, EntryKind::File, 1, 0, 0)),
            })
            .collect())
    }
}

impl Fake {
    /// Sends `event` as `dir`'s watch would; false when `dir` is not watched.
    fn send(&self, dir: &str, event: WatchEvent) -> bool {
        match self.live.lock().unwrap().get(Path::new(dir)) {
            Some(on_event) => {
                on_event(event);
                true
            }
            None => false,
        }
    }

    fn is_watched(&self, dir: &str) -> bool {
        self.live.lock().unwrap().contains_key(Path::new(dir))
    }
}

/// The packets, with when they came.
#[derive(Default)]
struct Got(Mutex<Vec<(Instant, TabId, u64, Changes)>>);

impl WatchSink for Got {
    fn changes(&self, tab: TabId, epoch: u64, changes: Changes) {
        self.0
            .lock()
            .unwrap()
            .push((Instant::now(), tab, epoch, changes));
    }
}

impl Got {
    fn all(&self) -> Vec<(Instant, TabId, u64, Changes)> {
        self.0.lock().unwrap().clone()
    }

    /// Waits for `n` packets.
    fn wait(&self, n: usize) -> Vec<(Instant, TabId, u64, Changes)> {
        until("the packets", || self.0.lock().unwrap().len() >= n);
        self.all()
    }
}

fn job(tab: u64, epoch: u64, dir: &str) -> WatchJob {
    WatchJob {
        tab: TabId(tab),
        epoch,
        dir: PathBuf::from(dir),
    }
}

fn names(n: &[&str]) -> WatchEvent {
    WatchEvent::Names(n.iter().map(|s| (*s).to_string()).collect())
}

/// Waits for `ok`, as long as a busy machine may need: the watches live on threads of their own.
fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "not in time: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// How long the folders of [`service`] must be quiet: longer than [`super::QUIET`], for a busy
/// machine may stop a test for that long in the middle of its burst.
const CALM: Duration = Duration::from_millis(500);

fn service() -> (Arc<Fake>, Arc<Got>, Watcher) {
    service_with(CALM, CALM * 10)
}

fn service_with(quiet: Duration, max_wait: Duration) -> (Arc<Fake>, Arc<Got>, Watcher) {
    let fake = Arc::new(Fake::default());
    let got = Arc::new(Got::default());
    let watcher = Watcher::with_timing(fake.clone(), got.clone(), quiet, max_wait);
    (fake, got, watcher)
}

/// [`Watcher::set`], which waits a moment only for the new watches, then until they are there.
fn set(fake: &Fake, watcher: &Watcher, jobs: &[WatchJob]) {
    watcher.set(jobs);
    until("the folders are watched", || {
        let live = fake.live.lock().unwrap();
        jobs.iter().all(|j| live.contains_key(&j.dir))
    });
}

#[test]
fn a_burst_makes_one_packet_once_the_folder_is_quiet() {
    let (fake, got, watcher) = service();
    set(&fake, &watcher, &[job(1, 7, r"D:\x")]);
    let mut last = Instant::now();
    for n in ["a", "b", "a", "c-parti"] {
        // (before: the test may be stopped right after)
        last = Instant::now();
        assert!(fake.send(r"D:\x", names(&[n])));
        std::thread::sleep(Duration::from_millis(10));
    }
    let packets = got.wait(1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(got.all().len(), 1, "one packet for one burst");
    let (at, tab, epoch, changes) = &packets[0];
    assert!(at.duration_since(last) >= CALM);
    assert_eq!((*tab, *epoch), (TabId(1), 7));
    let Changes::Names { changed, .. } = changes else {
        panic!("names: {changes:?}");
    };
    let read: Vec<(&str, bool)> = changed
        .iter()
        .map(|c| (&*c.name, c.entry.is_some()))
        .collect();
    assert_eq!(
        read,
        [("a", true), ("b", true), ("c-parti", false)],
        "each name once"
    );
}

/// The folder is never quiet long enough: only the cap can let a packet go.
#[test]
fn a_burst_that_never_pauses_still_gives_packets_and_every_name() {
    let cap = Duration::from_millis(200);
    let (fake, got, watcher) = service_with(Duration::from_secs(3600), cap);
    set(&fake, &watcher, &[job(1, 1, r"D:\x")]);
    let start = Instant::now();
    let mut sent = 0;
    until("three packets during the burst", || {
        fake.send(r"D:\x", names(&[&format!("f{sent}")]));
        sent += 1;
        got.all().len() >= 3
    });
    assert!(start.elapsed() >= cap * 3, "no sooner than the cap");
    until("the end of the burst", || {
        let came = got.all().into_iter().map(|p| match p.3 {
            Changes::Names { changed, .. } => changed.len(),
            Changes::Rescan => panic!("too many names"),
        });
        came.sum::<usize>() == sent
    });
}

#[test]
fn over_256_names_rescans() {
    let (fake, got, watcher) = service();
    set(&fake, &watcher, &[job(1, 1, r"D:\x")]);
    let many: Vec<String> = (0..300).map(|i| format!("f{i}")).collect();
    fake.send(r"D:\x", WatchEvent::Names(many));
    fake.send(r"D:\x", names(&["encore"]));
    let packets = got.wait(1);
    assert_eq!(packets[0].3, Changes::Rescan);
    assert_eq!(fake.stats.load(Ordering::SeqCst), 0, "no name read");
    // a rescan the system asks for, too; and a folder that cannot be read
    fake.send(r"D:\x", WatchEvent::Rescan);
    assert_eq!(got.wait(2)[1].3, Changes::Rescan);
    let both = [job(1, 1, r"D:\x"), job(2, 3, r"D:\interdit")];
    set(&fake, &watcher, &both);
    fake.send(r"D:\interdit", names(&["a"]));
    let packets = got.wait(3);
    assert_eq!(
        (packets[2].1, packets[2].3.clone()),
        (TabId(2), Changes::Rescan)
    );
}

#[test]
fn renames_come_with_their_names() {
    let (fake, got, watcher) = service();
    set(&fake, &watcher, &[job(1, 1, r"D:\x")]);
    fake.send(r"D:\x", names(&["vieux-parti"]));
    fake.send(r"D:\x", names(&["neuf"]));
    fake.send(
        r"D:\x",
        WatchEvent::Renamed {
            from: "vieux-parti".into(),
            to: "neuf".into(),
        },
    );
    let packets = got.wait(1);
    let Changes::Names { changed, renamed } = &packets[0].3 else {
        panic!("names");
    };
    assert_eq!(changed.len(), 2);
    assert_eq!(renamed, &[("vieux-parti".into(), "neuf".into())]);
}

#[test]
fn unwatchable_folder_is_silent() {
    let (fake, got, watcher) = service();
    watcher.set(&[job(1, 1, r"D:\muet")]);
    until("tried", || fake.watched.load(Ordering::SeqCst) == 1);
    watcher.set(&[job(1, 2, r"D:\muet")]);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        fake.watched.load(Ordering::SeqCst),
        1,
        "not tried again for each change of the state"
    );
    assert!(!fake.send(r"D:\muet", names(&["a"])));
    assert!(got.all().is_empty());
    assert_eq!(watcher.len(), 1);
}

#[test]
fn watches_follow_the_state_and_late_packets_carry_the_epoch() {
    let (fake, got, watcher) = service();
    set(&fake, &watcher, &[job(1, 1, r"D:\x"), job(2, 5, r"D:\y")]);
    assert_eq!(fake.watched.load(Ordering::SeqCst), 2);
    // the same folder, a new epoch: the same watch, its packets with the new epoch
    watcher.set(&[job(1, 2, r"d:\X"), job(2, 5, r"D:\y")]);
    assert_eq!(fake.watched.load(Ordering::SeqCst), 2);
    fake.send(r"D:\x", names(&["a"]));
    assert_eq!(got.wait(1)[0].2, 2);
    // another folder for tab 1, tab 2 gone (a hidden pane, closed): their watches drop
    set(&fake, &watcher, &[job(1, 3, r"D:\z")]);
    until("the old watches drop", || {
        !fake.is_watched(r"D:\x") && !fake.is_watched(r"D:\y")
    });
    assert!(fake.is_watched(r"D:\z"));
    assert_eq!(watcher.len(), 1);
    watcher.set(&[]);
    assert!(watcher.is_empty());
}
