//! Assembly of the application: the settings, the state and its hub, the drives, the
//! updater, the window. Every command queues its intent on the [`Hub`], whose `hold-intents` thread
//! applies intents in order: lock, intent, unlock, then the work it asks for on the workers,
//! and a snapshot at the next frame.
//!
//! Lock rule (see `hold_engine::hub`): no listing, sort, file opening, folder watch,
//! operation or settings write runs under the state's lock, and commands are `async` so
//! that none runs on the window's thread.
//!
//! Closing goes through the state, as Alt F4 does: with operations under way it asks first
//! (« Des copies sont en cours »); once Hold is to quit, the operations are cancelled and
//! their threads waited for (a little) before the settings are written, the temporary copies
//! removed, and Hold exits.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hold_core::keymap::Action;
use hold_core::settings::{self, LoadOutcome, Settings};
use hold_core::state::{Core, Effects, Env};
use hold_engine::archives::{ArchiveDirs, ArchiveSizes, Tables};
use hold_engine::drives::{DrivesRefresher, REFRESH_EVERY};
use hold_engine::finder::{FindIndex, Finder, LateIndex, NoIndex};
use hold_engine::hub::{FRAME, Hub, HubConfig, SearchConfig};
use hold_engine::icons::Icons;
use hold_engine::windows::{
    ShellPainter, WinClip, WinDirs, WinDrives, WinFacts, WinFind, WinMenu, WinOps, WinPreview,
    WinSizes, WinWatch, search_start, sweep_temp, temp_dir,
};
use tauri::{App, Manager, WindowEvent};

use crate::publish::TauriOut;
use crate::window;

/// The folder of Hold's settings: `%APPDATA%\Hold`, `%APPDATA%\Hold-dev` for a debug build.
fn settings_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let name = if cfg!(debug_assertions) {
        "Hold-dev"
    } else {
        "Hold"
    };
    Some(PathBuf::from(appdata).join(name))
}

/// The folder of the thumbnails kept on disk: `%LOCALAPPDATA%\dev.hold.app\thumbs`, beside
/// the WebView's data and out of the installer's folder (`%LOCALAPPDATA%\Hold`, which an
/// uninstall or a reinstall empties); `%LOCALAPPDATA%\Hold-dev\thumbs` for a debug build.
fn thumbs_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(thumbs_dir_in(&PathBuf::from(local), cfg!(debug_assertions)))
}

/// The folder sizes kept from one launch to the next (lot 3): `sizes.json` beside the
/// thumbnails, out of the installer's folder for the same reason (the spec said
/// `%LOCALAPPDATA%\Hold\sizes.json`, which an update would empty).
fn kept_sizes_file() -> Option<PathBuf> {
    thumbs_dir()?.parent().map(|d| d.join("sizes.json"))
}

/// [`thumbs_dir`] under `local`.
fn thumbs_dir_in(local: &std::path::Path, debug: bool) -> PathBuf {
    let name = if debug { "Hold-dev" } else { "dev.hold.app" };
    local.join(name).join("thumbs")
}

/// The folder of the name index (lot 5), one file per drive: `%LOCALAPPDATA%\dev.hold.app\index`
/// beside the thumbnails (`Hold-dev\index` for a debug build). A cache: losing it costs a walk.
fn index_dir() -> Option<PathBuf> {
    thumbs_dir()?.parent().map(|d| d.join("index"))
}

/// How long Hold waits, as it exits, for its operations to stop between two chunks.
const OPS_STOP: Duration = Duration::from_secs(3);
/// How much longer it waits, its window hidden, for an operation that has not stopped by
/// then (a slow share, the shell's engine): a copy stopped by the exit itself would leave a
/// part-written file under its final name, which a copy that stops on its own removes.
const OPS_STOP_MORE: Duration = Duration::from_secs(60);

/// Cancels the operations and waits for them to stop through `close` ([`Hub::close_ops`]):
/// [`OPS_STOP`], then [`OPS_STOP_MORE`] if they have not. Whether they all stopped.
fn stop_ops(close: impl Fn(Duration) -> bool) -> bool {
    close(OPS_STOP) || close(OPS_STOP_MORE)
}

