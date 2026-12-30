//! The state Hold's one Rust process owns: panes of tabs, the drives, the settings. Views
//! render its [`Snapshot`](crate::snapshot::Snapshot), ask for rows with
//! [`Core::rows`], and send intents back (Berth's rule).
//!
//! Nothing here touches the disk: an intent changes the state and returns the
//! [`Effects`] the caller hands to the workers once the state's lock is released
//! (listings to start or cancel, sorts to run, files to open, folders to walk for their
//! size, lines of the command line to carry out, an entry to preview). Their results come
//! back through [`Core::on_progress`], [`Core::on_failed`], [`Core::on_open_failed`],
//! [`Core::on_size`], [`Core::on_command_folder`], [`Core::on_folder_missing`],
//! [`Core::on_launch_failed`], [`Core::on_preview`], [`Core::on_dest_check`], [`Core::on_rename_check`] and
//! [`Core::on_password`].

mod accounts;
mod agent_panel;
mod agent_sync;
mod agents;
mod archives;
mod bastions;
mod clip;
mod closing;
mod command;
mod compare;
mod compare_files;
mod component;
mod connections;
mod cut;
mod disk_usage;
mod drops;
mod duplicates;
mod editing;
mod favorites;
mod filters;
pub(crate) mod flat;
mod git;
mod groups;
mod intents;
mod jumps;
mod kept;
mod kept_olds;
mod keys;
mod links;
#[cfg(test)]
mod links_tests;
mod multi_rename;
mod ops;
mod outside;
mod palette;
mod pane;
mod passwords;
mod preview;
mod remote_open;
mod remote_pane;
mod results;
mod search;
mod sessions;
mod settings;
mod shortcuts;
mod tab;
mod tags;
mod trial;
mod typed;
mod unsent;
mod watch;
mod whats_new;
mod windows_account;

#[cfg(test)]
mod account_tests;
#[cfg(test)]
mod advanced_tests;
#[cfg(test)]
mod agent_ops_tests;
#[cfg(test)]
mod agent_panel_tests;
#[cfg(test)]
mod agent_questions_tests;
#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod archive_edit_tests;
#[cfg(test)]
mod archive_tests;
#[cfg(test)]
mod bastion_session_tests;
#[cfg(test)]
mod bastion_tests;
#[cfg(test)]
mod clip_tests;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod compare_files_tests;
#[cfg(test)]
mod compare_tests;
#[cfg(test)]
mod component_tests;
#[cfg(test)]
mod connection_tests;
#[cfg(test)]
mod cut_tests;
#[cfg(test)]
mod disk_usage_tests;
#[cfg(test)]
mod drop_tests;
#[cfg(test)]
mod duplicates_tests;
#[cfg(test)]
mod extract_tests;
#[cfg(test)]
mod favorite_tests;
#[cfg(test)]
mod filter_tests;
#[cfg(test)]
mod flat_tests;
#[cfg(test)]
mod git_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod jump_tests;
#[cfg(test)]
mod kept_tests;
#[cfg(test)]
mod key_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod mark_tests;
#[cfg(test)]
mod multi_rename_tests;
#[cfg(test)]
mod ops_tests;
#[cfg(test)]
mod outside_tests;
#[cfg(test)]
mod pack_tests;
#[cfg(test)]
mod palette_tests;
#[cfg(test)]
mod pane_tests;
#[cfg(test)]
mod password_tests;
#[cfg(test)]
mod paste_tests;
#[cfg(test)]
mod path_tests;
#[cfg(test)]
mod prefs_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod remote_open_tests;
#[cfg(test)]
mod remote_pane_tests;
#[cfg(test)]
mod results_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod server_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod shortcuts_tests;
#[cfg(test)]
mod sidebar_sources_tests;
#[cfg(test)]
mod sidebar_tests;
#[cfg(test)]
mod size_tests;
#[cfg(test)]
mod tab_tests;
#[cfg(test)]
mod tags_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod watch_tests;
#[cfg(test)]
mod whats_new_tests;
#[cfg(test)]
mod window_tests;
#[cfg(test)]
mod windows_account_tests;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::drive::{Drive, KnownFolder};
use crate::entry::{Entry, Filter};
use crate::format::{FixedOffset, LocalOffset};
use crate::keymap::KeyBinding;
use crate::listing::TabId;
use crate::open_request::OpenRequest;
use crate::settings::{Letters, PaneSession, Session, Settings, TabSession, WindowPlace};
use crate::sort::SortSpec;
use crate::update::UpdateView;

