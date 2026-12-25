//! One Hold at a time: a second launch hands what it asks to the Hold that is open, and ends.
//!
//! The lock and the handing over are `tauri-plugin-single-instance`'s; a Hold that is closing
//! announces it ([`hold_win::instance`]), and one that starts waits for its end first.
//!
//! One started for an agent (`--background`) runs without its window; when nobody needs it any more
//! it closes by itself ([`close_at_rest`]).

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use hold_core::keymap::Action;
use hold_core::open_request::{self, OpenRequest};
use hold_core::state::Effects;
use hold_engine::agents::idle::{IDLE_EXIT, IdleExit};
use hold_engine::hub::Hub;
use hold_win::instance::{PreviousExit, announce_exit, wait_for_exit};
use tauri::{AppHandle, Manager};

use crate::update::log;
use crate::window::{self, to_front_or};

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
/// was run in: Hold comes to the front and does what it asks. One for an agent does nothing here.
///
/// A Hold that is quitting cannot do it: the launch came just before the exit was announced. It is
/// made again, and waits for this Hold to end.
///
/// It runs inside a message of the window's thread: the work is queued, and the window touched
/// from another thread.
pub fn on_second_launch(app: &AppHandle, args: Vec<String>, cwd: &str) {
    let request = open_request::parse(args.iter().skip(1).cloned(), cwd);
    if request == OpenRequest::Background {
        return;
    }
    match app.try_state::<Hub>() {
        Some(hub) => hub.intent(move |core| core.open_request(request)),
        None => eprintln!("second launch: Hold is not ready, nothing opened"),
    }
    let (app, cwd) = (app.clone(), PathBuf::from(cwd));
    tauri::async_runtime::spawn(async move {
        to_front_or(&app, move |app| again(app, args, cwd));
    });
}

/// Launches Hold again with `args` in `cwd`, on a thread of its own: this one is quitting.
fn again(app: &AppHandle, args: Vec<String>, cwd: PathBuf) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("hold-again".into())
        .spawn(move || {
            // (or the new one could hand over to this one again)
            if app.state::<Hub>().quitting() {
                announce(&app);
            }
            let started = std::env::current_exe().and_then(|me| {
                Command::new(me)
                    .args(args.iter().skip(1))
                    .current_dir(cwd)
                    .spawn()
            });
            match started {
                Ok(started) => hold_win::window::let_to_the_front(started.id()),
                Err(e) => log(&app, &format!("second launch: Hold not started again: {e}")),
            }
        });
}

/// Starts Hold again, with nothing asked, and ends this one: it is of no use any more, though its
/// operations, its settings and its agents are over with properly.
pub fn start_again(app: &AppHandle) {
    let started = std::env::current_exe().and_then(|me| Command::new(me).spawn());
    match started {
        Ok(started) => hold_win::window::let_to_the_front(started.id()),
        Err(e) => log(app, &format!("not started again: {e}")),
    }
    app.exit(0);
}

/// How often a Hold without its window looks whether it is still needed.
const LOOK: Duration = Duration::from_secs(1);

/// How long it stays when nobody needs it: [`IDLE_EXIT`]; with `HOLD_TRACE=1`, the seconds
/// `HOLD_IDLE_EXIT` says, for the tests.
fn idle_limit() -> Duration {
    let var = |name: &str| std::env::var(name).ok();
    let given = var("HOLD_TRACE")
        .filter(|v| v == "1")
        .and_then(|_| var("HOLD_IDLE_EXIT")?.parse().ok());
    given.map_or(IDLE_EXIT, Duration::from_secs)
}

/// Follows a Hold started without its window: it closes by itself [`IDLE_EXIT`] after the last agent
/// left, or at once when agents may not connect any more; never with an operation, a question or an
/// agent, nor once the person opened its window. A window that a question put in the taskbar, and
/// that nobody opened, does not keep it.
pub fn close_at_rest(app: &AppHandle) {
    let handle = app.clone();
    let followed = thread::Builder::new()
        .name("hold-idle".into())
        .spawn(move || {
            let mut idle = IdleExit::new(idle_limit());
            while window::never_opened() {
                let hub = handle.state::<Hub>();
                let agents = crate::agents::service(&handle).map_or(0, |a| a.count());
                let busy = agents > 0 || !hub.at_rest();
                let due = idle.check(Instant::now(), busy);
                if (due || !busy && !hub.agents_may_connect()) && leave(&handle) {
                    return;
                }
                thread::sleep(LOOK);
            }
        });
    if let Err(e) = followed {
        log(app, &format!("idle: no thread, Hold stays: {e}"));
    }
}

/// Quits as Alt F4 does, if nobody needs this Hold. Each of those who could is shut out before the
/// last look: an agent that comes is turned away without a word, and `hold-mcp` calls the next
/// Hold; a person's launch is made again ([`again`]).
fn leave(app: &AppHandle) -> bool {
    let Some(agents) = crate::agents::service(app) else {
        return false;
    };
    if !agents.shut_if_none() {
        return false;
    }
    let Some(stage) = window::leaves() else {
        agents.open_again();
        return false;
    };
    let (tell, told) = mpsc::channel();
    app.state::<Hub>().intent_wait(move |core| {
        let rest = core.at_rest();
        let _ = tell.send(rest);
        match rest {
            true => core.act(Action::Quit, 0, 1),
            false => Effects::default(),
        }
    });
    if told.recv() == Ok(true) {
        log(app, "idle: nobody needs this Hold any more, it closes");
        return true;
    }
    window::stays(app, stage);
    agents.open_again();
    false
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
