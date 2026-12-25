// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src-tauri/src/update.rs at 34129a2, adapted for Hold.

//! Hold's own updates, through `tauri-plugin-updater` (ADR 0006).
//!
//! A release build asks the release feed two minutes after its window shows, then every six hours
//! ([`next_check_delay`]); `check_for_update` asks at once ([`check_now`]). A newer version
//! is downloaded and verified in the background and kept in memory; the state then shows it
//! as ready, and the title bar offers « Mise à jour prête ». A click asks the state
//! ([`Core::install_update`](hold_core::state::Core::install_update)): with operations under way, the
//! agents' too, the window « Des copies sont en cours » asks first, as when quitting. Then the state
//! shows « Installation de … », and [`install_later`] goes on, on a `hold-update` thread: the operations
//! are stopped and their threads waited for, since the end of the process would leave a part-written
//! file under its final name; if one does not stop, nothing is installed and the update is offered
//! again. The plugin then writes the installer, runs [`stop_hook`] (what the close button does), starts
//! the NSIS installer in passive mode and exits; the installer starts the new version.
//!
//! The plugin exits with `std::process::exit`, so the window's close handler never runs:
//! the hook does its work, for good: when the installer then does not start, Hold is started again.
//! Everything here runs on `hold-update` threads, never on the
//! window's: the feed, the download and the installer's file are network and disk.
//!
//! A debug build never checks: it would replace itself with the release.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};

use hold_core::open_request::OpenRequest;
use hold_core::state::Effects;
use hold_core::update::{FIRST_CHECK_DELAY, REQUEST_TIMEOUT, UpdateView, next_check_delay};
use hold_engine::hub::{Hub, Outside};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::agents;
use crate::app::stop_ops;
use crate::instance;
use crate::publish::TauriOut;
use crate::settings_window::{self, SETTINGS};
use crate::window::{self, MAIN};

/// The downloaded update waiting for the user, if any.
#[derive(Default)]
pub struct Pending {
    ready: Mutex<Option<Ready>>,
    /// [`stop_hook`] ran: this Hold only has to end.
    hooked: AtomicBool,
}

impl Pending {
    fn ready(&self) -> MutexGuard<'_, Option<Ready>> {
        self.ready.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An update and its verified installer.
struct Ready {
    update: Update,
    bytes: Vec<u8>,
}

pub(crate) fn log(app: &AppHandle, line: &str) {
    app.state::<std::sync::Arc<TauriOut>>().log(line);
}

/// Runs `f` on a new `hold-update` thread; a failure to start it is logged, and gives `false`.
fn spawn(app: &AppHandle, f: impl FnOnce() + Send + 'static) -> bool {
    let spawned = std::thread::Builder::new()
        .name("hold-update".into())
        .spawn(f);
    if let Err(e) = &spawned {
        log(app, &format!("update: no thread: {e}"));
    }
    spawned.is_ok()
}

/// Manages the pending update; [`follow`] looks for one.
pub fn start(app: &AppHandle) {
    app.manage(Pending::default());
}

/// In a release build, starts the check loop: once, when the window shows. A Hold that runs for
/// agents without its window looks for no update: nobody would see it is ready, and what it
/// downloaded would go with it.
pub fn follow(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let handle = app.clone();
    spawn(app, move || {
        std::thread::sleep(FIRST_CHECK_DELAY);
        let mut failures = 0;
        loop {
            if begin(&handle) {
                failures = if check_once(&handle) { 0 } else { failures + 1 };
            }
            std::thread::sleep(next_check_delay(failures));
        }
    });
}

/// Checks now, at the user's request, beside the periodic loop, whose pace it leaves
/// alone. Does nothing while a check or a download runs, once an update is ready, or in a
/// debug build.
pub fn check_now(app: &AppHandle) {
    if cfg!(debug_assertions) {
        log(app, "update: a debug build never checks");
        return;
    }
    let handle = app.clone();
    spawn(app, move || {
        if begin(&handle) {
            check_once(&handle);
        }
    });
}

/// Claims the check and shows it as running; `false` when none may run now. Waits for the
/// intents' queue: call it on a `hold-update` thread.
fn begin(app: &AppHandle) -> bool {
    let (send, begun) = mpsc::channel();
    app.state::<Hub>().intent_wait(move |core| {
        let _ = send.send(core.begin_update_check());
        Effects::default()
    });
    begun.recv().unwrap_or(false)
}

/// Asks the feed once and downloads a newer version, after [`begin`] claimed the check.
/// Returns whether it all went well. Blocks: call it on a `hold-update` thread.
fn check_once(app: &AppHandle) -> bool {
    tauri::async_runtime::block_on(check_and_download(app))
}

async fn check_and_download(app: &AppHandle) -> bool {
    let mut builder = app
        .updater_builder()
        .timeout(REQUEST_TIMEOUT)
        .on_before_exit(stop_hook(app));
    // (the installer starts Hold with the arguments this one had: started for an agent, it would come
    // back without its window, for a person who had it open. `/R` alone starts it without any)
    if instance::asked() == OpenRequest::Background {
        builder = builder.restart_after_install(false).installer_arg("/R");
    }
    let found = match builder.build() {
        Ok(updater) => updater.check().await,
        Err(e) => Err(e),
    };
    let update = match found {
        Ok(Some(update)) => update,
        Ok(None) => {
            set(app, UpdateView::UpToDate);
            return true;
        }
        Err(e) => return failed(app, &format!("check: {e}")),
    };
    let version = update.version.clone();
    log(app, &format!("update: downloading {version}"));
    set(
        app,
        UpdateView::Downloading {
            version: version.clone(),
        },
    );
    match update.download(|_, _| {}, || {}).await {
        Ok(bytes) => {
            *app.state::<Pending>().ready() = Some(Ready { update, bytes });
            log(app, &format!("update: {version} ready"));
            set(app, UpdateView::Ready { version });
            true
        }
        Err(e) => failed(app, &format!("download of {version}: {e}")),
    }
}

fn failed(app: &AppHandle, what: &str) -> bool {
    log(app, &format!("update: {what}"));
    set(app, UpdateView::Failed);
    false
}

fn set(app: &AppHandle, update: UpdateView) {
    app.state::<Hub>().intent(move |core| {
        core.set_update(update);
        Effects::default()
    });
}

/// Installs the pending update on a `hold-update` thread, once the state said so
/// ([`Core::install_update`](hold_core::state::Core::install_update)). Returns at once.
pub fn install_later(app: &AppHandle) {
    let Some(ready) = app.state::<Pending>().ready().take() else {
        return not_installed(app, "nothing to install");
    };
    let handle = app.clone();
    if !spawn(app, move || install(&handle, ready)) {
        not_installed(app, "not installed");
    }
}

/// Hold goes on without the update, which is gone: it looks for it again rather than show « prête ».
fn not_installed(app: &AppHandle, why: &str) {
    log(app, &format!("update: {why}"));
    let hub = app.state::<Hub>();
    hub.reopen_ops();
    hub.intent(|core| {
        core.set_update(UpdateView::Failed);
        Effects {
            agents: true,
            ..Effects::default()
        }
    });
}

/// The plugin's `on_before_exit`: what the window's close handler does, which the plugin's
/// `std::process::exit` skips. The operations ended before ([`install`]). Runs on the `hold-update`
/// thread that installs; from then on this Hold only has to end.
fn stop_hook(app: &AppHandle) -> impl Fn() + Send + Sync + 'static {
    let app = app.clone();
    move || {
        app.state::<Pending>().hooked.store(true, Ordering::SeqCst);
        instance::announce(&app);
        let hub = app.state::<Hub>();
        let kept = hub.settings();
        let main = app.get_webview_window(MAIN);
        let place = main.and_then(|main| window::place_of(&main, kept.window));
        let settings_place = settings_window::place_now(&app, kept.settings_window);
        for label in [MAIN, SETTINGS] {
            if let Some(window) = app.get_webview_window(label) {
                let _ = window.hide();
            }
        }
        agents::stop(&app);
        hub.intent(move |core| {
            if let Some(place) = place {
                core.set_window(place);
            }
            if let Some(place) = settings_place {
                core.set_settings_window(place);
            }
            Effects::default()
        });
        hub.stop_search();
        hub.flush();
    }
}