pub use accounts::{AccountJob, ConnectError, LetterJob};
pub use agent_panel::{
    AgentOpView, AgentRowState, AgentShow, AgentView, AgentsView, ApprovalView, Harness,
};
pub use agent_sync::{AgentBin, AgentCopy, AgentSync};
pub use agents::{AGENT_OPS, AGENT_TOLD, AgentId, AgentOp, AgentOpState, ToDelete};
pub use bastions::{
    BastionAnswer, BastionDelete, BastionDraft, BastionForm, BastionTestJob, BastionTrialView,
    BastionView, RouteView, bastion_draft,
};
pub use clip::{
    ClipJob, CopiedFrom, CopiedView, CopiedWhat, MenuAt, MenuChoice, MenuJob, MenuTarget,
    PropertiesJob,
};
pub use closing::{CloseChoice, CloseUnsent, CloseUnsentView};
pub use compare::{
    CompareChoices, CompareCounts, CompareDownloadView, CompareEnd, CompareEndView, CompareJob,
    CompareLineView, CompareLines, CompareLost, CompareProgress, CompareSideView, CompareView,
    NO_SYNC_TO_A_SERVER, RemoteContents, SyncConfirmView, SyncPart, SyncPartView, ToDownload,
};
pub use compare_files::{
    CompareFileSide, CompareFilesDownload, CompareFilesJob, CompareFilesLines, CompareFilesSave,
    CompareFilesSaved, CompareFilesState, CompareFilesVerdict, CompareFilesView, FileFacts,
    FileSide, FilesProgress, FilesRead, SAVE_CLOSED, Written,
};
pub use connections::{
    CONNECTIONS_SETTINGS, ConnectionView, ConnectionsGo, ConnectionsView, FormAnswer, SettingsGo,
    connection_draft, form_is_saved,
};
pub use disk_usage::{DiskUsageJob, MAX_USAGE_ROWS, NO_DISK_USAGE, UsageItem, UsageThereJob};
pub use drops::DropHint;
pub use duplicates::{
    DupCopyView, DupGroupView, DuplicatesJob, DuplicatesView, KeepCopy, LOWER_THE_MINIMUM,
    MIN_UNREADABLE, NOTHING_MARKED, PROTECTED_TEXT, keep_one_text, parse_min,
};
pub use git::{GitJob, GitLine};
pub use kept_olds::{KeptOldGroup, KeptOldView};
pub use keys::{
    FileFault, KEYMAP_FILE_MAX, KeyCategoryView, KeyCell, KeyDone, KeyLoser, KeyRow, KeymapFileJob,
    KeymapPreview, KeymapState, KeysView, SchemeDiffRow,
};
pub use links::{LinkCheckJob, LinkKindView, LinkView, NO_LINK_HERE};
pub use multi_rename::{MultiRenameView, NO_MULTI_RENAME, RenameLineView, RenameLines};
pub use ops::{
    Asker, BinCheckJob, Conflict, ConflictChoice, DestCheckJob, DestRefused, Facts, LimitKind,
    OpAnswer, OpControl, OpJob, RenameCheckJob, ReplaceAsk, ReplaceChoice, ReplaceLimit,
    RoomChoice, SendBackChoice,
};
pub use palette::{PaletteLine, PaletteView};
pub use pane::MAX_CLOSED;
pub use passwords::PasswordJob;
pub use preview::{Content, EditJob, PreviewJob, ViewToken};
pub use results::{
    AdvancedWindow, FindEnd, FindJob, FindProgress, PlaceChoice, PlaceKind, ResultCheckJob,
    ResultFactsJob, ResultsStore, ResultsTab, Unreadable,
};
pub use search::{
    HereEnd, HereJob, IndexNotice, IndexRoots, MAX_HITS, PastSearch, SEARCH_ROWS, ScopeView,
    SearchJob, SearchRow, SearchView,
};
pub use sessions::{
    ConnectJob, HopJob, KeyLine, NamesJob, RememberView, RemoteQuestion, RemoteQuestionKind,
    SessionView,
};
pub use settings::{
    ConnectionsFold, DriveChoice, DriveRow, FavoriteCheckJob, FavoritesFold, FolderSwitch,
    HistoryCount, LastChange, MoveTo, NotDefault, NoteKind, NoteTopic, SaveFailKind, SaveFailure,
    SearchHistory, SectionMove, SectionSwitch, SettingChange, SettingsFile, SettingsNote,
    SettingsSection, SettingsValues, SettingsView, UiScaleStep,
};
pub use shortcuts::{
    ShortcutCheckJob, ShortcutFunction, ShortcutKind, ShortcutPreview, ShortcutView,
    ShortcutWindow, ShortcutsView,
};
pub use tab::View;
pub use trial::{TrialFailure, TrialJob, TrialView, Tried};
pub use unsent::{UnsentEdition, UnsentFound, UnsentView};
pub use watch::WatchJob;
pub use whats_new::{WhatsNewOpen, WhatsNewView};

pub(crate) use pane::Pane;
pub(crate) use tab::DirSize;
pub(crate) use tab::{ListState, Tab};

/// Lists `dir` for `tab`; its results come back with `generation`.
#[derive(Debug, Clone, PartialEq)]
pub struct ListJob {
    /// The tab.
    pub tab: TabId,
    /// The listing's generation, given back with its results.
    pub generation: u64,
    /// The folder.
    pub dir: PathBuf,
    /// The order to give the entries.
    pub sort: SortSpec,
    /// Which entries the list shows.
    pub filter: Filter,
}

/// Sorts a listing already received again (the sort or the hidden files changed), off the
/// state's lock; the order comes back through [`Core::on_progress`], done, with `generation`.
#[derive(Debug, Clone)]
pub struct SortJob {
    /// The tab.
    pub tab: TabId,
    /// Given back with the order.
    pub generation: u64,
    /// Every entry of the listing.
    pub entries: Arc<[Entry]>,
    /// The new sort.
    pub sort: SortSpec,
    /// Which entries the list shows.
    pub filter: Filter,
    /// The folders' sizes known, by index in `entries`: a sort by size takes them instead of
    /// the folders' 0.
    pub sizes: Arc<HashMap<u32, u64>>,
    /// An order of `entries` already sorted with `sort`, which holds every entry `filter`
    /// shows: the quick filter's text grew. The order is then this one, filtered, not sorted
    /// again.
    pub within: Option<Arc<[u32]>>,
}

impl SortJob {
    /// The order of the entries the filter shows, sorted. Takes time on a big folder: run it
    /// on a worker thread.
    pub fn order(&self) -> Arc<[u32]> {
        let accepts = |i: u32| {
            self.entries
                .get(i as usize)
                .is_some_and(|e| self.filter.accepts(e))
        };
        if let Some(within) = &self.within {
            return within.iter().copied().filter(|&i| accepts(i)).collect();
        }
        let mut order: Vec<u32> = (0..self.entries.len() as u32)
            .filter(|&i| accepts(i))
            .collect();
        self.sort
            .sort_indices_sized(&self.entries, &mut order, &self.sizes);
        order.into()
    }
}

/// Walks a folder for its size, off the window's thread and the state's lock; the size
/// comes back through [`Core::on_size`] with `tab`, `epoch` and `walk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeJob {
    /// The tab whose list shows the folder.
    pub tab: TabId,
    /// The tab's sizes when it was asked: a folder change or Ctrl R makes it late.
    pub epoch: u64,
    /// The walk's number in the tab's sizes, given back with the size: the folder it is for
    /// may sit at another index by then (a refresh replaced the entries).
    pub walk: u32,
    /// The folder.
    pub path: PathBuf,
}

/// The listing under way takes another sort or filter, without reading the disk again: from
/// its next publish on, its batches come sorted with `sort` and `filter`, under `generation`
/// instead of `from`. If that listing is over already, the caller starts a new one with
/// [`list`](Self::list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResortJob {
    /// The tab.
    pub tab: TabId,
    /// The generation of the listing under way.
    pub from: u64,
    /// The generation its batches come under from now on.
    pub generation: u64,
    /// The new sort.
    pub sort: SortSpec,
    /// Which entries the list shows.
    pub filter: Filter,
    /// The folder, for the new listing if the one under way is over.
    pub dir: PathBuf,
}

impl ResortJob {
    /// The listing to start instead, when the one under way is over.
    pub fn list(&self) -> ListJob {
        ListJob {
            tab: self.tab,
            generation: self.generation,
            dir: self.dir.clone(),
            sort: self.sort,
            filter: self.filter.clone(),
        }
    }
}

