//! Archives through the hub: the places told by the listing, the content looked at off the
//! state's lock, the watch, `cd`, and the tables told when they are no longer wanted.

use std::sync::Condvar;

use hold_core::archive::{ArchiveFault, ArchivePlace, Password, Place};
use hold_core::state::{CommandJob, CommandKind};

use super::*;
use crate::archives::{ArchiveFinder, InArchive};

/// `D:\x\a.zip` and `D:\programmes\setup.exe` are archives.
#[derive(Default)]
pub(super) struct FakeArchives {
    /// What `in_use` was told last, and how many times it changed.
    pub used: Mutex<(bool, usize)>,
    /// The threads the paths were looked at on.
    pub threads: Mutex<Vec<Option<String>>>,
    /// While set, looking at a path waits.
    pub held: (Mutex<bool>, Condvar),
    /// The archives ask for the password `sésame-ouvre-toi`, the fake disk's listings too.
    pub locked: Arc<AtomicBool>,
    /// The passwords being tried now, and the most at once.
    pub tries: (AtomicUsize, AtomicUsize),
    /// A try does not hear that it is given up.
    pub deaf: AtomicBool,
    /// A try panics.
    pub panics: AtomicBool,
    /// The paths in archives asked for, which reads their tables.
    pub read: Mutex<Vec<String>>,
}

pub(super) fn place(path: &Path) -> Option<ArchivePlace> {
    let text = path.to_string_lossy();
    [r"D:\x\a.zip", r"D:\programmes\setup.exe"]
        .iter()
        .find_map(|a| {
            let inner = text.strip_prefix(a)?;
            (inner.is_empty() || inner.starts_with('\\')).then(|| ArchivePlace {
                file: a.into(),
                inner: inner.trim_start_matches('\\').replace('\\', "/"),
                kind: "zip".into(),
                editable: true,
            })
        })
}

impl ArchiveFinder for FakeArchives {
    fn locate(&self, path: &Path) -> Option<ArchivePlace> {
        let thread = std::thread::current().name().map(String::from);
        self.threads.lock().unwrap().push(thread);
        let held = self.held.0.lock().unwrap();
        let _held = self
            .held
            .1
            .wait_timeout_while(held, Duration::from_secs(10), |h| *h)
            .unwrap();
        place(path)
    }

    /// `photos` and `lisez.txt`.
    fn entry(&self, place: &ArchivePlace) -> InArchive {
        self.read.lock().unwrap().push(place.inner.clone());
        match place.inner.as_str() {
            "" | "photos" => InArchive::Folder,
            "lisez.txt" => InArchive::File,
            _ => InArchive::Nothing,
        }
    }

    /// Waits while `held`; unless `deaf`, until it is given up.
    fn unlock(
        &self,
        _: &Path,
        password: &Password,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), ListError> {
        let thread = std::thread::current().name().map(String::from);
        self.threads.lock().unwrap().push(thread);
        assert!(!self.panics.load(Ordering::SeqCst), "on purpose");
        let now = self.tries.0.fetch_add(1, Ordering::SeqCst) + 1;
        self.tries.1.fetch_max(now, Ordering::SeqCst);
        let end = Instant::now() + Duration::from_secs(20);
        while *self.held.0.lock().unwrap() && Instant::now() < end {
            if cancelled() && !self.deaf.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.tries.0.fetch_sub(1, Ordering::SeqCst);
        if cancelled() {
            return Err(ListError::Cancelled);
        }
        if password.expose() != SECRET {
            return Err(ListError::Archive(ArchiveFault::PasswordWrong));
        }
        self.locked.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn in_use(&self, in_use: bool) {
        let mut used = self.used.lock().unwrap();
        if used.0 != in_use {
            *used = (in_use, used.1 + 1);
        }
    }
}

fn go(r: &Rig, path: &'static str) -> Snapshot {
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, path));
    r.until(|s| s.panes[0].tab.path == path && s.panes[0].tab.listing == ListingState::Ready)
}

