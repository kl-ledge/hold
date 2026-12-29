//! The hub: the one [`Core`] behind its lock, and everything that turns intents into work
//! and work back into snapshots. The app (Tauri) hands it intents and gets snapshots out
//! through [`Outside`]; nothing here knows Tauri, so it runs in the Linux tests.
//!
//! Order rule: every intent goes through one queue, run by the `hold-intents` thread, so
//! intents are applied in the order they were sent, and never on the caller's thread (a
//! Tauri command's worker, the window's thread). Pages of rows and the snapshot are read
//! directly, under the lock.
//!
//! Lock rule: the state's lock is held only while the state changes or is read. Listings
//! and folder walks are started and cancelled, sorts run, files open, the editor starts, files
//! are looked at for archives, passwords tried on them, the destinations typed looked at, the
//! command line's folders are looked for and its programs launched, folders' watches set and
//! dropped, operations started, paused, answered and cancelled, settings are written and
//! snapshots published after it is released ([`Lister::start`] may wait for a hand-over to the
//! sink, which takes the lock). Three things are only noted under it, by services that
//! neither wait nor touch the disk there, so that they come in the changes' order: the
//! settings and the folder sizes to write, and the preview to read ([`Previews::show`]). The
//! preview service in turn never takes the state's lock: what it read comes back through the
//! queue. Where a listing's folder is (the disk or an archive) goes into the state as its
//! entries do, straight from the listing's thread.
//!
//! Operations (lot 3): each runs on a thread of its own ([`Operations`]); what it reports
//! comes back as intents, except its progress, which a `hold-ops-tick` thread takes
//! [`TICK`] after [`TICK`] while the state has operations, with the copies window's clock
//! ([`Core::tick_ops`]): progress never sends more than ten snapshots a second.
//!
//! Search (lot 5): the name index ([`SearchService`]) starts once the first snapshot is
//! published, and is stopped as Hold exits ([`Hub::stop_search`]). The searches, the drives
//! added by hand and the retries go to it once the lock is released, the drives as they
//! change; its answers and its roots' states come back through the queue. The size and date
//! of the rows shown are read on a `hold-facts` thread, [`FACT_LIMIT`] each at most.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use hold_core::archive::ArchiveFault;
use hold_core::archive::Password;
use hold_core::archive::{ArchivePlace, Place, opens_on_enter};
use hold_core::command::{file_url_paths, program_path};
use hold_core::drive::{Drive, KnownFolder};
use hold_core::entry::Entry;
use hold_core::listing::{FolderSize, ListError, TabId};
use hold_core::messages::{self, OpenFailure};
use hold_core::ops::queue::Lanes;
use hold_core::ops::{OpId, Outcome, SendBackQuestion};
use hold_core::paste::{Clipped, Pasted};
use hold_core::path;
use hold_core::remote::ConnectionSettings;
use hold_core::remote::Refusal as RemoteRefusal;
use hold_core::remote::connection::SmbAccount;
use hold_core::rows::RowsPage;
use hold_core::search::{Hit, Query, RootState, is_system, rank};
use hold_core::settings::Settings;
use hold_core::settings::Terminal;
use hold_core::shortcuts::Program;
use hold_core::snapshot::Snapshot;
use hold_core::state::{
    AccountJob, BastionTestJob, CommandJob, CommandKind, CompareEnd, CompareFilesJob, CompareJob,
    CompareLines, Conflict, ConnectError, ConnectJob, Content, CopiedFrom, Core, DestRefused,
    EditJob, Effects, FavoriteCheckJob, FileFault, FilesRead, FindJob, FindProgress, HereEnd,
    HereJob, IndexRoots, KEYMAP_FILE_MAX, KeymapFileJob, LetterJob, ListJob, LookJob, NamesJob,
    PasswordJob, Refusal, SearchJob, SettingsFile, ShortcutCheckJob, ShortcutPreview, SortJob,
    TerminalJob, TrialFailure, TrialJob, Tried, Unreadable, ViewToken, WatchJob,
};
use hold_core::terminal::Installed;

use crate::archives::{ArchiveFinder, InArchive};
use crate::clip::{ClipSink, ClipSource, Clipboard};
use crate::disk_usage::{Measurer, UsageSink};
use crate::drives::DrivesSink;
use crate::duplicates::DupSink;
use crate::finder::{self, FindSink, FindSkip, Finder, Found};
use crate::git::GitSource;
use crate::icons::Icons;
use crate::lister::{DirSource, Lister, ListingSink};
use crate::menu::{MenuSink, MenuSource, Menus};
use crate::ops::{OpSink, OpSource, Operations, words};
use crate::preview::{PreviewSink, PreviewSource, Previews};
use crate::remote::{Access, HopAccess, RemoteDirs, RemoteSource};
use crate::results::ResultsDirs;
use crate::search::{
    FACT_LIMIT, FactSource, IndexSink, SearchService, SearchStart, StartSearch, read_facts,
    read_gone,
};
use crate::settings_file::{FileEvent, SettingsDisk, SettingsStart};
use crate::sizes::{KeptWriter, LaterWriter, SizeSink, SizeSource, Sizer};
use crate::watcher::{WatchEvent, WatchSink, WatchSource, Watcher};

/// The least time between two snapshots: one a frame. Intents and batches within it share
/// one snapshot.
pub const FRAME: Duration = Duration::from_millis(16);

/// How often the operations' progress is taken and the copies window's clock read, while
/// the state has operations: ten times a second at most.
pub const TICK: Duration = Duration::from_millis(100);

/// How many results of the index have their size and date read at once (a thread each), and
/// handed to the state together.
pub const RESULT_FACTS: usize = 64;

/// How long the tags' writer waits after a change before writing `tags.json` (lot 8): a
/// tag put on a selection is one write.
pub const TAGS_WRITE_AFTER: Duration = Duration::from_millis(500);

/// What the hub needs from the app around it.
pub trait Outside: Send + Sync + 'static {
    /// Sends a snapshot to the views. Called on the hub's publishing thread.
    fn publish(&self, snapshot: &Snapshot);
    /// Opens a file with its default program. Blocks: called on a worker thread.
    ///
    /// # Errors
    ///
    /// Why it did not open, for the alert line.
    fn open(&self, path: &Path, from_archive: bool) -> Result<(), OpenFailure>;
    /// Quits Hold (the settings are written already).
    fn quit(&self);
    /// The person agreed to install the update that is ready: once every operation has ended
    /// ([`Hub::close_ops`]), the app starts the installer. Called on the `hold-intents` thread;
    /// returns at once.
    fn install_update(&self) {}
    /// Whether `path` is a folder (`cd`, a path typed alone in the command line). Blocks:
    /// called on a worker thread.
    fn is_dir(&self, path: &Path) -> bool;
    /// Launches `program` with `args` in the folder `dir`, as Windows' Run box does, without
    /// administrator rights. Blocks: called on a worker thread.
    ///
    /// # Errors
    ///
    /// Windows' message, for the alert line.
    fn launch(&self, program: &str, args: &str, dir: &Path) -> Result<(), String>;
    /// Opens `file` in `editor`, a program's path, or in Notepad without one, without
    /// administrator rights. Blocks: called on a worker thread.
    ///
    /// # Errors
    ///
    /// Why it did not start, for the alert line.
    fn edit(&self, editor: Option<&str>, file: &Path) -> Result<(), String>;
    /// Connects Windows to a server with the account of `job`; whether the password was kept as
    /// asked. Blocks: called on a worker thread. The password is written nowhere.
    ///
    /// # Errors
    ///
    /// Why Windows did not connect, for the window.
    fn connect(&self, job: &AccountJob) -> Result<bool, ConnectError>;
    /// Gives an SMB share its connection's drive letter for the session only (decision 28).
    /// Blocks: called on a worker thread. By default nothing is given, and nothing is said.
    ///
    /// # Errors
    ///
    /// Windows' words, for the alert line.
    fn map_letter(&self, _job: &LetterJob) -> Result<(), u32> {
        Ok(())
    }
    /// Closes the connections [`connect`](Self::connect) opened, before Hold exits. Blocks for a
    /// short while.
    fn disconnect(&self);
    /// Closes the connections Hold opened to the SMB server `server` (in lower case): « Oublier le
    /// mot de passe de nas retenu par Windows » (PR 5). Blocks: called on a worker thread. By
    /// default nothing is closed.
    fn close_server(&self, _server: &str) {}
    /// « Tester » an SMB connection (PR 5, C): lists `share` through Windows and names the
    /// account Windows used, if it says. Blocks: called on a worker thread. By default the share
    /// is read as a folder, without an account.
    ///
    /// # Errors
    ///
    /// Why it could not be listed.
    fn try_share(&self, share: &Path) -> Result<(u64, Option<String>), ListError> {
        let read = std::fs::read_dir(share).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ListError::NotFound,
            std::io::ErrorKind::PermissionDenied => ListError::AccessDenied,
            _ => ListError::Os(
                e.raw_os_error()
                    .and_then(|c| u32::try_from(c).ok())
                    .unwrap_or(0),
            ),
        })?;
        Ok((read.count() as u64, None))
    }
    /// One line of the log: `HOLD_TRACE` timings, a settings file that could not be written.
    fn log(&self, line: &str);
    /// Opens the Settings window, or brings it to the front (Ctrl ,, lot 6). Returns at once.
    fn open_settings(&self) {}
    /// Whether agents may connect changed ([`Hub::agents_may_connect`]): the app opens or closes their
    /// pipe. Called on the `hold-intents` thread; returns at once.
    fn agents_changed(&self) {}
    /// Opens `terminal` in the folder `dir` (Ctrl Alt T, lot 6), without administrator
    /// rights; with `ssh`, running `ssh` on that server in its folder (an SFTP pane). Blocks:
    /// called on a worker thread.
    ///
    /// # Errors
    ///
    /// Windows' message, for the alert line.
    fn terminal(
        &self,
        terminal: &Terminal,
        dir: &Path,
        ssh: Option<&hold_core::terminal::Ssh>,
    ) -> Result<(), String> {
        let _ = (terminal, dir, ssh);
        Err("no terminal here".into())
    }
    /// The terminals and shells this PC has. Blocks: called on the `hold-look` thread.
    fn terminals(&self) -> Installed {
        Installed::default()
    }
    /// Windows' accent colour, `(light, dark)` as `#rrggbb`, as Berth takes it; `None` when
    /// it cannot be read. Called on the `hold-look` thread.
    fn windows_accent(&self) -> Option<(String, String)> {
        None
    }
}

/// The remote sources (sources distantes): what opens their sessions, and where the files
/// received to be opened go.
pub struct RemoteConfig {
    /// Opens the sessions.
    pub source: Arc<dyn RemoteSource>,
    /// Where Enter receives a server's file before it opens, and what marks it; `None`
    /// refuses it.
    pub received: Option<crate::remote_ops::Received>,
    /// Where F4 receives a server's file to change it, and sends it back from; `None` refuses
    /// it.
    pub editions: Option<crate::edition::Editions>,
    /// Where copies from one server to another pass on this PC; `None` refuses them.
    pub scratch: Option<crate::remote_copy::Scratch>,
    /// Where the copies to a server note their steps, settled when its session opens again
    /// (« Coupure pendant la publication »); `None` notes nothing.
    pub journals: Option<PathBuf>,
}

impl RemoteConfig {
    /// Sessions from `source`, nothing received to be opened.
    pub fn new(source: Arc<dyn RemoteSource>) -> Self {
        Self {
            source,
            received: None,
            editions: None,
            scratch: None,
            journals: None,
        }
    }
}

/// How the hub is set up.
pub struct HubConfig {
    /// Opens the remote connections' sessions (sources distantes); `None` opens none: a tab
    /// sent to a remote folder hears « injoignable ». No kind is offered yet.
    pub remote: Option<RemoteConfig>,
    /// The settings file, read at launch: written over, and read again when it changes;
    /// `None` never writes it (a newer Hold's file, no `%APPDATA%`).
    pub settings: Option<SettingsStart>,
    /// Log the timings (`HOLD_TRACE=1`): start to the first rows, each listing's first rows
    /// and end, each intent to its snapshot.
    pub trace: bool,
    /// When Hold started, for the start's timing.
    pub started: Instant,
    /// The least time between two snapshots: [`FRAME`].
    pub frame: Duration,
    /// The icon service: a listing started drops the icons still queued, and the pages of
    /// rows teach it the files of their keys.
    pub icons: Option<Arc<Icons>>,
    /// Finds the archives (lot 4): what Ctrl PgDn and `cd` look at, and what is told when no tab
    /// is inside one any more. `None` finds none.
    pub archives: Option<Arc<dyn ArchiveFinder>>,
    /// Where folders are walked for their size.
    pub sizes: Arc<dyn SizeSource>,
    /// Where folders are watched, so that the lists follow the disk; `None` watches nothing.
    pub watch: Option<Arc<dyn WatchSource>>,
    /// Where operations are carried out; `None` carries none out (they wait forever).
    pub ops: Option<Arc<dyn OpSource>>,
    /// Where the clipboard is (lot 3); `None` leaves Ctrl C, X, V doing nothing.
    pub clipboard: Option<Arc<dyn ClipSource>>,
    /// Where right-click menus and properties are shown (lot 3); `None` shows none.
    pub menus: Option<Arc<dyn MenuSource>>,
    /// Where the quick view and the viewer read files (lot 4); `None` shows no content.
    pub previews: Option<Arc<dyn PreviewSource>>,
    /// Where the folder sizes are kept from one launch to the next (`sizes.json`, lot 3); read
    /// before the first intent, written after changes. `None` keeps them in memory only.
    pub kept_sizes: Option<PathBuf>,
    /// Where the colour tags are kept (`tags.json`, lot 8); read before the first intent,
    /// written after changes. `None` keeps them in memory only.
    pub tags: Option<PathBuf>,
    /// Where the old files kept on servers are listed (`anciens.json`, PR 8b3); read before
    /// the first intent, written after changes. `None` keeps them in memory only.
    pub kept_olds: Option<PathBuf>,
    /// The name index (lot 5), started after the first snapshot; `None` finds nothing.
    pub search: Option<SearchConfig>,
    /// Where the size and date of the search's rows are read; `None` leaves them empty.
    pub facts: Option<Arc<dyn FactSource>>,
    /// Where the folders' Git state is read (lot 8, PR 30); `None` shows no Git state.
    pub git: Option<Arc<dyn GitSource>>,
    /// Runs Alt F7's searches (lot 5); `None` runs none (a results tab stays « Recherche… »).
    pub finder: Option<Arc<Finder>>,
    /// Measures Utilisation du disque (Ctrl Maj U, lot 8); `None` measures nothing (the pane
    /// stays « Mesure… »).
    pub measurer: Option<Arc<Measurer>>,
    /// Berth's settings file (`%APPDATA%\Berth\settings.json`), followed with Windows'
    /// accent colour and the terminals by the `hold-look` thread (lot 6); `None` starts no
    /// such thread.
    pub berth: Option<PathBuf>,
}

