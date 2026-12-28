//! The hub with a fake disk and a fake app around it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use hold_core::archive::{ArchiveFault, Password, Place};
use hold_core::entry::{Entry, EntryKind};
use hold_core::keymap::Action;
use hold_core::listing::{Changed, FolderSize, ListError};
use hold_core::messages::OpenFailure;
use hold_core::settings::{self, LoadOutcome, Settings};
use hold_core::snapshot::{ListingState, Snapshot};
use hold_core::state::{AccountJob, ConnectError, Core, Effects, Env, Refusal};

use super::{Hub, HubConfig, Outside};
use crate::icons::{Done, Icons, Job, Painter, Target};
use crate::lister::DirSource;
use crate::sizes::SizeSource;
use crate::watcher::{WatchEvent, WatchSource};

mod archives;
mod clip;
mod compare;
mod disk_usage;
mod drops;
mod find;
mod ops;
mod preview;
mod remote;
mod search;
mod settings_file;
mod tags;

/// Folders: `D:\x` has three files and a folder `sous`; `D:\x\sous` one file;
/// `D:\programmes` a program; `D:\interdit`
/// is refused; `D:\grand` has 600 files, in two batches of 300 with `gate` between them;
/// anything else does not exist. Notes a call made on a forbidden thread.
#[derive(Default)]
struct Disk {
    forbidden: Mutex<Option<ThreadId>>,
    on_forbidden_thread: AtomicBool,
    calls: AtomicUsize,
    /// How many times `D:\grand` was read.
    grand: AtomicUsize,
    /// How many folders were walked for their size.
    walks: AtomicUsize,
    gate: Mutex<Option<Receiver<()>>>,
    /// The archives want their password.
    locked: Arc<AtomicBool>,
    /// The folders watched, each with where its notifications go.
    watched: Arc<Mutex<HashMap<PathBuf, OnEvent>>>,
}

type OnEvent = Box<dyn Fn(WatchEvent) + Send>;

/// Drops its folder's watch when the service lets it go.
struct Unwatch(Arc<Mutex<HashMap<PathBuf, OnEvent>>>, PathBuf);

impl Drop for Unwatch {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(&self.1);
    }
}

/// Every folder can be watched; a name read again is a file of 10 bytes, or gone when it
/// ends with `parti`.
impl WatchSource for Disk {
    fn watch(&self, dir: &Path, on_event: OnEvent) -> Option<Box<dyn Send>> {
        self.watched
            .lock()
            .unwrap()
            .insert(dir.to_path_buf(), on_event);
        Some(Box::new(Unwatch(self.watched.clone(), dir.to_path_buf())))
    }

    fn stat(&self, _dir: &Path, names: &[Arc<str>]) -> Result<Vec<Changed>, ListError> {
        Ok(names
            .iter()
            .map(|n| Changed {
                name: n.clone(),
                entry: (!n.ends_with("parti")).then(|| Entry::new(n, EntryKind::File, 10, 0, 0)),
            })
            .collect())
    }
}

impl Disk {
    /// Sends `event` as `dir`'s watch would; false when `dir` is not watched.
    fn notify(&self, dir: &str, event: WatchEvent) -> bool {
        match self.watched.lock().unwrap().get(Path::new(dir)) {
            Some(on_event) => {
                on_event(event);
                true
            }
            None => false,
        }
    }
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
                let _ = gate.recv_timeout(Duration::from_secs(20));
            }
            on_batch(batch(300));
            return Ok(600);
        }
        let entries = match dir.to_string_lossy().as_ref() {
            r"\\coffre" => return Err(ListError::Account),
            r"\\nas" | r"\\wsl.localhost" => vec![Entry::new("un", EntryKind::Dir, 0, 0, 0)],
            r"D:\x" => vec![
                f("a.txt"),
                f("b.txt"),
                f("rapport.xyz"),
                Entry::new("sous", EntryKind::Dir, 0, 0, 0),
            ],
            r"D:\x\sous" => vec![f("dedans.txt")],
            r"D:\programmes" => vec![f("setup.exe")],
            r"D:\interdit" => return Err(ListError::AccessDenied),
            _ => return Err(ListError::NotFound),
        };
        let n = entries.len();
        on_batch(entries);
        Ok(n)
    }

    fn list_placed(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let Some(place) = archives::place(dir) else {
            return self.list(dir, batch, cancelled, on_batch);
        };
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.locked.load(Ordering::SeqCst) {
            on_place(archives::inside(place));
            return Err(ListError::Archive(ArchiveFault::PasswordNeeded));
        }
        let entries = archives::list(&place)?;
        on_place(archives::inside(place));
        let n = entries.len();
        on_batch(entries);
        Ok(n)
    }
}

