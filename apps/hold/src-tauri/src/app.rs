//! Assembly of the application: the settings, the state and its hub, the drives, the
//! updater, the window, the agents' service. Every command queues its intent on the [`Hub`],
//! whose `hold-intents` thread applies intents in order: lock, intent, unlock, then the work it
//! asks for on the workers, and a snapshot at the next frame.
//!
//! Lock rule (see `hold_engine::hub`): no listing, sort, file opening, folder watch,
//! operation or settings write runs under the state's lock, nor on the window's
//! thread: a command that only queues an intent runs there, every other one is `async` (see
//! `commands`).
//!
//! Hold started for an agent does the same with its window hidden, and closes by itself when nobody
//! needs it (`instance.rs`).
//!
//! Closing goes through the state, as Alt F4 does: with operations under way it asks first
//! (« Des copies sont en cours »); once Hold is to quit, the agents' pipe closes, then the
//! operations are cancelled and their threads waited for (a little) before the settings are
//! written, the temporary copies removed, and Hold exits.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::NotServing;
use hold_core::keymap::Action;
use hold_core::open_request::OpenRequest;
use hold_core::settings::{self, LoadOutcome, Settings, Unreadable};
use hold_core::state::{Core, Effects, Env, SettingsFile};
use hold_core::whats_new::{self, Origin};
use hold_engine::agents::AgentSources;
use hold_engine::archives::{ArchiveDirs, ArchiveSizes, Tables};
use hold_engine::disk_usage::Measurer;
use hold_engine::drives::{DrivesRefresher, REFRESH_EVERY};
use hold_engine::edition::Editions;
use hold_engine::finder::{FindIndex, Finder, LateIndex, NoIndex};
use hold_engine::git::GitCommand;
use hold_engine::hub::{FRAME, Hub, HubConfig, RemoteConfig, SearchConfig};
use hold_engine::icons::Icons;
use hold_engine::remote_copy::{FreeSpace, Scratch};
use hold_engine::remote_ops::Received;
use hold_engine::settings_file::SettingsStart;
use hold_engine::temp::TempDir;
use hold_engine::windows::{
    ShellPainter, WinClip, WinDirs, WinDrives, WinDups, WinFacts, WinFind, WinMenu, WinOps,
    WinPreview, WinSizes, WinWatch, free_at, mark_from_a_server, search_start, sweep_temp,
    temp_dir,
};
use tauri::{App, AppHandle, Manager, WindowEvent};

use crate::agents;
use crate::instance;
use crate::publish::TauriOut;
use crate::window;

/// The folder of Hold's settings: `%APPDATA%\Hold`, `%APPDATA%\Hold-dev` for a debug build.
pub(crate) fn settings_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let name = if cfg!(debug_assertions) {
        "Hold-dev"
    } else {
        "Hold"
    };
    Some(PathBuf::from(appdata).join(name))
}

/// Berth's settings file, `%APPDATA%\Berth\settings.json` (`berth_shell::settings_dir`),
/// followed for « Comme Berth » (lot 6).
fn berth_settings() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Berth").join("settings.json"))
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
fn thumbs_dir_in(local: &Path, debug: bool) -> PathBuf {
    let name = if debug { "Hold-dev" } else { "dev.hold.app" };
    local.join(name).join("thumbs")
}

/// The folder of the name index (lot 5), one file per drive: `%LOCALAPPDATA%\dev.hold.app\index`
/// beside the thumbnails (`Hold-dev\index` for a debug build). A cache: losing it costs a walk.
fn index_dir() -> Option<PathBuf> {
    thumbs_dir()?.parent().map(|d| d.join("index"))
}

/// The folder of the copies' journals (lot 8): `%LOCALAPPDATA%\dev.hold.app\journal` beside the
/// thumbnails, on this machine only (a journal names its drives by letter), and out of the
/// installer's folder, which an update empties. Without %LOCALAPPDATA% nothing is journaled.
fn journal_dir() -> Option<PathBuf> {
    thumbs_dir()?.parent().map(|d| d.join("journal"))
}

/// The folder of F4's copies of a server's files (sources distantes):
/// `%LOCALAPPDATA%\dev.hold.app\Édition` beside the journal, out of the installer's folder, which
/// an update empties: a change not sent back yet must outlive it (decision 168 of the remote
/// sources' spec). Without %LOCALAPPDATA%, F4 on a server is refused.
fn editions_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(editions_dir_in(
        &PathBuf::from(local),
        cfg!(debug_assertions),
    ))
}