/// How the name index is started.
pub struct SearchConfig {
    /// Makes the service, once.
    pub start: StartSearch,
    /// Where it keeps its files (`%LOCALAPPDATA%\dev.hold.app\index\`).
    pub dir: PathBuf,
}

/// The name index: waiting for the first snapshot, then running; what was asked before it
/// ran waits here.
#[derive(Default)]
struct SearchSlot {
    start: Option<SearchConfig>,
    service: Option<Arc<dyn SearchService>>,
    /// The start was asked for (the first snapshot went out).
    asked: bool,
    /// Hold exits: nothing starts or goes to the service any more.
    stopped: bool,
    /// Asked before the service ran: the last search, the drives added and left out, the
    /// folders left out, the retries.
    job: Option<SearchJob>,
    roots: Option<IndexRoots>,
    excluded: Option<Vec<String>>,
    retry: Vec<char>,
    /// The drives last heard of.
    drives: Option<Vec<Drive>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The state, its workers and its publications.
pub struct Hub {
    inner: Arc<Inner>,
}

/// Something for the `hold-intents` thread to do.
type Task = Box<dyn FnOnce(&Inner) + Send>;

struct Inner {
    core: Mutex<Core>,
    lister: Lister,
    /// The results of the searches, which `lister` serves under their path (lot 5).
    results: Arc<ResultsDirs>,
    /// The remote folders' sessions, which `lister` lists through, when there is a source.
    remote: Option<Arc<RemoteDirs>>,
    /// Where a file of a server passes while it is compared with another's.
    scratch: PathBuf,
    /// The journals of the copies to a server, settled as each session opens (A1).
    journals: Option<PathBuf>,
    archives: Option<Arc<dyn ArchiveFinder>>,
    sizer: Sizer,
    /// The folders' watches, when there is a source.
    watcher: Option<Watcher>,
    /// What watches the copies of the editions (F4 on a server's file), and their watches,
    /// which live as long as Hold.
    editions: Option<Arc<dyn WatchSource>>,
    edition_watches: Mutex<Vec<Box<dyn Send>>>,
    /// The operations under way, when there is a source.
    ops: Option<Operations>,
    /// The clipboard, when there is one.
    clipboard: Option<Arc<Clipboard>>,
    /// The menus, when there is a source.
    menus: Option<Menus>,
    /// The `hold-look` thread, when it runs.
    look: Option<crate::look::LookWatch>,
    /// What the quick view and the viewer show, when there is a source.
    previews: Option<Previews>,
    /// The kept sizes' writer, and the table's revision last handed to it.
    kept: Option<(KeptWriter, Mutex<u64>)>,
    /// The tags' writer, and their revision last handed to it.
    tags: Option<(LaterWriter<Vec<u8>>, Mutex<u64>)>,
    kept_olds: Option<(LaterWriter<Vec<u8>>, Mutex<u64>)>,
    /// The `hold-ops-tick` thread runs.
    ticking: Mutex<bool>,
    /// Hold was told to quit: the window's close goes through.
    quitting: AtomicBool,
    out: Arc<dyn Outside>,
    pacer: Arc<Pacer>,
    saver: Option<SettingsDisk>,
    trace: Option<Trace>,
    icons: Option<Arc<Icons>>,
    /// The folder each tab listed last: listing it again (a refresh, a sort) keeps the
    /// pictures queued, another folder drops them.
    listed: Mutex<HashMap<TabId, PathBuf>>,
    /// The intents' queue; taken away when the hub goes, which ends its thread.
    queue: Mutex<Option<Sender<Task>>>,
    /// The archives whose passwords are being tried.
    tries: Mutex<Vec<Try>>,
    /// Each tab's sort: the one to run next, and whether its thread runs.
    sorts: Mutex<HashMap<TabId, SortSlot>>,
    /// How many sorts ran, for the tests.
    sorts_run: AtomicUsize,
    /// The name index.
    search: Mutex<SearchSlot>,
    /// Where the search's rows' facts are read.
    facts: Option<Arc<dyn FactSource>>,
    /// Where the folders' Git state is read (lot 8), when there is a source.
    git: Option<Arc<dyn GitSource>>,
    /// How many batches of facts went back to the state, for the tests.
    facts_delivered: AtomicUsize,
    /// Alt F7's searches.
    finder: Option<Arc<Finder>>,
    /// Utilisation du disque's walks.
    measurer: Option<Arc<Measurer>>,
    /// The run each tab's search was started with last; a tab stopped is not here. What reads
    /// the facts of a search's results gives up when its run is no longer there.
    find_runs: Arc<Mutex<HashMap<TabId, u64>>>,
    /// The disk as the hub was given it, for « Comparer les dossiers » (lot 8).
    dirs: Arc<dyn DirSource>,
    /// What stops the comparison under way, if one runs: one at a time.
    comparing: Mutex<Option<Arc<AtomicBool>>>,
    /// What stops the reading of « Comparer deux fichiers » under way: one at a time.
    reading_files: Mutex<Option<Arc<AtomicBool>>>,
    me: Weak<Inner>,
}

/// The passwords tried on an archive, one after the other.
struct Try {
    archive: PathBuf,
    /// The one tried now, by its window ([`PasswordJob::ask`]), and what stops it.
    ask: u64,
    stop: Arc<AtomicBool>,
    next: Vec<PasswordJob>,
}

/// Held by the thread that tries an archive's passwords. When it goes before the end (the thread
/// panicked, or never started), every window that waits for that thread has an answer, and the
/// archive's next password a thread of its own.
struct Trying {
    me: Weak<Inner>,
    archive: PathBuf,
    /// The answer then: [`ListError::Cancelled`] leaves the window ready for another password.
    error: ListError,
    /// The thread ended, its passwords all answered.
    over: bool,
}

impl Drop for Trying {
    fn drop(&mut self) {
        let Some(inner) = self.me.upgrade().filter(|_| !self.over) else {
            return;
        };
        let error = self.error;
        let mut tries = lock(&inner.tries);
        let at = tries
            .iter()
            .position(|t| path::same(&t.archive, &self.archive));
        let gone = at.map(|at| tries.remove(at));
        drop(tries);
        if let Some(on) = gone {
            let waiting = on.next.iter().map(|job| job.ask);
            for ask in std::iter::once(on.ask).chain(waiting) {
                inner.intent(move |core| core.on_password(ask, Err(error)));
            }
        }
    }
}

/// A tab's sorting: one thread at most, running the latest sort asked.
#[derive(Default)]
struct SortSlot {
    next: Option<SortJob>,
    running: bool,
}

impl Hub {
    /// A hub over `core`, reading folders from `dirs`. Starts its publishing thread, and its
    /// settings writer when there is a path.
    pub fn new(
        core: Core,
        dirs: Arc<dyn DirSource>,
        out: Arc<dyn Outside>,
        config: HubConfig,
    ) -> Self {
        let pacer = Arc::new(Pacer {
            frame: config.frame,
            state: Mutex::default(),
            wake: Condvar::new(),
        });
        let current = config.settings.is_some().then(|| core.settings());
        let (send, tasks) = mpsc::channel::<Task>();
        let kept_path = config.kept_sizes.clone();
        let kept = config.kept_sizes.map(|path| {
            let log = out.clone();
            let writer = KeptWriter::start(path, move |line| log.log(line));
            (writer, Mutex::new(0))
        });
        let tags_path = config.tags.clone();
        let tags = config.tags.map(|path| {
            let log = out.clone();
            let writer = LaterWriter::start(
                "hold-tags-file",
                TAGS_WRITE_AFTER,
                move |json: &Vec<u8>| hold_core::tags::save(&path, json),
                move |line| log.log(&format!("tags: {line}")),
            );
            (writer, Mutex::new(0))
        });
        let olds_path = config.kept_olds.clone();
        let kept_olds = config.kept_olds.map(|path| {
            let log = out.clone();
            let writer = LaterWriter::start(
                "hold-anciens-file",
                TAGS_WRITE_AFTER,
                move |json: &Vec<u8>| hold_core::kept_olds::save(&path, json),
                move |line| log.log(&format!("anciens: {line}")),
            );
            (writer, Mutex::new(0))
        });
        // (the searches' results are listed as folders are: ADR 0005)
        let results = Arc::new(ResultsDirs::new(dirs.clone()));
        // (the remote folders too, through their connection's session: PR 2c)
        // (a journal folder that cannot be made notes nothing: a copy is not refused for it)
        let (remote, received, journals) = match config.remote {
            Some(c) => (
                Some(Arc::new(RemoteDirs::new(results.clone(), c.source))),
                (c.received, c.editions, c.scratch),
                c.journals
                    .filter(|dir| std::fs::create_dir_all(dir).is_ok()),
            ),
            None => (None, (None, None, None), None),
        };
        let scratch = (received.2.as_ref()).map_or_else(std::env::temp_dir, |s| s.dir.clone());
        let listed: Arc<dyn DirSource> = match &remote {
            Some(remote) => remote.clone(),
            None => results.clone(),
        };
        let copies = core.prefs().copies;
        // (the remote files' operations too, through the same sessions: PR 7)
        let ops_source = config.ops.map(|source| match &remote {
            Some(dirs) => {
                let mut ops = crate::remote_ops::RemoteOps::new(source, dirs.clone());
                let (received, editions, scratch) = received;
                if let Some(received) = received {
                    ops = ops.with_received(received);
                }
                if let Some(editions) = editions {
                    ops = ops.with_editions(editions);
                }
                if let Some(scratch) = scratch {
                    ops = ops.with_scratch(scratch);
                }
                if let Some(dir) = &journals {
                    ops = ops.with_journals(dir.clone());
                }
                Arc::new(ops) as Arc<dyn OpSource>
            }
            None => source,
        });
        let inner = Arc::new_cyclic(|me| {
            let clipboard = config.clipboard.map(|source| {
                let sink: Arc<dyn ClipSink> = Arc::new(ClipTo(me.clone()));
                Arc::new(Clipboard::new(source, sink))
            });
            let menus = config.menus.map(|source| {
                let sink: Arc<dyn MenuSink> = Arc::new(MenusTo(me.clone()));
                Menus::new(source, sink, clipboard.clone())
            });
            let saver = config.settings.zip(current).map(|(start, current)| {
                let me = me.clone();
                SettingsDisk::start(
                    start,
                    current,
                    out.clone(),
                    Box::new(move |event| {
                        if let Some(inner) = me.upgrade() {
                            inner.settings_event(event);
                        }
                    }),
                )
            });
            let look = config.berth.map(|berth| {
                let me = me.clone();
                crate::look::LookWatch::start(
                    berth,
                    out.clone(),
                    // (heard only once the hub is built: before, `false`, and it is sent
                    // again; taken as seen, the first look would be lost to the session)
                    Box::new(move |event| match me.upgrade() {
                        Some(inner) => {
                            inner.look_event(event);
                            true
                        }
                        None => false,
                    }),
                )
            });
            Inner {
                look,
                core: Mutex::new(core),
                lister: Lister::new(listed),
                results,
                remote: remote.clone(),
                scratch,
                journals: journals.clone(),
                archives: config.archives,
                sizer: Sizer::new(config.sizes),
                editions: config.watch.clone(),
                edition_watches: Mutex::default(),
                watcher: config.watch.map(|source| {
                    let sink: Arc<dyn WatchSink> = Arc::new(WatchTo(me.clone()));
                    Watcher::new(source, sink)
                }),
                ops: ops_source.map(|source| {
                    let sink: Arc<dyn OpSink> = Arc::new(OpsTo(me.clone()));
                    let ops = Operations::new(source, sink);
                    ops.set_copies(copies);
                    ops
                }),
                clipboard,
                menus,
                previews: config.previews.map(|source| {
                    let sink: Arc<dyn PreviewSink> = Arc::new(PreviewTo(me.clone()));
                    // (a server's files through their sessions: PR 8)
                    let source: Arc<dyn PreviewSource> = match &remote {
                        Some(dirs) => Arc::new(crate::remote_preview::RemotePreview::new(
                            source,
                            dirs.clone(),
                        )),
                        None => source,
                    };
                    Previews::new(source, sink)
                }),
                kept,
                tags,
                kept_olds,
                ticking: Mutex::new(false),
                quitting: AtomicBool::new(false),
                out,
                pacer: pacer.clone(),
                saver,
                trace: config.trace.then(|| Trace::new(config.started)),
                icons: config.icons,
                listed: Mutex::default(),
                queue: Mutex::new(Some(send)),
                tries: Mutex::default(),
                sorts: Mutex::default(),
                sorts_run: AtomicUsize::new(0),
                search: Mutex::new(SearchSlot {
                    start: config.search,
                    ..SearchSlot::default()
                }),
                facts: config.facts,
                git: config.git,
                facts_delivered: AtomicUsize::new(0),
                finder: config.finder,
                measurer: config.measurer,
                find_runs: Arc::default(),
                dirs,
                comparing: Mutex::default(),
                reading_files: Mutex::default(),
                me: me.clone(),
            }
        });
        let weak = Arc::downgrade(&inner);
        let _ = std::thread::Builder::new()
            .name("hold-publish".into())
            .spawn(move || publish_loop(&pacer, &weak));
        // the kept sizes are read first, on the intents' thread: before any listing ends
        if let (Some(path), Some(queue)) = (kept_path, lock(&inner.queue).as_ref()) {
            let _ = queue.send(Box::new(move |inner: &Inner| {
                let (table, note) = hold_core::sizes_cache::load(&path);
                if let Some(note) = note {
                    inner.out.log(&note);
                }
                inner.apply_intent(move |core| core.set_kept(table));
            }));
        }
        // and the tags, as read: nothing to write until they change
        if let (Some(path), Some(queue)) = (tags_path, lock(&inner.queue).as_ref()) {
            let _ = queue.send(Box::new(move |inner: &Inner| {
                let (tags, note) = hold_core::tags::load(&path);
                if let Some(note) = note {
                    inner.out.log(&note);
                }
                inner.apply_intent(move |core| {
                    core.set_tags(tags);
                    Effects::default()
                });
            }));
        }
        // and the old files kept on servers (PR 8b3)
        if let (Some(path), Some(queue)) = (olds_path, lock(&inner.queue).as_ref()) {
            let _ = queue.send(Box::new(move |inner: &Inner| {
                let (list, note) = hold_core::kept_olds::load(&path);
                if let Some(note) = note {
                    inner.out.log(&note);
                }
                inner.apply_intent(move |core| {
                    core.set_kept_olds(list);
                    Effects::default()
                });
            }));
        }
        // the copies an earlier Hold left cut off (lot 8)
        if let Some(ops) = &inner.ops {
            ops.find_interrupted();
            // and the editions of F4 it kept (PR 8b2)
            ops.find_unsent();
        }
        let weak = Arc::downgrade(&inner);
        let _ = std::thread::Builder::new()
            .name("hold-intents".into())
            .spawn(move || {
                for task in tasks {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    task(&inner);
                }
            });
        Self { inner }
    }

    /// Queues an intent: the `hold-intents` thread runs it on the state after those sent
    /// before it, then does what it asks once the lock is released, and publishes. Returns
    /// at once.
    pub fn intent(&self, f: impl FnOnce(&mut Core) -> Effects + Send + 'static) {
        self.inner.intent(f);
    }