/// `D:\x\sous` weighs 1,2 Mo; any other folder nothing. Notes a walk made on a forbidden
/// thread, as the listing does.
impl SizeSource for Disk {
    fn size(&self, dir: &Path, _cancelled: &dyn Fn() -> bool) -> FolderSize {
        self.walks.fetch_add(1, Ordering::SeqCst);
        if *self.forbidden.lock().unwrap() == Some(std::thread::current().id()) {
            self.on_forbidden_thread.store(true, Ordering::SeqCst);
        }
        FolderSize {
            bytes: if dir == Path::new(r"D:\x\sous") {
                1_258_291
            } else {
                0
            },
            partial: false,
        }
    }
}

/// The app around the hub: snapshots go to a channel, files "open" or not.
struct App {
    snapshots: Mutex<Sender<Snapshot>>,
    published: AtomicUsize,
    opened: Mutex<Vec<PathBuf>>,
    quit: AtomicBool,
    /// How many times the installer was asked for.
    installs: AtomicUsize,
    /// How many times `agents` was said to have changed.
    agents: AtomicUsize,
    logs: Mutex<Vec<String>>,
    /// The programs launched.
    launched: Mutex<Vec<Launched>>,
    /// The files opened in an editor: the editor, the file, the thread's name.
    edited: Mutex<Vec<Edited>>,
}

/// A file opened in an editor: the editor, the file, the thread's name.
type Edited = (Option<String>, PathBuf, Option<String>);

/// A program launched: program, arguments, working folder, the thread's name.
type Launched = (String, String, PathBuf, Option<String>);

impl Outside for App {
    fn publish(&self, snapshot: &Snapshot) {
        self.published.fetch_add(1, Ordering::SeqCst);
        let _ = self.snapshots.lock().unwrap().send(snapshot.clone());
    }

    fn open(&self, path: &Path, _: bool) -> Result<(), OpenFailure> {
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

    fn install_update(&self) {
        self.installs.fetch_add(1, Ordering::SeqCst);
    }

    fn agents_changed(&self) {
        self.agents.fetch_add(1, Ordering::SeqCst);
    }

    /// The server `nas` knows « bon ».
    fn connect(&self, job: &AccountJob) -> Result<bool, ConnectError> {
        match job.password.expose() {
            "bon" => Ok(job.remember),
            _ => Err(ConnectError::Refused),
        }
    }

    fn disconnect(&self) {}

    /// Noted in `logs`, as « close_server nas ».
    fn close_server(&self, server: &str) {
        self.logs
            .lock()
            .unwrap()
            .push(format!("close_server {server}"));
    }

    /// The folders of the fake disk.
    fn is_dir(&self, path: &Path) -> bool {
        [r"D:\x", r"D:\x\sous", r"D:\programmes", r"D:\grand"]
            .iter()
            .any(|d| Path::new(d) == path)
    }

    /// `introuvable.exe` is not found; anything else launches.
    fn launch(&self, program: &str, args: &str, dir: &Path) -> Result<(), String> {
        let thread = std::thread::current().name().map(String::from);
        self.launched.lock().unwrap().push((
            program.into(),
            args.into(),
            dir.to_path_buf(),
            thread,
        ));
        if program == "introuvable.exe" {
            Err("Le fichier spécifié est introuvable.".into())
        } else {
            Ok(())
        }
    }

    /// `b.txt` does not open; anything else does.
    fn edit(&self, editor: Option<&str>, file: &Path) -> Result<(), String> {
        self.edited.lock().unwrap().push((
            editor.map(String::from),
            file.to_path_buf(),
            std::thread::current().name().map(String::from),
        ));
        if file.to_string_lossy().ends_with("b.txt") {
            Err("Le fichier spécifié est introuvable.".into())
        } else {
            Ok(())
        }
    }

    fn log(&self, line: &str) {
        self.logs.lock().unwrap().push(line.to_string());
    }
}

/// A painter that notes its jobs and its clears, and answers nothing.
#[derive(Default)]
struct Brush {
    jobs: Mutex<Vec<Job>>,
    clears: AtomicUsize,
}

impl Painter for Brush {
    fn paint(&self, job: Job, _done: Done) {
        self.jobs.lock().unwrap().push(job);
    }