/// [`editions_dir`] under `local`.
fn editions_dir_in(local: &Path, debug: bool) -> PathBuf {
    thumbs_dir_in(local, debug)
        .parent()
        .unwrap_or(local)
        .join("Édition")
}

/// The folder of the journals of the copies to a server (sources distantes, « Coupure pendant
/// la publication »): `%LOCALAPPDATA%\dev.hold.app\journal-distant`, beside the copies' journal
/// and out of the installer's folder, which an update empties: what a cut left is settled when
/// the server's session opens again, after a restart too. Without %LOCALAPPDATA% nothing is
/// noted.
fn remote_journals_dir() -> Option<PathBuf> {
    thumbs_dir()?.parent().map(|d| d.join("journal-distant"))
}

/// What this Hold speaks to servers: `hold-remote`'s sources, and S3 through hold-s3.exe where
/// `components` finds it (one place for it: [`Components::beside_hold`]). Without the program
/// the source is still given: its connections are refused as the component missing, which
/// `components` also tells the views (PR 11).
fn remote_sources(components: &Components) -> hold_engine::remote::KindSources {
    let sources = hold_remote::sources();
    match &components.s3 {
        Some(s3) => sources.with(
            hold_core::remote::RemoteKind::S3,
            Arc::new(hold_remote::companion::Companion::program(s3.clone())),
        ),
        None => sources,
    }
}

/// The remote sources (sources distantes): what this Hold speaks (`hold-remote`), where Enter
/// receives a server's file before opening it, where F4 receives one to change it, and where a
/// copy from one server to another passes. They are opened only for the kinds offered.
fn remote_config(temp: &Arc<TempDir>) -> RemoteConfig {
    let free = || Box::new(|p: &Path| free_at(p)) as FreeSpace;
    RemoteConfig {
        source: Arc::new(remote_sources(&Components::beside_hold())),
        received: Some(Received {
            temp: temp.clone(),
            mark: Box::new(mark_from_a_server),
            free: free(),
        }),
        editions: editions_dir().map(Editions::new),
        journals: remote_journals_dir(),
        // (in this Hold's own temporary folder: what one that ended badly left goes with it)
        scratch: Some(Scratch {
            dir: temp.path().to_path_buf(),
            free: free(),
        }),
    }
}

/// How long Hold waits, as it exits, for its operations to stop between two chunks.
pub(crate) const OPS_STOP: Duration = Duration::from_secs(3);
/// How much longer it waits, its window hidden, for an operation that has not stopped by
/// then (a slow share, the shell's engine): a copy stopped by the exit itself would leave a
/// part-written file, which a copy that stops on its own removes.
pub(crate) const OPS_STOP_MORE: Duration = Duration::from_secs(60);

/// Cancels the operations and waits for them to stop through `close` ([`Hub::close_ops`]):
/// [`OPS_STOP`], then [`OPS_STOP_MORE`] if they have not. Whether they all stopped.
pub(crate) fn stop_ops(close: impl Fn(Duration) -> bool) -> bool {
    close(OPS_STOP) || close(OPS_STOP_MORE)
}

/// What Windows says of Hold, on its own screen, when it is asked to shut down, restart or log off with
/// operations under way (the owner's words, 2026-12-25).
const ENDS_WITH_OPS: &str =
    "Des opérations sont en cours. Si vous arrêtez maintenant, elles resteront incomplètes.";

/// How long the operations have to stop when Windows ends the session: it ends a program that has
/// not answered `WM_ENDSESSION` in 5 seconds.
/// https://learn.microsoft.com/windows/win32/shutdown/shutdown-changes-for-windows-vista
const OPS_STOP_SESSION: Duration = Duration::from_secs(4);

/// Hold's last word, on the window's thread: it ends the process. Closed as
/// usual, its operations are over already. When Windows shuts down, restarts or logs off, nothing
/// else ran: a hidden window of tao's ends the process on `WM_ENDSESSION`, and a copy cut there
/// leaves a part-written file; stopped here, it removes it. (Messages wait meanwhile: another
/// window told of the same end would end the process at once.)
pub(crate) fn ending(app: &AppHandle) -> ! {
    if let Some(hub) = app.try_state::<Hub>()
        && !hub.close_ops(OPS_STOP_SESSION)
    {
        eprintln!("hold: ends with an operation that has not stopped");
    }
    // (not left to tao's `std::process::exit`, which now and then never ended: the settings are
    // written, the operations are over, and Windows lets go of the rest)
    hold_win::process::end_at_once(0)
}

