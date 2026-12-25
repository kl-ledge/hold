//! The settings file, on a thread of its own (`hold-settings`): the latest settings written
//! over the document as it was read, only when they changed; and the file read again when
//! it changes outside Hold (lot 6, the owner's decision 3).
//!
//! Reading again is all in [`SettingsShared::check`]: without it, Hold is back to « change
//! settings.json with Hold closed ».

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use hold_core::settings::{self, Read, Settings, Unreadable};
use hold_core::state::SaveFailure;
use serde_json::Value;

use crate::hub::Outside;

/// How often the file is looked at, and the writer wakes to notice the hub has gone.
pub const CHECK_EVERY: Duration = Duration::from_secs(1);

/// How many saves fail running before the state is told the settings are not saved: about
/// 5 s, so that a file held a moment by an antivirus or a sync says nothing (spec « Les
/// réglages qui ne peuvent pas être enregistrés »).
pub const FAILS_TOLD: u32 = 5;

/// A navigation (the tabs' folders, the recent folders) is written once in this at most:
/// going through ten folders writes the file once, not ten times (sidebar plan, decision 3).
/// Any other change is written at once, with the navigation waiting; quitting writes it too.
pub const NAVIGATION_EVERY: Duration = Duration::from_secs(2);

/// Whether `next` differs from `before` only by where the tabs are and the recent folders.
fn only_navigation(before: &Settings, next: &Settings) -> bool {
    let mut moved = before.clone();
    moved.session = next.session.clone();
    moved.recent_folders = next.recent_folders.clone();
    moved == *next
}

/// What the file did, for the state.
#[derive(Debug)]
pub enum FileEvent {
    /// Changed outside Hold and read: apply what changed from `before`, the settings the
    /// file held as Hold last wrote or read it (`None`: no file then, apply all of it).
    Reloaded {
        /// The settings the file held before.
        before: Option<Box<Settings>>,
        /// The file as read now.
        read: Box<Read>,
    },
    /// Changed outside Hold into something unreadable: nothing is written until it reads.
    Broken(String),
    /// The settings could not be saved, [`FAILS_TOLD`] times running: why, the last time.
    /// Told again when the reason changes.
    NotSaved(SaveFailure),
    /// A save worked after the state was told [`FileEvent::NotSaved`].
    Saved,
}

/// The settings file at launch.
#[derive(Debug, Clone)]
pub struct SettingsStart {
    /// Where it is.
    pub path: PathBuf,
    /// The document as read, and its bytes; `None` when there was no file to keep (a first
    /// run, a file moved aside): the first settings offered are then written, unless
    /// `unwritten`.
    pub read: Option<(Value, Vec<u8>)>,
    /// Without a file, one is made only for settings that changed since: a Hold that nobody sees
    /// leaves the first run to the person.
    pub unwritten: bool,
}

/// Writes the settings and watches the file.
pub struct SettingsDisk {
    shared: Arc<SettingsShared>,
}

struct SettingsShared {
    path: PathBuf,
    out: Arc<dyn Outside>,
    /// Told when the file changes outside Hold.
    on_change: Box<dyn Fn(FileEvent) + Send + Sync>,
    /// The settings waiting to be written.
    pending: Mutex<Option<Settings>>,
    /// When what waits is only a navigation (the tabs' folders, the recent folders): it is
    /// written then, not at once ([`NAVIGATION_EVERY`]). `None` for a change written at once.
    /// Locked only while `pending` is.
    due: Mutex<Option<Instant>>,
    wake: Condvar,
    /// The settings last offered: equal ones are not offered again.
    offered: Mutex<Option<Settings>>,
    /// What is on disk, as far as Hold knows; held while writing or reading.
    disk: Mutex<Disk>,
    /// How many times the file was read (the tests).
    #[cfg(test)]
    reads: std::sync::atomic::AtomicUsize,
    /// How many times the thread waited, and how many of those waits ended before
    /// [`CHECK_EVERY`]: woken by a change, or by Windows without one (the tests).
    #[cfg(test)]
    waits: [std::sync::atomic::AtomicUsize; 2],
}

