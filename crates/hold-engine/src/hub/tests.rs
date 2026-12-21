//! The hub with a fake disk and a fake app around it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use hold_core::entry::{Entry, EntryKind};
use hold_core::keymap::Action;
use hold_core::listing::ListError;
use hold_core::messages::OpenFailure;
use hold_core::settings::{self, LoadOutcome, Settings};
use hold_core::snapshot::{ListingState, Snapshot};
use hold_core::state::{Core, Effects, Env, Refusal};

use super::{Hub, HubConfig, Outside};
use crate::lister::DirSource;

/// Folders: `D:\x` has three files and a folder `sous`; `D:\x\sous` one file; `D:\interdit`
/// is refused; `D:\grand` has 600 files, in two batches of 300 with `gate` between them;
/// anything else does not exist. Notes a call made on a forbidden thread.
#[derive(Default)]
struct Disk {
    forbidden: Mutex<Option<ThreadId>>,
    on_forbidden_thread: AtomicBool,
    calls: AtomicUsize,
    /// How many times `D:\grand` was read.
    grand: AtomicUsize,
    gate: Mutex<Option<Receiver<()>>>,
}

impl DirSource for Disk {
    fn list(
        &self,
        dir: &Path,
        _batch: usize,
        _cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if *self.forbidden.lock().unwrap() == Some(std::thread::current().id()) {
            self.on_forbidden_thread.store(true, Ordering::SeqCst);
        }
        let f = |n: &str| Entry::new(n, EntryKind::File, 10, 0, 0);
        if dir == Path::new(r"D:\grand") {
            self.grand.fetch_add(1, Ordering::SeqCst);
            let batch = |from: u64| {
                (from..from + 300)
                    .map(|i| Entry::new(&format!("f{i:03}"), EntryKind::File, i, 0, 0))
                    .collect()
            };
            on_batch(batch(0));
            if let Some(gate) = self.gate.lock().unwrap().as_ref() {
                let _ = gate.recv_timeout(Duration::from_secs(5));
            }
            on_batch(batch(300));
            return Ok(600);
        }
        let entries = match dir.to_string_lossy().as_ref() {
            r"D:\x" => vec![
                f("a.txt"),
                f("b.txt"),
                f("rapport.xyz"),
                Entry::new("sous", EntryKind::Dir, 0, 0, 0),
            ],
            r"D:\x\sous" => vec![f("dedans.txt")],
            r"D:\interdit" => return Err(ListError::AccessDenied),
            _ => return Err(ListError::NotFound),
        };
        let n = entries.len();
        on_batch(entries);
        Ok(n)
    }
}

/// The app around the hub: snapshots go to a channel, files "open" or not.
struct App {
    snapshots: Mutex<Sender<Snapshot>>,
    published: AtomicUsize,
    opened: Mutex<Vec<PathBuf>>,
    quit: AtomicBool,
    logs: Mutex<Vec<String>>,
}

impl Outside for App {
    fn publish(&self, snapshot: &Snapshot) {
        self.published.fetch_add(1, Ordering::SeqCst);
        let _ = self.snapshots.lock().unwrap().send(snapshot.clone());
    }

    fn open(&self, path: &Path) -> Result<(), OpenFailure> {
        self.opened.lock().unwrap().push(path.to_path_buf());
        if path.extension().is_some_and(|e| e == "xyz") {
            Err(OpenFailure::NoAssociation)
        } else {
            Ok(())
        }
    }

    fn quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
    }

    fn log(&self, line: &str) {
        self.logs.lock().unwrap().push(line.to_string());
    }
}

struct Rig {
    hub: Hub,
    disk: Arc<Disk>,
    app: Arc<App>,
    snapshots: Receiver<Snapshot>,
}

fn rig(settings_path: Option<PathBuf>) -> Rig {
    rig_with(settings_path, super::FRAME)
}