    /// Queues an intent and waits until it is applied, with those sent before it. Never call
    /// it from an intent.
    pub fn intent_wait(&self, f: impl FnOnce(&mut Core) -> Effects + Send + 'static) {
        let (done, applied) = mpsc::channel();
        self.inner.enqueue(move |inner| {
            inner.apply_intent(f);
            let _ = done.send(());
        });
        let _ = applied.recv();
    }

    /// The hub for a service that may outlive it ([`crate::agents::Agents`]).
    pub fn handle(&self) -> HubHandle {
        HubHandle(self.inner.me.clone())
    }

    /// How many sorts ran since the hub started.
    pub fn sorts_run(&self) -> usize {
        self.inner.sorts_run.load(Ordering::SeqCst)
    }

    /// The snapshot now, for a view's first paint.
    pub fn snapshot(&self) -> Snapshot {
        self.inner.snapshot()
    }

    /// The colour tags' names, in the menu's order, for Paramètres › Affichage (lot 8): asked
    /// by the view, never in the snapshot.
    pub fn tag_names(&self) -> [String; 6] {
        lock(&self.inner.core).tags().names()
    }

    /// The tagged paths `exists` does not find: « N étiquettes sur des fichiers introuvables ».
    /// The paths are read under the state's lock, the disk is asked after it: never call it on
    /// the window's thread.
    pub fn tag_orphans(&self, exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
        let paths = lock(&self.inner.core).tags().paths();
        paths.into_iter().filter(|p| !exists(p)).collect()
    }

    /// « Les retirer »: the tags of the paths `exists` does not find are forgotten; how many.
    /// Blocks on the disk: never on the window's thread.
    pub fn tag_forget_orphans(&self, exists: impl Fn(&Path) -> bool) -> usize {
        let gone = self.tag_orphans(exists);
        let n = gone.len();
        if n > 0 {
            self.intent(move |core| core.tags_forget(&gone));
        }
        n
    }

    /// The preview's text and pictures, for the `preview_text` command and the `hold-view`
    /// protocol.
    pub fn previews(&self) -> Option<&Previews> {
        self.inner.previews.as_ref()
    }

    /// The settings as they are now (the window's place among them).
    pub fn settings(&self) -> Settings {
        lock(&self.inner.core).settings()
    }

    /// Whether agents may connect now ([`Core::agents_may_connect`]): never while an update of Hold is
    /// being installed.
    pub fn agents_may_connect(&self) -> bool {
        let core = lock(&self.inner.core);
        core.agents_may_connect() && !core.installing()
    }

    /// Whether an operation is under way, so that quitting asks first
    /// ([`Core::has_unfinished_ops`]).
    pub fn has_unfinished_ops(&self) -> bool {
        lock(&self.inner.core).has_unfinished_ops()
    }

    /// Whether quitting asked something: « Des copies sont en cours » or the question at
    /// closing (PR 8b3), which a minimized window must show.
    pub fn quit_asks(&self) -> bool {
        let core = lock(&self.inner.core);
        core.has_unfinished_ops() || core.closing_asked()
    }

    /// Whether no operation nor question is under way ([`Core::at_rest`]).
    pub fn at_rest(&self) -> bool {
        lock(&self.inner.core).at_rest()
    }

    /// A page of rows (see [`Core::rows`]); the files of its icon keys go to the icon
    /// service once the lock is released.
    ///
    /// # Errors
    ///
    /// [`Refusal::Stale`] for a generation no longer the tab's.
    pub fn rows(
        &self,
        tab: TabId,
        generation: u64,
        start: u32,
        count: u32,
    ) -> Result<RowsPage, Refusal> {
        let page = lock(&self.inner.core).rows(tab, generation, start, count)?;
        if let Some(icons) = &self.inner.icons {
            icons.learn(&page.paths);
        }
        Ok(page)
    }

    /// What a combination given to an action would do (Paramètres › Raccourcis clavier),
    /// read under the lock: nothing changes, no disk.
    pub fn keymap_try(
        &self,
        action: hold_core::keymap::Action,
        slot: u8,
        keys: &str,
    ) -> hold_core::keymap::KeyTry {
        lock(&self.inner.core).keymap_try(action, slot, keys)
    }

    /// Lines of Ctrl M's window `id` (lot 8), read under the lock: nothing changes, no disk.
    pub fn multi_rename_lines(
        &self,
        id: u64,
        start: usize,
        count: usize,
    ) -> Option<hold_core::state::RenameLines> {
        lock(&self.inner.core).multi_rename_lines(id, start, count)
    }

    /// Lines of « Comparer les dossiers » `id` (lot 8), read under the lock: nothing changes,
    /// no disk.
    pub fn compare_lines(&self, id: u64, start: usize, count: usize) -> Option<CompareLines> {
        lock(&self.inner.core).compare_lines(id, start, count)
    }

    /// Rows of « Comparer deux fichiers » `id` (lot 8, PR 34, decision 243), read under the
    /// lock: nothing changes, no disk.
    pub fn compare_files_lines(
        &self,
        id: u64,
        start: usize,
        count: usize,
    ) -> Option<hold_core::state::CompareFilesLines> {
        lock(&self.inner.core).compare_files_lines(id, start, count)
    }

    /// « Enregistrer » `side` of « Comparer deux fichiers » `id` (decision 240): written off the
    /// lock, then the screen told, before the answer. Not for the window's thread.
    pub fn compare_files_save(
        &self,
        id: u64,
        side: hold_core::state::FileSide,
        force: bool,
    ) -> hold_core::state::CompareFilesSaved {
        self.compare_files_save_in(id, side, force, &crate::compare_files::RecycleBin)
    }

    pub(crate) fn compare_files_save_in(
        &self,
        id: u64,
        side: hold_core::state::FileSide,
        force: bool,
        bin: &dyn crate::compare_files::Bin,
    ) -> hold_core::state::CompareFilesSaved {
        let closed = || hold_core::state::CompareFilesSaved::Refused {
            reason: hold_core::state::SAVE_CLOSED.into(),
        };
        // (in the intents' queue, after those sent before it: a key typed just before Ctrl S is
        // in the text written)
        let (job, gave_job) = mpsc::channel();
        self.intent_wait(move |core| {
            let _ = job.send(core.compare_files_save_job(id, side, force));
            Effects::default()
        });
        let job = match gave_job.recv() {
            Ok(Ok(job)) => job,
            Ok(Err(answer)) => return answer,
            Err(_) => return closed(),
        };
        let written = crate::compare_files::save(&job, bin);
        let (answer, gave) = mpsc::channel();
        self.intent_wait(move |core| {
            let _ = answer.send(core.on_compare_files_saved(id, side, job.text, written));
            Effects::default()
        });
        gave.recv().unwrap_or_else(|_| closed())
    }

    /// Les doublons of the measure open (lot 8, PR 20), read under the lock: nothing changes,
    /// no disk. Nothing calls it before the front of PR 21.
    pub fn duplicates_view(&self) -> Option<hold_core::state::DuplicatesView> {
        lock(&self.inner.core).duplicates_view()
    }

    /// Tab in the command line: the lines `text` completes to, read from the active tab's
    /// listing under the lock (no disk).
    pub fn complete(&self, text: &str) -> Vec<String> {
        lock(&self.inner.core).complete(text)
    }

    /// The question before removing connection `id` (decision 42), read under the lock; `None`
    /// for a connection gone.
    pub fn connection_delete_question(
        &self,
        id: hold_core::remote::ConnectionId,
    ) -> Option<String> {
        lock(&self.inner.core).connection_delete_question(id)
    }

    /// The box of that question for an SMB connection, read under the lock; `None` for another
    /// kind, or a connection gone.
    pub fn connection_delete_forget(&self, id: hold_core::remote::ConnectionId) -> Option<String> {
        lock(&self.inner.core).connection_delete_forget(id)
    }

    /// The account Windows keeps a password for, for the server of `draft`'s share (PR 5, A):
    /// what the form's box « Oublier le mot de passe de nas retenu par Windows » names, read
    /// under the lock; `None` when there is no box.
    pub fn connection_server_kept(&self, draft: &hold_core::remote::Connection) -> Option<String> {
        lock(&self.inner.core).connection_server_kept(draft)
    }

    /// Connection `id` as `settings.json` writes it, for Paramètres › Connexions' form, read
    /// after the changes already queued (its folder's new name, left by the click that opens
    /// the page); `None` for a connection gone. Never a secret. Waits for the queue: never on
    /// the window's thread.
    pub fn connection_form(
        &self,
        id: hold_core::remote::ConnectionId,
    ) -> Option<serde_json::Value> {
        self.ask(move |core| (core.connection_form(id), Effects::default()))?
    }

    /// Which way `draft`, a connection's form, goes, read under the lock.
    pub fn connection_route(
        &self,
        draft: &hold_core::remote::Connection,
    ) -> hold_core::state::RouteView {
        lock(&self.inner.core).connection_route(draft)
    }

    /// Which way `draft`, a bastion's form, is reached, read under the lock.
    pub fn bastion_route(
        &self,
        draft: &hold_core::state::BastionDraft,
    ) -> hold_core::state::RouteView {
        lock(&self.inner.core).bastion_route(draft)
    }

    /// Bastion `id` for its form, its key read once the lock is released; `None` for a bastion
    /// gone. Never a secret. Blocks on the disk: never on the window's thread.
    pub fn bastion_form(&self, id: hold_core::remote::BastionId) -> Option<serde_json::Value> {
        let form = lock(&self.inner.core).bastion_form(id)?;
        Some(form.read())
    }

    /// What « Supprimer… » shows for bastion `id`, read under the lock; `None` for a bastion
    /// gone.
    pub fn bastion_delete_question(
        &self,
        id: hold_core::remote::BastionId,
    ) -> Option<hold_core::state::BastionDelete> {
        lock(&self.inner.core).bastion_delete_question(id)
    }

    /// « Ajouter » a bastion: saved, then `settings.json` written at once, as
    /// [`connection_create`](Self::connection_create). Blocks on the disk: never on the
    /// window's thread.
    pub fn bastion_create(
        &self,
        draft: hold_core::state::BastionDraft,
        typed: Option<hold_core::remote::Secret>,
    ) -> Option<hold_core::state::BastionAnswer> {
        let answer = self.ask(move |core| core.bastion_create(draft, typed))?;
        if answer.id.is_some() {
            self.settings_save_now();
        }
        Some(answer)
    }

    /// A bastion made from its address alone: added and written as [`Self::bastion_create`].
    pub fn bastion_create_from(&self, address: String) -> Option<hold_core::state::BastionAnswer> {
        let answer =
            self.ask(move |core| (core.bastion_create_from(&address), Effects::default()))?;
        if answer.id.is_some() {
            self.settings_save_now();
        }
        Some(answer)
    }

    /// An intent that answers: queued after those sent before it, applied, and its answer
    /// given back once it is. `None` if the hub went meanwhile. Never call it from an intent.
    pub fn ask<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Core) -> (T, Effects) + Send + 'static,
    ) -> Option<T> {
        let (done, answer) = mpsc::channel();
        self.inner.enqueue(move |inner| {
            // (the answer goes once the intent is applied, its settings offered to the writer
            // among it: « Créer » then writes them at once, without a race with the offer)
            let mut out = None;
            inner.apply_intent(|core| {
                let (answer, fx) = f(core);
                out = Some(answer);
                fx
            });
            if let Some(out) = out {
                let _ = done.send(out);
            }
        });
        answer.recv().ok()
    }

    /// « Créer » in Paramètres › Connexions: the connection saved, then `settings.json`
    /// written at once, on this thread (review-qa2, PR 2b: a reading of the file changed
    /// outside Hold before the settings thread's write would lose it). Blocks on the disk:
    /// never on the window's thread.
    pub fn connection_create(
        &self,
        draft: hold_core::remote::Connection,
        password: Option<hold_core::remote::Secret>,
        forget_server: bool,
    ) -> Option<hold_core::state::FormAnswer> {
        let answer =
            self.ask(move |core| core.connection_create_form(draft, password, forget_server))?;
        if answer.id.is_some() {
            self.settings_save_now();
        }
        Some(answer)
    }

    /// The commands run, the most recent first.
    pub fn command_history(&self) -> Vec<String> {
        lock(&self.inner.core).command_history()
    }

    /// The command of a program of the toolbar being written, as it would run now: read under the
    /// lock, no disk.
    pub fn shortcut_preview(&self, program: &Program) -> ShortcutPreview {
        lock(&self.inner.core).shortcut_preview(program)
    }

    /// What the drag picture says while `items` hover tab `tab` (or `into`, a folder of its
    /// list or of the sidebar) with `keys` held (lot 8): read under the lock, no disk.
    pub fn drop_hint(
        &self,
        tab: TabId,
        into: Option<PathBuf>,
        items: &[PathBuf],
        keys: hold_core::dnd::DropKeys,
    ) -> hold_core::state::DropHint {
        lock(&self.inner.core).drop_hint(tab, into, items, keys)
    }

    /// What the drag picture says while a text or a picture without files (a browser's) hovers
    /// tab `tab`, or `into` (decision 213): read under the lock, no disk.
    pub fn content_hint(&self, tab: TabId, into: Option<PathBuf>) -> hold_core::state::DropHint {
        lock(&self.inner.core).content_hint(tab, into)
    }

    /// The paths a drag pressed on row `row` of tab `tab`'s list drawn at `generation` takes
    /// out of Hold (lot 8): read under the lock, no disk.
    pub fn drag_paths(&self, tab: TabId, generation: u64, row: u32) -> Vec<PathBuf> {
        lock(&self.inner.core).drag_paths(tab, generation, row)
    }

    /// The folder a drag hovering row `row` of tab `tab`'s list drawn at `generation` would
    /// drop into (lot 8): read under the lock, no disk.
    pub fn row_folder(&self, tab: TabId, generation: u64, row: u32) -> Option<PathBuf> {
        lock(&self.inner.core).row_folder(tab, generation, row)
    }

    /// `paths` dropped onto tab `tab` (or `into`) with `keys` held (lot 8): which of them are
    /// folders is read on a thread of its own ([`Outside::is_dir`], the disk may be slow), then
    /// the state starts the copy or the move. Returns at once.
    pub fn drop_files(
        &self,
        tab: TabId,
        into: Option<PathBuf>,
        paths: Vec<PathBuf>,
        keys: hold_core::dnd::DropKeys,
    ) {
        let me = self.inner.me.clone();
        let out = self.inner.out.clone();
        let _ = std::thread::Builder::new()
            .name("hold-drop".into())
            .spawn(move || {
                let items: Vec<(PathBuf, bool)> = paths
                    .into_iter()
                    .map(|p| {
                        let dir = out.is_dir(&p);
                        (p, dir)
                    })
                    .collect();
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| core.on_drop(tab, into, items, keys));
                }
            });
    }

    /// A text or a picture dropped onto tab `tab`, or `into`, from a program that gives no
    /// files (a browser: decision 212): written as Ctrl V writes it.
    pub fn drop_content(&self, tab: TabId, into: Option<PathBuf>, content: Pasted) {
        let at_ms = crate::clip::now_ms();
        self.intent(move |core| core.on_dropped_content(tab, into, content, at_ms));
    }

    /// Where the drives go: into the state, then a snapshot.
    pub fn drives_sink(&self) -> Arc<dyn DrivesSink> {
        Arc::new(DrivesTo(self.inner.me.clone()))
    }

    /// Whether Hold was told to quit (Alt F4, « Quitter quand même », the window's close
    /// with no operation under way): the window's close then goes through.
    pub fn quitting(&self) -> bool {
        self.inner.quitting.load(Ordering::SeqCst)
    }

    /// « Montrer » in the « Agents » panel: a tab shows what operation `id` made, or the folder it
    /// worked in; both gone, the alert line says so. Reads the disk: never on the window's thread
    /// nor from an intent.
    pub fn agent_show(&self, id: OpId) {
        let shown = lock(&self.inner.core).agent_to_show(id);
        let (Some(shown), Some(ops)) = (shown, &self.inner.ops) else {
            return;
        };
        let request = ops.still_there(shown.made, shown.place);
        self.intent(move |core| match request {
            Some(request) => core.open_request(request),
            None => core.agent_nothing_to_show(),
        });
    }

    /// Cancels every operation under way and waits for their threads, at most `limit`:
    /// before Hold exits, so that each ends between two chunks (a replace keeps the old
    /// file, a new one that is not whole goes). None starts from then on. Returns whether all ended.
    /// Never on the window's thread, but for the end of the Windows session.
    pub fn close_ops(&self, limit: Duration) -> bool {
        self.inner.ops.as_ref().is_none_or(|ops| ops.close(limit))
    }

    /// Hold does not exit after all: operations start again.
    pub fn reopen_ops(&self) {
        if let Some(ops) = &self.inner.ops {
            ops.reopen();
        }
    }

    /// Stops the name index as Hold exits: it saves what changed (this may block on the
    /// disk: never on the window's thread). Once only; an index not started yet never starts.
    pub fn stop_search(&self) {
        let service = {
            let mut slot = lock(&self.inner.search);
            if slot.stopped {
                return;
            }
            slot.stopped = true;
            slot.start = None;
            slot.service.take()
        };
        if let Some(service) = service {
            service.stop();
        }
    }

    /// Réessayer (« Les réglages ne peuvent pas être enregistrés »): the settings saved now,
    /// on this thread, without waiting for the settings thread's next round. Blocks on the
    /// disk: never on the window's thread. `true` when nothing waits any more (and when Hold
    /// keeps no settings file).
    pub fn settings_save_now(&self) -> bool {
        self.inner.saver.as_ref().is_none_or(SettingsDisk::save_now)
    }

    /// The settings file, when Hold keeps one (« Ouvrir le dossier »).
    pub fn settings_path(&self) -> Option<std::path::PathBuf> {
        self.inner.saver.as_ref().map(|s| s.path().to_path_buf())
    }

    /// Writes the settings now if they changed since the last write, and waits for it:
    /// before Hold exits. The intents sent before are applied first. Blocks on the disk:
    /// never on the window's thread.
    pub fn flush(&self) {
        self.intent_wait(|_| Effects::default());
        if let Some(saver) = &self.inner.saver {
            saver.flush();
        }
        if let Some((writer, _)) = &self.inner.kept {
            writer.flush();
        }
        if let Some((writer, _)) = &self.inner.tags {
            writer.flush();
        }
        self.inner.out.disconnect();
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        if let Some(ops) = &self.inner.ops {
            ops.cancel_all();
        }
        self.inner.pacer.stop();
        self.inner.stop_comparing();
        self.inner.stop_reading_files();
        lock(&self.inner.queue).take();
    }
}