/// What looking at the file found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// As Hold wrote or read it last, or absent.
    Same,
    /// Changed outside Hold, and read again.
    Reloaded,
    /// Unreadable now: broken, or held by another program. Nothing is written over it.
    Unreadable,
}

struct Disk {
    /// The settings the file holds.
    settings: Option<Settings>,
    /// The document the next write goes over.
    document: Value,
    /// The file's bytes as Hold wrote or read them last; `None` when there is no file.
    bytes: Option<Vec<u8>>,
    /// The file no longer reads: nothing is written.
    broken: bool,
    /// Why it could not be read last, said once in the log and not every second.
    said: Option<String>,
    /// Readings of the file the state has not applied yet ([`SettingsDisk::reload_applied`]):
    /// nothing is written meanwhile. The settings offered until then were made without the
    /// file's change, and would write over it.
    unapplied: u32,
    /// Saves that failed running; back to 0 at the first that works.
    failures: u32,
    /// The failure the state was told of ([`FileEvent::NotSaved`]), until a save works.
    told: Option<SaveFailure>,
    /// The last failure said in the log: said once, not every second.
    said_failed: Option<String>,
}

impl SettingsShared {
    /// Takes what waits, and with it the moment it was due.
    fn take_pending(&self) -> Option<Settings> {
        let mut pending = lock(&self.pending);
        *lock(&self.due) = None;
        pending.take()
    }

    /// Writes what waits, if it differs from what is on disk. The file is looked at first:
    /// changed by hand, it is read and nothing is written over it, the settings read going
    /// to the state, which offers its own again with them; unreadable (broken, or held by
    /// another program), nothing is written and the change waits. `true` when a change
    /// waits for the file, or for a save that failed: the thread then tries again a moment
    /// later, not at once.
    fn write_pending(&self) -> bool {
        match self.check() {
            // (what waited was dropped with the reading, under the lock)
            Look::Reloaded => return false,
            Look::Unreadable => return lock(&self.pending).is_some(),
            Look::Same => {}
        }
        let mut disk = lock(&self.disk);
        if disk.broken || disk.unapplied > 0 {
            return lock(&self.pending).is_some();
        }
        let Some(settings) = self.take_pending() else {
            return false;
        };
        if disk.settings.as_ref() == Some(&settings) {
            // (nothing to save: what the file holds is what waited)
            self.saved(disk);
            return false;
        }
        match settings::save_merged(&self.path, &disk.document, &settings) {
            Ok((document, bytes)) => {
                disk.document = document;
                disk.bytes = Some(bytes);
                disk.settings = Some(settings);
                self.saved(disk);
                false
            }
            Err(e) => {
                // (under Windows, another program holding the file a moment: the change
                // waits, unless a newer one came meanwhile, and is tried again a moment
                // later, not at once)
                lock(&self.pending).get_or_insert(settings);
                let failure = match &e {
                    settings::SettingsError::Io(io) => SaveFailure::new(io, &self.path),
                    other => {
                        SaveFailure::new(&std::io::Error::other(other.to_string()), &self.path)
                    }
                };
                if disk.said_failed.as_deref() != Some(&failure.message) {
                    self.out.log(&format!("settings: save failed: {e}"));
                    disk.said_failed = Some(failure.message.clone());
                }
                disk.failures = disk.failures.saturating_add(1);
                // (told after FAILS_TOLD running, and again when the reason changes)
                let tell = disk.failures >= FAILS_TOLD && disk.told.as_ref() != Some(&failure);
                if tell {
                    disk.told = Some(failure.clone());
                }
                drop(disk);
                if tell {
                    (self.on_change)(FileEvent::NotSaved(failure));
                }
                true
            }
        }
    }