/// The personal folder, opened at the first launch.
fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map_or_else(|| PathBuf::from(r"C:\"), PathBuf::from)
}

/// `hold.exe "<dossier>"`: the first argument that is not an option, made absolute.
fn folder_argument() -> Option<String> {
    folder_argument_from(std::env::args().skip(1))
}

/// The first of `args` that is not an option, made absolute. A trailing `"` is the end of
/// `"D:\"` or `"D:\Projets\"`, whose `\"` Windows reads as a quote: the backslash is put
/// back, so that `D:"` is the root `D:\`, not the current folder of D:.
fn folder_argument_from(mut args: impl Iterator<Item = String>) -> Option<String> {
    let arg = args.find(|a| !a.starts_with('-'))?;
    let arg = match arg.strip_suffix('"') {
        Some(rest) => format!("{rest}\\"),
        None => arg,
    };
    let absolute = std::path::absolute(&arg).unwrap_or_else(|_| PathBuf::from(&arg));
    Some(absolute.to_string_lossy().into_owned())
}

/// The settings to run with, and where to write them: nowhere when the file is a newer
/// Hold's or could not be read (it is then never overwritten).
fn load_settings(out: &TauriOut, path: Option<PathBuf>) -> (Settings, Option<PathBuf>) {
    use hold_engine::hub::Outside;
    let Some(path) = path else {
        out.log("settings: no %APPDATA%, settings not kept");
        return (Settings::default(), None);
    };
    match settings::load(&path) {
        Ok(LoadOutcome::Loaded(s, notes)) => {
            for note in notes {
                out.log(&format!("settings: {note}"));
            }
            (*s, Some(path))
        }
        Ok(LoadOutcome::FirstRun) => (Settings::default(), Some(path)),
        Ok(LoadOutcome::Recovered { backup }) => {
            out.log(&format!(
                "settings: unreadable, moved to {}",
                backup.display()
            ));
            (Settings::default(), Some(path))
        }
        Ok(LoadOutcome::Newer { found }) => {
            out.log(&format!(
                "settings: version {found} is a newer Hold's, left as it is"
            ));
            (Settings::default(), None)
        }
        Err(e) => {
            out.log(&format!("settings: {e}; left as it is"));
            (Settings::default(), None)
        }
    }
}

/// Builds the state from the settings, opens the folder passed in, starts the listing of
/// the tabs shown, the drives and the window.
///
/// # Errors
///
/// When the window cannot be created.
pub fn setup(app: &mut App, started: Instant) -> tauri::Result<()> {
    let trace = std::env::var("HOLD_TRACE").is_ok_and(|v| v == "1");
    let dir = settings_dir();
    let out = TauriOut::new(
        app.handle().clone(),
        dir.as_ref().filter(|_| trace).map(|d| d.join("trace.log")),
    );
    // (read before the window exists: there is no window to keep responsive yet)
    let (settings, settings_path) = load_settings(&out, dir.map(|d| d.join("settings.json")));
    let place = settings.window;
    for note in hold_core::keymap::effective(&settings.keymap).1 {
        use hold_engine::hub::Outside;
        out.log(&format!("settings: keymap: {note}"));
    }
    for note in hold_core::favorites::read(&settings.favorites).1 {
        use hold_engine::hub::Outside;
        out.log(&format!("settings: favorites: {note}"));
    }
    let env = Env {
        tz: Arc::new(hold_win::time::WindowsTime),
        os_message: Arc::new(hold_win::open::system_message),
        vars: Arc::new(hold_win::env::WindowsVars),
        icons: Arc::new(hold_win::thumbs::WindowsKinds),
    };
    let core = Core::new(settings, home(), env);
    // (no disk here: the folder is made by the first thumbnail written, on a worker)
    hold_win::thumb_disk::configure(thumbs_dir(), true, hold_win::thumb_disk::DEFAULT_LIMIT_MB);
    let icons = Arc::new(Icons::new(Arc::new(ShellPainter::new())));
    app.manage(icons.clone());
    let out = Arc::new(out);
    // (the updater logs through it too: `update::log`)
    app.manage(out.clone());
    if trace {
        let log = out.clone();
        app.manage(Arc::new(crate::icons::IconTrace::new(move |line| {
            hold_engine::hub::Outside::log(&*log, line);
        })));
        // (the engine's lines, taken from rustyfiles' `log::` calls)
        let log = out.clone();
        hold_win::trace::set_sink(move |line| {
            hold_engine::hub::Outside::log(&*log, &format!("engine: {line}"));
        });
    }
    let tables = Tables::new();
    // (what the Holds that ended badly left there goes, on a worker)
    sweep_temp();
    let temp = temp_dir();
    // (Alt F7 asks the name index once it runs; without %LOCALAPPDATA% there is none)
    let index_dir = index_dir();
    let late = Arc::new(LateIndex::default());
    let find_index: Arc<dyn FindIndex> = if index_dir.is_some() {
        late.clone()
    } else {
        Arc::new(NoIndex)
    };
    let finder = Arc::new(Finder::new(Arc::new(WinFind), find_index));
    let hub = Hub::new(
        core,
        Arc::new(ArchiveDirs::new(Arc::new(WinDirs), tables.clone())),
        out,
        HubConfig {
            settings_path,
            trace,
            started,
            frame: FRAME,
            icons: Some(icons),
            sizes: Arc::new(ArchiveSizes::new(Arc::new(WinSizes), tables.clone())),
            archives: Some(tables.clone()),
            watch: Some(Arc::new(WinWatch)),
            ops: Some(Arc::new(WinOps::new(tables.clone(), temp.clone()))),
            clipboard: Some(Arc::new(WinClip)),
            menus: Some(Arc::new(WinMenu)),
            previews: Some(Arc::new(WinPreview::new(tables, temp.clone()))),
            kept_sizes: kept_sizes_file(),
            // (no %LOCALAPPDATA%: nothing is indexed)
            search: index_dir.map(|dir| SearchConfig {
                start: search_start(late),
                dir,
            }),
            facts: Some(Arc::new(WinFacts)),
            finder: Some(finder),
        },
    );
    let arg = folder_argument();
    hub.intent(move |core| {
        let mut fx = arg.as_deref().map(|a| core.open_arg(a)).unwrap_or_default();
        fx.merge(core.start());
        fx
    });
    let drives = DrivesRefresher::start(Arc::new(WinDrives), hub.drives_sink(), REFRESH_EVERY);
    app.manage(hub);
    app.manage(drives);
    crate::update::start(app.handle());
    let main = window::create_main(app.handle(), place)?;
    // (the shell engine's own windows, its request for administrator rights among them,
    // belong to Hold's: in front of it, never behind)
    if let Ok(hwnd) = main.hwnd() {
        hold_win::ops::fileops::set_dialog_owner(hwnd.0 as isize);
    }
    let handle = app.handle().clone();
    let follower = main.clone();
    let closing = Arc::new(AtomicBool::new(false));
    main.on_window_event(move |event| match event {
        WindowEvent::Focused(true) => handle.state::<DrivesRefresher>().refresh(),
        WindowEvent::CloseRequested { api, .. } => {
            // Nothing that touches the disk on the window's thread: the window's place is
            // read here, the window hidden, and the settings written on a worker, which then
            // ends Hold.
            api.prevent_close();
            if !handle.state::<Hub>().quitting() {
                // as Alt F4: the state quits, or asks first with operations under way
                handle
                    .state::<Hub>()
                    .intent(|core| core.act(Action::Quit, 0, 1));
                return;
            }
            if closing.swap(true, Ordering::SeqCst) {
                return;
            }
            let place = window::place_of(&follower, handle.state::<Hub>().settings().window);
            let _ = follower.hide();
            let app = handle.clone();
            let temp = temp.clone();
            let spawned = std::thread::Builder::new()
                .name("hold-close".into())
                .spawn(move || {
                    let hub = app.state::<Hub>();
                    stop_ops(|limit| hub.close_ops(limit));
                    if let Some(place) = place {
                        hub.intent(move |core| {
                            core.set_window(place);
                            Effects::default()
                        });
                    }
                    // (the name index saves what changed)
                    hub.stop_search();
                    hub.flush();
                    // (the files of archives that were opened: they do not outlive Hold)
                    temp.clear();
                    app.exit(0);
                });
            if spawned.is_err() {
                handle.exit(0);
            }
        }
        _ => {}
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_waits_longer_for_operations_that_did_not_stop() {
        let waits = std::cell::RefCell::new(Vec::new());
        let close = |stopped: bool| {
            waits.borrow_mut().clear();
            let ok = stop_ops(|limit| {
                waits.borrow_mut().push(limit);
                stopped || waits.borrow().len() > 1
            });
            (ok, waits.borrow().clone())
        };
        assert_eq!(close(true), (true, vec![OPS_STOP]));
        assert_eq!(close(false), (true, vec![OPS_STOP, OPS_STOP_MORE]));
    }

    fn arg(args: &[&str]) -> Option<String> {
        folder_argument_from(args.iter().map(|a| (*a).to_string()))
    }

    #[test]
    fn the_thumbnails_are_kept_out_of_the_installer_s_folder() {
        let local = PathBuf::from(r"C:\Users\moi\AppData\Local");
        assert_eq!(
            thumbs_dir_in(&local, false),
            local.join("dev.hold.app").join("thumbs")
        );
        assert_eq!(
            thumbs_dir_in(&local, true),
            local.join("Hold-dev").join("thumbs")
        );
        assert!(!thumbs_dir_in(&local, false).starts_with(local.join("Hold")));
        // the kept folder sizes beside them
        let sizes = thumbs_dir_in(&local, false)
            .parent()
            .map(|d| d.join("sizes.json"));
        assert_eq!(sizes, Some(local.join("dev.hold.app").join("sizes.json")));
        // and the name index
        let index = thumbs_dir_in(&local, false)
            .parent()
            .map(|d| d.join("index"));
        assert_eq!(index, Some(local.join("dev.hold.app").join("index")));
    }

    #[test]
    fn a_quoted_root_keeps_its_backslash() {
        // `hold.exe "D:\"`: Windows reads `\"` as a quote, the argument comes as `D:"`
        assert_eq!(arg(&[r#"D:""#]).as_deref(), Some(r"D:\"));
        assert_eq!(arg(&[r#"D:\Projets\""#]).as_deref(), Some(r"D:\Projets\"));
    }

    #[test]
    fn the_first_argument_that_is_not_an_option() {
        assert_eq!(arg(&["--x", r"E:\photos"]).as_deref(), Some(r"E:\photos"));
        assert_eq!(arg(&["--x"]), None);
        assert_eq!(arg(&[]), None);
    }
}