    fn clear(&self) {
        self.clears.fetch_add(1, Ordering::SeqCst);
    }
}

struct Rig {
    hub: Hub,
    /// The operations' fake engine.
    ops: Arc<ops::FakeOps>,
    /// The fake clipboard.
    clip: Arc<clip::FakeClip>,
    /// The fake menus.
    menus: Arc<clip::FakeMenus>,
    archives: Arc<archives::FakeArchives>,
    brush: Arc<Brush>,
    icons: Arc<Icons>,
    disk: Arc<Disk>,
    app: Arc<App>,
    snapshots: Receiver<Snapshot>,
    /// The fake name index, started after the first snapshot.
    search: Arc<search::FakeSearch>,
    /// The fake sizes and dates of the search's rows.
    facts: Arc<search::FakeFacts>,
    /// The name index Alt F7's finder asks.
    find_index: Arc<find::FakeFindIndex>,
}

fn rig(settings_path: Option<PathBuf>) -> Rig {
    rig_with(settings_path, super::FRAME)
}

fn rig_with(settings_path: Option<PathBuf>, frame: Duration) -> Rig {
    rig_full(settings_path, frame, None)
}

/// A rig whose folder sizes are kept in `kept_sizes`.
fn rig_full(settings_path: Option<PathBuf>, frame: Duration, kept_sizes: Option<PathBuf>) -> Rig {
    let start = settings_path.map(|path| crate::settings_file::SettingsStart {
        path,
        read: None,
        unwritten: false,
    });
    rig_on(Settings::default(), start, frame, kept_sizes)
}

/// A rig whose state starts from `settings`, the settings file being `start`.
fn rig_on(
    settings: Settings,
    start: Option<crate::settings_file::SettingsStart>,
    frame: Duration,
    kept_sizes: Option<PathBuf>,
) -> Rig {
    rig_ops(settings, start, frame, kept_sizes, ops::FakeOps::default())
}

/// A rig whose operations' fake engine is `fake_ops`, from before the hub starts.
fn rig_ops(
    settings: Settings,
    start: Option<crate::settings_file::SettingsStart>,
    frame: Duration,
    kept_sizes: Option<PathBuf>,
    fake_ops: ops::FakeOps,
) -> Rig {
    let (tx, rx) = mpsc::channel();
    let disk = Arc::new(Disk::default());
    let app = Arc::new(App {
        snapshots: Mutex::new(tx),
        published: AtomicUsize::new(0),
        opened: Mutex::new(Vec::new()),
        quit: AtomicBool::new(false),
        installs: AtomicUsize::new(0),
        agents: AtomicUsize::new(0),
        logs: Mutex::new(Vec::new()),
        launched: Mutex::new(Vec::new()),
        edited: Mutex::new(Vec::new()),
    });
    let core = Core::new(settings, PathBuf::from(r"D:\x"), Env::plain());
    let brush = Arc::new(Brush::default());
    let icons = Arc::new(Icons::new(brush.clone()));
    let fake_ops = Arc::new(fake_ops);
    let fake_clip = Arc::new(clip::FakeClip::default());
    let fake_menus = Arc::new(clip::FakeMenus::default());
    let fake_archives = Arc::new(archives::FakeArchives {
        locked: disk.locked.clone(),
        ..Default::default()
    });
    let fake_search = Arc::new(search::FakeSearch::default());
    let fake_facts = Arc::new(search::FakeFacts::default());
    let find_index = Arc::new(find::FakeFindIndex::default());
    // (the finder walks through a source that finds nothing: the tests ask the index)
    let finder = crate::finder::Finder::new(Arc::new(find::SlowDisk), find_index.clone());
    let hub = Hub::new(
        core,
        disk.clone(),
        app.clone(),
        HubConfig {
            remote: None,
            search: Some(super::SearchConfig {
                start: search::starter(&fake_search, &app),
                dir: PathBuf::from(r"C:\index"),
            }),
            facts: Some(fake_facts.clone()),
            git: None,
            finder: Some(Arc::new(finder)),
            measurer: Some(Arc::new(crate::disk_usage::Measurer::new(Arc::new(
                find::SlowDisk,
            )))),
            settings: start,
            trace: true,
            started: Instant::now(),
            frame,
            icons: Some(icons.clone()),
            archives: Some(fake_archives.clone()),
            sizes: disk.clone(),
            watch: Some(disk.clone()),
            ops: Some(fake_ops.clone()),
            clipboard: Some(fake_clip.clone()),
            menus: Some(fake_menus.clone()),
            previews: Some(Arc::new(preview::Reader)),
            // (`tags.json` beside the kept sizes, when they are kept)
            tags: kept_sizes.as_ref().map(|f| f.with_file_name("tags.json")),
            kept_olds: kept_sizes
                .as_ref()
                .map(|f| f.with_file_name("anciens.json")),
            kept_sizes,
            berth: None,
        },
    );
    hub.intent(Core::start);
    Rig {
        hub,
        ops: fake_ops,
        clip: fake_clip,
        menus: fake_menus,
        archives: fake_archives,
        brush,
        icons,
        disk,
        app,
        snapshots: rx,
        search: fake_search,
        facts: fake_facts,
        find_index,
    }
}

impl Rig {
    /// Waits for a snapshot that satisfies `ok`.
    #[track_caller]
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

