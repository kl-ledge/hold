//! What the hub needs from the app: snapshots sent to the window, files opened by the
//! shell or in the editor, the command line's folders and programs, quitting, and the log.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use hold_core::messages::OpenFailure;
use hold_core::snapshot::Snapshot;
use hold_core::state::{AccountJob, ConnectError};
use hold_engine::hub::Outside;
use hold_win::open::{OpenError, open_document, open_with_default};
use tauri::{AppHandle, Emitter, Manager};

use crate::window::MAIN;

/// Event carrying a [`Snapshot`], sent to the window after each change.
pub const SNAPSHOT_EVENT: &str = "hold://snapshot";

/// The app, as the hub sees it.
pub struct TauriOut {
    app: AppHandle,
    /// `HOLD_TRACE=1`: the log also goes to this file (a release build has no console).
    log_file: Option<Mutex<File>>,
}

impl TauriOut {
    /// The app's side of the hub; with `trace_file`, the log is also appended there.
    pub fn new(app: AppHandle, trace_file: Option<PathBuf>) -> Self {
        let log_file = trace_file.and_then(|path| {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok()
                .map(Mutex::new)
        });
        Self { app, log_file }
    }
}

impl Outside for TauriOut {
    fn publish(&self, snapshot: &Snapshot) {
        if let Err(e) = self.app.emit(SNAPSHOT_EVENT, snapshot) {
            self.log(&format!("publish: {e}"));
        }
    }

    fn open(&self, path: &Path, from_archive: bool) -> Result<(), OpenFailure> {
        let open = match from_archive {
            true => open_document,
            false => open_with_default,
        };
        open(path).map_err(|e| match e {
            OpenError::Program => OpenFailure::Program,
            OpenError::NoAssociation => OpenFailure::NoAssociation,
            OpenError::Os { code, message } if message.is_empty() => {
                OpenFailure::Os(format!("erreur {code}"))
            }
            OpenError::Os { message, .. } => OpenFailure::Os(message),
        })
    }

    fn is_dir(&self, path: &Path) -> bool {
        hold_win::launch::is_folder(path)
    }

    fn launch(&self, program: &str, args: &str, dir: &Path) -> Result<(), String> {
        let program = hold_win::launch::program_in(program, dir);
        hold_win::launch::launch(&program, args, dir).map_err(|e| e.message)
    }

    fn edit(&self, editor: Option<&str>, file: &Path) -> Result<(), String> {
        hold_win::launch::edit(editor, file).map_err(|e| e.message)
    }

    fn connect(&self, job: &AccountJob) -> Result<bool, ConnectError> {
        hold_win::accounts::connect(
            &job.address,
            &job.server,
            &job.user,
            job.password.expose(),
            job.remember,
        )
    }

    fn disconnect(&self) {
        hold_win::accounts::close_all();
    }

    fn quit(&self) {
        // Closing the window saves its place and ends the app, as its close button does.
        match self.app.get_webview_window(MAIN) {
            Some(window) => {
                if let Err(e) = window.close() {
                    self.log(&format!("quit: {e}"));
                    self.app.exit(0);
                }
            }
            None => self.app.exit(0),
        }
    }

    fn log(&self, line: &str) {
        eprintln!("{line}");
        if let Some(file) = &self.log_file {
            let mut file = file
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _ = writeln!(file, "{line}");
        }
    }
}