fn rig_with(settings_path: Option<PathBuf>, frame: Duration) -> Rig {
    let (tx, rx) = mpsc::channel();
    let disk = Arc::new(Disk::default());
    let app = Arc::new(App {
        snapshots: Mutex::new(tx),
        published: AtomicUsize::new(0),
        opened: Mutex::new(Vec::new()),
        quit: AtomicBool::new(false),
        logs: Mutex::new(Vec::new()),
    });
    let core = Core::new(Settings::default(), PathBuf::from(r"D:\x"), Env::plain());
    let hub = Hub::new(
        core,
        disk.clone(),
        app.clone(),
        HubConfig {
            settings_path,
            trace: true,
            started: Instant::now(),
            frame,
        },
    );
    hub.intent(Core::start);
    Rig {
        hub,
        disk,
        app,
        snapshots: rx,
    }
}

impl Rig {
    /// Waits for a snapshot that satisfies `ok`.
    fn until(&self, ok: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let s = self
                .snapshots
                .recv_timeout(left)
                .expect("a snapshot in time");
            if ok(&s) {
                return s;
            }
        }
    }

    fn ready(&self) -> Snapshot {
        self.until(|s| s.panes[0].tab.listing == ListingState::Ready)
    }

    /// Waits until no snapshot has come for `quiet`.
    fn settle(&self, quiet: Duration) {
        while self.snapshots.recv_timeout(quiet).is_ok() {}
    }
}

#[test]
fn a_command_never_lists_on_its_own_thread() {
    let r = rig(None);
    r.ready();
    *r.disk.forbidden.lock().unwrap() = Some(std::thread::current().id());
    let calls = r.disk.calls.load(Ordering::SeqCst);
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(|core| core.navigate(tab, r"D:\x\sous"));
    r.hub.intent(|core| core.act(Action::Refresh, 10));
    let s = r.until(|s| {
        s.panes[0].tab.path == r"D:\x\sous" && s.panes[0].tab.listing == ListingState::Ready
    });
    assert_eq!(s.panes[0].tab.row_count, 2);
    assert!(
        r.disk.calls.load(Ordering::SeqCst) > calls,
        "the folder was listed"
    );
    assert!(
        !r.disk.on_forbidden_thread.load(Ordering::SeqCst),
        "listed on the command's thread"
    );
}

#[test]
fn sorting_while_reading_does_not_read_the_disk_again() {
    let r = rig(None);
    r.ready();
    let (open, gate) = mpsc::channel();
    *r.disk.gate.lock().unwrap() = Some(gate);
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\grand"));
    r.until(|s| s.panes[0].tab.received == 300);
    r.hub.intent(|core| core.act(Action::SortSize, 10));
    open.send(()).unwrap();
    let s = r.until(|s| {
        s.panes[0].tab.path == r"D:\grand" && s.panes[0].tab.listing == ListingState::Ready
    });
    let v = &s.panes[0].tab;
    assert_eq!(v.received, 600, "the count went on");
    assert_eq!(r.disk.grand.load(Ordering::SeqCst), 1, "read once");
    let first = &r.hub.rows(v.id, v.generation, 1, 1).unwrap().rows[0];
    assert_eq!(first.0, "f599", "biggest first");
}

#[test]
fn rows_refuses_stale_generation() {
    let r = rig(None);
    let s = r.ready();
    let tab = &s.panes[0].tab;
    let page = r.hub.rows(tab.id, tab.generation, 0, 100).unwrap();
    assert_eq!(page.rows.len(), 5);
    let old = tab.generation;
    r.hub.intent(|core| core.act(Action::SortSize, 10));
    let s = r.until(|s| s.panes[0].tab.generation != old);
    assert_eq!(
        r.hub.rows(s.panes[0].tab.id, old, 0, 100),
        Err(Refusal::Stale)
    );
    assert!(
        r.hub
            .rows(s.panes[0].tab.id, s.panes[0].tab.generation, 0, 100)
            .is_ok()
    );
}