    #[track_caller]
    fn ready(&self) -> Snapshot {
        self.until(|s| s.panes[0].tab.listing == ListingState::Ready)
    }

    /// Waits until no snapshot has come for `quiet`.
    fn settle(&self, quiet: Duration) {
        while self.snapshots.recv_timeout(quiet).is_ok() {}
    }
}

#[test]
fn a_navigation_drops_the_icons_queued_and_rows_teach_the_files_of_their_keys() {
    let r = rig(None);
    let s = r.ready();
    let old = s.panes[0].tab.generation;
    r.hub.intent(|core| core.act(Action::Refresh, 10, 1));
    r.until(|s| s.panes[0].tab.generation != old && s.panes[0].tab.listing == ListingState::Ready);
    let clears = r.brush.clears.load(Ordering::SeqCst);
    assert_eq!(
        clears, 0,
        "a refresh of the same folder keeps the pictures queued"
    );
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub
        .intent(move |core| core.navigate(tab, r"D:\programmes"));
    let s = r.until(|s| {
        s.panes[0].tab.path == r"D:\programmes" && s.panes[0].tab.listing == ListingState::Ready
    });
    assert!(r.brush.clears.load(Ordering::SeqCst) > clears);
    let page = r.hub.rows(tab, s.panes[0].tab.generation, 0, 10).unwrap();
    let key = page.rows[1].5.clone().expect("a key");
    assert!(key.starts_with("f:"), "{key}");
    r.icons.get(&key, 1.0, Box::new(|_| {}));
    assert_eq!(
        r.brush.jobs.lock().unwrap()[0].target,
        Target::File(PathBuf::from(r"D:\programmes").join("setup.exe"))
    );
}

#[test]
fn a_command_never_lists_on_its_own_thread() {
    let r = rig(None);
    r.ready();
    *r.disk.forbidden.lock().unwrap() = Some(std::thread::current().id());
    let calls = r.disk.calls.load(Ordering::SeqCst);
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\x\sous"));
    r.hub.intent(|core| core.act(Action::Refresh, 10, 1));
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
    r.hub.intent(|core| core.act(Action::SortSize, 10, 1));
    // the sort is in before the reading goes on: else it may end first, and is then done again
    r.until(|s| s.panes[0].tab.sort.key == hold_core::sort::SortKey::Size);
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
fn a_folder_size_is_walked_off_the_command_s_thread_and_shown() {
    let r = rig(None);
    r.ready();
    *r.disk.forbidden.lock().unwrap() = Some(std::thread::current().id());
    // `..`, then sous: Space walks it
    r.hub.intent(|core| core.act(Action::Down, 10, 1));
    r.hub.intent(|core| core.act(Action::Mark, 10, 1));
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let v = r.hub.snapshot().panes[0].tab.clone();
        if let Ok(page) = r.hub.rows(v.id, v.generation, 1, 1)
            && page.rows[0].2 == "1,2\u{a0}Mo"
        {
            assert_eq!(page.rows[0].0, "sous");
            assert!(
                v.summary.starts_with("1 marqué sur 4, 1,2\u{a0}Mo · "),
                "{}",
                v.summary
            );
            break;
        }
        assert!(Instant::now() < end, "the size in time");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !r.disk.on_forbidden_thread.load(Ordering::SeqCst),
        "walked on the command's thread"
    );
}

#[test]
fn rows_refuses_stale_generation() {
    let r = rig(None);
    let s = r.ready();
    let tab = &s.panes[0].tab;
    let page = r.hub.rows(tab.id, tab.generation, 0, 100).unwrap();
    assert_eq!(page.rows.len(), 5);
    let old = tab.generation;
    r.hub.intent(|core| core.act(Action::SortSize, 10, 1));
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
fn a_search_s_results_are_listed_like_a_folder_and_forgotten_with_their_tab() {
    use hold_core::search::{Advanced, Places};
    let r = rig(None);
    r.ready();
    let (tx, rx) = mpsc::channel();
    r.hub.intent(move |core| {
        let rule = Advanced::named("*.txt", Places::Folders(vec![PathBuf::from(r"D:\x")]));
        let fx = core.advanced_start(rule);
        tx.send((fx.find[0].tab, fx.find[0].run)).unwrap();
        fx
    });
    let (tab, run) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let file = |path: &str| {
        let name = path.rsplit('\\').next().unwrap();
        (
            PathBuf::from(path),
            Entry::new(name, EntryKind::File, 10, 0, 0),
        )
    };
    r.hub.intent(move |core| {
        core.on_found(
            tab,
            run,
            vec![file(r"D:\x\sous\b.txt"), file(r"D:\x\a.txt")],
        )
    });
    let s = r.until(|s| {
        let t = &s.panes[0].tab;
        t.id == tab && t.results.is_some() && t.row_count == 2 && t.listing == ListingState::Ready
    });
    let page = r.hub.rows(tab, s.panes[0].tab.generation, 0, 10).unwrap();
    let names: Vec<&str> = page.rows.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    let folders = page.folders.expect("the Folder column");
    assert_eq!(folders[1], ["sous".to_string(), r"D:\x\sous".to_string()]);
    assert_eq!(r.hub.inner.results.kept(), 1);
    r.hub.intent(move |core| core.tab_close(tab));
    r.until(|s| s.panes[0].tabs.len() == 1);
    assert_eq!(r.hub.inner.results.kept(), 0);
}

#[test]
fn two_intents_in_one_frame_give_one_snapshot() {
    // a long frame, so that a slow machine still sends both intents within it
    let r = rig_with(None, Duration::from_secs(1));
    r.ready();
    r.settle(Duration::from_millis(1200));
    // a snapshot goes out at once after a quiet while…
    r.hub.intent(|core| core.act(Action::Down, 10, 1));
    let first = r.until(|_| true);
    assert_eq!(first.panes[0].tab.cursor, 1);
    let before = r.app.published.load(Ordering::SeqCst);
    // …and the two intents that follow within its frame share the next one
    r.hub.intent(|core| core.act(Action::Down, 10, 1));
    r.hub.intent(|core| core.act(Action::Down, 10, 1));
    let next = r.until(|_| true);
    r.settle(Duration::from_millis(1200));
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
        r.hub.intent(|core| core.act(Action::Down, 10, 1));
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
    r.hub.intent(move |core| core.navigate(tab, r"D:\interdit"));
    let s = r.until(|s| s.panes[0].tab.alert.is_some());
    assert_eq!(s.panes[0].tab.path, r"D:\x");
    assert_eq!(s.panes[0].tab.row_count, 5);
}

#[test]
fn hold_trace_logs_the_timings() {
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.act(Action::Down, 10, 1));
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
    r.hub.intent(|core| core.act(Action::ToggleHidden, 10, 1));
    r.hub.intent_wait(|core| core.act(Action::Quit, 10, 1));
    assert!(r.app.quit.load(Ordering::SeqCst));
    match settings::load(&path).unwrap() {
        LoadOutcome::Loaded(s, _) => {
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
    r.hub.intent(|core| core.act(Action::ToggleHidden, 10, 1));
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

#[test]
fn intents_are_applied_in_the_order_they_are_sent_on_one_thread() {
    let r = rig(None);
    r.ready();
    // the first intent holds the queue…
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    r.hub.intent(move |_| {
        let _ = held.lock().unwrap().recv_timeout(Duration::from_secs(60));
        Effects::default()
    });
    // …while eight threads send, one after the other, without waiting for it
    let seen = Arc::new(Mutex::new(Vec::new()));
    let turn = Arc::new((Mutex::new(0usize), std::sync::Condvar::new()));
    let sent_by = Instant::now();
    std::thread::scope(|scope| {
        for n in 0..8 {
            let (hub, seen, turn) = (&r.hub, seen.clone(), turn.clone());
            scope.spawn(move || {
                let (next, cv) = &*turn;
                let mut next = cv.wait_while(next.lock().unwrap(), |t| *t != n).unwrap();
                hub.intent(move |_| {
                    let name = std::thread::current().name().map(str::to_string);
                    seen.lock().unwrap().push((n, name));
                    Effects::default()
                });
                *next += 1;
                cv.notify_all();
            });
        }
    });
    assert!(
        sent_by.elapsed() < Duration::from_secs(20),
        "sending does not wait for the state"
    );
    release.send(()).unwrap();
    r.hub.intent_wait(|_| Effects::default());
    let seen = seen.lock().unwrap();
    let order: Vec<usize> = seen.iter().map(|s| s.0).collect();
    assert_eq!(order, (0..8).collect::<Vec<_>>());
    assert!(
        seen.iter().all(|s| s.1.as_deref() == Some("hold-intents")),
        "{seen:?}"
    );
}

#[test]
fn the_settings_file_holds_the_latest_settings() {
    let path = temp_settings();
    let r = rig(Some(path.clone()));
    r.ready();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..25 {
                    r.hub.intent(|core| core.act(Action::ToggleHidden, 10, 1));
                }
            });
        }
        scope.spawn(|| {
            for _ in 0..25 {
                r.hub.flush();
            }
        });
    });
    r.hub.intent(|core| core.act(Action::ToggleHidden, 10, 1));
    r.hub.flush();
    let want = r.hub.settings().show_hidden;
    assert!(want, "201 toggles");
    match settings::load(&path).unwrap() {
        LoadOutcome::Loaded(s, _) => assert_eq!(s.show_hidden, want),
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_tab_sorts_on_one_thread_the_latest_sort_only() {
    let r = rig(None);
    r.ready();
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\grand"));
    r.until(|s| {
        s.panes[0].tab.path == r"D:\grand" && s.panes[0].tab.listing == ListingState::Ready
    });
    // twenty sorts asked at once, the last one by size
    r.hub.intent_wait(|core| {
        let mut fx = Effects::default();
        for _ in 0..10 {
            fx.merge(core.act(Action::SortSize, 10, 1));
            fx.merge(core.act(Action::SortName, 10, 1));
        }
        fx.merge(core.act(Action::SortSize, 10, 1));
        fx
    });
    assert_eq!(
        r.hub.snapshot().panes[0].tab.sort.key,
        hold_core::sort::SortKey::Size
    );
    let s = r.until(|s| {
        let v = &s.panes[0].tab;
        v.listing == ListingState::Ready
            && r.hub
                .rows(v.id, v.generation, 1, 1)
                .is_ok_and(|p| p.rows[0].0 == "f599")
    });
    assert_eq!(s.panes[0].tab.sort.key, hold_core::sort::SortKey::Size);
    r.settle(Duration::from_millis(100));
    let ran = r.hub.sorts_run();
    assert!(ran <= 2, "{ran} sorts ran, not the 21 asked");
}

/// A server that refuses the account: another goes to Windows and back, off the intents' thread.
#[test]
fn an_account_goes_to_windows_and_its_answer_to_the_window() {
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.run_command(r"cd \\coffre"));
    let mut wrong = "Identifiants refusés par coffre.";
    r.until(|s| s.dialog.is_some());
    for password in ["faux", "bon"] {
        r.hub.intent(move |core| {
            let shown = core.dialog_shown();
            core.account_submit(shown, "moi", Password::new(password), true)
        });
        // (the right one is taken, and the fake server refuses its list still)
        r.until(|s| {
            let refusal = s.dialog.as_ref().and_then(|d| d.refusal.as_deref());
            refusal == Some(wrong)
        });
        wrong = r"Ce compte n'a pas accès à \\coffre.";
    }
}