/// The hub, held without keeping it alive: once it is gone, every call does nothing and gives
/// `None`.
#[derive(Clone)]
pub struct HubHandle(Weak<Inner>);

impl HubHandle {
    /// Reads the state under its lock: `f` must be short, and touch neither disk nor network.
    pub(crate) fn read<T>(&self, f: impl FnOnce(&Core) -> T) -> Option<T> {
        let inner = self.0.upgrade()?;
        let core = lock(&inner.core);
        Some(f(&core))
    }

    /// Whether Hold was told to quit ([`Hub::quitting`]), or the hub is gone.
    pub(crate) fn quitting(&self) -> bool {
        let inner = self.0.upgrade();
        inner.is_none_or(|inner| inner.quitting.load(Ordering::SeqCst))
    }

    /// Queues an intent, as [`Hub::intent`].
    pub(crate) fn intent(&self, f: impl FnOnce(&mut Core) -> Effects + Send + 'static) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(f);
        }
    }

    /// Queues an intent and waits until it is applied, as [`Hub::intent_wait`]; gives what `f`
    /// gives beside its effects.
    pub(crate) fn intent_wait<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Core) -> (T, Effects) + Send + 'static,
    ) -> Option<T> {
        let (done, applied) = mpsc::channel();
        // (the hub is let go before the wait: if it goes, `done` goes with the queue)
        self.0.upgrade()?.enqueue(move |inner| {
            let mut given = None;
            inner.apply_intent(|core| {
                let (value, fx) = f(core);
                given = Some(value);
                fx
            });
            if let Some(value) = given {
                let _ = done.send(value);
            }
        });
        applied.recv().ok()
    }

    /// Whether `path` is a folder ([`Outside::is_dir`]). Blocks on the disk.
    pub(crate) fn is_dir(&self, path: &Path) -> Option<bool> {
        let out = self.0.upgrade()?.out.clone();
        Some(out.is_dir(path))
    }
}

impl Inner {
    fn enqueue(&self, task: impl FnOnce(&Inner) + Send + 'static) {
        if let Some(queue) = lock(&self.queue).as_ref() {
            let _ = queue.send(Box::new(task));
        }
    }

    fn intent(&self, f: impl FnOnce(&mut Core) -> Effects + Send + 'static) {
        self.enqueue(move |inner| inner.apply_intent(f));
    }

    /// The settings file changed outside Hold: its settings go to the state as an intent,
    /// in order with the window's changes.
    fn settings_event(&self, event: FileEvent) {
        match event {
            FileEvent::Reloaded { before, read } => {
                let read = *read;
                // (the writer waits until the state has applied it and offered its settings
                // with it: those offered before were made without the file's change)
                self.enqueue(move |inner| {
                    inner.apply_intent(move |core| {
                        core.reload_settings(before.map(|b| *b), read.settings, read.notes)
                    });
                    if let Some(saver) = &inner.saver {
                        saver.reload_applied();
                    }
                });
            }
            FileEvent::Broken(reason) => self.intent(move |core| {
                core.settings_file_changed(SettingsFile::Broken { reason });
                Effects::default()
            }),
            FileEvent::NotSaved(reason) => self.intent(move |core| {
                core.settings_save_failed(reason);
                Effects::default()
            }),
            FileEvent::Saved => self.intent(|core| {
                core.settings_saved();
                Effects::default()
            }),
        }
    }

    /// Berth's settings, Windows' accent or the terminals, found by `hold-look`.
    fn look_event(&self, event: crate::look::LookEvent) {
        match event {
            crate::look::LookEvent::Look {
                berth,
                windows_accent,
            } => self.intent(move |core| core.set_look(berth, windows_accent)),
            crate::look::LookEvent::Terminals(installed) => {
                self.intent(move |core| core.set_terminals(installed));
            }
        }
    }

    /// An intent, on the `hold-intents` thread.
    fn apply_intent(&self, f: impl FnOnce(&mut Core) -> Effects) {
        let asked = Instant::now();
        let (fx, watches, in_archives, forget) = self.change(f);
        if let Some(archives) = &self.archives {
            archives.in_use(in_archives);
            // (« Jamais retenus »: when nothing uses an archive any more; and at once when the
            // setting turns to it with nothing in use)
            if forget {
                archives.forget_passwords();
            }
        }
        // (the watches first: a change made as a listing starts is then not missed)
        self.watch(watches);
        self.apply(fx);
        self.pacer.request(asked);
    }

    /// Changes the state under its lock, and offers its settings to the writer there: the
    /// offer does no I/O, and offers so made follow the changes' order. Gives the folders to
    /// watch now too, when there is a watch service, and whether a tab is inside an archive.
    fn change(
        &self,
        f: impl FnOnce(&mut Core) -> Effects,
    ) -> (Effects, Option<Vec<WatchJob>>, bool, bool) {
        let mut core = lock(&self.core);
        let mut fx = f(&mut core);
        core.agent_question_covered();
        // (what launches of `hold.exe` asked while the window this closed was open)
        fx.merge(core.take_waiting_requests());
        self.offer_preview(&mut fx);
        if let Some(saver) = &self.saver {
            saver.offer(core.settings());
        }
        if let Some((writer, offered)) = &self.kept {
            let mut offered = lock(offered);
            if core.kept_revision() != *offered {
                *offered = core.kept_revision();
                writer.offer(core.kept_entries());
            }
        }
        if let Some((writer, offered)) = &self.tags {
            let mut offered = lock(offered);
            if core.tags_revision() != *offered {
                *offered = core.tags_revision();
                writer.offer(core.tags_json());
            }
        }
        if let Some((writer, offered)) = &self.kept_olds {
            let mut offered = lock(offered);
            if core.kept_olds_revision() != *offered && core.kept_olds_writable() {
                *offered = core.kept_olds_revision();
                writer.offer(core.kept_olds_json());
            }
        }
        let watches = self.watcher.is_some().then(|| core.watches());
        (fx, watches, core.in_archives(), core.forgets_passwords())
    }

    /// Hands the preview to read, or the stop, to its service, under the state's lock: a stop
    /// has no token to tell its place among the requests. The service only notes it.
    fn offer_preview(&self, fx: &mut Effects) {
        if let (Some(previews), Some(job)) = (&self.previews, fx.preview.take()) {
            previews.show(job);
        }
    }

    /// The snapshot now. The files of the icons it shows (the preview's, the toolbar's) go to
    /// the icon service before anyone can ask for them.
    fn snapshot(&self) -> Snapshot {
        let (snapshot, shown) = {
            let core = lock(&self.core);
            let mut shown = core.shortcut_icons();
            shown.extend(core.preview_icon());
            (core.snapshot(), shown)
        };
        if let (Some(icons), false) = (&self.icons, shown.is_empty()) {
            icons.learn(&shown);
        }
        snapshot
    }

    /// Hands the folders to watch to the watch service, once the lock is released.
    fn watch(&self, watches: Option<Vec<WatchJob>>) {
        if let (Some(watcher), Some(watches)) = (&self.watcher, watches) {
            watcher.set(&watches);
        }
    }

    fn apply(&self, fx: Effects) {
        self.operations(&fx);
        self.searching(
            fx.search,
            (fx.index_roots, fx.index_excluded),
            fx.index_retry,
        );
        self.searching_here(fx.here_stop, fx.here);
        self.comparing(fx.compare_stop, fx.compare);
        self.reading_files(fx.compare_files_stop, fx.compare_files);
        self.read_facts(fx.search_facts);
        self.finding(fx.find_stop, fx.find);
        for job in fx.result_facts {
            lock(&self.find_runs).insert(job.tab, job.run);
            self.read_result_facts(job.tab, job.run, job.paths);
        }
        for job in fx.result_checks {
            self.check_results(job.tab, job.run, job.paths);
        }
        // (before the listings that read them)
        for store in fx.results {
            self.results.keep(store);
        }
        // (the sessions before the listings that go through them)
        for (id, attempt) in fx.disconnect {
            if let Some(remote) = &self.remote {
                remote.close(id, attempt);
            }
        }
        for job in fx.connect {
            self.open_session(job);
        }
        for job in fx.probe_names {
            self.ask_names(job);
        }
        for job in fx.test {
            self.try_connection(job);
        }
        for job in fx.test_bastion {
            self.try_bastion(job);
        }
        for tab in fx.cancel {
            self.lister.cancel(tab);
        }
        for job in fx.list {
            self.start(job);
        }
        for job in fx.resort {
            if !self.lister.resort(
                job.tab,
                job.from,
                job.generation,
                job.sort,
                job.filter.clone(),
            ) {
                // the listing was over already: list again with the new sort
                self.start(job.list());
            }
        }
        for job in fx.sort {
            self.sort(job);
        }
        for tab in fx.cancel_sizes {
            self.sizer.cancel(tab);
        }
        for job in fx.sizes {
            let sink: Arc<dyn SizeSink> = Arc::new(SizesTo(self.me.clone()));
            self.sizer
                .start(job.tab, job.epoch, job.walk, job.path, sink);
        }
        if let (Some(measurer), Some(token)) = (&self.measurer, fx.stop_disk_usage) {
            measurer.stop(token);
        }
        if let (Some(measurer), Some(job)) = (&self.measurer, fx.disk_usage) {
            let sink: Arc<dyn UsageSink> = Arc::new(UsageTo(self.me.clone()));
            measurer.start(job.token, job.root, sink);
        }
        if let Some(job) = fx.usage_there {
            // (a thread of its own: a share that does not answer holds nothing else)
            let me = self.me.clone();
            let _ = std::thread::Builder::new()
                .name("hold-usage-there".into())
                .spawn(move || {
                    let there = crate::disk_usage::still_there(&job.path);
                    if let Some(inner) = me.upgrade() {
                        inner.intent(move |core| core.on_usage_there(job.check, there));
                    }
                });
        }
        if let (Some(measurer), Some(token)) = (&self.measurer, fx.stop_duplicates) {
            measurer.stop_duplicates(token);
        }
        if let (Some(measurer), Some(job)) = (&self.measurer, fx.duplicates) {
            let sink: Arc<dyn DupSink> = Arc::new(DupsTo(self.me.clone()));
            measurer.find_duplicates(job, sink);
        }
        if let Some(source) = &self.git {
            // (one run at a time per tab, the core says when; each on a thread of its own)
            for job in fx.git {
                let me = self.me.clone();
                let source = source.clone();
                let (tab, epoch) = (job.tab, job.epoch);
                let started =
                    std::thread::Builder::new()
                        .name("hold-git".into())
                        .spawn(move || {
                            let outcome = source.status(&job.dir);
                            if let Some(inner) = me.upgrade() {
                                inner.intent(move |core| core.on_git(job.tab, job.epoch, outcome));
                            }
                        });
                // (no thread: the run is over, with nothing found, or the tab would wait for
                // it until another folder or Ctrl R)
                if started.is_err() {
                    self.intent(move |core| {
                        core.on_git(tab, epoch, hold_core::git::Outcome::Nothing)
                    });
                }
            }
        }
        for job in fx.open {
            let me = self.me.clone();
            let out = self.out.clone();
            let _ = std::thread::Builder::new()
                .name("hold-open".into())
                .spawn(move || {
                    if let Err(failure) = out.open(&job.path, job.from_archive)
                        && let Some(inner) = me.upgrade()
                    {
                        inner.intent(move |core| {
                            core.on_open_failed(job.tab, &job.name, &failure);
                            Effects::default()
                        });
                    }
                });
        }
        for job in fx.look {
            self.look(job);
        }
        for ask in fx.password_stops {
            self.stop_try(ask);
        }
        for job in fx.passwords {
            self.unlock(job);
        }
        for job in fx.accounts {
            self.connect(job);
        }
        for job in fx.letters {
            self.map_letter(job);
        }
        for server in fx.close_servers {
            self.close_server(server);
        }
        for job in fx.commands {
            self.command(job);
        }
        for copy in fx.watch_editions {
            self.watch_edition(copy);
        }
        for job in fx.edit {
            self.edit(job);
        }
        if let Some(job) = fx.terminal {
            self.terminal(job);
        }
        if fx.find_terminals
            && let Some(look) = &self.look
        {
            look.find_terminals();
        }
        if fx.open_settings {
            self.out.open_settings();
        }
        if fx.agents {
            self.out.agents_changed();
        }
        if let Some(job) = fx.favorite_check {
            self.check_favorites(job);
        }
        if let Some(job) = fx.shortcut_check {
            self.check_shortcuts(job);
        }
        for job in fx.keymap_files {
            self.keymap_file(job);
        }
        if let Some(clipboard) = &self.clipboard {
            for job in fx.clip {
                clipboard.run(job);
            }
        }
        if let Some(menus) = &self.menus {
            for job in fx.menus {
                menus.show(job);
            }
            for job in fx.properties {
                menus.properties(job);
            }
        }
        if fx.install {
            self.out.install_update();
        }
        if fx.quit {
            self.quitting.store(true, Ordering::SeqCst);
            if let Some(ops) = &self.ops {
                ops.cancel_all();
            }
            if let Some(saver) = &self.saver {
                saver.flush();
            }
            if let Some((writer, _)) = &self.kept {
                writer.flush();
            }
            if let Some((writer, _)) = &self.tags {
                writer.flush();
            }
            if let Some((writer, _)) = &self.kept_olds {
                writer.flush();
            }
            self.out.quit();
        }
    }