/// Opens a file with its default program; a failure comes back through
/// [`Core::on_open_failed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenJob {
    /// The tab it was opened from, where the alert goes.
    pub tab: TabId,
    /// The file.
    pub path: PathBuf,
    /// Its name, for the alert.
    pub name: String,
    /// The temporary copy of a file of an archive: opened as a document, never run
    /// ([`OpenFailure::Program`](crate::messages::OpenFailure)).
    pub from_archive: bool,
}

/// Looks at a file's content, off the window's thread and the state's lock: is it an archive?
/// The answer comes back through [`Core::on_looked`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookJob {
    /// The tab it is asked from.
    pub tab: TabId,
    /// The file.
    pub path: PathBuf,
}

/// A line of the command line to carry out off the window's thread and the state's lock:
/// a folder to look for, a program to launch. A folder found comes back through
/// [`Core::on_command_folder`], one missing through [`Core::on_folder_missing`], a launch
/// that failed through [`Core::on_launch_failed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandJob {
    /// The tab the line was run in, where a folder opens and the alert goes.
    pub tab: TabId,
    /// Its folder: the program's working folder.
    pub dir: PathBuf,
    /// What to do.
    pub kind: CommandKind,
}

/// What a [`CommandJob`] does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    /// `cd`: the folder if it is one, else « Dossier introuvable ».
    Cd(PathBuf),
    /// A path typed alone: `folder` if it is one, else `program` launched without arguments.
    FolderOrLaunch {
        /// The folder the path names.
        folder: PathBuf,
        /// The path as typed, variables expanded.
        program: String,
    },
    /// A program and its arguments, launched in `dir` without administrator rights.
    Launch {
        /// The program, variables expanded.
        program: String,
        /// Its arguments, variables expanded.
        args: String,
    },
}

/// What an intent asks of the workers, to do once the state's lock is released.
#[derive(Debug, Default)]
pub struct Effects {
    /// Listings to give up (their tab closed), before the listings to start.
    pub cancel: Vec<TabId>,
    /// Listings to start; each replaces its tab's listing in progress.
    pub list: Vec<ListJob>,
    /// Listings to sort again.
    pub sort: Vec<SortJob>,
    /// Listings under way to sort again as they go.
    pub resort: Vec<ResortJob>,
    /// Files to open.
    pub open: Vec<OpenJob>,
    /// Files whose content may be an archive's (Ctrl PgDn).
    pub look: Vec<LookJob>,
    /// Folder sizes to walk for: a new epoch of a tab gives up that tab's older walks.
    pub sizes: Vec<SizeJob>,
    /// Tabs whose folder walks are given up (a folder change, Ctrl R, the tab closed), before
    /// the walks to start.
    pub cancel_sizes: Vec<TabId>,
    /// Folders whose Git state to read (lot 8): a new epoch of a tab makes its older runs late.
    pub git: Vec<GitJob>,
    /// A measure to start (Ctrl Maj U); it replaces the one under way.
    pub disk_usage: Option<DiskUsageJob>,
    /// The measure to stop (Arrêter, the pane closed).
    pub stop_disk_usage: Option<u64>,
    /// A doublons' search to start in the measure (PR 20); it replaces the one under way.
    pub duplicates: Option<DuplicatesJob>,
    /// The doublons' search to stop (Arrêter, a new search, the measure closed).
    pub stop_duplicates: Option<u64>,
    /// The entry of the measure to look for before a pane opens it.
    pub usage_there: Option<UsageThereJob>,
    /// Lines of the command line to carry out.
    pub commands: Vec<CommandJob>,
    /// Operations to carry out (lot 3): the short ones start now, the others find their
    /// lanes first ([`Core::on_op_lanes`]).
    pub ops: Vec<OpJob>,
    /// Queued operations whose lanes are free: they start now.
    pub op_run: Vec<crate::ops::OpId>,
    /// Pause, resume or cancel operations under way.
    pub op_control: Vec<(crate::ops::OpId, OpControl)>,
    /// Answers an operation's thread waits for.
    pub op_answers: Vec<(crate::ops::OpId, OpAnswer)>,
    /// Journals of cut copies the person gave up (« Abandonner »): the engine removes their
    /// temporary files, then them (lot 8).
    pub cut_discard: Vec<std::path::PathBuf>,
    /// Editions sent back from « Modifications non renvoyées » (PR 8b2): the engine removes
    /// their folder if it is settled, as at the start.
    pub unsent_settle: Vec<std::path::PathBuf>,
    /// What the recycle bin refuses, for the Delete window.
    pub bin_checks: Vec<BinCheckJob>,
    /// Whether the Copy and Move windows' destination will do.
    pub dest_checks: Vec<DestCheckJob>,
    /// Whether the names committed in the rename field of results tabs are taken in their
    /// result's folder.
    pub rename_checks: Vec<RenameCheckJob>,
    /// What Windows allows for Ctrl Maj F5's links (lot 8).
    pub link_checks: Vec<LinkCheckJob>,
    /// Passwords typed, to try on their archives.
    pub passwords: Vec<PasswordJob>,
    /// Accounts to connect Windows to a server with.
    pub accounts: Vec<AccountJob>,
    /// Drive letters to give SMB shares, for the session only (decision 28).
    pub letters: Vec<LetterJob>,
    /// SMB servers, in lower case, whose accesses opened by Hold close: « Oublier le mot de
    /// passe de nas retenu par Windows » (PR 5), once that server's copies are over.
    pub close_servers: Vec<String>,
    /// Sessions to open to remote connections (sources distantes).
    pub connect: Vec<ConnectJob>,
    /// Whether a server's rename overwrites a name taken, to ask in a folder, once per session
    /// ([`NamesJob`]).
    pub probe_names: Vec<NamesJob>,
    /// Remote sessions to close, before the sessions to open: each with the last attempt given
    /// up ([`ConnectJob::attempt`]), which opens nothing any more, nor do those before it.
    pub disconnect: Vec<(crate::remote::ConnectionId, u64)>,
    /// « Tester » in a connection's form.
    pub test: Vec<TrialJob>,
    /// « Tester » in a bastion's form.
    pub test_bastion: Vec<BastionTestJob>,
    /// Password windows closed: what was typed in them is no longer tried
    /// ([`PasswordJob::ask`]).
    pub password_stops: Vec<u64>,
    /// The clipboard's work (Ctrl C, X, V, Ctrl Shift C…).
    pub clip: Vec<ClipJob>,
    /// Right-click menus to open.
    pub menus: Vec<MenuJob>,
    /// Properties to open (Alt Enter).
    pub properties: Vec<PropertiesJob>,
    /// The entry to read for the quick view and the viewer, in place of the one before;
    /// `Some(None)`: neither needs one any more, stop reading. `None`: no change.
    pub preview: Option<Option<PreviewJob>>,
    /// Files to open in the editor.
    pub edit: Vec<EditJob>,
    /// The copies of editions to watch (F4 on a server's file): each save of one is told by
    /// [`Core::on_edition_saved`] with its folder, until Hold ends.
    pub watch_editions: Vec<PathBuf>,
    /// Hold is to quit.
    pub quit: bool,
    /// The update that is ready is to be installed, once every operation has ended
    /// ([`Core::install_update`]).
    pub install: bool,
    /// The search to run in the index (Ctrl F), in place of the one before.
    pub search: Option<SearchJob>,
    /// The search to run in the open folder (Ctrl F), in place of the one before.
    pub here: Option<HereJob>,
    /// The search in the open folder is of no use any more: stop it. Before [`here`](Self::here).
    pub here_stop: bool,
    /// The comparison to run for « Comparer les dossiers » (lot 8), in place of the one before.
    pub compare: Option<CompareJob>,
    /// The comparison under way is of no use any more (stopped, compared again, the window
    /// closed): stop it. Before [`compare`](Self::compare).
    pub compare_stop: bool,
    /// The two files to read for « Comparer deux fichiers » (lot 8, PR 34).
    pub compare_files: Option<CompareFilesJob>,
    /// The reading under way is of no use any more (the screen closed): stop it. Before
    /// [`compare_files`](Self::compare_files).
    pub compare_files_stop: bool,
    /// The entries of the search's rows shown whose size and date to read, 2 s each at most
    /// ([`Core::on_search_facts`]).
    pub search_facts: Vec<PathBuf>,
    /// The drives the index takes changed: those added beside the defaults
    /// (`Settings::index_drives`) and the defaults left out (`indexSkipped`).
    pub index_roots: Option<IndexRoots>,
    /// The folders the index leaves out changed (`indexExcluded`): the drives are walked
    /// again with them.
    pub index_excluded: Option<Vec<String>>,
    /// The copies' settings changed (`copies`): the speed limit holds at once for the
    /// operations under way, the check for those that start.
    pub copies: Option<crate::settings::Copies>,
    /// The favourites' folders to look at for Paramètres (« introuvable »), in place of the
    /// check before.
    pub favorite_check: Option<FavoriteCheckJob>,
    /// The toolbar's programs to look for, in place of the check before.
    pub shortcut_check: Option<ShortcutCheckJob>,