#[test]
fn two_intents_in_one_frame_give_one_snapshot() {
    // a long frame, so that a slow machine still sends both intents within it
    let r = rig_with(None, Duration::from_millis(300));
    r.ready();
    r.settle(Duration::from_millis(400));
    // a snapshot goes out at once after a quiet while…
    r.hub.intent(|core| core.act(Action::Down, 10));
    let first = r.until(|_| true);
    assert_eq!(first.panes[0].tab.cursor, 1);
    let before = r.app.published.load(Ordering::SeqCst);
    // …and the two intents that follow within its frame share the next one
    r.hub.intent(|core| core.act(Action::Down, 10));
    r.hub.intent(|core| core.act(Action::Down, 10));
    let next = r.until(|_| true);
    r.settle(Duration::from_millis(400));
    assert_eq!(r.app.published.load(Ordering::SeqCst), before + 1);
    assert_eq!(next.panes[0].tab.cursor, 3);
}

#[test]
fn snapshots_are_a_frame_apart_at_least() {
    let r = rig(None);
    r.ready();
    r.settle(Duration::from_millis(100));
    let start = Instant::now();
    for _ in 0..20 {
        r.hub.intent(|core| core.act(Action::Down, 10));
        std::thread::sleep(Duration::from_millis(2));
    }
    r.settle(Duration::from_millis(100));
    let frames = start.elapsed().as_millis() as usize / 16 + 2;
    assert!(r.app.published.load(Ordering::SeqCst) <= frames + 5);
}

#[test]
fn a_file_that_does_not_open_gives_the_alert() {
    let r = rig(None);
    r.ready();
    let tab = r.hub.snapshot().panes[0].tab.clone();
    // `..`, sous, a.txt, b.txt, rapport.xyz
    r.hub
        .intent(move |core| core.open_row(tab.id, tab.generation, 4));
    let s = r.until(|s| s.panes[0].tab.alert.is_some());
    assert_eq!(
        s.panes[0].tab.alert.as_ref().unwrap().text(),
        "Impossible d'ouvrir rapport.xyz : aucun programme associé."
    );
    assert_eq!(
        *r.app.opened.lock().unwrap(),
        [PathBuf::from(r"D:\x\rapport.xyz")]
    );
}

#[test]
fn a_folder_that_cannot_be_read_gives_the_alert_and_keeps_the_list() {
    let r = rig(None);
    r.ready();
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(|core| core.navigate(tab, r"D:\interdit"));
    let s = r.until(|s| s.panes[0].tab.alert.is_some());
    assert_eq!(s.panes[0].tab.path, r"D:\x");
    assert_eq!(s.panes[0].tab.row_count, 5);
}

#[test]
fn hold_trace_logs_the_timings() {
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.act(Action::Down, 10));
    r.until(|_| true);
    let logs = r.app.logs.lock().unwrap().join("\n");
    assert!(logs.contains("trace: start to first rows"), "{logs}");
    assert!(
        logs.contains(r"trace: first rows") && logs.contains(r"entries: D:\x"),
        "{logs}"
    );
    assert!(logs.contains("trace: listed"), "{logs}");
    assert!(logs.contains("trace: intent to snapshot"), "{logs}");
}

fn temp_settings() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hold-hub-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("settings.json")
}

#[test]
fn settings_are_written_off_the_lock_and_flushed_before_quitting() {
    let path = temp_settings();
    let r = rig(Some(path.clone()));
    r.ready();
    r.hub.intent(|core| core.act(Action::ToggleHidden, 10));
    r.hub.intent(|core| core.act(Action::Quit, 10));
    assert!(r.app.quit.load(Ordering::SeqCst));
    match settings::load(&path).unwrap() {
        LoadOutcome::Loaded(s) => {
            assert!(s.show_hidden);
            assert_eq!(s.session.panes[0].tabs[0].path, r"D:\x");
        }
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn without_a_path_nothing_is_written() {
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.act(Action::ToggleHidden, 10));
    r.hub.flush();
    r.hub.intent(|_| Effects::default());
    assert!(
        r.app
            .logs
            .lock()
            .unwrap()
            .iter()
            .all(|l| !l.starts_with("settings"))
    );
}
