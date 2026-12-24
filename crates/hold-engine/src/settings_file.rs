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
    /// Changed outside Hold and read: apply it.
    Reloaded(Box<Read>),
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
}

impl SettingsShared {
    /// Writes what waits, if it differs from what is on disk and the file is not broken.
    /// The file is looked at first: changed by hand, it is read and nothing is written over
    /// it, the settings read going to the state, which offers them again with its own.
    fn write_pending(&self) {
        if self.check() {
            lock(&self.pending).take();
            lock(&self.offered).take();
            return;
        }
        let mut disk = lock(&self.disk);
        if disk.broken {
            return;
        }
        let Some(settings) = lock(&self.pending).take() else {
            return;
        };
        if disk.settings.as_ref() == Some(&settings) {
            return;
        }
        match settings::save_merged(&self.path, &disk.document, &settings) {
            Ok((document, bytes)) => {
                disk.document = document;
                disk.bytes = Some(bytes);
                disk.settings = Some(settings);
            }
            Err(e) => self.out.log(&format!("settings: save failed: {e}")),
        }
    }

    /// Reads the file if it changed outside Hold, and says so; `true` when it was read
    /// again.
    fn check(&self) -> bool {
        let mut disk = lock(&self.disk);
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
                return false;
            }
            Err(e) => {
                self.out.log(&format!("settings: not read again: {e}"));
                return false;
            }
        };
        if disk.bytes.as_deref() == Some(&bytes[..]) {
            return false;
        }
        disk.bytes = Some(bytes);
        let read = settings::read(disk.bytes.as_deref().unwrap_or_default());
        match read {
            Ok(r) => {
                disk.broken = false;
                disk.document = r.document.clone();
                disk.settings = Some(r.settings.clone());
                drop(disk);
                self.out
                    .log("settings: settings.json changed outside Hold, read again");
                (self.on_change)(FileEvent::Reloaded(Box::new(r)));
                true
            }
            Err(why) => {
                disk.broken = true;
                drop(disk);
                let why = match why {
                    Unreadable::Newer { found } => {
                        format!("version {found} est celle d'un Hold plus récent")
                    }
                    other => other.to_string(),
                };
                self.out.log(&format!(
                    "settings: settings.json unreadable, not written: {why}"
                ));
                (self.on_change)(FileEvent::Broken(why));
                false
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
            }),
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

    /// Writes what waits now, on this thread, and waits for a write in progress.
    pub fn flush(&self) {
        self.shared.write_pending();
    }

    /// Looks at the file now, on this thread (the tests).
    #[cfg(test)]
    pub fn check_now(&self) -> bool {
        self.shared.check()
    }
}

fn run(weak: &Weak<SettingsShared>) {
    loop {
        let Some(shared) = weak.upgrade() else {
            return;
        };
        {
            let pending = lock(&shared.pending);
            if pending.is_none() {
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
        shared.write_pending();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