    /// Failed drives to walk again (« Réessayer »).
    pub index_retry: Vec<char>,
    /// The results to serve under their path, or to forget, before the listings to start
    /// (lot 5, the results tab).
    pub results: Vec<ResultsStore>,
    /// Advanced searches to start (Alt F7, Ctrl R in a results tab).
    pub find: Vec<FindJob>,
    /// The advanced searches of these tabs to stop (Escape, the tab closed), before those to
    /// start.
    pub find_stop: Vec<TabId>,
    /// The size and date to read for results that came without them (Ctrl F's Shift Enter),
    /// as for Alt F7's results of the index.
    pub result_facts: Vec<ResultFactsJob>,
    /// Results a deletion that did not end whole may have taken away, to look for on disk.
    pub result_checks: Vec<ResultCheckJob>,
    /// The Settings window to open, or bring to the front (Ctrl ,, lot 6).
    pub open_settings: bool,
    /// The terminal to open (Ctrl Alt T, lot 6).
    pub terminal: Option<TerminalJob>,
    /// Which terminals and shells this PC has, to find for the Settings window (lot 6).
    pub find_terminals: bool,
    /// Whether agents may connect changed (`Settings::agents`).
    pub agents: bool,
    /// Keys files to write (« Exporter… ») or read (« Importer… »), off the window's thread
    /// (lot 6).
    pub keymap_files: Vec<KeymapFileJob>,
}

/// A terminal to open (Ctrl Alt T): the one of Ligne de commande, in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalJob {
    /// The tab it was asked from, where a failure is said.
    pub tab: TabId,
    /// Its folder: the active pane's, beside the archive or the results' folder.
    pub dir: PathBuf,
    /// Which terminal: the one chosen, or the default that is there when a part of it is
    /// not.
    pub terminal: crate::settings::Terminal,
    /// The one chosen was not there: the one opened is the default.
    pub fell_back: bool,
    /// On an SFTP pane: `ssh` on its server, in its folder; `dir` is then a local folder of the
    /// tab's history, or the other pane's, or none (empty).
    pub ssh: Option<crate::terminal::Ssh>,
}

impl Effects {
    /// Adds what `other` asks, after what this asks.
    pub fn merge(&mut self, other: Effects) {
        self.cancel.extend(other.cancel);
        self.list.extend(other.list);
        self.sort.extend(other.sort);
        self.resort.extend(other.resort);
        self.open.extend(other.open);
        self.look.extend(other.look);
        self.sizes.extend(other.sizes);
        self.cancel_sizes.extend(other.cancel_sizes);
        self.commands.extend(other.commands);
        self.ops.extend(other.ops);
        self.op_run.extend(other.op_run);
        self.op_control.extend(other.op_control);
        self.op_answers.extend(other.op_answers);
        self.bin_checks.extend(other.bin_checks);
        self.dest_checks.extend(other.dest_checks);
        self.rename_checks.extend(other.rename_checks);
        self.link_checks.extend(other.link_checks);
        self.passwords.extend(other.passwords);
        self.accounts.extend(other.accounts);
        self.letters.extend(other.letters);
        self.close_servers.extend(other.close_servers);
        self.connect.extend(other.connect);
        self.probe_names.extend(other.probe_names);
        self.disconnect.extend(other.disconnect);
        self.test.extend(other.test);
        self.test_bastion.extend(other.test_bastion);
        self.password_stops.extend(other.password_stops);
        self.clip.extend(other.clip);
        self.menus.extend(other.menus);
        self.properties.extend(other.properties);
        if other.preview.is_some() {
            self.preview = other.preview;
        }
        self.edit.extend(other.edit);
        self.quit |= other.quit;
        self.install |= other.install;
        if other.search.is_some() {
            self.search = other.search;
        }
        if other.here.is_some() {
            self.here = other.here;
        }
        self.here_stop |= other.here_stop;
        if other.compare.is_some() {
            self.compare = other.compare;
        }
        self.compare_stop |= other.compare_stop;
        if other.compare_files.is_some() {
            self.compare_files = other.compare_files;
        }
        self.compare_files_stop |= other.compare_files_stop;
        if other.usage_there.is_some() {
            self.usage_there = other.usage_there;
        }
        self.search_facts.extend(other.search_facts);
        if other.index_roots.is_some() {
            self.index_roots = other.index_roots;
        }
        if other.index_excluded.is_some() {
            self.index_excluded = other.index_excluded;
        }
        if other.copies.is_some() {
            self.copies = other.copies;
        }
        if other.favorite_check.is_some() {
            self.favorite_check = other.favorite_check;
        }
        if other.shortcut_check.is_some() {
            self.shortcut_check = other.shortcut_check;
        }

        self.index_retry.extend(other.index_retry);
        self.results.extend(other.results);
        self.find.extend(other.find);
        self.find_stop.extend(other.find_stop);
        self.result_facts.extend(other.result_facts);
        self.result_checks.extend(other.result_checks);
        self.open_settings |= other.open_settings;
        if other.terminal.is_some() {
            self.terminal = other.terminal;
        }
        self.find_terminals |= other.find_terminals;
        self.agents |= other.agents;
        self.keymap_files.extend(other.keymap_files);
    }