/// The personal folder, opened at the first launch.
fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map_or_else(|| PathBuf::from(r"C:\"), PathBuf::from)
}

/// The account's `~/.ssh/config`, as it is now; empty when missing or unreadable.
fn ssh_config() -> String {
    std::env::home_dir()
        .map(|home| hold_core::remote::ssh_config::read(&home))
        .unwrap_or_default()
}

/// The settings read at launch: those to run with, the notes of their reading, where the
/// file stands for the Settings window, and the file to keep writing (with the document
/// read, written over) unless it is a newer Hold's or could not be read.
struct Loaded {
    settings: Settings,
    notes: Vec<String>,
    file: SettingsFile,
    start: Option<SettingsStart>,
    /// A file is there, or was, and nothing of it could be used: what it said is not known.
    unusable: bool,
    /// Where `settings` come from, which decides what « Quoi de neuf » shows.
    origin: Origin,
}

fn load_settings(log: &dyn Fn(&str), path: Option<PathBuf>) -> Loaded {
    let not_kept = |unusable| Loaded {
        settings: Settings::default(),
        notes: Vec::new(),
        file: SettingsFile::NotKept,
        start: None,
        unusable,
        origin: Origin::NotKept,
    };
    let Some(path) = path else {
        log("settings: no %APPDATA%, settings not kept");
        return not_kept(false);
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Loaded {
                settings: Settings::default(),
                notes: Vec::new(),
                file: SettingsFile::Ok,
                start: Some(SettingsStart {
                    path,
                    read: None,
                    unwritten: false,
                }),
                unusable: false,
                origin: Origin::FirstRun,
            };
        }
        Err(e) => {
            log(&format!("settings: {e}; left as it is"));
            return not_kept(true);
        }
    };
    match settings::read(&bytes) {
        Ok(r) => {
            for note in &r.notes {
                log(&format!("settings: {note}"));
            }
            Loaded {
                settings: r.settings,
                notes: r.notes,
                file: SettingsFile::Ok,
                start: Some(SettingsStart {
                    path,
                    read: Some((r.document, bytes)),
                    unwritten: false,
                }),
                unusable: false,
                origin: Origin::Kept,
            }
        }
        Err(Unreadable::Newer { found }) => {
            log(&format!(
                "settings: version {found} is a newer Hold's, left as it is"
            ));
            not_kept(true)
        }
        Err(Unreadable::Io(e)) => {
            log(&format!("settings: {e}; left as it is"));
            not_kept(true)
        }
        // (moved aside, as before lot 6: `load` renames it)
        Err(Unreadable::Content(_)) => match settings::load(&path) {
            Ok(LoadOutcome::Recovered { backup }) => {
                log(&format!(
                    "settings: unreadable, moved to {}",
                    backup.display()
                ));
                Loaded {
                    // (the person may have turned them off in it, by hand: these settings are
                    // written, and on, agents would enter at the next start)
                    settings: Settings {
                        agents: false,
                        ..Settings::default()
                    },
                    notes: Vec::new(),
                    file: SettingsFile::SetAside {
                        backup: backup.to_string_lossy().into_owned(),
                    },
                    start: Some(SettingsStart {
                        path,
                        read: None,
                        unwritten: false,
                    }),
                    unusable: true,
                    origin: Origin::SetAside,
                }
            }
            other => {
                log(&format!("settings: {other:?}; left as it is"));
                not_kept(true)
            }
        },
    }
}

/// Why a Hold started for an agent would run for nothing: agents may not connect, or what the
/// settings say of them is not known. Only looks: a file that cannot be used stays where it is, for
/// the person's next start to move it aside and say so.
pub fn no_use_for_agents(settings: Option<&Path>) -> Option<NotServing> {
    let Some(settings) = settings else {
        return Some(NotServing::Settings);
    };
    let bytes = match std::fs::read(settings) {
        Ok(bytes) => bytes,
        // (a first run)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(NotServing::Settings),
    };
    match settings::read(&bytes) {
        Ok(read) => (!read.settings.agents).then_some(NotServing::Off),
        Err(_) => Some(NotServing::Settings),
    }
}

/// The settings file.
pub fn settings_file() -> Option<PathBuf> {
    settings_dir().map(|dir| dir.join("settings.json"))
}

