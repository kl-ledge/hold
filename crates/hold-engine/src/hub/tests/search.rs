//! « Rechercher partout » through the hub (lot 5), with a fake index and fake facts.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hold_core::drive::{Drive, DriveKind};
use hold_core::search::{Hit, Rank, RootState};
use hold_core::state::{Effects, IndexRoots, SearchJob};

use super::{App, Rig, rig};
use crate::search::{FACT_LIMIT, FactSource, IndexSink, SearchService, SearchStart, StartSearch};

/// What the fake index was told, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::hub) enum Told {
    /// A search, its token, and the name of the thread that asked.
    Search(u64, Option<String>),
    /// The drives added, then left out.
    Roots(Vec<char>, Vec<char>),
    Excluded(Vec<String>),
    Drives(Vec<char>),
    Retry(char),
    Stop,
}

/// An index that notes what it is told and answers every search with `D:\x\rapport.xyz`;
/// a search waits for `gate` when there is one.
#[derive(Default)]
pub(in crate::hub) struct FakeSearch {
    /// How many snapshots were published when it was started, and what it started with.
    pub started: Mutex<Option<(usize, Vec<char>, PathBuf)>>,
    pub told: Mutex<Vec<Told>>,
    pub gate: Mutex<Option<Receiver<()>>>,
    pub sink: Mutex<Option<Arc<dyn IndexSink>>>,
}

impl SearchService for FakeSearch {
    fn search(&self, job: SearchJob, reply: Box<dyn FnOnce(u64, Vec<Hit>) + Send>) {
        let thread = std::thread::current().name().map(String::from);
        self.told
            .lock()
            .unwrap()
            .push(Told::Search(job.token, thread));
        if let Some(gate) = self.gate.lock().unwrap().as_ref() {
            let _ = gate.recv_timeout(Duration::from_secs(10));
        }
        let hit = Hit {
            rank: Rank::default(),
            path: PathBuf::from(r"D:\x\rapport.xyz"),
            is_dir: false,
            attrs: 0,
        };
        reply(job.token, vec![hit]);
    }

    fn set_roots(&self, roots: IndexRoots) {
        self.told
            .lock()
            .unwrap()
            .push(Told::Roots(roots.added, roots.skipped));
    }

    fn set_excluded(&self, excluded: Vec<String>) {
        self.told.lock().unwrap().push(Told::Excluded(excluded));
    }

    fn drives(&self, drives: Vec<Drive>) {
        let letters = drives.iter().map(|d| d.letter).collect();
        self.told.lock().unwrap().push(Told::Drives(letters));
    }

    fn retry(&self, letter: char) {
        self.told.lock().unwrap().push(Told::Retry(letter));
    }

    fn stop(&self) {
        self.told.lock().unwrap().push(Told::Stop);
    }
}

/// The starter the rig gives the hub: notes when, and hands back `fake`.
pub(in crate::hub) fn starter(fake: &Arc<FakeSearch>, app: &Arc<App>) -> StartSearch {
    let fake = fake.clone();
    let app = app.clone();
    Box::new(move |start: SearchStart| {
        let published = app.published.load(Ordering::SeqCst);
        *fake.started.lock().unwrap() = Some((published, start.roots.added, start.dir));
        *fake.sink.lock().unwrap() = Some(start.sink);
        let service: Arc<dyn SearchService> = fake;
        service
    })
}

/// Every file is 7 bytes, modified at 1000, but `lent.txt`, which never answers in time.
#[derive(Default)]
pub(in crate::hub) struct FakeFacts {
    pub reads: AtomicUsize,
}

impl FactSource for FakeFacts {
    fn facts(&self, path: &Path) -> (Option<u64>, Option<i64>) {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if path.to_string_lossy().ends_with("lent.txt") {
            std::thread::sleep(Duration::from_secs(30));
        }
        (Some(7), Some(1000))
    }
    /// What a name with `rapport` in it was is gone; anything else is there.
    fn present(&self, path: &Path) -> Option<bool> {
        Some(!path.to_string_lossy().contains("rapport"))
    }
}