    /// Whether there is nothing to do.
    pub fn is_empty(&self) -> bool {
        self.cancel.is_empty()
            && self.list.is_empty()
            && self.sort.is_empty()
            && self.resort.is_empty()
            && self.open.is_empty()
            && self.look.is_empty()
            && self.sizes.is_empty()
            && self.cancel_sizes.is_empty()
            && self.commands.is_empty()
            && self.ops.is_empty()
            && self.op_run.is_empty()
            && self.op_control.is_empty()
            && self.op_answers.is_empty()
            && self.bin_checks.is_empty()
            && self.dest_checks.is_empty()
            && self.rename_checks.is_empty()
            && self.link_checks.is_empty()
            && self.passwords.is_empty()
            && self.accounts.is_empty()
            && self.letters.is_empty()
            && self.close_servers.is_empty()
            && self.connect.is_empty()
            && self.probe_names.is_empty()
            && self.disconnect.is_empty()
            && self.test.is_empty()
            && self.test_bastion.is_empty()
            && self.password_stops.is_empty()
            && self.clip.is_empty()
            && self.menus.is_empty()
            && self.properties.is_empty()
            && self.preview.is_none()
            && self.edit.is_empty()
            && !self.quit
            && !self.install
            && self.search.is_none()
            && self.here.is_none()
            && !self.here_stop
            && self.compare.is_none()
            && !self.compare_stop
            && self.compare_files.is_none()
            && !self.compare_files_stop
            && self.usage_there.is_none()
            && self.search_facts.is_empty()
            && self.index_roots.is_none()
            && self.index_excluded.is_none()
            && self.copies.is_none()
            && self.favorite_check.is_none()
            && self.shortcut_check.is_none()
            && self.index_retry.is_empty()
            && self.results.is_empty()
            && self.find.is_empty()
            && self.find_stop.is_empty()
            && self.result_facts.is_empty()
            && self.result_checks.is_empty()
            && !self.open_settings
            && self.terminal.is_none()
            && !self.find_terminals
            && !self.agents
            && self.keymap_files.is_empty()
    }
}

/// Why [`Core::rows`] gave no rows; the view asks again after the next snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// The generation asked for is no longer the tab's.
    Stale,
    /// No tab has this id (it was closed).
    UnknownTab,
}

/// The environment variables of a path typed in the path line (`%APPDATA%\Hold`). Reading
/// them touches neither the disk nor the network: it runs under the state's lock. `hold-win`
/// gives Windows' own expansion.
pub trait ExpandVars: Send + Sync {
    /// `text` with every `%NAME%` of a variable that exists replaced by its value, without
    /// case as Windows reads names; an unknown `%NAME%` stays as it is.
    fn expand(&self, text: &str) -> String;
}

/// No variables: `text` as it is.
struct NoVars;

impl ExpandVars for NoVars {
    fn expand(&self, text: &str) -> String {
        text.to_string()
    }
}

/// What the state needs from the system and cannot ask itself: the local time zone, for
/// the dates, Windows' message for an error code, and the environment variables.
#[derive(Clone)]
pub struct Env {
    /// The time zone the Modified column is written in.
    pub tz: Arc<dyn LocalOffset + Send + Sync>,
    /// Windows' message for an error code, for errors the spec has no sentence for.
    pub os_message: Arc<dyn Fn(u32) -> String + Send + Sync>,
    /// The environment variables of a typed path.
    pub vars: Arc<dyn ExpandVars>,
    /// Which types have an icon per file or a thumbnail, for the rows' icon keys.
    pub icons: Arc<dyn crate::icons::IconKinds>,
    /// Where the remote connections' secrets are kept: Windows' Credential Manager, or the
    /// store in memory of the tests and of Linux (sources distantes, decision 161).
    pub secrets: Arc<dyn crate::remote::SecretStore>,
    /// What Windows is connected to, for « Mon compte Windows » (PR 5): Windows itself, or
    /// the memory of the tests and of Linux.
    pub windows: Arc<dyn crate::remote::WindowsUses>,
    /// Whether the program of a kind Hold carries apart is installed (hold-s3.exe beside
    /// hold.exe); every one for the tests and Linux.
    pub components: Arc<dyn crate::remote::Components>,
    /// The remote kinds offered: Hold's [`OFFERED_KINDS`](crate::remote::OFFERED_KINDS), each
    /// added by its kind's PR; tests give theirs.
    pub offered: &'static [crate::remote::RemoteKind],
    /// The text of `~/.ssh/config`, read at each call and not kept; empty when it is missing
    /// or cannot be read. For the route of a connection ([`crate::remote::route()`]).
    pub ssh_config: Arc<dyn Fn() -> String + Send + Sync>,
    /// The key `~/.ssh/known_hosts` trusts for a host and port, read at each call. For the form
    /// of a bastion ([`BastionForm::read`]), never under the state's lock.
    pub known_key: Arc<KnownKeys>,
}

/// [`Env::known_key`].
pub type KnownKeys = dyn Fn(&str, u16) -> KnownKey + Send + Sync;

/// What `~/.ssh/known_hosts` says of a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownKey {
    /// It trusts this key.
    Trusted {
        /// `ED25519 SHA256:k3J0…`, as `ssh` writes it.
        key: String,
        /// The file it was read in (`C:\Users\moi\.ssh\known_hosts`).
        file: String,
    },
    /// The server was never met, or there is no such file yet.
    NotMet,
    /// The file is there, and cannot be read.
    Unreadable,
}