/// Builds the state from the settings, opens the folder passed in, starts the listing of
/// the tabs shown, the drives and the window. Started for an agent, the window stays hidden and the
/// tabs are not listed, until something shows it (`window.rs`).
///
/// # Errors
///
/// When the window cannot be created.
pub fn setup(app: &mut App, started: Instant, asked: OpenRequest) -> tauri::Result<()> {
    let shown = asked != OpenRequest::Background;
    let trace = std::env::var("HOLD_TRACE").is_ok_and(|v| v == "1");
    let dir = settings_dir();
    let out = TauriOut::new(
        app.handle().clone(),
        dir.as_ref().filter(|_| trace).map(|d| d.join("trace.log")),
    );
    // (read before the window exists: there is no window to keep responsive yet)
    let loaded = load_settings(
        &|line| hold_engine::hub::Outside::log(&out, line),
        settings_file(),
    );
    let start = loaded.start.map(|start| SettingsStart {
        unwritten: !shown,
        ..start
    });
    let settings = loaded.settings;
    let place = settings.window;
    for note in hold_core::keymap::effective(settings.prefs.key_scheme, &settings.keymap).1 {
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
        secrets: Arc::new(hold_win::credentials::CredentialStore),
        windows: Arc::new(hold_win::accounts::WindowsConnections),
        components: Arc::new(Components::beside_hold()),
        offered: hold_core::remote::OFFERED_KINDS,
        ssh_config: Arc::new(ssh_config),
        known_key: Arc::new(hold_remote::sftp::known_key),
    };
    let mut core = Core::new(settings, home(), env);
    // (before the hub and any start: what a first run keeps, a Hold that stays hidden keeps too;
    // the page waits for the start that has a window)
    core.whats_new_from(
        whats_new::embedded(),
        env!("CARGO_PKG_VERSION"),
        loaded.origin,
    );
    core.set_settings_file(loaded.file, loaded.notes);
    if loaded.unusable {
        core.hold_agents();
    }
    // (no disk here: the folder is made by the first thumbnail written, on a worker)
    hold_win::thumb_disk::configure(thumbs_dir(), true, hold_win::thumb_disk::DEFAULT_LIMIT_MB);
    // (the copies' journals, which the next start finds when one is cut off: lot 8; before the
    // hub, which looks for them as it starts)
    if let Some(dir) = journal_dir() {
        hold_win::ops::fastcopy::set_journal_dir(dir.clone());
        // (and the archives being changed: what an end cut off left goes, on a worker; decision
        // 190)
        hold_engine::edits::set_dir(dir);
        std::thread::spawn(hold_engine::edits::sweep);
    }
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
    let finder = Arc::new(Finder::new(Arc::new(WinFind), find_index.clone()));
    let dirs = Arc::new(ArchiveDirs::new(Arc::new(WinDirs), tables.clone()));
    let ops = Arc::new(WinOps::new(tables.clone(), temp.clone()));
    let hub = Hub::new(
        core,
        dirs.clone(),
        out,
        HubConfig {
            // (each kind's PR offers its own: until then, none is opened)
            remote: Some(remote_config(&temp)),
            settings: start,
            trace,
            started,
            frame: FRAME,
            icons: Some(icons),
            sizes: Arc::new(ArchiveSizes::new(Arc::new(WinSizes), tables.clone())),
            archives: Some(tables.clone()),
            watch: Some(Arc::new(WinWatch)),
            ops: Some(ops.clone()),
            clipboard: Some(Arc::new(WinClip)),
            menus: Some(Arc::new(WinMenu)),
            previews: Some(Arc::new(WinPreview::new(tables, temp.clone()))),
            kept_sizes: kept_sizes_file(),
            tags: settings_dir().map(|d| d.join("tags.json")),
            kept_olds: settings_dir().map(|d| d.join("anciens.json")),
            // (no %LOCALAPPDATA%: nothing is indexed)
            search: index_dir.map(|dir| SearchConfig {
                start: search_start(late),
                dir,
            }),
            facts: Some(Arc::new(WinFacts)),
            git: Some(Arc::new(GitCommand::default())),
            finder: Some(finder),
            // (the doublons' reading is ready, but nothing asks for it before PR 21)
            measurer: Some(Arc::new(
                Measurer::new(Arc::new(WinFind)).with_duplicates(Arc::new(WinDups)),
            )),
            // (« Comme Berth »: Berth's file, whether Berth is there or not)
            berth: berth_settings(),
        },
    );
    if shown {
        hub.intent(move |core| {
            let mut fx = core.open_request(asked);
            fx.merge(core.start());
            fx
        });
    }
    let hub_handle = hub.handle();
    let drives = DrivesRefresher::start(Arc::new(WinDrives), hub.drives_sink(), REFRESH_EVERY);
    app.manage(hub);
    app.manage(drives);
    crate::update::start(app.handle());
    if shown {
        crate::update::follow(app.handle());
    }
    let main = window::create_main(app.handle(), place, shown)?;
    // (the shell engine's own windows, its request for administrator rights among them,
    // belong to Hold's: in front of it, never behind)
    if let Ok(hwnd) = main.hwnd() {
        hold_win::ops::fileops::set_dialog_owner(hwnd.0 as isize);
        let app = app.handle().clone();
        let busy = move || app.state::<Hub>().has_unfinished_ops();
        if !hold_win::session::ask_while(hwnd.0 as isize, busy, ENDS_WITH_OPS) {
            eprintln!("hold: Windows will shut down without asking about the operations");
        }
    }
    let handle = app.handle().clone();
    let front = {
        let handle = handle.clone();
        Arc::new(move || window::to_front(&handle))
    };
    let sources = AgentSources {
        dirs,
        index: find_index,
        find: Arc::new(WinFind),
        ops,
        dups: Arc::new(WinDups),
        front,
    };
    agents::start(app.handle(), hub_handle, sources);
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
                // (closed from the taskbar while minimized: what is asked would not be seen)
                if follower.is_minimized().unwrap_or(false) && handle.state::<Hub>().quit_asks() {
                    let app = handle.clone();
                    tauri::async_runtime::spawn(async move { window::to_front(&app) });
                }
                return;
            }
            if closing.swap(true, Ordering::SeqCst) {
                return;
            }
            instance::announce(&handle);
            let kept = handle.state::<Hub>().settings();
            // (closing by itself, Hold may have its window opened from the taskbar at that very
            // moment: nobody placed it)
            let place = if window::never_opened() {
                kept.window
            } else {
                window::place_of(&follower, kept.window)
            };
            // (the Settings window, if open, closes with Hold: its place is kept too)
            let settings_place = crate::settings_window::place_now(&handle, kept.settings_window);
            let _ = follower.hide();
            let app = handle.clone();
            let temp = temp.clone();
            let spawned = std::thread::Builder::new()
                .name("hold-close".into())
                .spawn(move || {
                    let hub = app.state::<Hub>();
                    agents::stop(&app);
                    stop_ops(|limit| hub.close_ops(limit));
                    if let Some(place) = place {
                        hub.intent(move |core| {
                            core.set_window(place);
                            Effects::default()
                        });
                    }
                    if let Some(place) = settings_place {
                        hub.intent(move |core| {
                            core.set_settings_window(place);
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
    if !shown {
        instance::close_at_rest(app.handle());
    }
    Ok(())
}

/// The programs of the kinds Hold carries apart, beside hold.exe: hold-s3.exe, which the
/// installer always puts there (the S3 component).
struct Components {
    s3: Option<std::path::PathBuf>,
}

impl Components {
    fn beside_hold() -> Self {
        let dir = std::env::current_exe().ok();
        Self {
            s3: dir.and_then(|exe| Some(exe.parent()?.join("hold-s3.exe"))),
        }
    }
}

impl hold_core::remote::Components for Components {
    fn installed(&self, kind: hold_core::remote::RemoteKind) -> bool {
        kind != hold_core::remote::RemoteKind::S3 || self.s3.as_ref().is_some_and(|p| p.is_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind offered that speaks a network protocol has its source in the hub: offered without
    /// one, its connections would open on a refusal (SMB is Windows', through its paths). S3's
    /// is hold-s3.exe, given even where the program is missing.
    #[test]
    fn every_offered_kind_but_smb_has_its_source() {
        let components = Components {
            s3: Some(PathBuf::from(r"C:\Hold\hold-s3.exe")),
        };
        let kinds = remote_sources(&components).kinds();
        for kind in hold_core::remote::OFFERED_KINDS {
            if *kind != hold_core::remote::RemoteKind::Smb {
                assert!(kinds.contains(kind), "{kind:?} offered without a source");
            }
        }
    }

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

    /// What the file said of the agents is not known only when there was one.
    #[test]
    fn a_settings_file_that_cannot_be_used_is_told_from_none() {
        let dir = std::env::temp_dir().join(format!("hold-app-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let load = || load_settings(&|_| {}, Some(path.clone()));
        let with = |text: &str| {
            std::fs::write(&path, text).unwrap();
            load()
        };

        assert!(!load_settings(&|_| {}, None).unusable, "no %APPDATA%");
        let first = load();
        assert!(!first.unusable && first.settings.agents, "a first run");
        let off = with(r#"{ "version": 3, "agents": false }"#);
        assert!(!off.unusable && !off.settings.agents);

        let newer = with(r#"{ "version": 9999, "agents": false }"#);
        assert!(newer.unusable && newer.start.is_none(), "a newer Hold's");
        let invalid = with(r#"{ "agents": false, "#);
        assert!(invalid.unusable && matches!(invalid.file, SettingsFile::SetAside { .. }));
        // (it was moved aside; a folder in its place cannot be read)
        std::fs::create_dir(&path).unwrap();
        let unreadable = load();
        assert!(unreadable.unusable && unreadable.file == SettingsFile::NotKept);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Each way of reading the settings says where they come from (« Quoi de neuf »).
    #[test]
    fn the_settings_say_where_they_come_from() {
        let dir = std::env::temp_dir().join(format!("hold-app-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let load = || load_settings(&|_| {}, Some(path.clone()));
        let with = |text: &str| {
            std::fs::write(&path, text).unwrap();
            load()
        };

        let none = load_settings(&|_| {}, None);
        assert_eq!(none.origin, Origin::NotKept, "no %APPDATA%");
        assert_eq!(load().origin, Origin::FirstRun);
        assert_eq!(with(r#"{ "version": 3 }"#).origin, Origin::Kept);
        let newer = with(r#"{ "version": 9999 }"#);
        assert_eq!(newer.origin, Origin::NotKept, "a newer Hold's");
        assert_eq!(with(r#"{ "version": 3, "#).origin, Origin::SetAside);
        // (it was moved aside; a folder in its place cannot be read)
        std::fs::create_dir(&path).unwrap();
        assert_eq!(load().origin, Origin::NotKept, "cannot be read");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A comma forgotten beside `"agents": false`: the person's « off » holds at the next starts too.
    /// Everything else is as at a first run.
    #[test]
    fn agents_stay_off_after_a_settings_file_set_aside() {
        let dir = std::env::temp_dir().join(format!("hold-app-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{ "version": 3 "agents": false }"#).unwrap();
        let load = || load_settings(&|_| {}, Some(path.clone()));

        let first = load();
        assert!(matches!(first.file, SettingsFile::SetAside { .. }));
        // (a person's start writes at once the settings it runs with)
        let start = first.start.expect("kept");
        assert!(start.read.is_none() && !start.unwritten);
        settings::save_merged(&path, &serde_json::Value::Null, &first.settings).unwrap();
        let second = load();
        assert!(!second.unusable && !second.settings.agents);
        let agents = Settings::default().agents;
        let but_the_agents = Settings {
            agents,
            ..second.settings
        };
        assert_eq!(but_the_agents, Settings::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A Hold for an agent is not started for nothing, and leaves the file to the person's start.
    #[test]
    fn agents_kept_out_start_no_hold_and_the_file_stays() {
        let dir = std::env::temp_dir().join(format!("hold-app-no-use-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let with = |text: &str| {
            std::fs::write(&path, text).unwrap();
            let code = no_use_for_agents(Some(&path));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            code
        };
        let unusable = Some(NotServing::Settings);
        assert_eq!(no_use_for_agents(None), unusable, "no %APPDATA%");
        assert_eq!(no_use_for_agents(Some(&path)), None, "a first run");
        assert_eq!(with(r#"{ "version": 3 }"#), None);
        assert_eq!(with(r#"{ "version": 3, "agents": true }"#), None);
        let off = with(r#"{ "version": 3, "agents": false }"#);
        assert_eq!(off, Some(NotServing::Off));
        assert_eq!(with(r#"{ "agents": true, "#), unusable);
        assert_eq!(with(r#"{ "version": 9999, "agents": true }"#), unusable);
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "nothing beside"
        );
        std::fs::remove_dir_all(&dir).unwrap();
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
    fn the_edited_copies_are_kept_out_of_the_installer_s_folder() {
        let local = PathBuf::from(r"C:\Users\moi\AppData\Local");
        assert_eq!(
            editions_dir_in(&local, false),
            local.join("dev.hold.app").join("Édition")
        );
        assert_eq!(
            editions_dir_in(&local, true),
            local.join("Hold-dev").join("Édition")
        );
        assert!(!editions_dir_in(&local, false).starts_with(local.join("Hold")));
    }
}