    /// The settings are on disk: the failures before end, and the state hears of it if it was
    /// told they were not saved.
    fn saved(&self, mut disk: std::sync::MutexGuard<'_, Disk>) {
        if disk.failures == 0 {
            return;
        }
        self.out.log(&format!(
            "settings: saved again after {} failed saves",
            disk.failures
        ));
        disk.failures = 0;
        disk.said_failed = None;
        let told = disk.told.take().is_some();
        drop(disk);
        if told {
            (self.on_change)(FileEvent::Saved);
        }
    }

    /// Reads the file if it changed outside Hold, and says so.
    fn check(&self) -> Look {
        let mut disk = lock(&self.disk);
        #[cfg(test)]
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if disk.bytes.take().is_some() {
                    // (removed: written again from what Hold has, at the next change)
                    disk.document = Value::Null;
                    disk.settings = None;
                    disk.broken = false;
                    self.out.log("settings: settings.json removed");
                }
                return Look::Same;
            }
            Err(e) => {
                // (under Windows, an editor that holds it while saving: looked at again
                // later, never written over unseen)
                let why = e.to_string();
                if disk.said.as_deref() != Some(&why) {
                    self.out.log(&format!("settings: not read now: {why}"));
                    disk.said = Some(why);
                }
                return Look::Unreadable;
            }
        };
        disk.said = None;
        if disk.bytes.as_deref() == Some(&bytes[..]) {
            return if disk.broken {
                Look::Unreadable
            } else {
                Look::Same
            };
        }
        disk.bytes = Some(bytes);
        let read = settings::read(disk.bytes.as_deref().unwrap_or_default());
        match read {
            Ok(r) => {
                disk.broken = false;
                disk.document = r.document.clone();
                // (what it held before, as Hold last wrote or read it: kept while it was
                // broken)
                let before = disk.settings.replace(r.settings.clone()).map(Box::new);
                // (before the state hears of it, and under the lock: what waits was made
                // without the file's change, and so is anything offered until the state has
                // applied it; the state offers its settings again then)
                disk.unapplied += 1;
                self.take_pending();
                lock(&self.offered).take();
                drop(disk);
                self.out
                    .log("settings: settings.json changed outside Hold, read again");
                (self.on_change)(FileEvent::Reloaded {
                    before,
                    read: Box::new(r),
                });
                Look::Reloaded
            }
            Err(why) => {
                disk.broken = true;
                // (the state drops what it was told of a failed save: its banner gives way to
                // the broken file's, and a failure that goes on is told again once it reads)
                disk.told = None;
                drop(disk);
                let why = match why {
                    Unreadable::Newer { found } => {
                        format!("version {found} is a newer Hold's")
                    }
                    other => other.to_string(),
                };
                self.out.log(&format!(
                    "settings: settings.json unreadable, not written: {why}"
                ));
                (self.on_change)(FileEvent::Broken(why));
                Look::Unreadable
            }
        }
    }
}

impl SettingsDisk {
    /// Starts the `hold-settings` thread. `current` is the state's settings now: when the
    /// file held them already, nothing is written until they change.
    pub fn start(
        start: SettingsStart,
        current: Settings,
        out: Arc<dyn Outside>,
        on_change: Box<dyn Fn(FileEvent) + Send + Sync>,
    ) -> Self {
        let first = start.unwritten.then(|| current.clone());
        let (document, bytes, on_disk) = match start.read {
            Some((document, bytes)) => (document, Some(bytes), Some(current)),
            None => (Value::Null, None, None),
        };
        let shared = Arc::new(SettingsShared {
            path: start.path,
            out,
            on_change,
            pending: Mutex::new(None),
            due: Mutex::new(None),
            wake: Condvar::new(),
            offered: Mutex::new(on_disk.clone().or(first)),
            disk: Mutex::new(Disk {
                settings: on_disk,
                document,
                bytes,
                broken: false,
                said: None,
                unapplied: 0,
                failures: 0,
                told: None,
                said_failed: None,
            }),
            #[cfg(test)]
            reads: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            waits: Default::default(),
        });
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new()
            .name("hold-settings".into())
            .spawn(move || run(&weak));
        Self { shared }
    }