impl Env {
    /// UTC, error codes as numbers, no environment variables nor `~/.ssh`, the plain icon
    /// kinds: for tests.
    pub fn plain() -> Self {
        Self {
            tz: Arc::new(FixedOffset(0)),
            os_message: Arc::new(|code| format!("erreur {code}")),
            vars: Arc::new(NoVars),
            icons: Arc::new(crate::icons::PlainKinds),
            secrets: Arc::new(crate::remote::MemoryStore::default()),
            windows: Arc::new(crate::remote::MemoryUses::default()),
            components: Arc::new(crate::remote::AllInstalled),
            offered: crate::remote::OFFERED_KINDS,
            ssh_config: Arc::new(String::new),
            known_key: Arc::new(|_, _| KnownKey::NotMet),
        }
    }
}

impl std::fmt::Debug for Env {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Env")
    }
}

/// The state holder views render from and send intents to.
#[derive(Debug)]
pub struct Core {
    /// The left pane, and the right one once it has been shown: hidden, it keeps its tabs.
    pub(crate) panes: Vec<Pane>,
    /// Always a pane shown.
    pub(crate) active_pane: usize,
    /// Two panes shown (Ctrl F11).
    pub(crate) split: bool,
    pub(crate) drives: Vec<Drive>,
    pub(crate) show_hidden: bool,
    pub(crate) window: Option<WindowPlace>,
    pub(crate) keymap: Vec<KeyBinding>,
    /// The settings' `keymap`, as written, saved back as it is.
    pub(crate) keymap_overrides: serde_json::Value,
    pub(crate) env: Env,
    /// Where Hold's own update stands (ADR 0006).
    pub(crate) update: UpdateView,
    /// « Quoi de neuf »: the page open at start, the version seen.
    pub(crate) whats_new: whats_new::WhatsNew,
    /// Shift ↑ ↓ under way: they mark (`true`) or unmark, until Shift is let go or another
    /// intent comes.
    pub(crate) mark_run: Option<bool>,
    /// A drag that selects under way (decision 161): the marks before it, kept here rather
    /// than in the page, which does not know every row's.
    pub(crate) drag: Option<intents::DragMarks>,
    /// Where letters typed in a pane go (`letters`).
    pub(crate) letters: Letters,
    /// The drive letters of SMB connections opened from the drives' window, given once their
    /// share is read ([`Core::connection_open`]).
    pub(crate) letters_after: Vec<LetterJob>,
    /// The function key bar is shown (`functionBar`).
    pub(crate) function_bar: bool,
    /// The toolbar and its shortcuts (`shortcutBar`, `shortcutNames`, `shortcuts`).
    pub(crate) toolbar: shortcuts::Toolbar,
    /// The program F4 opens files in (`editor`); `None` for Notepad.
    pub(crate) editor: Option<String>,
    /// The commands run, the most recent first.
    pub(crate) command_history: Vec<String>,
    /// La palette de commandes (Ctrl K) is open.
    pub(crate) palette: bool,
    /// The last actions run from it, the most recent first.
    pub(crate) palette_recent: Vec<crate::keymap::Action>,
    /// The settings' `favorites`, as written (see [`crate::favorites`]).
    pub(crate) favorites: serde_json::Value,
    /// The saved remote connections (`connections`, sources distantes).
    pub(crate) book: crate::remote::Book,
    /// The saved bastions (`bastions`).
    pub(crate) bastions: crate::remote::Bastions,
    /// The section « Bastions » of Paramètres is folded (`bastionsFolded`).
    pub(crate) bastions_folded: bool,
    /// The operations, their queue, the copies window, the questions, undo and redo.
    pub(crate) ops: ops::Ops,
    /// The archives' passwords asked for.
    pub(crate) asks: passwords::Asks,
    /// The servers' accounts asked for.
    pub(crate) accounts: accounts::Accounts,
    /// The remote connections' sessions, open or opening.
    pub(crate) sessions: sessions::Sessions,
    /// The S3 component: installed or not, silent at its last try.
    pub(crate) component: component::Component,
    /// The connections of a day, for addresses typed without a connection.
    pub(crate) typed: typed::Typed,
    /// The agents connected.
    pub(crate) agents: agents::Agents,
    /// Agents may connect (`agents`).
    pub(crate) agents_access: settings::AgentsAccess,
    /// The quick view and the viewer.
    pub(crate) preview: preview::Previews,
    /// The clock the operations' times are read on.
    clock: ops::Clock,
    /// The folder sizes kept from one launch to the next (lot 3).
    pub(crate) kept: crate::sizes_cache::KeptSizes,
    /// The colour tags (lot 8), read from `tags.json` once at start.
    pub(crate) tags: crate::tags::TagStore,
    /// The old files kept on servers, and the deletions of what copies kept there (PR 8b3).
    kept_olds: kept_olds::KeptOldsState,
    /// The view asked for the tags in the rows ([`Core::tags_show`]): masked on main until
    /// PR 32 (decision 216).
    pub(crate) tags_shown: bool,
    /// The right-click menu open, and the last menu number given out.
    pub(crate) menu: Option<clip::OpenMenu>,
    next_menu: u64,
    /// The last text the clipboard took (Ctrl Shift C, Ctrl Alt C).
    pub(crate) copied: Option<CopiedView>,
    /// « Rechercher partout » (lot 5).
    pub(crate) search: search::Searches,
    /// Alt F7's window, while it is open.
    pub(crate) advanced: Option<results::AdvancedWin>,
    /// The names Alt F7 searched for, the most recent first (« Rechercher »'s list).
    pub(crate) advanced_names: Vec<String>,
    /// « Comparer les dossiers », while it is open (lot 8).
    pub(crate) compare: Option<compare::CompareWin>,
    /// Its options kept for the next opening (`compare`).
    pub(crate) compare_kept: crate::settings::CompareOptions,
    /// « Comparer deux fichiers », while it is open (lot 8, PR 34).
    pub(crate) compare_files: Option<compare_files::CompareFilesWin>,
    /// Its « Ignorer les espaces et fins de ligne », kept for the next opening.
    pub(crate) compare_files_spaces: bool,
    /// The folders of the disk the tabs last arrived in, for the sidebar's Récents
    /// (`recentFolders`): the most recent first, kept in the settings.
    pub(crate) recent_folders: Vec<String>,
    /// Windows' folders found, as `hold-win` read them off the window's thread; empty until.
    pub(crate) known_folders: Vec<KnownFolder>,
    /// Ctrl M's window, while it is open (lot 8).
    pub(crate) multi_rename: Option<multi_rename::MultiRenameWin>,
    /// Ctrl Maj F5's window, while it is open (lot 8).
    pub(crate) link: Option<links::LinkWin>,
    /// Utilisation du disque, while it is open (lot 8).
    pub(crate) disk_usage: Option<disk_usage::Usage>,
    /// The last measure's token.
    pub(crate) usage_token: u64,
    /// The session's tabs have been listed ([`start`](Self::start)).
    pub(crate) started: bool,
    /// What launches of `hold.exe` asked while a window waited for an answer, in order.
    pub(crate) waiting_requests: VecDeque<OpenRequest>,
    /// The Settings window's part: the file's state, the notes, the last change (lot 6).
    pub(crate) settings_state: settings::SettingsState,
    /// The settings lot 6 adds: theme, accent, startup, display, panes, command line.
    pub(crate) prefs: crate::settings::Prefs,
    /// Where the Settings window was.
    pub(crate) settings_window: Option<WindowPlace>,
    /// The Settings window is open.
    pub(crate) settings_open: bool,
    /// Berth's theme and accent, read from its settings; `None`: Berth is not installed.
    pub(crate) berth: Option<crate::look::BerthLook>,
    /// Windows' accent colour, `(light, dark)`, when read.
    pub(crate) windows_accent: Option<(String, String)>,
    /// The terminals and shells this PC has, once found.
    pub(crate) terminals: Option<crate::terminal::Installed>,
    /// Ctrl Alt T opened another terminal than the one chosen, this session: said once.
    pub(crate) terminal_fell_back: bool,
    /// The personal folder: Ctrl T's « Sur le dossier personnel », the startup's tab.
    pub(crate) home: PathBuf,
    /// The last tab id and the last generation given out.
    next_tab: u64,
    next_generation: u64,
}

