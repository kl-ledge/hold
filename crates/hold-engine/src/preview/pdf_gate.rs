//! Which PDFs may be opened, and when. Windows cannot be made to stop opening a PDF: one
//! made to last goes on taking memory after Hold gave up on it. So PDFs open one at a time,
//! none while a given-up one is still being opened, and a file given up is never tried again.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use hold_core::messages;

/// A file as it was when it was opened: changed since, it is another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileId {
    /// Its full path.
    pub path: PathBuf,
    /// Its size in bytes.
    pub size: u64,
    /// Its last write, in milliseconds since 1970.
    pub modified_ms: i64,
}

/// Why a PDF is not opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The preview went elsewhere while the PDF waited for its turn.
    Cancelled,
    /// The whole sentence to show.
    Because(String),
}

/// How often a PDF waiting for its turn asks whether it is still wanted.
const ASK_EVERY: Duration = Duration::from_millis(20);

/// How many files given up are remembered; the oldest is forgotten first.
const REMEMBERED: usize = 256;

#[derive(Default)]
struct State {
    opening: bool,
    /// The files given up, each with what was said of it.
    given_up: Vec<(FileId, String)>,
}

/// The way in to Windows' PDF reader.
#[derive(Default)]
pub struct PdfGate {
    state: Mutex<State>,
    freed: Condvar,
}

/// The right to open one PDF, until it is dropped.
pub struct Turn<'a> {
    gate: &'a PdfGate,
    file: FileId,
}

impl PdfGate {
    /// Waits for the turn of `file`, as long as `cancelled` says no. `given_up_alive` tells
    /// whether Windows is still opening a PDF Hold gave up on.
    ///
    /// # Errors
    ///
    /// When the file was given up before, when another one given up is still being opened, or
    /// when the wait was cancelled.
    pub fn enter(
        &self,
        file: FileId,
        cancelled: &dyn Fn() -> bool,
        given_up_alive: &dyn Fn() -> bool,
    ) -> Result<Turn<'_>, Refused> {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some((_, why)) = s.given_up.iter().find(|(f, _)| *f == file) {
                return Err(Refused::Because(why.clone()));
            }
            if given_up_alive() {
                return Err(Refused::Because(messages::PDF_TOO_SLOW.into()));
            }
            if !s.opening {
                s.opening = true;
                return Ok(Turn { gate: self, file });
            }
            if cancelled() {
                return Err(Refused::Cancelled);
            }
            s = self
                .freed
                .wait_timeout(s, ASK_EVERY)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Turn<'_> {
    /// The file was given up, for the reason `why` (a whole sentence): it is never opened
    /// again.
    pub fn give_up(self, why: &str) {
        let mut s = self
            .gate
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if s.given_up.len() >= REMEMBERED {
            s.given_up.remove(0);
        }
        s.given_up.push((self.file.clone(), why.into()));
        // (the lock goes before `self`, whose drop takes it)
        drop(s);
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.gate
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .opening = false;
        self.gate.freed.notify_all();
    }
}