    /// Hands the operations' effects to the service: operations to start, those the queue
    /// lets run, pauses, resumes, cancels, answers, and the checks of the recycle bin, of a
    /// destination and of a rename's name in a results tab.
    fn operations(&self, fx: &Effects) {
        let Some(ops) = &self.ops else {
            return;
        };
        if let Some(copies) = fx.copies {
            ops.set_copies(copies);
        }
        for job in &fx.ops {
            ops.start(job.clone());
        }
        for &id in &fx.op_run {
            ops.run(id);
        }
        for &(id, control) in &fx.op_control {
            ops.control(id, control);
        }
        for (id, answer) in &fx.op_answers {
            ops.answer(*id, answer.clone());
        }
        for job in &fx.bin_checks {
            ops.check_bin(job.clone());
        }
        for journal in &fx.cut_discard {
            ops.discard(journal.clone());
        }
        for dir in &fx.unsent_settle {
            ops.settle_unsent(dir.clone());
        }

        for job in &fx.dest_checks {
            ops.check_dest(job.clone());
        }
        for job in &fx.rename_checks {
            ops.check_rename(job.clone());
        }
        for job in &fx.link_checks {
            ops.check_links(job.clone());
        }
        if !fx.ops.is_empty() {
            self.tick_on();
        }
    }

    /// Hands a search, the drives and folders the settings give and the retries to the name
    /// index; kept for it while it has not started. On the `hold-intents` thread, the lock
    /// released.
    fn searching(
        &self,
        job: Option<SearchJob>,
        (roots, excluded): (Option<IndexRoots>, Option<Vec<String>>),
        retry: Vec<char>,
    ) {
        if job.is_none() && roots.is_none() && excluded.is_none() && retry.is_empty() {
            return;
        }
        let service = {
            let mut slot = lock(&self.search);
            if slot.stopped {
                return;
            }
            match slot.service.clone() {
                Some(service) => service,
                None => {
                    if job.is_some() {
                        slot.job = job;
                    }
                    if roots.is_some() {
                        slot.roots = roots;
                    }
                    if excluded.is_some() {
                        slot.excluded = excluded;
                    }
                    slot.retry.extend(retry);
                    return;
                }
            }
        };
        if let Some(roots) = roots {
            service.set_roots(roots);
        }
        if let Some(excluded) = excluded {
            service.set_excluded(excluded);
        }
        for letter in retry {
            service.retry(letter);
        }
        if let Some(job) = job {
            service.search(job, self.answer());
        }
    }

    /// Ctrl F's search in the open folder: the one before stopped, then `job` started. On the
    /// `hold-intents` thread, the lock released.
    fn searching_here(&self, stop: bool, job: Option<HereJob>) {
        let Some(finder) = &self.finder else {
            return;
        };
        if stop {
            finder.stop(FIELD_TAB);
        }
        if let Some(job) = job {
            let sink: Arc<dyn FindSink> = Arc::new(HereTo {
                me: self.me.clone(),
                query: job.rule.name.clone(),
                pending: Mutex::default(),
            });
            finder.start(FIELD_TAB, job.token, job.rule, job.tz, sink);
        }
    }

    /// The comparison under way, if any, stops.
    fn stop_comparing(&self) {
        if let Some(cancel) = lock(&self.comparing).take() {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// « Comparer les dossiers » (lot 8): the comparison before stopped, then `job` started on
    /// a `hold-compare` thread; its batches and its end go to the state through the queue. On
    /// the `hold-intents` thread, the lock released.
    fn comparing(&self, stop: bool, job: Option<CompareJob>) {
        // (a new job takes the place of the one before, which the state no longer hears)
        if stop || job.is_some() {
            self.stop_comparing();
        }
        let Some(job) = job else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        *lock(&self.comparing) = Some(cancel.clone());
        let token = job.token;
        let me = self.me.clone();
        // (a server's folders are listed through its session, the others on the disk)
        let dirs = self.dirs.clone();
        let (remote, scratch) = (self.remote.clone(), self.scratch.clone());
        let spawned = std::thread::Builder::new()
            .name("hold-compare".into())
            .spawn(move || {
                let listed: &dyn DirSource = match &remote {
                    Some(remote) => &**remote,
                    None => &*dirs,
                };
                let servers = remote.as_deref().map(|dirs| crate::compare::Servers {
                    dirs,
                    scratch: &scratch,
                });
                crate::compare::run(listed, servers, &job, &cancel, &mut |event| {
                    // (the hub gone, nobody hears: the comparison stops)
                    let Some(inner) = me.upgrade() else {
                        cancel.store(true, Ordering::SeqCst);
                        return;
                    };
                    match event {
                        crate::compare::Event::Found { lines, seen } => {
                            inner.intent(move |core| core.on_compare_found(token, lines, seen));
                        }
                        crate::compare::Event::MinuteDates(side) => inner.intent(move |core| {
                            core.on_compare_minute_dates(token, side);
                            Effects::default()
                        }),
                        crate::compare::Event::Progress(progress) => inner.intent(move |core| {
                            core.on_compare_progress(token, progress);
                            Effects::default()
                        }),
                        crate::compare::Event::Done(end) => inner.intent(move |core| {
                            core.on_compare_done(token, end);
                            Effects::default()
                        }),
                    }
                });
            });
        if spawned.is_err() {
            // (else the window would say « Comparaison… » for ever)
            self.intent(move |core| {
                core.on_compare_done(
                    token,
                    CompareEnd {
                        cancelled: true,
                        ..CompareEnd::default()
                    },
                );
                Effects::default()
            });
        }
    }

    /// The reading of « Comparer deux fichiers » under way, if any, stops.
    fn stop_reading_files(&self) {
        if let Some(cancel) = lock(&self.reading_files).take() {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// « Comparer deux fichiers » (lot 8, PR 34): the reading before stopped, then `job` read
    /// on a `hold-compare-files` thread; what it read goes to the state through the queue. On
    /// the `hold-intents` thread, the lock released.
    fn reading_files(&self, stop: bool, job: Option<CompareFilesJob>) {
        if stop || job.is_some() {
            self.stop_reading_files();
        }
        let Some(job) = job else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        *lock(&self.reading_files) = Some(cancel.clone());
        let token = job.token;
        let me = self.me.clone();
        let (remote, scratch) = (self.remote.clone(), self.scratch.clone());
        let spawned = std::thread::Builder::new()
            .name("hold-compare-files".into())
            .spawn(move || {
                let servers = remote.as_deref().map(|dirs| crate::compare::Servers {
                    dirs,
                    scratch: &scratch,
                });
                let mut progress = |progress| {
                    if let Some(inner) = me.upgrade() {
                        inner.intent(move |core| {
                            core.on_compare_files_progress(token, progress);
                            Effects::default()
                        });
                    }
                };
                let read = crate::compare_files::read(&job, servers, &cancel, &mut progress);
                let Some(read) = read else {
                    return;
                };
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| {
                        core.on_compare_files_read(token, read);
                        Effects::default()
                    });
                }
            });
        if spawned.is_err() {
            // (else the screen would say it reads for ever)
            self.intent(move |core| {
                core.on_compare_files_read(
                    token,
                    FilesRead::Failed {
                        reason: words::NO_THREAD.into(),
                    },
                );
                Effects::default()
            });
        }
    }

    /// Where a search's answer goes: the state, through the queue.
    fn answer(&self) -> Box<dyn FnOnce(u64, Vec<Hit>) + Send> {
        let me = self.me.clone();
        Box::new(move |token, hits| {
            if let Some(inner) = me.upgrade() {
                inner.intent(move |core| core.on_search(token, hits));
            }
        })
    }

    /// Asks for the name index's start, once: after a snapshot went out.
    fn published(&self) {
        let mut slot = lock(&self.search);
        if slot.asked || slot.start.is_none() {
            return;
        }
        slot.asked = true;
        drop(slot);
        self.enqueue(Inner::start_search);
    }

    /// Starts the name index with the drives added by hand, tells it the drives known and what
    /// was asked before. On the `hold-intents` thread, the state's lock released.
    fn start_search(&self) {
        let (roots, excluded) = {
            let core = lock(&self.core);
            (core.index_roots(), core.prefs().index_excluded.clone())
        };
        let (service, job) = {
            let mut slot = lock(&self.search);
            let Some(config) = slot.start.take().filter(|_| !slot.stopped) else {
                return;
            };
            let sink: Arc<dyn IndexSink> = Arc::new(IndexTo(self.me.clone()));
            let service = (config.start)(SearchStart {
                dir: config.dir,
                roots,
                excluded,
                sink,
            });
            // (under the slot's lock: a change of drives meanwhile comes after these)
            if let Some(drives) = slot.drives.clone() {
                service.drives(drives);
            }
            if let Some(roots) = slot.roots.take() {
                service.set_roots(roots);
            }
            if let Some(excluded) = slot.excluded.take() {
                service.set_excluded(excluded);
            }
            for letter in std::mem::take(&mut slot.retry) {
                service.retry(letter);
            }
            slot.service = Some(service.clone());
            (service, slot.job.take())
        };
        if let Some(job) = job {
            service.search(job, self.answer());
        }
    }

    /// The drives now, for the name index: kept, and told to it when it runs. Under the slot's
    /// lock, so that two changes reach it in their order.
    fn search_drives(&self, drives: Vec<Drive>) {
        let mut slot = lock(&self.search);
        if slot.stopped {
            return;
        }
        if let Some(service) = &slot.service {
            service.drives(drives.clone());
        }
        slot.drives = Some(drives);
    }

    /// Reads the size and date of `paths` on a `hold-facts` thread, [`FACT_LIMIT`] each at
    /// most, and hands them to the state through the queue.
    fn read_facts(&self, paths: Vec<PathBuf>) {
        let Some(source) = self.facts.clone().filter(|_| !paths.is_empty()) else {
            return;
        };
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("hold-facts".into())
            .spawn(move || {
                let facts = read_facts(&source, paths, FACT_LIMIT);
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| {
                        core.on_search_facts(facts);
                        Effects::default()
                    });
                    inner.facts_delivered.fetch_add(1, Ordering::SeqCst);
                }
            });
    }

    /// Alt F7's searches: those to stop, then those to start, so that a search started again
    /// in its tab stops the one before first. On the `hold-intents` thread, the lock released.
    fn finding(&self, stops: Vec<TabId>, jobs: Vec<FindJob>) {
        let Some(finder) = &self.finder else {
            return;
        };
        for tab in stops {
            lock(&self.find_runs).remove(&tab);
            finder.stop(tab);
        }
        for job in jobs {
            lock(&self.find_runs).insert(job.tab, job.run);
            let sink: Arc<dyn FindSink> = Arc::new(FindTo {
                me: self.me.clone(),
                unknown: Mutex::default(),
            });
            if job.flat {
                finder.start_flat(job.tab, job.run, job.rule, job.tz, sink);
            } else {
                finder.start(job.tab, job.run, job.rule, job.tz, sink);
            }
        }
    }

    /// Reads the size and date of the results `paths` of run `run` of tab `tab`, found by the
    /// index without them, on a `hold-result-facts` thread: [`RESULT_FACTS`] at a time, each
    /// [`FACT_LIMIT`] at most, handed to the state as they come. Gives up when the tab's search
    /// was started again or stopped.
    fn read_result_facts(&self, tab: TabId, run: u64, paths: Vec<PathBuf>) {
        let Some(source) = self.facts.clone().filter(|_| !paths.is_empty()) else {
            return;
        };
        let me = self.me.clone();
        let runs = self.find_runs.clone();
        let _ = std::thread::Builder::new()
            .name("hold-result-facts".into())
            .spawn(move || {
                for chunk in paths.chunks(RESULT_FACTS) {
                    if lock(&runs).get(&tab) != Some(&run) {
                        return;
                    }
                    let facts = read_facts(&source, chunk.to_vec(), FACT_LIMIT);
                    let Some(inner) = me.upgrade() else {
                        return;
                    };
                    inner.intent(move |core| core.on_result_facts(tab, run, facts));
                }
            });
    }

    /// Asks the disk whether the results `paths` of run `run` of tab `tab` are still there,
    /// after a deletion that did not end whole, on a `hold-result-check` thread:
    /// [`RESULT_FACTS`] at a time, each [`FACT_LIMIT`] at most. Those it says are gone go to
    /// the state; a slow or refused one stays (the state drops a late answer by its run).
    fn check_results(&self, tab: TabId, run: u64, paths: Vec<PathBuf>) {
        let Some(source) = self.facts.clone().filter(|_| !paths.is_empty()) else {
            return;
        };
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("hold-result-check".into())
            .spawn(move || {
                for chunk in paths.chunks(RESULT_FACTS) {
                    let gone = read_gone(&source, chunk.to_vec(), FACT_LIMIT);
                    if gone.is_empty() {
                        continue;
                    }
                    let Some(inner) = me.upgrade() else {
                        return;
                    };
                    inner.intent(move |core| core.on_results_gone(tab, run, gone));
                }
            });
    }