impl Core {
    /// The state of the settings' session; its tabs are listed by [`start`](Self::start).
    /// A first launch, or a session without tabs, opens `home` (the personal folder).
    pub fn new(settings: Settings, home: PathBuf, env: Env) -> Self {
        let mut core = Self {
            panes: Vec::new(),
            active_pane: 0,
            split: false,
            drives: Vec::new(),
            show_hidden: settings.show_hidden,
            window: settings.window,
            keymap: Vec::new(),
            keymap_overrides: serde_json::Value::Null,
            env,
            update: UpdateView::default(),
            whats_new: whats_new::WhatsNew::new(settings.last_seen_version.clone()),
            mark_run: None,
            drag: None,
            letters: settings.letters,
            letters_after: Vec::new(),
            function_bar: settings.function_bar,
            toolbar: shortcuts::Toolbar::new(
                settings.shortcuts.clone(),
                settings.shortcut_bar,
                settings.shortcut_names,
            ),
            editor: settings.editor.clone(),
            command_history: settings
                .command_history
                .iter()
                .take(crate::settings::COMMAND_HISTORY)
                .cloned()
                .collect(),
            palette: false,
            palette_recent: palette::read_recent(&settings.palette_recent),
            favorites: settings.favorites.clone(),
            book: crate::remote::Book::read(&settings),
            bastions: crate::remote::Bastions::read(&settings),
            bastions_folded: settings.bastions_folded,
            ops: ops::Ops::default(),
            asks: passwords::Asks::default(),
            accounts: accounts::Accounts::default(),
            sessions: sessions::Sessions::default(),
            component: component::Component::default(),
            typed: typed::Typed::default(),
            agents: agents::Agents::default(),
            agents_access: settings::AgentsAccess::new(settings.agents),
            preview: preview::Previews::default(),
            clock: ops::Clock(Arc::new(std::time::Instant::now)),
            kept: crate::sizes_cache::KeptSizes::default(),
            tags: crate::tags::TagStore::default(),
            kept_olds: kept_olds::KeptOldsState::default(),
            tags_shown: false,
            menu: None,
            next_menu: 0,
            copied: None,
            search: search::Searches::new(&settings.search_history, &settings.index_drives),
            advanced: None,
            multi_rename: None,
            link: None,
            compare: None,
            compare_kept: settings.compare,
            compare_files: None,
            compare_files_spaces: settings.compare.ignore_spaces,
            disk_usage: None,
            usage_token: 0,
            advanced_names: settings
                .advanced_names
                .iter()
                .take(crate::settings::ADVANCED_NAMES)
                .cloned()
                .collect(),
            recent_folders: (settings.recent_folders.iter())
                .take(crate::settings::RECENT_FOLDERS)
                .cloned()
                .collect(),
            known_folders: Vec::new(),
            started: false,
            waiting_requests: VecDeque::new(),
            settings_state: settings::SettingsState::default(),
            prefs: settings.prefs.clone(),
            settings_window: settings.settings_window,
            settings_open: false,
            berth: None,
            windows_accent: None,
            terminals: None,
            terminal_fell_back: false,
            home: crate::path::clean(&home.to_string_lossy()).unwrap_or(home),
            next_tab: 0,
            next_generation: 0,
        };
        core.set_keymap(settings.keymap.clone());
        let mut session = settings.clamped_session();
        // (« À l'ouverture », lot 6)
        if core.prefs.startup.tabs == crate::settings::StartupTabs::Home {
            session.panes.clear();
            session.active_pane = 0;
        }
        match core.prefs.startup.panes {
            crate::settings::StartupPanes::One => session.split = false,
            crate::settings::StartupPanes::Two => session.split = true,
            crate::settings::StartupPanes::Last => {}
        }
        for pane in session.panes {
            let tabs = pane
                .tabs
                .into_iter()
                .map(|t| {
                    let id = core.new_tab_id();
                    let mut tab = Tab::new(id, PathBuf::from(t.path), t.sort, t.view, t.locked);
                    tab.group_by = t.group_by;
                    tab
                })
                .collect();
            core.panes.push(Pane::new(tabs, pane.active));
        }
        if core.panes.is_empty() {
            // (a tab that is not a copy: the view and sort of a new tab)
            let id = core.new_tab_id();
            let (sort, view) = core.new_tab_look();
            core.panes.push(Pane::new(
                vec![Tab::new(id, core.home.clone(), sort, view, false)],
                0,
            ));
        }
        core.split = session.split;
        if core.split && core.panes.len() == 1 {
            // two panes asked for, one written: the second on the left one's folder
            let tab = core.new_right_tab();
            core.panes.push(Pane::new(vec![tab], 0));
        }
        core.active_pane = session.active_pane.min(core.shown() - 1);
        // (the folders opened at launch are reached already: nobody opened them, they are no
        // recent folders, and a Hold launched and closed leaves its file as it was)
        for tab in core.panes.iter_mut().flat_map(|p| p.tabs.iter_mut()) {
            tab.reached = Some(tab.path().to_path_buf());
        }
        core
    }