#[test]
fn a_command_line_runs_off_the_intents_thread_in_the_open_folder() {
    let r = rig(None);
    r.ready();
    let launched = |n: usize| {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let l = r.app.launched.lock().unwrap().clone();
            if l.len() >= n {
                return l;
            }
            assert!(Instant::now() < end, "launched in time");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    r.hub.intent(|core| core.run_command("notepad a.txt"));
    assert_eq!(
        launched(1)[0],
        (
            "notepad".into(),
            "a.txt".into(),
            PathBuf::from(r"D:\x"),
            Some("hold-command".into())
        )
    );
    // cd to a folder that is one goes there
    r.hub.intent(|core| core.run_command("cd sous"));
    r.until(|s| {
        s.panes[0].tab.path == r"D:\x\sous" && s.panes[0].tab.listing == ListingState::Ready
    });
    // cd to one that is not says so
    r.hub.intent(|core| core.run_command("cd nulle-part"));
    r.until(|s| {
        s.panes[0].tab.alert.as_ref().map(|a| a.text())
            == Some(r"Dossier introuvable : D:\x\sous\nulle-part".into())
    });
    // a server alone is no folder of the disk, and is listed all the same
    for line in [r"cd \\nas", r"\\wsl.localhost"] {
        r.hub.intent(move |core| core.run_command(line));
        let server = line.trim_start_matches("cd ");
        r.until(|s| s.panes[0].tab.path == server && s.panes[0].tab.listing == ListingState::Ready);
    }
    // a path alone: its folder, or launched when it is not one
    r.hub.intent(|core| core.run_command(r"D:\programmes"));
    r.until(|s| s.panes[0].tab.path == r"D:\programmes");
    r.hub.intent(|core| core.run_command(r"..\x\a.txt"));
    assert_eq!(launched(2)[1].0, r"..\x\a.txt");
    assert_eq!(launched(2)[1].2, PathBuf::from(r"D:\programmes"));
    // Windows' refusal goes to the alert line
    r.hub.intent(|core| core.run_command("introuvable.exe"));
    r.until(|s| {
        s.panes[0].tab.alert.as_ref().map(|a| a.text())
            == Some(
                "Impossible de lancer « introuvable.exe » : Le fichier spécifié est introuvable."
                    .into(),
            )
    });
}

#[test]
fn a_file_made_on_disk_shows_in_the_list_and_a_folder_left_is_no_longer_watched() {
    let rig = rig(None);
    rig.until(|s| s.panes[0].tab.listing == ListingState::Ready);
    // (the watch is set with the listing)
    let start = Instant::now();
    while !rig
        .disk
        .notify(r"D:\x", WatchEvent::Names(vec!["neuf.txt".into()]))
    {
        assert!(start.elapsed() < Duration::from_secs(10), "D:\\x watched");
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = rig.until(|s| s.panes[0].tab.row_count == 6);
    let tab = s.panes[0].tab.clone();
    let rows = rig.hub.rows(tab.id, tab.generation, 0, 10).unwrap().rows;
    assert!(
        rows.iter().any(|r| r.0 == "neuf" && r.1 == "txt"),
        "{rows:?}"
    );
    // into `sous`: D:\x is no longer watched, D:\x\sous is
    let id = tab.id;
    rig.hub.intent(move |core| core.navigate(id, r"D:\x\sous"));
    rig.until(|s| {
        s.panes[0].tab.path == r"D:\x\sous" && s.panes[0].tab.listing == ListingState::Ready
    });
    rig.hub.flush();
    let watched: Vec<PathBuf> = rig.disk.watched.lock().unwrap().keys().cloned().collect();
    let start = Instant::now();
    let mut watched = watched;
    while watched != [PathBuf::from(r"D:\x\sous")] && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
        watched = rig.disk.watched.lock().unwrap().keys().cloned().collect();
    }
    assert_eq!(watched, [PathBuf::from(r"D:\x\sous")]);
}

#[test]
fn ctrl_alt_t_that_does_not_start_gives_the_alert() {
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.act(Action::OpenTerminal, 10, 1));
    let s = r.until(|s| s.panes[0].tab.alert.is_some());
    let text = s.panes[0].tab.alert.as_ref().unwrap().text();
    assert!(text.contains("wt.exe"), "{text}");
}

#[test]
fn windows_folders_read_reach_the_sidebar() {
    use hold_core::drive::KnownFolder;
    use hold_core::settings::FolderId;
    let r = rig(None);
    r.ready();
    r.hub.drives_sink().known_folders(vec![KnownFolder {
        id: FolderId::Desktop,
        path: r"C:\Users\me\Desktop".into(),
    }]);
    let s = r.until(|s| !s.sidebar.folders.is_empty());
    assert_eq!(s.sidebar.folders[0].name, "Bureau");
    assert_eq!(s.sidebar.folders[0].path, r"C:\Users\me\Desktop");
}