    /// Starts the `hold-ops-tick` thread if it does not run.
    fn tick_on(&self) {
        let mut ticking = lock(&self.ticking);
        if *ticking {
            return;
        }
        *ticking = true;
        let me = self.me.clone();
        let spawned = std::thread::Builder::new()
            .name("hold-ops-tick".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(TICK);
                    let Some(inner) = me.upgrade() else {
                        return;
                    };
                    if !inner.tick() {
                        return;
                    }
                }
            });
        if spawned.is_err() {
            *ticking = false;
        }
    }

    /// One tick of the operations: their progress into the state, the copies window's
    /// clock, a snapshot if something shows differently. Returns whether to tick again: the
    /// thread ends with the state's last operation.
    fn tick(&self) -> bool {
        let progress = self
            .ops
            .as_ref()
            .map(Operations::take_progress)
            .unwrap_or_default();
        // (`ticking` before the state's lock: `tick_on` takes it with the lock released)
        let mut ticking = lock(&self.ticking);
        let (changed, alive) = {
            let mut core = lock(&self.core);
            let moved = !progress.is_empty();
            for (id, p) in progress {
                core.on_op_progress(id, p);
            }
            (core.tick_ops() || moved, core.has_ops())
        };
        if changed {
            self.pacer.request(Instant::now());
        }
        if !alive {
            *ticking = false;
        }
        alive
    }

    /// Looks at whether a file is an archive on a `hold-look` thread, and tells the state.
    fn look(&self, job: LookJob) {
        let Some(archives) = self.archives.clone() else {
            return;
        };
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("hold-look".into())
            .spawn(move || {
                let found = archives.locate(&job.path);
                let is_archive = found.is_some_and(|a| a.inner.is_empty());
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| core.on_looked(job.tab, job.path, is_archive));
                }
            });
    }

    /// Connects Windows to a server on a `hold-account` thread, and tells the state how it went.
    /// Nothing here prints a password.
    fn connect(&self, job: AccountJob) {
        let (me, out, ask) = (self.me.clone(), self.out.clone(), job.ask);
        let started = std::thread::Builder::new()
            .name("hold-account".into())
            .spawn(move || {
                let result = out.connect(&job);
                drop(job);
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| core.on_account(ask, result));
                }
            });
        // ERROR_NOT_ENOUGH_MEMORY: the window says so, and takes another press
        if started.is_err() {
            self.intent(move |core| core.on_account(ask, Err(ConnectError::Os(8))));
        }
    }

    /// Gives an SMB share its drive letter on a `hold-letter` thread, and tells the state how it
    /// went.
    fn map_letter(&self, job: LetterJob) {
        let (me, out) = (self.me.clone(), self.out.clone());
        let started = std::thread::Builder::new()
            .name("hold-letter".into())
            .spawn(move || {
                let result = out.map_letter(&job);
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| core.on_letter(&job, result));
                }
            });
        // (no thread: the share is read by its address, without its letter)
        drop(started);
    }

    /// Closes Hold's connections to an SMB server on a thread of their own (PR 5).
    fn close_server(&self, server: String) {
        let out = self.out.clone();
        let started = std::thread::Builder::new()
            .name("hold-close-server".into())
            .spawn(move || out.close_server(&server));
        // (no thread: they close when Hold exits)
        drop(started);
    }

    /// Opens a remote session on a thread of its own, never the window's nor under the state's
    /// lock, telling the state each step and then the answer. Without a source, nothing
    /// answers: « injoignable ».
    fn open_session(&self, job: ConnectJob) {
        let (id, attempt) = (job.connection.id, job.attempt);
        let Some(remote) = self.remote.clone() else {
            self.intent(move |core| {
                core.on_remote_open(id, attempt, Err(RemoteRefusal::Unreachable))
            });
            return;
        };
        let me = self.me.clone();
        let journals = self.journals.clone();
        let started = std::thread::Builder::new()
            .name("hold-remote".into())
            .spawn(move || {
                let kind = job.connection.kind();
                let steps = me.clone();
                let access = Access {
                    connection: &job.connection,
                    secret: job.secret.as_ref(),
                    trust: job.trust.as_deref(),
                    hop: job.hop.as_ref().map(HopAccess::of),
                };
                let result = remote.open(&access, attempt, &mut |step| {
                    let step = step.to_string();
                    if let Some(inner) = steps.upgrade() {
                        inner.intent(move |core| {
                            core.on_remote_step(id, attempt, &step);
                            Effects::default()
                        });
                    }
                });
                // (the secret goes before the state hears the answer)
                drop(job);
                // (given up meanwhile: there is no session, and nobody waits for the answer)
                if result == Ok(false) {
                    return;
                }
                // what a cut left on this server is settled before anything else is done there
                let opened = result.is_ok();
                if opened && let Some(session) = remote.session_of(id, attempt) {
                    settle_cuts(journals.as_deref(), session.as_ref(), kind, id);
                }
                if let Some(inner) = me.upgrade() {
                    let result = result.map(|_| ());
                    inner.intent(move |core| core.on_remote_open(id, attempt, result));
                }
                // then its health is told to the state as it changes: « perdue… Nouvel essai
                // dans 5 s. », « hors ligne », « Reconnecter » (acceptance 3.11)
                if opened && kind != hold_core::remote::RemoteKind::S3 {
                    watch_health(me, remote, id, attempt);
                }
            });
        if started.is_err() {
            self.intent(move |core| {
                core.on_remote_open(id, attempt, Err(RemoteRefusal::Unreachable))
            });
        }
    }

    /// Asks a session, on a thread of its own, whether its rename overwrites a name taken, in
    /// the folder a copy goes to (it writes two test names there), and tells the state.
    fn ask_names(&self, job: NamesJob) {
        let Some(remote) = self.remote.clone() else {
            return;
        };
        let me = self.me.clone();
        let started = std::thread::Builder::new()
            .name("hold-remote-names".into())
            .spawn(move || {
                let Some(session) = remote.session(job.connection) else {
                    return;
                };
                let overwrites = !session.refuses_taken_names_in(&job.folder);
                if let Some(inner) = me.upgrade() {
                    let (id, attempt) = (job.connection, job.attempt);
                    inner.intent(move |core| core.on_remote_names(id, attempt, overwrites));
                }
            });
        // (no thread: not known, the window keeps saying the limit)
        drop(started);
    }

    /// « Tester » a connection's form on a thread of its own (never the window's, nor under the
    /// state's lock), and gives the state the answer.
    fn try_connection(&self, job: TrialJob) {
        let attempt = job.attempt;
        let unreachable = || Err::<Tried, _>(TrialFailure::Refused(RemoteRefusal::Unreachable));
        if let ConnectionSettings::Smb {
            share,
            account,
            user,
            ..
        } = &job.connection.settings
        {
            let share = PathBuf::from(share.trim());
            // « Un autre compte »: the account typed, with its password (decision 167)
            let account = match account {
                SmbAccount::Windows => None,
                // Hold's connection to the server already has this account: listed through it,
                // never connected again (which would close it first) nor closed (decision 167)
                SmbAccount::Other if job.held => None,
                SmbAccount::Other => {
                    let typed = job.secret.as_ref().filter(|s| !s.is_empty());
                    // none typed, Windows keeping one for the account (the form's dots, m-l):
                    // Windows connects with it
                    let password = match typed {
                        Some(secret) => Some(Password::new(secret.expose())),
                        None if job.stored => Some(Password::new("")),
                        None => None,
                    };
                    let Some(password) = password else {
                        self.intent(move |core| {
                            let asked = RemoteRefusal::NeedsSecret { tried: None };
                            core.on_connection_test(
                                attempt,
                                Err::<Tried, _>(TrialFailure::Refused(asked)),
                            );
                            Effects::default()
                        });
                        return;
                    };
                    let server = (path::server(&share))
                        .or_else(|| path::up(&share).and_then(|up| path::server(&up)))
                        .unwrap_or_default();
                    Some(AccountJob {
                        ask: 0,
                        address: share.clone(),
                        server,
                        user: user.trim().to_string(),
                        password,
                        remember: false,
                        stored: typed.is_none(),
                    })
                }
            };
            self.try_share(attempt, share, account);
            return;
        }
        let Some(remote) = self.remote.clone() else {
            self.intent(move |core| {
                core.on_connection_test(attempt, unreachable());
                Effects::default()
            });
            return;
        };
        let me = self.me.clone();
        let started = std::thread::Builder::new()
            .name("hold-remote-test".into())
            .spawn(move || {
                let access = Access {
                    hop: job.hop.as_ref().map(HopAccess::of),
                    ..Access::direct(&job.connection, job.secret.as_ref(), None)
                };
                let result = remote.trial(&access);
                // (the secret goes before the state hears the answer)
                drop(job);
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| {
                        core.on_connection_test(attempt, result);
                        Effects::default()
                    });
                }
            });
        if started.is_err() {
            self.intent(move |core| {
                core.on_connection_test(attempt, unreachable());
                Effects::default()
            });
        }
    }

    /// « Tester » a bastion's form on a thread of its own (never the window's, nor under the
    /// state's lock), and gives the state the answer.
    fn try_bastion(&self, job: BastionTestJob) {
        let attempt = job.attempt;
        let unreachable =
            move |core: &mut Core| core.on_bastion_test(attempt, Err(RemoteRefusal::Unreachable));
        let Some(remote) = self.remote.clone() else {
            self.intent(unreachable);
            return;
        };
        let me = self.me.clone();
        let started = std::thread::Builder::new()
            .name("hold-bastion-test".into())
            .spawn(move || {
                let result = remote.reach(&HopAccess::of(&job.hop));
                // (the secret goes before the state hears the answer)
                drop(job);
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| core.on_bastion_test(attempt, result));
                }
            });
        if started.is_err() {
            self.intent(unreachable);
        }
    }

    /// « Tester » an SMB connection on a thread of its own (PR 5, C): with « Un autre compte »,
    /// Windows first connects to the server with the account typed (`account`), as the window
    /// « Se connecter à nas » does, the password kept nowhere; then its share is listed through
    /// Windows, counted, with the account Windows used; then that connection is closed.
    fn try_share(&self, attempt: u64, share: PathBuf, account: Option<AccountJob>) {
        let (me, out) = (self.me.clone(), self.out.clone());
        let started = std::thread::Builder::new()
            .name("hold-share-test".into())
            .spawn(move || {
                let began = Instant::now();
                // (the server of a connection the test opened itself, closed once listed)
                let mut opened = None;
                let connected = account.map_or(Ok(true), |job| {
                    let done = out.connect(&job);
                    if done.is_ok() {
                        opened = Some(job.server.to_lowercase());
                    }
                    done
                });
                let result = match connected {
                    Err(e) => Err(TrialFailure::Connect(e)),
                    Ok(_) => (out.try_share(&share))
                        .map(|(count, account)| Tried {
                            took: began.elapsed(),
                            account,
                            count: Some(count),
                        })
                        .map_err(TrialFailure::List),
                };
                // a test keeps nothing open (decision 167): Hold had no connection to that
                // server before it (else `held`, or refused), so the one closed is its own
                if let Some(server) = opened {
                    out.close_server(&server);
                }
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| {
                        core.on_connection_test(attempt, result);
                        Effects::default()
                    });
                }
            });
        if started.is_err() {
            self.intent(move |core| {
                core.on_connection_test(
                    attempt,
                    Err::<Tried, _>(TrialFailure::Refused(RemoteRefusal::Unreachable)),
                );
                Effects::default()
            });
        }
    }

    /// Writes or reads a keys file (« Exporter… », « Importer… ») on a thread of its own, never
    /// the window's nor under the state's lock, and gives the state the answer.
    fn keymap_file(&self, job: KeymapFileJob) {
        fn fault(e: &std::io::Error) -> FileFault {
            FileFault {
                code: e.raw_os_error().and_then(|c| u32::try_from(c).ok()),
                text: e.to_string(),
            }
        }
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("hold-keymap-file".into())
            .spawn(move || match job {
                KeymapFileJob::Write { path, text } => {
                    let result = hold_core::settings::write_atomic(&path, text.as_bytes())
                        .map_err(|e| fault(&e));
                    if let Some(inner) = me.upgrade() {
                        inner.intent(move |core| {
                            core.on_keymap_written(&path, result);
                            Effects::default()
                        });
                    }
                }
                KeymapFileJob::Read { path, seq, import } => {
                    let result = std::fs::File::open(&path).and_then(|f| {
                        use std::io::Read;
                        let mut bytes = Vec::new();
                        f.take(KEYMAP_FILE_MAX).read_to_end(&mut bytes)?;
                        Ok(bytes)
                    });
                    let result = result.map_err(|e| fault(&e));
                    if let Some(inner) = me.upgrade() {
                        inner.intent(move |core| core.on_keymap_read(seq, &path, import, result));
                    }
                }
            });
    }

    /// Looks at the favourites' folders on a thread of its own (a share away may take its
    /// time): those that are not folders go to the state, « introuvable ».
    fn check_favorites(&self, job: FavoriteCheckJob) {
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("hold-favorites".into())
            .spawn(move || {
                let missing = job
                    .paths
                    .into_iter()
                    .filter(|(_, path)| !path.as_deref().is_some_and(Path::is_dir))
                    .map(|(written, _)| written)
                    .collect();
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| {
                        core.on_favorite_check(job.check, missing);
                        Effects::default()
                    });
                }
            });
    }

    /// Looks for the toolbar's programs on a thread of its own (one on a share away may take its
    /// time).
    fn check_shortcuts(&self, job: ShortcutCheckJob) {
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("hold-shortcuts".into())
            .spawn(move || {
                let found = (job.files.into_iter())
                    .map(|file| {
                        let of = program_facts(&file);
                        (file, of)
                    })
                    .collect();
                if let Some(inner) = me.upgrade() {
                    inner.intent(move |core| {
                        core.on_shortcut_check(job.check, found);
                        Effects::default()
                    });
                }
            });
    }

    /// Tries a password on its archive on a `hold-password` thread, and tells the state whether it
    /// is the right one. An archive has one such thread: some tries cannot be stopped, and those
    /// asked meanwhile wait for its end. Nothing here prints a password.
    fn unlock(&self, job: PasswordJob) {
        let Some(archives) = self.archives.clone() else {
            return;
        };
        let Some((trying, mut stop)) = self.begin_try(&job) else {
            return;
        };
        let me = self.me.clone();
        // (no thread: `trying` goes with what it was given, and answers)
        let _ = std::thread::Builder::new()
            .name("hold-password".into())
            .spawn(move || {
                // (the whole of it, not its fields: it is here that it goes)
                let mut trying = trying;
                trying.error = ListError::Archive(ArchiveFault::Damaged);
                let mut job = job;
                loop {
                    let cancelled = || stop.load(Ordering::Relaxed);
                    let result = archives.unlock(&job.archive, &job.password, &cancelled);
                    let Some(inner) = me.upgrade() else {
                        return;
                    };
                    let ask = job.ask;
                    let next = inner.next_try(&job.archive);
                    trying.over = next.is_none();
                    inner.intent(move |core| core.on_password(ask, result));
                    let Some(next) = next else {
                        return;
                    };
                    (job, stop) = next;
                }
            });
    }

    /// Notes that the password of `job` is tried now; `None` when its archive has a thread
    /// already, which `job` then waits for.
    fn begin_try(&self, job: &PasswordJob) -> Option<(Trying, Arc<AtomicBool>)> {
        let mut tries = lock(&self.tries);
        if let Some(on) = tries
            .iter_mut()
            .find(|t| path::same(&t.archive, &job.archive))
        {
            on.next.push(job.clone());
            return None;
        }
        let stop = Arc::<AtomicBool>::default();
        tries.push(Try {
            archive: job.archive.clone(),
            ask: job.ask,
            stop: stop.clone(),
            next: Vec::new(),
        });
        let trying = Trying {
            me: self.me.clone(),
            archive: job.archive.clone(),
            error: ListError::Cancelled,
            over: false,
        };
        Some((trying, stop))
    }

    /// What the thread that tries the passwords of `archive` does next; nothing: it ends.
    fn next_try(&self, archive: &Path) -> Option<(PasswordJob, Arc<AtomicBool>)> {
        let mut tries = lock(&self.tries);
        let at = tries.iter().position(|t| path::same(&t.archive, archive))?;
        if tries[at].next.is_empty() {
            tries.remove(at);
            return None;
        }
        let job = tries[at].next.remove(0);
        tries[at].ask = job.ask;
        tries[at].stop = Arc::default();
        Some((job, tries[at].stop.clone()))
    }

    /// The password typed in window `ask` is not wanted any more: its try stops, or never starts.
    fn stop_try(&self, ask: u64) {
        for on in lock(&self.tries).iter_mut() {
            on.next.retain(|job| job.ask != ask);
            if on.ask == ask {
                on.stop.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Carries out a line of the command line on a `hold-command` thread: a folder looked
    /// for, a program launched; what comes of it goes back to the state as an intent.
    fn command(&self, job: CommandJob) {
        let me = self.me.clone();
        let out = self.out.clone();
        let archives = self.archives.clone();
        let _ = std::thread::Builder::new()
            .name("hold-command".into())
            .spawn(move || {
                // what an archive has at a path; its table is not read for the archive itself
                let inside = |path: &Path| {
                    let archives = archives.as_ref()?;
                    let place = archives.locate(path)?;
                    let entry = match place.inner.as_str() {
                        "" => InArchive::Folder,
                        _ => archives.entry(&place),
                    };
                    Some((entry, place))
                };
                // (a server alone or a share: its listing says if it answers, or asks for an account)
                let is_dir = |path: &Path| {
                    let on_server =
                        path::parent(path).is_none() && path.to_string_lossy().starts_with(r"\\");
                    on_server || out.is_dir(path)
                };
                let CommandJob { tab, dir, kind } = job;
                let back = |f: Box<dyn FnOnce(&mut Core) -> Effects + Send>| {
                    if let Some(inner) = me.upgrade() {
                        inner.intent(f);
                    }
                };
                let (program, args) = match kind {
                    CommandKind::Cd(folder) => {
                        // (one that cannot be read: its listing says why)
                        let has = |(entry, _): (InArchive, ArchivePlace)| {
                            matches!(entry, InArchive::Folder | InArchive::Unread)
                        };
                        if is_dir(&folder) || inside(&folder).is_some_and(has) {
                            back(Box::new(move |core| core.on_command_folder(tab, folder)));
                        } else {
                            back(Box::new(move |core| {
                                core.on_folder_missing(tab, &folder);
                                Effects::default()
                            }));
                        }
                        return;
                    }
                    CommandKind::FolderOrLaunch { folder, program } => {
                        // (an archive itself: as Enter does, a document runs)
                        let enters = |(entry, place): (InArchive, ArchivePlace)| {
                            let name = path::file_name(&place.file).unwrap_or_default();
                            entry != InArchive::Nothing
                                && (!place.inner.is_empty() || opens_on_enter(name))
                        };
                        if is_dir(&folder) || inside(&folder).is_some_and(enters) {
                            back(Box::new(move |core| core.on_command_folder(tab, folder)));
                            return;
                        }
                        (program, String::new())
                    }
                    CommandKind::Launch { program, args } => (program, args),
                };
                // (a program of an archive: Windows would look for it in the zip itself. It is
                // read as the launch will: `program_path`)
                let mut named = file_url_paths(&program, &dir);
                named.extend(program_path(&program, &dir));
                let in_archive = named.into_iter().any(|p| {
                    let folder = path::parent(&p).or_else(|| p.parent().map(Path::to_path_buf));
                    let Some(f) = folder else {
                        return false;
                    };
                    let archives = archives.as_ref().filter(|_| !out.is_dir(&f));
                    archives.is_some_and(|a| a.locate(&f).is_some())
                });
                let launched = if in_archive {
                    Err(messages::PROGRAM_IN_ARCHIVE.to_string())
                } else {
                    out.launch(&program, &args, &dir)
                };
                if let Err(message) = launched {
                    back(Box::new(move |core| {
                        core.on_launch_failed(tab, &program, &message);
                        Effects::default()
                    }));
                }
            });
    }

    /// Watches the copy of an edition (F4 on a server's file): once it has been quiet for
    /// [`SAVE_QUIET`] after a change, the state is told it was saved, which sends it back. An
    /// editor writes a file in several steps: only what it left goes.
    fn watch_edition(&self, copy: PathBuf) {
        let (Some(source), Some(dir), Some(name)) = (
            self.editions.clone(),
            copy.parent().map(Path::to_path_buf),
            copy.file_name().map(|n| n.to_string_lossy().into_owned()),
        ) else {
            return;
        };
        let me = self.me.clone();
        let quiet = Arc::new(Mutex::new(None::<Instant>));
        let watched = dir.clone();
        let on_event = Box::new(move |event: WatchEvent| {
            let ours = match &event {
                WatchEvent::Names(names) => names.contains(&name),
                WatchEvent::Renamed { to, .. } => *to == name,
                WatchEvent::Rescan => true,
            };
            if !ours {
                return;
            }
            // (the first change of a burst starts its wait; the others push its end)
            let waiting = lock(&quiet).replace(Instant::now()).is_some();
            if waiting {
                return;
            }
            let quiet = quiet.clone();
            let me = me.clone();
            let dir = watched.clone();
            let _ = std::thread::Builder::new()
                .name("hold-edition".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(SAVE_QUIET / 2);
                        let mut last = lock(&quiet);
                        if last.is_some_and(|t| t.elapsed() >= SAVE_QUIET) {
                            *last = None;
                            break;
                        }
                    }
                    if let Some(inner) = me.upgrade() {
                        inner.intent(move |core| core.on_edition_saved(&dir));
                    }
                });
        });
        // (on its own thread: a watch may block as it starts)
        let me = self.me.clone();
        let _ = std::thread::Builder::new()
            .name("hold-edition-watch".into())
            .spawn(move || {
                if let (Some(handle), Some(inner)) = (source.watch(&dir, on_event), me.upgrade()) {
                    lock(&inner.edition_watches).push(handle);
                }
            });
    }

    /// Opens a file in the editor on a `hold-edit` thread; a failure goes back to the state.
    fn edit(&self, job: EditJob) {
        let me = self.me.clone();
        let out = self.out.clone();
        let _ = std::thread::Builder::new()
            .name("hold-edit".into())
            .spawn(move || {
                let editor = job.editor.as_deref().filter(|e| !e.trim().is_empty());
                if let Err(message) = out.edit(editor, &job.path)
                    && let Some(inner) = me.upgrade()
                {
                    let program = editor.unwrap_or(messages::NOTEPAD).to_string();
                    inner.intent(move |core| {
                        core.on_launch_failed(job.tab, &program, &message);
                        Effects::default()
                    });
                }
            });
    }

    /// Opens a terminal on a `hold-terminal` thread; a failure goes back to the state.
    fn terminal(&self, job: TerminalJob) {
        let me = self.me.clone();
        let out = self.out.clone();
        let _ = std::thread::Builder::new()
            .name("hold-terminal".into())
            .spawn(move || {
                if let Err(message) = out.terminal(&job.terminal, &job.dir, job.ssh.as_ref())
                    && let Some(inner) = me.upgrade()
                {
                    let program = hold_core::terminal::program(&job.terminal).to_string();
                    inner.intent(move |core| {
                        core.on_launch_failed(job.tab, &program, &message);
                        Effects::default()
                    });
                }
            });
    }

    /// Sorts `job` on its tab's sort thread, started if none runs; a sort asked meanwhile
    /// for the same tab replaces it if it has not started.
    fn sort(&self, job: SortJob) {
        let tab = job.tab;
        {
            let mut sorts = lock(&self.sorts);
            let slot = sorts.entry(tab).or_default();
            slot.next = Some(job);
            if slot.running {
                return;
            }
            slot.running = true;
        }
        let me = self.me.clone();
        let spawned = std::thread::Builder::new()
            .name("hold-sort".into())
            .spawn(move || {
                loop {
                    let Some(inner) = me.upgrade() else {
                        return;
                    };
                    let job = {
                        let mut sorts = lock(&inner.sorts);
                        match sorts.get_mut(&tab).and_then(|s| s.next.take()) {
                            Some(job) => job,
                            None => {
                                sorts.remove(&tab);
                                return;
                            }
                        }
                    };
                    let order = job.order();
                    inner.sorts_run.fetch_add(1, Ordering::SeqCst);
                    inner.progress(job.tab, job.generation, job.entries, order, true);
                }
            });
        if spawned.is_err() {
            lock(&self.sorts).remove(&tab);
        }
    }

    fn start(&self, job: ListJob) {
        if let Some(trace) = &self.trace {
            trace.listing(job.tab, job.generation, &job.dir);
        }
        // (the pictures still queued were for the folder left; a refresh or a sort of the
        // same folder still wants them)
        let left = lock(&self.listed).insert(job.tab, job.dir.clone());
        if let (Some(icons), Some(left)) = (&self.icons, left)
            && left != job.dir
        {
            icons.navigated();
        }
        let sink: Arc<dyn ListingSink> = Arc::new(ListingTo(self.me.clone()));
        self.lister
            .start(job.tab, job.generation, job.dir, job.sort, job.filter, sink);
    }

    /// Where a listing's folder is, straight into the state: before its entries. What follows
    /// from another place (the folder to watch, the tables to keep) goes through the queue.
    fn place(&self, tab: TabId, generation: u64, place: Place) {
        let changed = lock(&self.core).on_place(tab, generation, place);
        if changed {
            self.intent(|_| Effects::default());
        }
    }

    fn progress(
        &self,
        tab: TabId,
        generation: u64,
        entries: Arc<[Entry]>,
        order: Arc<[u32]>,
        done: bool,
    ) {
        let received = entries.len();
        let (changed, sort, settled) = {
            let mut core = lock(&self.core);
            let changed = core.on_progress(tab, generation, entries, order, done);
            // (a listing sorted by size as it came in, sorted again with the folder sizes)
            let sort = core.size_sort(tab);
            // (the folder's changes that came meanwhile, once its listing or sort is over, and
            // its folders' kept sizes)
            let mut settled = if done {
                core.on_listed(tab)
            } else {
                Effects::default()
            };
            self.offer_preview(&mut settled);
            (changed, sort, settled)
        };
        if let Some(job) = sort {
            self.sort(job);
        }
        self.apply(settled);
        if changed {
            if let Some(trace) = &self.trace {
                trace.progress(&*self.out, tab, generation, received, done);
            }
            self.pacer.request(Instant::now());
        }
    }

    /// A listing failed: through the queue, as an intent.
    fn failed(&self, tab: TabId, generation: u64, error: ListError) {
        self.intent(move |core| core.on_failed(tab, generation, error));
    }
}