    /// The lot 6 settings as they are now.
    pub fn prefs(&self) -> &crate::settings::Prefs {
        &self.prefs
    }

    /// The settings to keep: the hidden files, the session as it is now, the window.
    pub fn settings(&self) -> Settings {
        let mut settings = Settings {
            show_hidden: self.show_hidden,
            session: Session {
                panes: self
                    .panes
                    .iter()
                    .map(|p| PaneSession {
                        tabs: p
                            .tabs
                            .iter()
                            .map(|t| TabSession {
                                // (a results tab is the folder it was on before)
                                path: t.kept_path().to_string_lossy().into_owned(),
                                sort: t.sort,
                                view: t.view,
                                locked: t.locked,
                                group_by: t.group_by,
                            })
                            .collect(),
                        active: p.active,
                    })
                    .collect(),
                active_pane: self.active_pane,
                split: self.split,
            },
            window: self.window,
            keymap: self.keymap_overrides.clone(),
            letters: self.letters,
            function_bar: self.function_bar,
            shortcut_bar: self.toolbar.shown,
            shortcut_names: self.toolbar.names,
            shortcuts: self.toolbar.written.clone(),
            agents: self.agents_access.on,
            editor: self.editor.clone(),
            command_history: self.command_history.clone(),
            palette_recent: self.palette_recent_written(),
            favorites: self.favorites.clone(),
            search_history: self.search.history.clone(),
            index_drives: self.search.index_drives.clone(),
            advanced_names: self.advanced_names.clone(),
            settings_window: self.settings_window,
            recent_folders: self.recent_folders.clone(),
            compare: crate::settings::CompareOptions {
                ignore_spaces: self.compare_files_spaces,
                ..self.compare_kept
            },
            prefs: self.prefs.clone(),
            bastions_folded: self.bastions_folded,
            last_seen_version: self.whats_new.seen.clone(),
            ..Settings::default()
        };
        self.book.write(&mut settings);
        self.bastions.write(&mut settings);
        settings
    }

    /// The sort and view of a new tab that is not a copy of another (« Vue » and « Tri
    /// d'un nouvel onglet »).
    pub(crate) fn new_tab_look(&self) -> (SortSpec, View) {
        (
            self.prefs.panes.new_tab_sort.spec(),
            self.prefs.panes.new_tab_view,
        )
    }

    /// Where the window is, kept with the settings.
    pub fn set_window(&mut self, place: WindowPlace) {
        self.window = Some(place);
    }

    /// Windows' folders found (Bureau, Documents…), read off the window's thread. Returns
    /// whether they changed.
    pub fn set_known_folders(&mut self, found: Vec<KnownFolder>) -> bool {
        if self.known_folders == found {
            return false;
        }
        self.known_folders = found;
        true
    }

    /// The drives the sidebar shows. Returns whether they changed.
    pub fn set_drives(&mut self, drives: Vec<Drive>) -> bool {
        if self.drives == drives {
            return false;
        }
        self.drives = drives;
        true
    }

    /// Whether the drives were read: they are a moment after the start.
    pub fn drives_known(&self) -> bool {
        !self.drives.is_empty()
    }

    /// Where Hold's own update stands.
    pub fn update(&self) -> &UpdateView {
        &self.update
    }

    /// Claims an update check: when one may run ([`UpdateView::wants_check`]), the state
    /// becomes [`UpdateView::Checking`] and it returns `true`. The periodic check and the
    /// user's go through here, so two never run at once.
    pub fn begin_update_check(&mut self) -> bool {
        let wants = self.update.wants_check();
        if wants {
            self.update = UpdateView::Checking;
        }
        wants
    }

    /// Claims the install of the update that is ready: the state becomes
    /// [`UpdateView::Installing`] and it returns its version; `None`, and nothing changes,
    /// when no update is ready (a second click while it installs).
    pub(crate) fn begin_update_install(&mut self) -> Option<String> {
        let UpdateView::Ready { version } = &self.update else {
            return None;
        };
        let version = version.clone();
        self.update = UpdateView::Installing {
            version: version.clone(),
        };
        Some(version)
    }

    /// Whether Hold's update is being installed: nothing starts any more, and no agent comes in.
    pub fn installing(&self) -> bool {
        matches!(self.update, UpdateView::Installing { .. })
    }

    /// Stores where Hold's own update stands, to publish.
    pub fn set_update(&mut self, update: UpdateView) {
        self.update = update;
    }

    /// Which entries tab `t` of pane `p` shows: the hidden files as set, and its quick
    /// filter.
    pub(crate) fn filter(&self, p: usize, t: usize) -> Filter {
        Filter {
            show_hidden: self.show_hidden,
            name: self.tab(p, t).filter.as_ref().map(|f| f.folded.clone()),
        }
    }

    pub(crate) fn new_tab_id(&mut self) -> TabId {
        self.next_tab += 1;
        TabId(self.next_tab)
    }

    pub(crate) fn next_generation(&mut self) -> u64 {
        self.next_generation += 1;
        self.next_generation
    }

    /// The pane and index of tab `id`.
    pub(crate) fn locate(&self, id: TabId) -> Option<(usize, usize)> {
        self.panes
            .iter()
            .enumerate()
            .find_map(|(p, pane)| pane.tabs.iter().position(|t| t.id == id).map(|t| (p, t)))
    }

    pub(crate) fn tab(&self, p: usize, t: usize) -> &Tab {
        &self.panes[p].tabs[t]
    }

    pub(crate) fn tab_mut(&mut self, p: usize, t: usize) -> &mut Tab {
        &mut self.panes[p].tabs[t]
    }

    /// How many panes are shown: the first `shown()` of `panes`.
    pub(crate) fn shown(&self) -> usize {
        if self.split {
            self.panes.len().min(2)
        } else {
            1
        }
    }

    /// The second pane's first tab: on the left pane's folder, with its sort and view; not
    /// listed yet.
    pub(crate) fn new_right_tab(&mut self) -> Tab {
        let left = &self.panes[0];
        let tab = &left.tabs[left.active];
        let (dir, sort, view) = (tab.path().to_path_buf(), tab.sort, tab.view);
        let id = self.new_tab_id();
        Tab::new(id, dir, sort, view, false)
    }

    /// The active pane and its active tab.
    pub(crate) fn active(&self) -> (usize, usize) {
        (self.active_pane, self.panes[self.active_pane].active)
    }
}

impl Settings {
    fn clamped_session(&self) -> Session {
        self.clone().clamped().session
    }
}