    /// Hands `settings` to the writer, unless they are the ones offered last. Only a
    /// navigation since then, it is written within [`NAVIGATION_EVERY`], not at once.
    pub fn offer(&self, settings: Settings) {
        let navigation = {
            let mut offered = lock(&self.shared.offered);
            if offered.as_ref() == Some(&settings) {
                return;
            }
            let navigation = offered
                .as_ref()
                .is_some_and(|before| only_navigation(before, &settings));
            *offered = Some(settings.clone());
            navigation
        };
        let mut pending = lock(&self.shared.pending);
        let mut due = lock(&self.shared.due);
        // (a change waiting to be written at once stays so; a navigation already waiting
        // keeps its moment, so that going on navigating does not put it off)
        *due = match (navigation, pending.is_some(), *due) {
            (true, false, _) => Some(Instant::now() + NAVIGATION_EVERY),
            (true, true, Some(at)) => Some(at),
            _ => None,
        };
        *pending = Some(settings);
        drop(due);
        drop(pending);
        self.shared.wake.notify_one();
    }

    /// The state has applied a reading of the file ([`FileEvent::Reloaded`]) and offered
    /// its settings since: they may be written again.
    pub fn reload_applied(&self) {
        {
            let mut disk = lock(&self.shared.disk);
            disk.unapplied = disk.unapplied.saturating_sub(1);
        }
        self.shared.wake.notify_one();
    }

    /// Writes what waits now, on this thread, and waits for a write in progress. A change
    /// that waits for an unreadable file, or whose save fails, is not written (Hold quitting:
    /// it is lost, and logged).
    pub fn flush(&self) {
        if self.shared.write_pending() {
            self.shared
                .out
                .log("settings: the last change not written (settings.json unreadable, read again just now, or the save failed)");
        }
    }

    /// Réessayer: writes what waits now, on this thread, without waiting for the thread's
    /// next round. `true` when nothing waits any more: saved, or nothing to save.
    pub fn save_now(&self) -> bool {
        !self.shared.write_pending()
    }

    /// The settings file.
    pub fn path(&self) -> &std::path::Path {
        &self.shared.path
    }

    /// How many saves failed running (the tests).
    #[cfg(test)]
    pub fn failures(&self) -> u32 {
        lock(&self.shared.disk).failures
    }

