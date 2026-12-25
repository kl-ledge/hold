//! The clipboard service (lot 3, task 8): Ctrl C, Ctrl X, Ctrl V, Ctrl Shift C and Ctrl Alt C
//! reach Windows' clipboard on a `hold-clip` thread of their own, in the order they were
//! asked, never on the window's thread nor under the state's lock (a program that holds the
//! clipboard must not freeze Hold). What a paste reads goes back to the state as an intent.

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};

use hold_core::listing::TabId;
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
    /// Whether the clipboard holds files (« Coller » is greyed otherwise). Cheap: nothing
    /// is opened.
    fn can_paste(&self) -> bool;
}

/// Where a paste's files go: the state, in the app. Called on the service's thread; it must
/// not call the service back (the hub queues an intent).
pub trait ClipSink: Send + Sync {
    /// The files read for Ctrl V in tab `tab`.
    fn pasted(&self, tab: TabId, items: Vec<(PathBuf, bool)>, cut: bool);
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

    /// Whether the clipboard holds files. Cheap.
    pub fn can_paste(&self) -> bool {
        self.source.can_paste()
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
        ClipJob::Paste { tab } => {
            if let Some((items, cut)) = source.files() {
                sink.pasted(tab, items, cut);
            }
            None
        }
    };
    if let Some(e) = failed {
        sink.log(&format!("clipboard: {e}"));
    }
}