fn wait(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_place_of_the_listing_reaches_the_state() {
    let r = rig(None);
    r.ready();
    go(&r, r"D:\programmes");
    // (the fake forgets a folder whose old watch ends after the new one began)
    wait("no longer watched", || {
        !r.disk
            .watched
            .lock()
            .unwrap()
            .contains_key(Path::new(r"D:\x"))
    });
    let s = go(&r, r"D:\x\a.zip");
    let tab = &s.panes[0].tab;
    // (a zip Hold can change says its kind only)
    assert_eq!(tab.archive.as_deref(), Some("archive zip"));
    assert!(tab.summary.ends_with("dans l'archive"));
    // its folder is watched, though the path said nothing before the listing
    wait("the folder is watched", || {
        let watched = r.disk.watched.lock().unwrap();
        watched.len() == 1 && watched.contains_key(Path::new(r"D:\x"))
    });
    wait("in use", || *r.archives.used.lock().unwrap() == (true, 1));
    // another file of the folder changes: nothing; the archive: listed again
    let calls = r.disk.calls.load(Ordering::SeqCst);
    let notify = |name: &str| r.disk.notify(r"D:\x", WatchEvent::Names(vec![name.into()]));
    assert!(notify("a.txt"));
    assert!(notify("a.zip"));
    wait("listed again", || {
        r.disk.calls.load(Ordering::SeqCst) > calls
    });
    r.settle(Duration::from_millis(300));
    assert_eq!(r.disk.calls.load(Ordering::SeqCst), calls + 1);
    go(&r, r"D:\x\sous");
    wait("no longer in use", || {
        *r.archives.used.lock().unwrap() == (false, 2)
    });
}

#[test]
fn ctrl_page_down_looks_at_the_content_on_a_worker() {
    let r = rig(None);
    r.ready();
    let s = go(&r, r"D:\programmes");
    let (tab, generation) = (s.panes[0].tab.id, s.panes[0].tab.generation);
    r.hub.intent(move |core| core.cursor_to(tab, generation, 1));
    *r.archives.held.0.lock().unwrap() = true;
    r.hub.intent(|core| core.act(Action::EnterArchive, 10, 1));
    // the state answers while the file is looked at
    r.hub.intent_wait(|_| Effects::default());
    assert_eq!(r.hub.snapshot().panes[0].tab.path, r"D:\programmes");
    *r.archives.held.0.lock().unwrap() = false;
    r.archives.held.1.notify_all();
    r.until(|s| s.panes[0].tab.path == r"D:\programmes\setup.exe");
    let threads = r.archives.threads.lock().unwrap().clone();
    assert_eq!(threads, [Some("hold-look".to_string())]);
}

#[test]
fn the_command_line_goes_into_archives() {
    let r = rig(None);
    r.ready();
    for (line, path) in [
        ("cd a.zip", r"D:\x\a.zip"),
        (r"cd D:\programmes\setup.exe", r"D:\programmes\setup.exe"),
        (r"D:\x\a.zip\photos", r"D:\x\a.zip\photos"),
        (r"D:\x\a.zip", r"D:\x\a.zip"),
    ] {
        go(&r, r"D:\x\sous");
        go(&r, r"D:\x");
        r.hub.intent(move |core| core.run_command(line));
        r.until(|s| s.panes[0].tab.path == path);
    }
    // a file typed alone that Enter would open is launched, even if it is an archive too
    go(&r, r"D:\x");
    r.hub
        .intent(|core| core.run_command(r"D:\programmes\setup.exe"));
    wait("launched", || !r.app.launched.lock().unwrap().is_empty());
    assert_eq!(
        r.app.launched.lock().unwrap()[0].0,
        r"D:\programmes\setup.exe"
    );
    // its table was not read for that, nor any archive's typed by its own path
    assert_eq!(*r.archives.read.lock().unwrap(), ["photos"]);
}

#[test]
fn the_command_line_knows_what_the_archive_has() {
    let r = rig(None);
    r.ready();
    // a folder that is not there, a file: as on the disk
    for line in ["cd faute", "cd lisez.txt"] {
        go(&r, r"D:\x\a.zip");
        r.hub.intent(move |core| core.run_command(line));
        let s = r.until(|s| s.panes[0].tab.alert.is_some());
        let tab = &s.panes[0].tab;
        assert_eq!(tab.path, r"D:\x\a.zip");
        let said = tab.alert.as_ref().unwrap().text();
        assert!(said.starts_with("Dossier introuvable"), "{said}");
        go(&r, r"D:\x");
    }
    // a program's bare name that came from a variable reads as a path of the folder shown
    go(&r, r"D:\x\a.zip");
    r.hub.intent(|core| core.run_command(r"%EDITEUR%"));
    wait("launched", || !r.app.launched.lock().unwrap().is_empty());
    let launched = r.app.launched.lock().unwrap()[0].clone();
    assert_eq!(
        (launched.0.as_str(), launched.2),
        ("%EDITEUR%", r"D:\x".into())
    );
}

const SECRET: &str = "sésame-ouvre-toi";

/// Types `password` in the window shown.
fn typed(r: &Rig, password: &'static str) {
    r.hub
        .intent(move |core| core.password_submit(core.dialog_shown(), Password::new(password)));
}

#[test]
fn the_password_window_opens_the_archive() {
    let r = rig(None);
    r.ready();
    r.archives.locked.store(true, Ordering::SeqCst);
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\x\a.zip"));
    r.until(|s| s.dialog.as_ref().is_some_and(|d| d.secret));
    typed(&r, "faux");
    r.until(|s| s.dialog.as_ref().is_some_and(|d| d.refusal.is_some()));
    typed(&r, SECRET);
    r.until(|s| {
        let tab = &s.panes[0].tab;
        s.dialog.is_none() && tab.archive.is_some() && tab.listing == ListingState::Ready
    });
    let threads = r.archives.threads.lock().unwrap().clone();
    assert_eq!(
        threads,
        [
            Some("hold-password".to_string()),
            Some("hold-password".to_string())
        ]
    );
}

/// Also what `HOLD_TRACE` writes, which is on in these tests, and what is kept on the disk.
#[test]
fn password_is_nowhere_in_snapshot_debug_or_trace() {
    let dir = std::env::temp_dir().join(format!("hold-hub-secret-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let r = rig(Some(path.clone()));
    r.ready();
    r.archives.locked.store(true, Ordering::SeqCst);
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\x\a.zip"));
    r.until(|s| s.dialog.is_some());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let notes = seen.clone();
    r.hub.intent(move |core| {
        let fx = core.password_submit(core.dialog_shown(), Password::new(SECRET));
        let mut notes = notes.lock().unwrap();
        notes.push(format!("{fx:?}"));
        notes.push(format!("{core:?}"));
        assert_eq!(fx.passwords.len(), 1);
        fx
    });
    let s = r.until(|s| s.dialog.is_none() && s.panes[0].tab.listing == ListingState::Ready);
    r.hub.flush();
    let mut seen = seen.lock().unwrap().clone();
    seen.push(format!("{s:?}"));
    let logs = r.app.logs.lock().unwrap().clone();
    assert!(logs.iter().any(|l| l.starts_with("trace: ")));
    seen.extend(logs);
    seen.push(std::fs::read_to_string(&path).unwrap());
    for text in &seen {
        assert!(!text.contains(SECRET), "{text}");
    }
    drop(r);
    let _ = std::fs::remove_dir_all(&dir);
}

/// However it is written, a program that is in an archive is never handed to Windows.
#[test]
fn a_program_of_an_archive_is_not_launched() {
    let r = rig(None);
    r.ready();
    let tab = r.hub.snapshot().panes[0].tab.id;
    // (from `D:\x`, where `a.zip` is)
    for program in [
        r"D:\x\a.zip\photos\prog.exe",
        r"D:\x\a.zip\prog.exe",
        r"a.zip\photos\prog.exe",
        r"a.zip\prog.exe",
        r".\a.zip\prog.exe",
        r"..\x\a.zip\prog.exe",
        r"sous\..\a.zip\prog.exe",
        "a.zip/photos/prog.exe",
        "D:/x/a.zip/prog.exe",
        r"\x\a.zip\prog.exe",
        r"D:a.zip\prog.exe",
        r"d:\X\..\x\a.zip\prog.exe",
        r"\\?\D:\x\a.zip\prog.exe",
        // (quotes a variable had)
        r#""D:\x\a.zip\prog.exe""#,
        r#""a.zip"\prog.exe"#,
        // (the shell opens such an address as the path it is)
        "file:///D:/x/a.zip/prog.exe",
        "FILE:///d:/x/a.zip/photos/prog.exe",
        "file://localhost/D:/x/a%2Ezip/prog%2eexe",
        r"file:\\\D:\x\a.zip\prog.exe",
        "file:a.zip/prog.exe",
        "file:///D|/x/a.zip/prog.exe?a#b",
    ] {
        r.hub.intent(move |core| {
            // (the alert before it goes)
            core.act(Action::First, 10, 1);
            Effects {
                commands: vec![CommandJob {
                    tab,
                    dir: r"D:\x".into(),
                    kind: CommandKind::Launch {
                        program: program.into(),
                        args: "-v".into(),
                    },
                }],
                ..Effects::default()
            }
        });
        let said =
            format!("Impossible de lancer « {program} » : ce programme est dans une archive.");
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let alert = r.hub.snapshot().panes[0].tab.alert.clone();
            if alert.is_some_and(|a| a.text() == said) {
                break;
            }
            let launched = r.app.launched.lock().unwrap().clone();
            assert!(launched.is_empty(), "{launched:?}");
            assert!(Instant::now() < end, "{program}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    // typed alone, what the archive has not
    r.hub
        .intent(|core| core.run_command(r"a.zip\outils\faute.exe"));
    r.until(|s| {
        let alert = s.panes[0].tab.alert.as_ref();
        alert.is_some_and(|a| a.text().contains("faute.exe") && a.text().ends_with("une archive."))
    });
    assert!(r.app.launched.lock().unwrap().is_empty());
    // what is beside an archive, an address and a bare name are launched as typed
    let others = [
        r"D:\programmes\setup.exe",
        r"..\programmes\setup.exe",
        r"a.zip\..\sous\x.exe",
        "https://exemple.fr/a.zip/x",
        "file:///D:/x/notes.txt",
        "notepad",
    ];
    for (i, program) in others.into_iter().enumerate() {
        r.hub
            .intent(move |core| core.run_command(&format!("{program} -v")));
        wait("launched", || r.app.launched.lock().unwrap().len() > i);
        assert_eq!(r.app.launched.lock().unwrap()[i].0, program);
    }
}

fn asked(r: &Rig) -> u64 {
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\x\a.zip"));
    let s = r.until(|s| s.dialog.as_ref().is_some_and(|d| d.busy.is_none()));
    s.dialog.unwrap().shown
}

fn cancel(r: &Rig) {
    r.hub.intent(|core| core.dialog_cancel(core.dialog_shown()));
    r.until(|s| s.dialog.is_none());
}

#[test]
fn a_try_given_up_stops_and_keeps_nothing() {
    let r = rig(None);
    r.ready();
    r.archives.locked.store(true, Ordering::SeqCst);
    *r.archives.held.0.lock().unwrap() = true;
    asked(&r);
    typed(&r, SECRET);
    wait("it tries", || {
        r.archives.tries.0.load(Ordering::SeqCst) == 1
    });
    cancel(&r);
    wait("it stops", || {
        r.archives.tries.0.load(Ordering::SeqCst) == 0
    });
    assert!(r.archives.locked.load(Ordering::SeqCst));
}

/// A try that cannot be stopped: the next one for that archive waits for its end.
#[test]
fn an_archive_is_tried_by_one_thread_at_a_time() {
    let r = rig(None);
    r.ready();
    r.archives.locked.store(true, Ordering::SeqCst);
    r.archives.deaf.store(true, Ordering::SeqCst);
    *r.archives.held.0.lock().unwrap() = true;
    for _ in 0..3 {
        asked(&r);
        typed(&r, SECRET);
        r.until(|s| s.dialog.as_ref().is_some_and(|d| d.busy.is_some()));
        cancel(&r);
    }
    asked(&r);
    typed(&r, SECRET);
    r.until(|s| s.dialog.as_ref().is_some_and(|d| d.busy.is_some()));
    // (a thread of its own would have come by now)
    r.hub.intent_wait(|_| Effects::default());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(r.archives.tries.0.load(Ordering::SeqCst), 1);
    *r.archives.held.0.lock().unwrap() = false;
    r.until(|s| s.dialog.is_none() && s.panes[0].tab.archive.is_some());
    assert_eq!(r.archives.tries.1.load(Ordering::SeqCst), 1);
    // those given up were never tried: the first, then the last
    assert_eq!(r.archives.threads.lock().unwrap().len(), 2);
}

/// A try that ends without an answer still gives one, and leaves the next password its turn.
#[test]
fn a_try_that_panics_answers_and_blocks_nothing() {
    let r = rig(None);
    r.ready();
    r.archives.locked.store(true, Ordering::SeqCst);
    r.archives.panics.store(true, Ordering::SeqCst);
    asked(&r);
    typed(&r, SECRET);
    let s = r.until(|s| s.dialog.is_none());
    assert!(s.panes[0].tab.alert.is_some(), "it says why");
    wait("its try is over", || {
        r.hub.inner.tries.lock().unwrap().is_empty()
    });
    r.archives.panics.store(false, Ordering::SeqCst);
    asked(&r);
    typed(&r, SECRET);
    r.until(|s| s.dialog.is_none() && s.panes[0].tab.archive.is_some());
}

/// The thread never started: the window is ready for another password, those that waited for
/// that thread too.
#[test]
fn a_try_that_never_starts_leaves_the_window_ready() {
    let r = rig(None);
    r.ready();
    r.archives.locked.store(true, Ordering::SeqCst);
    *r.archives.held.0.lock().unwrap() = true;
    let shown = asked(&r);
    // (its job is taken here, so that no thread has it)
    r.hub.intent(move |core| {
        core.password_submit(shown, Password::new(SECRET));
        Effects::default()
    });
    r.until(|s| s.dialog.as_ref().is_some_and(|d| d.busy.is_some()));
    let trying = r.hub.inner.begin_try(&hold_core::state::PasswordJob {
        ask: shown,
        archive: r"D:\x\a.zip".into(),
        password: Password::new(SECRET),
    });
    drop(trying.expect("no other try"));
    r.until(|s| s.dialog.as_ref().is_some_and(|d| d.busy.is_none()));
    assert!(r.hub.inner.tries.lock().unwrap().is_empty());
}

/// The Copy window's answer comes under its field.
#[test]
fn a_destination_is_looked_at_before_the_window_closes() {
    use hold_core::ops::OnConflict;
    let file = std::env::temp_dir().join(format!("hold-hub-dest-{}.txt", std::process::id()));
    std::fs::write(&file, "x").unwrap();
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.act(Action::Last, 10, 1));
    let submit = |r: &Rig, to: String| {
        r.hub.intent(|core| core.act(Action::CopyToOther, 10, 1));
        r.hub.intent(move |core| {
            core.dialog_submit(&to, OnConflict::Ask, false, core.dialog_shown())
        });
    };
    // (a path of this machine, which is no path of Windows' on Linux: only its refusal counts)
    if cfg!(windows) {
        submit(&r, format!(r"{}\", file.display()));
        let s = r.until(|s| s.dialog.as_ref().is_some_and(|d| d.refusal.is_some()));
        let want = format!("« {name} » est un fichier, pas un dossier.");
        assert_eq!(s.dialog.unwrap().refusal, Some(want));
    }
    submit(&r, r"E:\nulle-part\".into());
    wait("copied", || !r.ops.runs.lock().unwrap().is_empty());
    std::fs::remove_file(&file).unwrap();
}

/// The listing of the fake disk's archives: `photos` in each, one file in `photos`.
pub(super) fn list(place: &ArchivePlace) -> Result<Vec<Entry>, ListError> {
    match place.inner.as_str() {
        "" => Ok(vec![Entry::new("photos", EntryKind::Dir, 0, 0, 0)]),
        "photos" => Ok(vec![Entry::new("mer.jpg", EntryKind::File, 5, 0, 0)]),
        _ => Err(ListError::NotFound),
    }
}

pub(super) fn inside(place: ArchivePlace) -> Place {
    Place::Archive(place)
}

/// A hub over the real disk, its watch and its operations.
#[cfg(windows)]
fn real_hub(core: Core) -> (Hub, Receiver<Snapshot>) {
    let nowhere = std::env::temp_dir().join("hold-hub-nowhere");
    let (hub, rx, _) = real_hub_in(core, nowhere);
    (hub, rx)
}

/// The same, its temporary copies in `temp`.
#[cfg(windows)]
fn real_hub_in(core: Core, temp: PathBuf) -> (Hub, Receiver<Snapshot>, Arc<App>) {
    use crate::archives::{ArchiveDirs, ArchiveSizes, Tables};
    use crate::windows::{WinDirs, WinOps, WinSizes, WinWatch};
    let (tx, rx) = mpsc::channel();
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
    let tables = Tables::new();
    let temp = crate::temp::TempDir::new(temp, 1, 2);
    let ops = WinOps::new(tables.clone(), temp);
    let hub = Hub::new(
        core,
        Arc::new(ArchiveDirs::new(Arc::new(WinDirs), tables.clone())),
        app.clone(),
        HubConfig {
            remote: None,
            settings: None,
            trace: false,
            started: Instant::now(),
            frame: super::super::FRAME,
            icons: None,
            sizes: Arc::new(ArchiveSizes::new(Arc::new(WinSizes), tables.clone())),
            archives: Some(tables),
            watch: Some(Arc::new(WinWatch)),
            ops: Some(Arc::new(ops)),
            clipboard: None,
            menus: None,
            previews: None,
            kept_sizes: None,
            tags: None,
            kept_olds: None,
            berth: None,
            search: None,
            facts: None,
            git: None,
            finder: None,
            measurer: None,
        },
    );
    (hub, rx, app)
}

/// F5 and F6 towards a hidden pane of the session, never listed, which is on an archive.
#[cfg(windows)]
#[test]
fn an_archive_in_the_hidden_pane_is_never_replaced() {
    use hold_core::ops::OnConflict;
    use hold_core::settings::{PaneSession, Session, TabSession};
    let dir = std::env::temp_dir().join(format!("hold-hub-dest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let left = dir.join("gauche");
    std::fs::create_dir_all(&left).unwrap();
    for name in ["un.txt", "deux.txt"] {
        std::fs::write(left.join(name), name).unwrap();
    }
    let zip = dir.join("a.zip");
    let format = hold_archive::Format::Zip;
    let source = [left.join("un.txt")];
    hold_archive::compress(&source, &zip, format, 5, &mut |_| {}, &|| false).unwrap();
    let before = std::fs::read(&zip).unwrap();
    let pane = |path: &Path| PaneSession {
        tabs: vec![TabSession {
            path: path.to_string_lossy().into_owned(),
            sort: Default::default(),
            view: hold_core::state::View::Details,
            locked: false,
            group_by: Default::default(),
        }],
        active: 0,
    };
    for (action, several) in [
        (Action::CopyToOther, false),
        (Action::CopyToOther, true),
        (Action::MoveToOther, false),
        (Action::MoveToOther, true),
    ] {
        let settings = Settings {
            session: Session {
                panes: vec![pane(&left), pane(&zip)],
                active_pane: 0,
                split: false,
            },
            ..Settings::default()
        };
        let (hub, rx) = real_hub(Core::new(settings, dir.clone(), Env::plain()));
        hub.intent(Core::start);
        let until = |what: &str, ok: &dyn Fn(&Snapshot) -> bool| {
            let end = Instant::now() + Duration::from_secs(30);
            loop {
                let left = end.saturating_duration_since(Instant::now());
                match rx.recv_timeout(left) {
                    Ok(s) if ok(&s) => return s,
                    Ok(_) => {}
                    Err(_) => panic!("{what}: {:?}", hub.snapshot().ops),
                }
            }
        };
        until("listed", &|s| s.panes[0].tab.listing == ListingState::Ready);
        hub.intent(|core| core.act(Action::Last, 10, 1));
        if several {
            hub.intent(|core| core.act(Action::MarkAll, 10, 1));
        }
        hub.intent(move |core| core.act(action, 10, 1));
        hub.intent(|core| {
            let field = core.snapshot().dialog.unwrap().field.unwrap().value;
            core.dialog_submit(&field, OnConflict::Ask, false, core.dialog_shown())
        });
        let proposed = format!(r"{}\", zip.display());
        let s = until("answered", &|s| {
            let field = s.dialog.as_ref().and_then(|d| d.field.as_ref());
            let other = field.is_some_and(|f| f.value != proposed);
            other || s.ops.question.is_some() || !s.ops.cards.is_empty()
        });
        let field = s.dialog.and_then(|d| d.field).unwrap();
        assert_eq!(field.value, format!(r"{}\", dir.display()));
        assert_eq!(s.panes[0].tab.marked, if several { 2 } else { 0 });
        assert_eq!(s.ops.question, None);
        drop(hub);
        assert!(std::fs::read(&zip).unwrap() == before);
        assert!(left.join("un.txt").exists() && left.join("deux.txt").exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A real archive whose names are encrypted: its password typed wrong, then right.
#[cfg(windows)]
#[test]
fn a_real_archive_asks_for_its_password() {
    let dir = std::env::temp_dir().join(format!("hold-hub-secret7z-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("un.txt");
    std::fs::write(&source, "1").unwrap();
    let options = hold_archive::CompressOptions {
        password: Some(SECRET.into()),
        ..Default::default()
    };
    let (sources, file) = ([source], dir.join("a.7z"));
    let format = hold_archive::Format::SevenZ;
    hold_archive::compress_with(&sources, &file, format, 1, &options, &mut |_| {}, &|| false)
        .unwrap();
    let core = Core::new(Settings::default(), file.clone(), Env::plain());
    let (hub, rx) = real_hub(core);
    hub.intent(Core::start);
    let until = |what: &str, ok: &dyn Fn(&Snapshot) -> bool| {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(s) if ok(&s) => return s,
                Ok(_) => {}
                Err(_) => panic!("{what}: {:?}", hub.snapshot()),
            }
        }
    };
    let submit = |password: &'static str| {
        hub.intent(move |core| core.password_submit(core.dialog_shown(), Password::new(password)));
    };
    until("asked", &|s| s.dialog.as_ref().is_some_and(|d| d.secret));
    submit("faux");
    let s = until("refused", &|s| {
        s.dialog.as_ref().is_some_and(|d| d.refusal.is_some())
    });
    assert_eq!(
        s.dialog.unwrap().refusal.as_deref(),
        Some("Mot de passe incorrect.")
    );
    submit(SECRET);
    let s = until("entered", &|s| {
        s.panes[0].tab.listing == ListingState::Ready
    });
    assert_eq!(s.dialog, None);
    assert_eq!(
        s.panes[0].tab.archive.as_deref(),
        // (a 7z Hold changes says its kind only, decision 199)
        Some("archive 7z")
    );
    drop(hub);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The real disk and its watch, under a hub.
#[cfg(windows)]
#[test]
fn a_real_archive_changed_then_gone() {
    let dir = std::env::temp_dir().join(format!("hold-hub-arch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let put = |file: &str| {
        let source = dir.join(file);
        std::fs::write(&source, file).unwrap();
        let made = dir.join("fait.tmp");
        let zip = hold_archive::Format::Zip;
        hold_archive::compress(&[source], &made, zip, 5, &mut |_| {}, &|| false).unwrap();
        // (a listing may hold the old one open for a moment)
        wait("the archive is replaced", || {
            std::fs::rename(&made, dir.join("a.zip")).is_ok()
        });
    };
    put("un.txt");
    let core = Core::new(Settings::default(), dir.join("a.zip"), Env::plain());
    let (hub, rx) = real_hub(core);
    hub.intent(Core::start);
    let until = |what: &str, ok: &dyn Fn(&Snapshot) -> bool| {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(s) if ok(&s) => return,
                Ok(_) => {}
                Err(_) => panic!("{what}: {:?}", hub.snapshot().panes[0].tab),
            }
        }
    };
    let shows = |name: &str| {
        let tab = hub.snapshot().panes[0].tab.clone();
        let rows = hub.rows(tab.id, tab.generation, 0, 10);
        tab.archive.is_some()
            && rows.is_ok_and(|p| {
                p.rows.len() == 2 && format!("{}.{}", p.rows[1].0, p.rows[1].1) == name
            })
    };
    until("entered", &|_| shows("un.txt"));
    hub.intent_wait(|_| Effects::default());
    put("autre.txt");
    until("read again", &|_| shows("autre.txt"));
    wait("deleted", || {
        std::fs::remove_file(dir.join("a.zip")).is_ok()
    });
    let folder = dir.to_string_lossy().into_owned();
    until("climbed", &|s| s.panes[0].tab.path == folder);
    drop(hub);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Enter, then F5, on a file of a real zip whose names are in clear and whose files are not: each
/// asks for the password once, and goes on.
#[cfg(windows)]
#[test]
fn a_member_is_opened_and_extracted() {
    use hold_core::ops::OnConflict;
    let dir = std::env::temp_dir().join(format!("hold-hub-member-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sortie")).unwrap();
    let source = dir.join("un.txt");
    std::fs::write(&source, "1").unwrap();
    let options = hold_archive::CompressOptions {
        password: Some(SECRET.into()),
        ..Default::default()
    };
    let (sources, file) = ([source], dir.join("a.zip"));
    let format = hold_archive::Format::Zip;
    hold_archive::compress_with(&sources, &file, format, 1, &options, &mut |_| {}, &|| false)
        .unwrap();
    let core = Core::new(Settings::default(), file.clone(), Env::plain());
    let (hub, rx, app) = real_hub_in(core, dir.join("Hold"));
    hub.intent(Core::start);
    let until = |what: &str, ok: &dyn Fn(&Snapshot) -> bool| {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(s) if ok(&s) => return s,
                Ok(_) => {}
                Err(_) => panic!("{what}: {:?}", hub.snapshot()),
            }
        }
    };
    until("listed", &|s| s.panes[0].tab.listing == ListingState::Ready);
    hub.intent(|core| core.act(Action::Last, 10, 1));
    hub.intent(|core| core.act(Action::Open, 10, 1));
    until("asked", &|s| s.dialog.as_ref().is_some_and(|d| d.secret));
    hub.intent(|core| core.password_submit(core.dialog_shown(), Password::new(SECRET)));
    wait("opened", || !app.opened.lock().unwrap().is_empty());
    let opened = app.opened.lock().unwrap()[0].clone();
    assert!(
        opened.starts_with(dir.join("Hold").join("1-2")),
        "{opened:?}"
    );
    assert_eq!(std::fs::read_to_string(&opened).unwrap(), "1");
    // known now
    let to = format!(r"{}\", dir.join("sortie").display());
    hub.intent(|core| core.act(Action::CopyToOther, 10, 1));
    hub.intent(move |core| core.dialog_submit(&to, OnConflict::Ask, false, core.dialog_shown()));
    let out = dir.join("sortie").join("un.txt");
    until("extracted", &|s| s.ops.can_undo);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "1");
    assert_eq!(hub.snapshot().dialog, None);
    drop(hub);
    let _ = std::fs::remove_dir_all(&dir);
}