    /// How many times the file was read (the tests).
    #[cfg(test)]
    pub fn reads(&self) -> usize {
        self.shared.reads.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// How many times the thread waited, and how many of those waits ended early (the tests).
    #[cfg(test)]
    pub fn waits(&self) -> (usize, usize) {
        let [waits, early] = &self.shared.waits;
        let load =
            |n: &std::sync::atomic::AtomicUsize| n.load(std::sync::atomic::Ordering::Relaxed);
        (load(waits), load(early))
    }

    /// Looks at the file now, on this thread (the tests).
    #[cfg(test)]
    pub fn check_now(&self) -> bool {
        self.shared.check() == Look::Reloaded
    }
}

fn run(weak: &Weak<SettingsShared>) {
    // (a change waits for an unreadable file: looked at again a moment later, not at once)
    let mut waits = false;
    loop {
        let Some(shared) = weak.upgrade() else {
            return;
        };
        {
            let pending = lock(&shared.pending);
            // (read, and its lock let go at once: it is taken again below)
            let due = *lock(&shared.due);
            if pending.is_none() || waits {
                let (pending, waited) = shared
                    .wake
                    .wait_timeout(pending, CHECK_EVERY)
                    .unwrap_or_else(PoisonError::into_inner);
                drop(pending);
                #[cfg(test)]
                {
                    use std::sync::atomic::Ordering::Relaxed;
                    shared.waits[0].fetch_add(1, Relaxed);
                    if !waited.timed_out() {
                        shared.waits[1].fetch_add(1, Relaxed);
                    }
                }
                #[cfg(not(test))]
                let _ = waited;
            } else if let Some(at) = due {
                // (only a navigation waits: written at its moment, or at once when a change
                // comes meanwhile; the file is looked at each round still)
                let left = at.saturating_duration_since(Instant::now());
                if !left.is_zero() {
                    let _ = shared
                        .wake
                        .wait_timeout(pending, left.min(CHECK_EVERY))
                        .unwrap_or_else(PoisonError::into_inner);
                    if lock(&shared.due).is_some_and(|at| at > Instant::now()) {
                        shared.check();
                        continue;
                    }
                }
            }
        }
        // (woken by a navigation alone: it waits for its moment, above)
        if !waits && lock(&shared.due).is_some_and(|at| at > Instant::now()) {
            continue;
        }
        // (`write_pending` looks at the file first: an edit made by hand is never written
        // over with what Hold had before it)
        waits = shared.write_pending();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;

    use hold_core::messages::OpenFailure;
    use hold_core::settings::Letters;
    use hold_core::snapshot::Snapshot;
    use hold_core::state::{AccountJob, ConnectError};

    use super::*;

    struct Quiet;

    impl Outside for Quiet {
        fn publish(&self, _: &Snapshot) {}
        fn open(&self, _: &Path, _: bool) -> Result<(), OpenFailure> {
            Ok(())
        }
        fn quit(&self) {}
        fn is_dir(&self, _: &Path) -> bool {
            false
        }
        fn launch(&self, _: &str, _: &str, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn edit(&self, _: Option<&str>, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn connect(&self, _: &AccountJob) -> Result<bool, ConnectError> {
            Ok(false)
        }
        fn disconnect(&self) {}
        fn log(&self, _: &str) {}
    }

    /// What the thread logs (the tests).
    #[derive(Default)]
    struct Logged(Mutex<Vec<String>>);

    impl Outside for Logged {
        fn publish(&self, _: &Snapshot) {}
        fn open(&self, _: &Path, _: bool) -> Result<(), OpenFailure> {
            Ok(())
        }
        fn quit(&self) {}
        fn is_dir(&self, _: &Path) -> bool {
            false
        }
        fn launch(&self, _: &str, _: &str, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn edit(&self, _: Option<&str>, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn connect(&self, _: &AccountJob) -> Result<bool, ConnectError> {
            Ok(false)
        }
        fn disconnect(&self) {}
        fn log(&self, line: &str) {
            self.0.lock().unwrap().push(line.to_string());
        }
    }

    /// A save that fails (under Windows, another program holding the file a moment) loses
    /// nothing: the change still waits, the thread tries again a moment later and not at
    /// once, and the setting reaches the disk once the save works.
    #[test]
    fn a_save_that_fails_is_tried_again_and_loses_nothing() {
        let dir = std::env::temp_dir().join(format!("hold-settings-retry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let start = Settings::default();
        let (document, bytes) = settings::save_merged(&path, &Value::Null, &start).unwrap();
        let logged = Arc::new(Logged::default());
        let disk = SettingsDisk::start(
            SettingsStart {
                path: path.clone(),
                read: Some((document, bytes)),
                unwritten: false,
            },
            start.clone(),
            logged.clone(),
            Box::new(|_| {}),
        );
        // the save's temporary file cannot be made: a folder holds its name
        let tmp = dir.join("settings.json.tmp");
        fs::create_dir_all(&tmp).unwrap();
        let mut changed = start.clone();
        changed.letters = Letters::QuickJump;
        disk.offer(changed.clone());
        disk.flush();
        assert_eq!(letters_on_disk(&path), start.letters, "not saved yet");
        assert!(
            logged
                .0
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("save failed")),
            "said: {:?}",
            logged.0.lock().unwrap()
        );
        // still failing: tried again about once a second, not in a loop
        let reads = disk.reads();
        std::thread::sleep(CHECK_EVERY * 2 + CHECK_EVERY / 2);
        let more = disk.reads() - reads;
        assert!(
            more <= 6,
            "read the file {more} times in 2.5 s while the save failed"
        );
        assert_eq!(letters_on_disk(&path), start.letters, "still not saved");
        // the save works again: the change, kept, reaches the disk
        fs::remove_dir(&tmp).unwrap();
        disk.flush();
        assert_eq!(
            letters_on_disk(&path),
            Letters::QuickJump,
            "saved once it works"
        );
        drop(disk);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A settings file whose saves fail (a folder holds the temporary file's name), its
    /// thread, what it logs and what it tells the state.
    fn failing(
        tag: &str,
    ) -> (
        PathBuf,
        SettingsDisk,
        Arc<Logged>,
        mpsc::Receiver<FileEvent>,
    ) {
        let dir = std::env::temp_dir().join(format!("hold-settings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("settings.json.tmp")).unwrap();
        let path = dir.join("settings.json");
        let start = Settings::default();
        let (document, bytes) = {
            // (written once without the temporary file: straight)
            let bytes = serde_json::to_vec_pretty(&settings::merged(&Value::Null, &start)).unwrap();
            fs::write(&path, &bytes).unwrap();
            (settings::read(&bytes).unwrap().document, bytes)
        };
        let logged = Arc::new(Logged::default());
        let (told, heard) = mpsc::channel();
        let told = Mutex::new(told);
        let disk = SettingsDisk::start(
            SettingsStart {
                path: path.clone(),
                read: Some((document, bytes)),
                unwritten: false,
            },
            start,
            logged.clone(),
            Box::new(move |event| {
                let _ = told.lock().unwrap().send(event);
            }),
        );
        (path, disk, logged, heard)
    }

    /// A Hold that nobody sees, on a first run: the settings it starts with make no file, a setting
    /// that changes does.
    #[test]
    fn a_first_run_unwritten_makes_a_file_only_for_a_change() {
        let name = format!("hold-settings-unwritten-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let disk = SettingsDisk::start(
            SettingsStart {
                path: path.clone(),
                read: None,
                unwritten: true,
            },
            Settings::default(),
            Arc::new(Quiet),
            Box::new(|_| {}),
        );
        disk.offer(Settings::default());
        disk.flush();
        assert!(!path.exists(), "nothing changed");
        disk.offer(quick_jump());
        disk.flush();
        assert_eq!(letters_on_disk(&path), Letters::QuickJump);
        let _ = fs::remove_dir_all(&dir);
    }

    fn quick_jump() -> Settings {
        Settings {
            letters: Letters::QuickJump,
            ..Settings::default()
        }
    }

    fn said(logged: &Logged, what: &str) -> usize {
        logged
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.contains(what))
            .count()
    }

    /// Five failed saves running (about 5 s) tell the state that the settings are not saved,
    /// with why; not before. The log says the failure once, not every second. The first save
    /// that works (Réessayer, `save_now`) tells the state they are saved, and the log says it.
    #[test]
    fn five_failed_saves_are_told_once_and_a_save_that_works_ends_them() {
        let (path, disk, logged, heard) = failing("not-saved");
        disk.offer(quick_jump());
        assert!(!disk.save_now(), "the save fails");
        assert!(disk.failures() < FAILS_TOLD);
        assert!(
            !matches!(heard.try_recv(), Ok(FileEvent::NotSaved(_))),
            "not told after one failure"
        );
        while disk.failures() < FAILS_TOLD {
            assert!(!disk.save_now());
        }
        let told = heard
            .recv_timeout(Duration::from_secs(5))
            .expect("told after five");
        let FileEvent::NotSaved(reason) = told else {
            panic!("{told:?}");
        };
        assert_eq!(reason.path, path.display().to_string());
        assert!(!reason.message.is_empty());
        // failing on, the same way: told no more, logged no more
        for _ in 0..3 {
            assert!(!disk.save_now());
        }
        assert!(heard.try_recv().is_err(), "told once");
        assert_eq!(
            said(&logged, "save failed"),
            1,
            "{:?}",
            logged.0.lock().unwrap()
        );
        // the save works again
        fs::remove_dir(path.with_file_name("settings.json.tmp")).unwrap();
        assert!(disk.save_now(), "saved");
        assert_eq!(letters_on_disk(&path), Letters::QuickJump);
        assert!(matches!(
            heard.recv_timeout(Duration::from_secs(5)),
            Ok(FileEvent::Saved)
        ));
        assert_eq!(disk.failures(), 0);
        assert_eq!(
            said(&logged, "saved again"),
            1,
            "{:?}",
            logged.0.lock().unwrap()
        );
        drop(disk);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    /// A change put back to what the file holds, while the saves fail, leaves nothing to
    /// save: the settings are on disk, and the state is told so.
    #[test]
    fn nothing_left_to_save_ends_a_failed_save() {
        let (path, disk, _logged, heard) = failing("put-back");
        disk.offer(quick_jump());
        while disk.failures() < FAILS_TOLD {
            assert!(!disk.save_now());
        }
        assert!(matches!(
            heard.recv_timeout(Duration::from_secs(5)),
            Ok(FileEvent::NotSaved(_))
        ));
        disk.offer(Settings::default());
        assert!(disk.save_now(), "nothing waits");
        assert!(matches!(
            heard.recv_timeout(Duration::from_secs(5)),
            Ok(FileEvent::Saved)
        ));
        drop(disk);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    fn letters_on_disk(path: &Path) -> Letters {
        settings::read(&fs::read(path).unwrap())
            .unwrap()
            .settings
            .letters
    }

    /// The review's interleaving, forced: the file is read again; before the state applies
    /// it, settings made without it are offered and Hold flushes (it quits). The hand edit
    /// is never written over; the change made meanwhile is written once the state has
    /// applied the reading and offered its settings with it.
    #[test]
    fn nothing_offered_before_a_reading_is_applied_is_written_over_it() {
        let dir = std::env::temp_dir().join(format!("hold-settings-race-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let start = Settings::default();
        let (document, bytes) = settings::save_merged(&path, &Value::Null, &start).unwrap();
        let (told, heard) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let told = Mutex::new(told);
        let disk = SettingsDisk::start(
            SettingsStart {
                path: path.clone(),
                read: Some((document, bytes)),
                unwritten: false,
            },
            start.clone(),
            Arc::new(Quiet),
            Box::new(move |event| {
                if let FileEvent::Reloaded { read, .. } = event {
                    let _ = told.lock().unwrap().send(read.settings);
                    // (the state has not applied it yet)
                    let _ = wait.lock().unwrap().recv();
                }
            }),
        );
        // by hand: a letter alone jumps to the name
        let mut by_hand = start.clone();
        by_hand.letters = Letters::QuickJump;
        settings::save_merged(&path, &Value::Null, &by_hand).unwrap();
        // a change in the window, made without it: the thread looks, and reads the file
        let mut stale = start.clone();
        stale.function_bar = false;
        disk.offer(stale.clone());
        let read = heard
            .recv_timeout(Duration::from_secs(10))
            .expect("read again");
        assert_eq!(read.letters, Letters::QuickJump);
        // meanwhile another change made without it, and Hold quits
        stale.show_hidden = true;
        disk.offer(stale.clone());
        disk.flush();
        assert_eq!(
            letters_on_disk(&path),
            Letters::QuickJump,
            "not written over"
        );
        // the state applies the reading and offers its settings with it
        go.send(()).unwrap();
        let mut merged = stale.clone();
        merged.letters = Letters::QuickJump;
        disk.offer(merged.clone());
        disk.reload_applied();
        disk.flush();
        let now = settings::read(&fs::read(&path).unwrap()).unwrap().settings;
        assert_eq!(
            (now.letters, now.function_bar, now.show_hidden),
            (Letters::QuickJump, false, true)
        );
        drop(disk);
        let _ = fs::remove_dir_all(&dir);
    }
}