/// How long the copy of an edition stays unchanged before its save is taken as done.
const SAVE_QUIET: Duration = Duration::from_millis(500);

/// The tab under which the finder runs Ctrl F's search in the open folder: none has this id.
const FIELD_TAB: TabId = TabId(u64::MAX);

/// Ctrl F's search in the open folder, into the state, through the queue: one sink a search.
struct HereTo {
    me: Weak<Inner>,
    query: Query,
    /// The results not sent yet: an answer of the index goes whole at its end, a walk's at
    /// each tick.
    pending: Mutex<Vec<Hit>>,
}

/// The size and last write (ms since 1970) of a program, `None` when no file is there. Links are
/// not followed: the Microsoft Store's aliases (`WindowsApps\wt.exe`) cannot be.
fn program_facts(file: &Path) -> Option<(u64, i64)> {
    let meta = std::fs::symlink_metadata(file).ok()?;
    let since = (meta.modified().ok())
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    (!meta.is_dir()).then_some((meta.len(), since))
}

/// The result `found` of `query`, ranked as the index ranks its own.
fn here_hit(query: &Query, found: Found) -> Hit {
    let is_dir = found.entry.is_dir();
    let len = found.path.to_string_lossy().chars().count();
    let name = path::file_name(&found.path).unwrap_or_default();
    Hit {
        rank: rank(query, name, is_dir, len, is_system(&found.path)),
        attrs: found.entry.attrs,
        path: found.path,
        is_dir,
    }
}

impl HereTo {
    fn send(&self, token: u64) {
        let batch = std::mem::take(&mut *lock(&self.pending));
        if let Some(inner) = self.me.upgrade().filter(|_| !batch.is_empty()) {
            inner.intent(move |core| core.on_here_found(token, batch));
        }
    }
}

impl FindSink for HereTo {
    fn found(&self, _tab: TabId, _token: u64, batch: Vec<Found>) {
        let hits = batch.into_iter().map(|f| here_hit(&self.query, f));
        lock(&self.pending).extend(hits);
    }

    fn progress(&self, _tab: TabId, _token: u64, _: finder::Progress) {}

    fn tick(&self, _tab: TabId, token: u64) {
        self.send(token);
    }

    fn ended(&self, _tab: TabId, token: u64, end: finder::FindEnd) {
        self.send(token);
        if let Some(inner) = self.me.upgrade() {
            let end = HereEnd {
                by_index: end.by_index,
                truncated: end.truncated,
                unread: end.unread || end.stopped,
            };
            inner.intent(move |core| {
                core.on_here_done(token, end);
                Effects::default()
            });
        }
    }
}

/// Alt F7's search of one tab, into the state, through the queue: one sink a search.
struct FindTo {
    me: Weak<Inner>,
    /// The results that came without their size and date: read once the search ends, when the
    /// index answered it.
    unknown: Mutex<Vec<PathBuf>>,
}

impl FindSink for FindTo {
    fn found(&self, tab: TabId, generation: u64, batch: Vec<Found>) {
        let Some(inner) = self.me.upgrade() else {
            return;
        };
        let mut unknown = lock(&self.unknown);
        let mut found: Vec<(PathBuf, Entry)> = Vec::new();
        // (a member of an archive: its size and date are the table's)
        let mut members: Vec<(PathBuf, String, Entry)> = Vec::new();
        for f in batch {
            match f.inside {
                Some(inner) => members.push((f.path, inner, f.entry)),
                None => {
                    if f.entry.size == 0 && f.entry.modified_ms == 0 {
                        unknown.push(f.path.clone());
                    }
                    found.push((f.path, f.entry));
                }
            }
        }
        drop(unknown);
        if found.is_empty() && members.is_empty() {
            return;
        }
        inner.intent(move |core| {
            let mut fx = core.on_found(tab, generation, found);
            fx.merge(core.on_found_members(tab, generation, members));
            fx
        });
    }

