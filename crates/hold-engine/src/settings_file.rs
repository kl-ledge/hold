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
use std::time::Duration;

use hold_core::settings::{self, Read, Settings, Unreadable};
use serde_json::Value;

use crate::hub::Outside;

/// How often the file is looked at, and the writer wakes to notice the hub has gone.
pub const CHECK_EVERY: Duration = Duration::from_secs(1);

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
}

/// The settings file at launch.
#[derive(Debug, Clone)]
pub struct SettingsStart {
    /// Where it is.
    pub path: PathBuf,
    /// The document as read, and its bytes; `None` when there was no file to keep (a first
    /// run, a file moved aside): the first settings offered are then written.
    pub read: Option<(Value, Vec<u8>)>,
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
    wake: Condvar,
    /// The settings last offered: equal ones are not offered again.
    offered: Mutex<Option<Settings>>,
    /// What is on disk, as far as Hold knows; held while writing or reading.
    disk: Mutex<Disk>,
    /// How many times the file was read (the tests).
    #[cfg(test)]
    reads: std::sync::atomic::AtomicUsize,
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
}

impl SettingsShared {
    /// Writes what waits, if it differs from what is on disk. The file is looked at first:
    /// changed by hand, it is read and nothing is written over it, the settings read going
    /// to the state, which offers its own again with them; unreadable (broken, or held by
    /// another program), nothing is written and the change waits. `true` when a change
    /// waits for the file: the thread then looks at it again a moment later, not at once.
    fn write_pending(&self) -> bool {
        match self.check() {
            Look::Reloaded => {
                lock(&self.pending).take();
                lock(&self.offered).take();
                return false;
            }
            Look::Unreadable => return lock(&self.pending).is_some(),
            Look::Same => {}
        }
        let mut disk = lock(&self.disk);
        if disk.broken {
            return lock(&self.pending).is_some();
        }
        let Some(settings) = lock(&self.pending).take() else {
            return false;
        };
        if disk.settings.as_ref() == Some(&settings) {
            return false;
        }
        match settings::save_merged(&self.path, &disk.document, &settings) {
            Ok((document, bytes)) => {
                disk.document = document;
                disk.bytes = Some(bytes);
                disk.settings = Some(settings);
            }
            Err(e) => self.out.log(&format!("settings: save failed: {e}")),
        }
        false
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
        let (document, bytes, on_disk) = match start.read {
            Some((document, bytes)) => (document, Some(bytes), Some(current)),
            None => (Value::Null, None, None),
        };
        let shared = Arc::new(SettingsShared {
            path: start.path,
            out,
            on_change,
            pending: Mutex::new(None),
            wake: Condvar::new(),
            offered: Mutex::new(on_disk.clone()),
            disk: Mutex::new(Disk {
                settings: on_disk,
                document,
                bytes,
                broken: false,
                said: None,
            }),
            #[cfg(test)]
            reads: std::sync::atomic::AtomicUsize::new(0),
        });
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new()
            .name("hold-settings".into())
            .spawn(move || run(&weak));
        Self { shared }
    }

    /// Hands `settings` to the writer, unless they are the ones offered last.
    pub fn offer(&self, settings: Settings) {
        {
            let mut offered = lock(&self.shared.offered);
            if offered.as_ref() == Some(&settings) {
                return;
            }
            *offered = Some(settings.clone());
        }
        *lock(&self.shared.pending) = Some(settings);
        self.shared.wake.notify_one();
    }

    /// Writes what waits now, on this thread, and waits for a write in progress. A change
    /// that waits for an unreadable file is not written (Hold quitting: it is lost, and
    /// logged).
    pub fn flush(&self) {
        if self.shared.write_pending() {
            self.shared
                .out
                .log("settings: settings.json unreadable, the last change not written");
        }
    }

    /// How many times the file was read (the tests).
    #[cfg(test)]
    pub fn reads(&self) -> usize {
        self.shared.reads.load(std::sync::atomic::Ordering::Relaxed)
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
            if pending.is_none() || waits {
                drop(
                    shared
                        .wake
                        .wait_timeout(pending, CHECK_EVERY)
                        .unwrap_or_else(PoisonError::into_inner),
                );
            }
        }
        // (`write_pending` looks at the file first: an edit made by hand is never written
        // over with what Hold had before it)
        waits = shared.write_pending();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
