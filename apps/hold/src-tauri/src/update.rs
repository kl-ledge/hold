// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src-tauri/src/update.rs at 34129a2, adapted for Hold.

//! Hold's own updates, through `tauri-plugin-updater` (ADR 0006).
//!
//! A release build asks the release feed two minutes after its window shows, then every six hours
//! ([`next_check_delay`]); `check_for_update` asks at once ([`check_now`]). A newer version
//! is downloaded and verified in the background and kept in memory; the state then shows it
//! as ready, and the title bar offers « Mise à jour prête ». A click runs [`install_later`]:
//! the state shows « Installation de … », and on the `hold-update` thread the plugin writes
//! the installer, runs [`stop_hook`] (the window's place and the settings are saved, as the
//! close button does), starts the NSIS installer in passive mode and exits; the installer
//! starts the new version.
//!
//! The plugin exits with `std::process::exit`, so the window's close handler never runs:
//! the hook does its work. Everything here runs on `hold-update` threads, never on the
//! window's: the feed, the download and the installer's file are network and disk.
//!
//! A debug build never checks: it would replace itself with the release.

use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};

use hold_core::open_request::OpenRequest;
use hold_core::state::Effects;
use hold_core::update::{FIRST_CHECK_DELAY, REQUEST_TIMEOUT, UpdateView, next_check_delay};
use hold_engine::hub::{Hub, Outside};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::instance;
use crate::publish::TauriOut;
use crate::window::{self, MAIN};

/// The downloaded update waiting for the user, if any.
#[derive(Default)]
pub struct Pending {
    ready: Mutex<Option<Ready>>,
}

/// An update and its verified installer.
struct Ready {
    update: Update,
    bytes: Vec<u8>,
}

pub(crate) fn log(app: &AppHandle, line: &str) {
    app.state::<std::sync::Arc<TauriOut>>().log(line);
}

/// Runs `f` on a new `hold-update` thread; a failure to start it is logged.
fn spawn(app: &AppHandle, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new()
        .name("hold-update".into())
        .spawn(f)
    {
        log(app, &format!("update: no thread: {e}"));
    }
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
            *app.state::<Pending>()
                .ready
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(Ready { update, bytes });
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

/// Installs the pending update on a `hold-update` thread; does nothing without one (a
/// second click while it installs).
pub fn install_later(app: &AppHandle) {
    let taken = app
        .state::<Pending>()
        .ready
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Some(ready) = taken else {
        return;
    };
    app.state::<Hub>().intent(|core| {
        core.begin_update_install();
        Effects::default()
    });
    let handle = app.clone();
    spawn(app, move || install(&handle, &ready));
}

/// The plugin's `on_before_exit`: what the window's close handler does, which the plugin's
/// `std::process::exit` skips. Runs on the `hold-update` thread that installs.
fn stop_hook(app: &AppHandle) -> impl Fn() + Send + Sync + 'static {
    let app = app.clone();
    move || {
        let hub = app.state::<Hub>();
        if let Some(main) = app.get_webview_window(MAIN)
            && let Some(place) = window::place_of(&main, hub.settings().window)
        {
            hub.intent(move |core| {
                core.set_window(place);
                Effects::default()
            });
        }
        hub.stop_search();
        hub.flush();
    }
}

/// On success the plugin exits the process and never returns. On failure Hold keeps
/// running: its window is still there, the settings were only written.
fn install(app: &AppHandle, ready: &Ready) {
    log(app, &format!("update: installing {}", ready.update.version));
    if let Err(e) = ready.update.install(&ready.bytes) {
        // The update is gone with `ready`: check again rather than show « prête ».
        failed(app, &format!("install: {e}"));
    }
}