    fn progress(&self, tab: TabId, generation: u64, p: finder::Progress) {
        if let Some(inner) = self.me.upgrade() {
            let progress = FindProgress {
                read: p.read,
                found: p.found,
                online: p.online,
                refused: p.refused,
                at: p.at,
                dirs: p.dirs,
            };
            inner.intent(move |core| {
                core.on_find_progress(tab, generation, progress);
                // (a flat view's rows held back by its pace)
                core.find_catch_up(tab, generation)
            });
        }
    }

    fn ended(&self, tab: TabId, generation: u64, end: finder::FindEnd) {
        let Some(inner) = self.me.upgrade() else {
            return;
        };
        let by_index = end.by_index;
        // (`rule_error`: the window refused the rule before, so it is not expected here)
        let done = hold_core::state::FindEnd {
            read: end.read,
            found: end.found,
            online: end.online,
            refused: end.refused,
            elapsed_ms: u64::try_from(end.took.as_millis()).unwrap_or(u64::MAX),
            by_index,
            slow: end.slow,
            truncated: end.truncated,
            dirs: end.dirs,
            unreadable: end
                .unreadable
                .into_iter()
                .filter_map(|(dir, why)| {
                    let why = match why {
                        FindSkip::Refused => Unreadable::Refused,
                        FindSkip::Locked => Unreadable::Locked,
                        FindSkip::OnlineOnly => Unreadable::OnlineOnly,
                        FindSkip::Gone => return None,
                    };
                    Some((dir, why))
                })
                .collect(),
        };
        inner.intent(move |core| {
            core.on_find_done(tab, generation, done);
            core.find_catch_up(tab, generation)
        });
        // (the index knows names only)
        if by_index {
            let unknown = std::mem::take(&mut *lock(&self.unknown));
            inner.read_result_facts(tab, generation, unknown);
        }
    }
}

/// The listing service's results, into the state.
struct ListingTo(Weak<Inner>);

impl ListingSink for ListingTo {
    fn place(&self, tab: TabId, generation: u64, place: Place) {
        if let Some(inner) = self.0.upgrade() {
            inner.place(tab, generation, place);
        }
    }

    fn progress(
        &self,
        tab: TabId,
        generation: u64,
        entries: Arc<[Entry]>,
        order: Arc<[u32]>,
        done: bool,
    ) {
        if let Some(inner) = self.0.upgrade() {
            inner.progress(tab, generation, entries, order, done);
        }
    }

    fn failed(&self, tab: TabId, generation: u64, error: ListError) {
        if let Some(inner) = self.0.upgrade() {
            inner.failed(tab, generation, error);
        }
    }

    fn step(&self, tab: TabId, generation: u64, step: &'static str) {
        if let Some(inner) = self.0.upgrade()
            && lock(&inner.core).on_step(tab, generation, step)
        {
            inner.intent(|_| Effects::default());
        }
    }
}

/// The folder sizes, into the state: through the queue, as intents (a size may ask for a
/// sort by size).
struct SizesTo(Weak<Inner>);

impl SizeSink for SizesTo {
    fn size(&self, tab: TabId, epoch: u64, index: u32, size: FolderSize) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_size(tab, epoch, index, size));
        }
    }
}

/// Utilisation du disque's news, into the state: through the queue, as intents.
struct UsageTo(Weak<Inner>);

impl UsageSink for UsageTo {
    fn news(&self, token: u64, news: hold_core::disk_tree::UsageNews) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_disk_usage(token, news));
        }
    }
}

/// Les doublons' news, into the state: through the queue, as intents.
struct DupsTo(Weak<Inner>);

impl DupSink for DupsTo {
    fn news(&self, token: u64, news: hold_core::duplicates::DupNews) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_duplicates(token, news));
        }
    }
}

/// The folders' changes, into the state: through the queue, as intents (a rescan starts a
/// listing).
struct WatchTo(Weak<Inner>);

impl WatchSink for WatchTo {
    fn changes(&self, tab: TabId, epoch: u64, changes: hold_core::listing::Changes) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_changes(tab, epoch, changes));
        }
    }
}

/// The operations' news, into the state: through the queue, as intents (an operation that
/// ends lets the next one start).
struct OpsTo(Weak<Inner>);

impl OpsTo {
    fn intent(&self, f: impl FnOnce(&mut Core) -> Effects + Send + 'static) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(f);
        }
    }
}

impl OpSink for OpsTo {
    fn lanes(&self, id: OpId, lanes: Lanes) {
        self.intent(move |core| core.on_op_lanes(id, lanes));
    }

    fn conflicts(&self, id: OpId, list: Vec<Conflict>) {
        self.intent(move |core| core.on_op_conflicts(id, list));
    }

    fn room(&self, id: OpId, need: u64, free: u64, drive: String) {
        self.intent(move |core| core.on_op_room(id, need, free, &drive));
    }

    fn send_back(&self, id: OpId, why: SendBackQuestion, free_name: String) {
        self.intent(move |core| core.on_op_send_back(id, why, &free_name));
    }

    fn streams(&self, id: OpId, files: u64, drive: String) {
        self.intent(move |core| core.on_op_streams(id, files, &drive));
    }

    fn replace_confirm(&self, id: OpId, ask: hold_core::state::ReplaceAsk) {
        self.intent(move |core| core.on_op_replace_confirm(id, &ask));
    }

    fn done(&self, id: OpId, outcome: Outcome) {
        self.intent(move |core| core.on_op_done(id, outcome));
    }

    fn bin_check(&self, check: u64, refused: Vec<PathBuf>) {
        self.intent(move |core| core.on_bin_check(check, refused));
    }

    fn dest_check(&self, check: u64, refused: Option<DestRefused>) {
        self.intent(move |core| core.on_dest_check(check, refused));
    }

    fn rename_check(&self, tab: TabId, check: u64, existing: Option<String>) {
        self.intent(move |core| core.on_rename_check(tab, check, existing));
    }

    fn interrupted(&self, found: Vec<hold_core::ops::CutCopy>) {
        if !found.is_empty() {
            self.intent(move |core| core.on_interrupted(found));
        }
    }

    fn unsent(&self, found: Vec<hold_core::state::UnsentFound>) {
        if !found.is_empty() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
            self.intent(move |core| core.on_unsent(found, now));
        }
    }
    fn link_check(&self, id: u64, facts: hold_core::links::LinkFacts) {
        self.intent(move |core| core.on_link_check(id, facts));
    }
}

/// The clipboard's pastes, into the state: through the queue, as intents.
struct ClipTo(Weak<Inner>);

impl ClipSink for ClipTo {
    fn pasted(&self, tab: TabId, items: Vec<(PathBuf, bool)>, cut: bool) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_paste(tab, items, cut));
        }
    }

    fn clipped(&self, tab: TabId, clipped: Clipped, at_ms: i64) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_clipped(tab, clipped, at_ms));
        }
    }

    fn copied(&self, from: CopiedFrom, ok: bool) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| {
                core.on_copied(&from, ok);
                Effects::default()
            });
        }
    }

    fn log(&self, line: &str) {
        if let Some(inner) = self.0.upgrade() {
            inner.out.log(line);
        }
    }
}

/// What the previews read, into the state: through the queue, as intents. Called under the
/// service's lock: queueing is all it does.
struct PreviewTo(Weak<Inner>);

impl PreviewSink for PreviewTo {
    fn preview(&self, token: ViewToken, content: Content, facts: Vec<[String; 2]>) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| {
                core.on_preview(token, content, facts);
                Effects::default()
            });
        }
    }

    fn locked(&self, token: ViewToken, wrong: bool) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| {
                core.on_preview_locked(token, wrong);
                Effects::default()
            });
        }
    }
}

/// The menus' choices, into the state: through the queue, as intents.
struct MenusTo(Weak<Inner>);

impl MenuSink for MenusTo {
    fn chosen(&self, menu: u64, choice: hold_core::state::MenuChoice) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_menu(menu, choice));
        }
    }
}

/// The drives, into the state.
struct DrivesTo(Weak<Inner>);

impl DrivesSink for DrivesTo {
    fn drives(&self, drives: Vec<Drive>) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        let changed = lock(&inner.core).set_drives(drives.clone());
        // (the lock released: a drive gone leaves the index's results)
        inner.search_drives(drives);
        if changed {
            inner.pacer.request(Instant::now());
        }
    }

    fn known_folders(&self, folders: Vec<KnownFolder>) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        if lock(&inner.core).set_known_folders(folders) {
            inner.pacer.request(Instant::now());
        }
    }
}

/// The name index's roots' states, into the state: through the queue, as intents.
struct IndexTo(Weak<Inner>);

impl IndexSink for IndexTo {
    fn state(&self, roots: Vec<(PathBuf, RootState)>) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| core.on_index_state(roots));
        }
    }

    fn drives(&self, drives: Vec<hold_core::search::DriveIndex>) {
        if let Some(inner) = self.0.upgrade() {
            inner.intent(move |core| {
                core.on_index_drives(drives);
                Effects::default()
            });
        }
    }
}

// ---- publishing, a frame at a time ---------------------------------------------------

struct Pacer {
    frame: Duration,
    state: Mutex<PaceState>,
    wake: Condvar,
}

#[derive(Default)]
struct PaceState {
    /// A snapshot is wanted, since this instant (the oldest request not yet published).
    since: Option<Instant>,
    /// When the last snapshot went out.
    last: Option<Instant>,
    stop: bool,
}

impl Pacer {
    /// Asks for a snapshot; requests before it goes out share it.
    fn request(&self, at: Instant) {
        let mut s = lock(&self.state);
        s.since = Some(s.since.map_or(at, |t| t.min(at)));
        self.wake.notify_one();
    }

    fn stop(&self) {
        lock(&self.state).stop = true;
        self.wake.notify_one();
    }
}

/// The publishing thread: waits for a request, waits for the next frame, reads the latest
/// snapshot and sends it. Ends when the hub goes.
fn publish_loop(pacer: &Pacer, inner: &Weak<Inner>) {
    loop {
        let since = {
            let mut s = lock(&pacer.state);
            loop {
                if s.stop {
                    return;
                }
                if s.since.is_some() {
                    let due = s.last.map(|last| last + pacer.frame);
                    match due {
                        Some(due) if Instant::now() < due => {
                            let wait = due - Instant::now();
                            s = pacer
                                .wake
                                .wait_timeout(s, wait)
                                .unwrap_or_else(PoisonError::into_inner)
                                .0;
                            continue;
                        }
                        _ => break,
                    }
                }
                s = pacer.wake.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
            s.last = Some(Instant::now());
            s.since.take()
        };
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let snapshot = inner.snapshot();
        inner.out.publish(&snapshot);
        inner.published();
        if let (Some(trace), Some(since)) = (&inner.trace, since) {
            trace.published(&*inner.out, since);
        }
    }
}

// ---- HOLD_TRACE ----------------------------------------------------------------------

struct Trace {
    started: Instant,
    /// Whether the first rows of the launch were logged.
    first: Mutex<bool>,
    /// Listings in progress, by tab and generation.
    listings: Mutex<HashMap<(TabId, u64), Traced>>,
}

/// A listing in progress, as the trace follows it.
struct Traced {
    started: Instant,
    dir: PathBuf,
    /// Its first rows were logged.
    seen: bool,
}

impl Trace {
    fn new(started: Instant) -> Self {
        Self {
            started,
            first: Mutex::new(false),
            listings: Mutex::new(HashMap::new()),
        }
    }

    fn listing(&self, tab: TabId, generation: u64, dir: &Path) {
        lock(&self.listings).insert(
            (tab, generation),
            Traced {
                started: Instant::now(),
                dir: dir.to_path_buf(),
                seen: false,
            },
        );
    }

    fn progress(
        &self,
        out: &dyn Outside,
        tab: TabId,
        generation: u64,
        received: usize,
        done: bool,
    ) {
        {
            let mut first = lock(&self.first);
            if !*first {
                *first = true;
                out.log(&format!(
                    "trace: start to first rows {} ms",
                    self.started.elapsed().as_millis()
                ));
            }
        }
        let mut listings = lock(&self.listings);
        let Some(t) = listings.get_mut(&(tab, generation)) else {
            return;
        };
        let ms = t.started.elapsed().as_millis();
        if !t.seen {
            t.seen = true;
            out.log(&format!(
                "trace: first rows {ms} ms, {received} entries: {}",
                t.dir.display()
            ));
        }
        if done {
            out.log(&format!(
                "trace: listed {ms} ms, {received} entries: {}",
                t.dir.display()
            ));
            listings.remove(&(tab, generation));
        }
    }

    fn published(&self, out: &dyn Outside, since: Instant) {
        out.log(&format!(
            "trace: intent to snapshot {} µs",
            since.elapsed().as_micros()
        ));
    }
}

/// Settles, through `session`, the one of `connection` just opened, what the copies to it cut off
/// left (« Coupure pendant la publication », A1): an old file put aside is put back under its
/// name where the new one was surely not published; what Hold cannot tell stays as it is, and
/// nothing is deleted. Nothing is shown yet: the card « en pause » that would say it is to come.
fn settle_cuts(
    journals: Option<&Path>,
    session: &dyn crate::remote::Session,
    kind: hold_core::remote::RemoteKind,
    connection: hold_core::remote::ConnectionId,
) {
    let Some(dir) = journals else {
        return;
    };
    let at = hold_core::remote::RemoteLocation {
        kind,
        connection,
        path: "/".into(),
    };
    crate::remote_journal::reconcile(dir, &at, session);
}

#[cfg(test)]
mod tests;

/// How often the health of an open session is looked at: it reads a lock, never the network.
const HEALTH_EVERY: Duration = Duration::from_secs(1);

/// Tells the state each change of the health of the session `attempt` opened for `id`, on a thread
/// of its own, until it is no longer `id`'s (closed, or opened again by « Reconnecter », whose
/// session has its own) or the hub is gone. Not for S3, whose health asks its companion.
fn watch_health(
    me: Weak<Inner>,
    remote: Arc<RemoteDirs>,
    id: hold_core::remote::ConnectionId,
    attempt: u64,
) {
    let _ = std::thread::Builder::new()
        .name("hold-remote-health".into())
        .spawn(move || {
            let mut said = hold_core::remote::Health::Open;
            loop {
                std::thread::sleep(HEALTH_EVERY);
                let Some(session) = remote.session_of(id, attempt) else {
                    return;
                };
                let Some(inner) = me.upgrade() else {
                    return;
                };
                let now = session.health();
                if now != said {
                    said = now;
                    inner.intent(move |core| core.on_remote_health(id, now));
                }
            }
        });
}