fn drive(letter: char) -> Drive {
    Drive {
        root: format!(r"{letter}:\").into(),
        letter,
        label: String::new(),
        kind: DriveKind::Fixed,
        total: 1000,
        free: 10,
        no_media: false,
        share: None,
    }
}

impl Rig {
    /// Waits until the fake index has been started.
    fn search_started(&self) -> (usize, Vec<char>, PathBuf) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(s) = self.search.started.lock().unwrap().clone() {
                return s;
            }
            assert!(Instant::now() < end, "the index never started");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the fake index was told something that satisfies `ok`.
    fn told(&self, ok: impl Fn(&Told) -> bool) -> Told {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(t) = self.search.told.lock().unwrap().iter().find(|t| ok(t)) {
                return t.clone();
            }
            assert!(Instant::now() < end, "never told");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn indexer_starts_after_the_first_snapshot() {
    let r = rig(None);
    let (published, extra, dir) = r.search_started();
    assert!(published >= 1, "started before any snapshot went out");
    assert!(extra.is_empty());
    assert_eq!(dir, PathBuf::from(r"C:\index"));
    // started once, whatever the snapshots after
    r.ready();
    r.hub.intent(|core| core.search_text("rapport".into()));
    r.until(|s| s.search.as_ref().is_some_and(|v| v.total == 1));
    assert_eq!(
        r.search.started.lock().unwrap().as_ref().unwrap().0,
        published
    );
}

#[test]
fn search_never_runs_under_the_state_lock() {
    let r = rig(None);
    r.search_started();
    let (open, gate) = mpsc::channel();
    *r.search.gate.lock().unwrap() = Some(gate);
    r.hub.intent(|core| core.search_text("rapport".into()));
    let Told::Search(_, thread) = r.told(|t| matches!(t, Told::Search(..))) else {
        unreachable!()
    };
    // the search waits at its gate: the state can be read meanwhile
    let (tx, rx) = mpsc::channel();
    let core = r.hub.inner.clone();
    std::thread::spawn(move || {
        let _ = tx.send(core.snapshot().search.is_some());
    });
    let read = rx.recv_timeout(Duration::from_secs(2));
    open.send(()).unwrap();
    assert_eq!(
        read,
        Ok(true),
        "the state's lock was held during the search"
    );
    assert_eq!(thread.as_deref(), Some("hold-intents"));
    // and the answer comes back through the queue
    let s = r.until(|s| s.search.as_ref().is_some_and(|v| v.total == 1));
    assert_eq!(s.search.unwrap().rows[0].name, "rapport.xyz");
}

#[test]
fn an_older_answer_coming_late_is_dropped() {
    let r = rig(None);
    r.search_started();
    r.hub.intent(|core| core.search_text("rap".into()));
    r.hub.intent(|core| core.search_text("rapport".into()));
    r.told(|t| matches!(t, Told::Search(2.., _)));
    let s = r.until(|s| s.search.as_ref().is_some_and(|v| v.total == 1));
    assert_eq!(s.search.unwrap().text, "rapport");
}

#[test]
fn drive_removed_tells_the_indexer() {
    let r = rig(None);
    r.search_started();
    let sink = r.hub.drives_sink();
    sink.drives(vec![drive('C'), drive('D'), drive('E')]);
    r.told(|t| *t == Told::Drives(vec!['C', 'D', 'E']));
    sink.drives(vec![drive('C'), drive('D')]);
    r.told(|t| *t == Told::Drives(vec!['C', 'D']));
}

#[test]
fn drives_known_before_the_start_are_given_with_it() {
    // the drives come before the first snapshot: the index hears of them once started
    let r = rig(None);
    r.hub.drives_sink().drives(vec![drive('C')]);
    r.search_started();
    r.told(|t| *t == Told::Drives(vec!['C']));
}

#[test]
fn added_drive_and_retry_reach_the_indexer() {
    let r = rig(None);
    r.search_started();
    r.hub.intent(|core| core.index_add_drive('e'));
    r.told(|t| *t == Told::Roots(vec!['E'], Vec::new()));
    r.hub.intent(|core| core.index_retry('d'));
    r.told(|t| *t == Told::Retry('D'));
}

#[test]
fn root_states_come_back_into_the_state() {
    let r = rig(None);
    r.search_started();
    let sink = r.search.sink.lock().unwrap().clone().unwrap();
    sink.state(vec![(PathBuf::from(r"C:\"), RootState::Ready)]);
    r.hub.intent(|core| core.search_text("rapport".into()));
    let s = r.until(|s| s.search.as_ref().is_some_and(|v| !v.index_line.is_empty()));
    assert!(s.search.unwrap().index_line.contains("Index"));
}

#[test]
fn stop_saves_on_exit() {
    let r = rig(None);
    r.search_started();
    r.hub.stop_search();
    r.told(|t| *t == Told::Stop);
    // once only
    r.hub.stop_search();
    let stops = r
        .search
        .told
        .lock()
        .unwrap()
        .iter()
        .filter(|t| **t == Told::Stop)
        .count();
    assert_eq!(stops, 1);
}

#[test]
fn stop_before_the_start_never_starts_the_index() {
    let r = rig(None);
    r.hub.stop_search();
    r.ready();
    r.settle(Duration::from_millis(100));
    assert!(r.search.started.lock().unwrap().is_none());
}

#[test]
fn visible_rows_facts_are_read_off_the_lock_and_bounded() {
    let r = rig(None);
    r.search_started();
    r.hub.intent(|core| core.search_text("rapport".into()));
    let s = r.until(|s| {
        s.search
            .as_ref()
            .is_some_and(|v| v.rows.first().is_some_and(|row| row.modified.is_some()))
    });
    let row = &s.search.unwrap().rows[0];
    assert_eq!(row.size.as_deref(), Some("7\u{a0}o"));
    assert!(r.facts.reads.load(Ordering::SeqCst) >= 1);
}

#[test]
fn a_slow_fact_leaves_its_cells_empty_after_the_limit() {
    let r = rig(None);
    let started = Instant::now();
    r.hub.intent(|_| Effects {
        search_facts: vec![PathBuf::from(r"\\nas\lent.txt"), PathBuf::from(r"D:\a.txt")],
        ..Effects::default()
    });
    // both answers come together once the slow one's time is up
    let (tx, rx) = mpsc::channel();
    let probe = r.hub.inner.clone();
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if probe.facts_delivered.load(Ordering::SeqCst) > 0 {
                let _ = tx.send(());
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("facts delivered");
    let took = started.elapsed();
    assert!(took >= FACT_LIMIT, "waited for the slow one: {took:?}");
    assert!(took < Duration::from_secs(8), "{took:?}");
}