/// Why an update was not installed; when it is, the process ends.
#[derive(Debug, PartialEq, Eq)]
enum Not {
    /// An operation did not stop: it may still write.
    Stopped,
    /// The person quit Hold meanwhile, which ends as it does then.
    Quitting,
    /// The installer did not start, and Hold is as it was.
    Started(String),
    /// The installer did not start, and [`stop_hook`] ran.
    StartedLate(String),
}

/// Installs once nothing is being written: `stop` says whether every operation ended.
fn carry_out(
    stop: impl FnOnce() -> bool,
    quitting: impl FnOnce() -> bool,
    install: impl FnOnce() -> Result<(), String>,
    hooked: impl FnOnce() -> bool,
) -> Result<(), Not> {
    let stopped = stop();
    if quitting() {
        return Err(Not::Quitting);
    }
    if !stopped {
        return Err(Not::Stopped);
    }
    install().map_err(|why| match hooked() {
        true => Not::StartedLate(why),
        false => Not::Started(why),
    })
}

/// On success the plugin exits the process and never returns.
fn install(app: &AppHandle, ready: Ready) {
    let hub = app.state::<Hub>();
    let version = ready.update.version.clone();
    let ended = carry_out(
        || stop_ops(|limit| hub.close_ops(limit)),
        || hub.quitting(),
        || {
            log(app, &format!("update: installing {version}"));
            let installed = ready.update.install(&ready.bytes);
            installed.map_err(|e| e.to_string())
        },
        || app.state::<Pending>().hooked.load(Ordering::SeqCst),
    );
    match ended {
        Ok(()) | Err(Not::Quitting) => {}
        Err(Not::Stopped) => {
            log(app, "update: put off, an operation does not stop");
            *app.state::<Pending>().ready() = Some(ready);
            hub.reopen_ops();
            hub.intent(move |core| core.update_put_off(version));
        }
        Err(Not::Started(why)) => not_installed(app, &format!("install: {why}")),
        // (its window is hidden, its index stopped for good: another one takes over)
        Err(Not::StartedLate(why)) => {
            log(app, &format!("update: install: {why}; Hold starts again"));
            instance::start_again(app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn attempt(stopped: bool, quitting: bool, hooked: bool) -> (Result<(), Not>, bool) {
        let tried = Cell::new(false);
        let ended = carry_out(
            || stopped,
            || quitting,
            || {
                tried.set(true);
                Err("non".into())
            },
            || hooked,
        );
        (ended, tried.get())
    }

    #[test]
    fn nothing_is_installed_while_something_is_being_written() {
        assert_eq!(attempt(false, false, false), (Err(Not::Stopped), false));
        assert_eq!(attempt(true, true, false), (Err(Not::Quitting), false));
        assert_eq!(attempt(false, true, false), (Err(Not::Quitting), false));
    }

    #[test]
    fn an_installer_that_does_not_start_restarts_a_hold_that_was_put_away() {
        let why = || "non".to_string();
        let as_it_was = attempt(true, false, false);
        assert_eq!(as_it_was, (Err(Not::Started(why())), true));
        let put_away = attempt(true, false, true);
        assert_eq!(put_away, (Err(Not::StartedLate(why())), true));
    }
}
