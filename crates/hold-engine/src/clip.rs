//! The clipboard service (lot 3, task 8): Ctrl C, Ctrl X, Ctrl V, Ctrl Shift C and Ctrl Alt C
//! reach Windows' clipboard on a `hold-clip` thread of their own, in the order they were
//! asked, never on the window's thread nor under the state's lock (a program that holds the
//! clipboard must not freeze Hold). What a paste reads goes back to the state as an intent: its
//! files, or without files its text or its picture (lot 8), which the state writes as a new file
//! through an operation. Nothing a paste reads is ever put on the clipboard again.

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use hold_core::listing::TabId;
use hold_core::paste::{Clipped, PasteKind};
use hold_core::state::{ClipJob, CopiedFrom};

/// Where the clipboard is: Windows' on Windows (`hold-win`), a fake in tests. Each call may
/// block a while: it is made on the service's thread.
pub trait ClipSource: Send + Sync + 'static {
    /// Puts `paths` on the clipboard as Explorer does, for a copy or (`cut`) a move.
    ///
    /// # Errors
    ///
    /// Windows' message, for the log.
    fn set_files(&self, paths: &[PathBuf], cut: bool) -> Result<(), String>;
    /// Puts `text` on the clipboard.
    ///
    /// # Errors
    ///
    /// Windows' message, for the log.
    fn set_text(&self, text: &str) -> Result<(), String>;
    /// The files on the clipboard, each with whether it is a folder, and whether they were
    /// cut; `None` without files.
    fn files(&self) -> Option<(Vec<(PathBuf, bool)>, bool)>;
    /// Empties the clipboard.
    ///
    /// # Errors
    ///
    /// Windows' message, for the log.
    fn clear(&self) -> Result<(), String>;
    /// Without files, the clipboard's text or picture, as [`hold_core::paste::pick`] chooses
    /// it; or that it is empty, or holds nothing Hold writes. Read only, never written.
    ///
    /// # Errors
    ///
    /// Windows' message, for the log (another program holds the clipboard): nothing is said
    /// nor written then, as for files that could not be read.
    fn content(&self) -> Result<Clipped, String>;
    /// What « Coller » would paste: files, a text, a picture, or nothing (greyed). Cheap:
    /// nothing is opened, only the formats there are looked at.
    fn paste_kind(&self) -> PasteKind;
}

/// Where a paste's files go: the state, in the app. Called on the service's thread; it must
/// not call the service back (the hub queues an intent).
pub trait ClipSink: Send + Sync {
    /// The files read for Ctrl V in tab `tab`.
    fn pasted(&self, tab: TabId, items: Vec<(PathBuf, bool)>, cut: bool);
    /// What the clipboard held without files, read for Ctrl V in tab `tab` at `at_ms` (Unix
    /// milliseconds).
    fn clipped(&self, tab: TabId, clipped: Clipped, at_ms: i64);
    /// The clipboard took the text taken `from` a tab, or (`ok` false) refused it.
    fn copied(&self, from: CopiedFrom, ok: bool);
    /// A line for the log: what the clipboard refused.
    fn log(&self, line: &str);
}

/// The clipboard service: one thread, the jobs in order.
pub struct Clipboard {
    source: Arc<dyn ClipSource>,
    queue: Mutex<Option<Sender<ClipJob>>>,
}

impl Clipboard {
    /// The service over `source`, its results to `sink`; starts its thread.
    pub fn new(source: Arc<dyn ClipSource>, sink: Arc<dyn ClipSink>) -> Self {
        let (send, jobs) = mpsc::channel::<ClipJob>();
        let worker = source.clone();
        let _ = std::thread::Builder::new()
            .name("hold-clip".into())
            .spawn(move || {
                for job in jobs {
                    run(&*worker, &*sink, job);
                }
            });
        Self {
            source,
            queue: Mutex::new(Some(send)),
        }
    }

    /// Queues `job`; returns at once.
    pub fn run(&self, job: ClipJob) {
        if let Some(queue) = self
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            let _ = queue.send(job);
        }
    }

    /// What « Coller » would paste. Cheap.
    pub fn paste_kind(&self) -> PasteKind {
        self.source.paste_kind()
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // (the thread ends once its queue is gone)
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

fn run(source: &dyn ClipSource, sink: &dyn ClipSink, job: ClipJob) {
    let failed = match job {
        ClipJob::Files { paths, cut } => source.set_files(&paths, cut).err(),
        ClipJob::Text { text, from } => {
            let failed = source.set_text(&text).err();
            sink.copied(from, failed.is_none());
            failed
        }
        ClipJob::Clear => source.clear().err(),
        ClipJob::Paste { tab } => match source.files() {
            Some((items, cut)) => {
                sink.pasted(tab, items, cut);
                None
            }
            // (with the time it was read: the file's name says it)
            None => match source.content() {
                Ok(clipped) => {
                    sink.clipped(tab, clipped, now_ms());
                    None
                }
                Err(e) => Some(e),
            },
        },
    };
    if let Some(e) = failed {
        sink.log(&format!("clipboard: {e}"));
    }
}

/// Now, in Unix milliseconds.
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
