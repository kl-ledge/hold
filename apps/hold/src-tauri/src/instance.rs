//! One Hold at a time: a second launch hands what it asks to the Hold that is open, and ends.
//!
//! The lock and the handing over are `tauri-plugin-single-instance`'s; a Hold that is closing
//! announces it ([`hold_win::instance`]), and one that starts waits for its end first.

use std::path::PathBuf;
use std::time::Duration;

use hold_core::open_request::{self, OpenRequest};
use hold_engine::hub::Hub;
use hold_win::instance::{PreviousExit, announce_exit, wait_for_exit};
use tauri::{AppHandle, Manager};

use crate::update::log;
use crate::window::MAIN;

/// How long a Hold that starts waits for one that is closing: more than the closing one gives
/// its operations to stop (`app::OPS_STOP` and `app::OPS_STOP_MORE`).
pub const LONGEST_EXIT: Duration = Duration::from_secs(75);

/// What this launch asks.
pub fn asked() -> OpenRequest {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::new());
    let args = std::env::args_os().skip(1);
    let args = args.map(|a| a.to_string_lossy().into_owned());
    open_request::parse(args, &cwd.to_string_lossy())
}

/// At start, before the single-instance lock: waits for a Hold under `identifier` that
/// announced its exit to end. One still there after [`LONGEST_EXIT`] is taken as hung, and the
/// lock decides.
pub fn wait_for_previous_exit(identifier: &str) {
    if wait_for_exit(identifier, LONGEST_EXIT) == PreviousExit::StillRunning {
        eprintln!("start: the previous Hold is still closing");
    }
}

/// Tells a Hold that starts from now on that this one is closing. First thing of the exit: it
/// is only undone by the end of the process.
pub fn announce(app: &AppHandle) {
    if let Err(e) = announce_exit(&app.config().identifier) {
        log(app, &format!("close: exit not announced: {e}"));
    }
}

/// Another launch, with its command line (`args`, the program's name first) and the folder it
/// was run in: Hold comes to the front and does what it asks.
///
/// It runs inside a message of the window's thread: the work is queued, and the window touched
/// from another thread.
pub fn on_second_launch(app: &AppHandle, args: Vec<String>, cwd: &str) {
    let request = open_request::parse(args.into_iter().skip(1), cwd);
    match app.try_state::<Hub>() {
        Some(hub) => hub.intent(move |core| core.open_request(request)),
        None => eprintln!("second launch: Hold is not ready, nothing opened"),
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(main) = app.get_webview_window(MAIN) {
            if main.is_minimized().unwrap_or(false) {
                let _ = main.unminimize();
            }
            let _ = main.set_focus();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::LONGEST_EXIT;
    use crate::app::{OPS_STOP, OPS_STOP_MORE};

    #[test]
    fn a_start_outlasts_the_longest_close() {
        assert!(LONGEST_EXIT > OPS_STOP + OPS_STOP_MORE);
    }
}
