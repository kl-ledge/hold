//! The typed snapshot the state publishes to the views (event `hold://snapshot`, a few
//! kilobytes). Views render it and send intents back; they keep no state of their own.
//! It never carries the rows: the view asks for the ones it shows ([`Core::rows`], ADR 0005).
//!
//! The JSON shape is the contract with the TypeScript side (`apps/hold/src/lib/snapshot.ts`),
//! pinned by `tests/fixtures/snapshot.json`.

use serde::{Deserialize, Serialize};

use crate::drive::DriveKind;
use crate::favorites::{self, Favorite};
use crate::format::{free_fr, free_of_fr};
use crate::history;
use crate::keymap::{self, Action, KeyBinding};
use crate::listing::TabId;
use crate::messages::{self, Alert};
use crate::ops::names;
use crate::ops::view::{DialogView, OpsView, RenameView};
use crate::path;
use crate::settings::{FolderId, Letters, SectionEntry, SectionId, SidebarSection};
use crate::sort::SortSpec;
use crate::state::{
    AdvancedWindow, AgentsView, Content, CopiedView, Core, DuplicatesView, ListState, ResultsTab,
    SearchView, SettingsView, Tab, View, ViewToken,
};
use crate::update::UpdateView;

/// Everything the views render.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// The panes shown, left to right: one, or two with `split`.
    pub panes: Vec<PaneView>,
    /// Two panes shown (Ctrl F11, « Deux volets »).
    pub split: bool,
    /// The index of the active pane.
    pub active_pane: usize,
    /// The drives, for the drives popup.
    pub drives: Vec<DriveView>,
    /// Hidden files are shown (Ctrl H), in every tab.
    pub show_hidden: bool,
    /// Which key does what.
    pub keymap: Vec<KeyBinding>,
    /// Where Hold's own update stands: the title bar's « Mise à jour prête » pill.
    pub update: UpdateView,
    /// « Quoi de neuf »: the page open at start, and the notes to show again.
    pub whats_new: crate::state::WhatsNewView,
    /// The command line's prompt: the active pane's folder and `>` (`D:\Projets\berth>`).
    pub prompt: String,
    /// Where letters typed in a pane go (`letters` in `settings.json`).
    pub letters: Letters,
    /// The function key bar is shown (`functionBar` in `settings.json`).
    pub function_bar: bool,
    /// The function key bar's seven buttons, left to right: Voir, Modifier, Copier,
    /// Déplacer, Nouveau dossier, Supprimer, Quitter.
    pub function_keys: Vec<FunctionKey>,
    /// The toolbar of the shortcuts, under the title bar.
    pub shortcuts: crate::state::ShortcutsView,
    /// The favourites menu (Ctrl D, the star), first level first.
    pub favorites: Vec<FavoriteView>,
    /// The saved remote connections and their groups (sources distantes): nothing shows them
    /// before the views of the kinds' PRs. Never a secret.
    pub connections: crate::state::ConnectionsView,
    /// Paramètres › « Anciens fichiers gardés » (PR 8b3): by server, the most recent first.
    pub kept_old: Vec<crate::state::KeptOldGroup>,
    /// The question at closing (PR 8b3, maquette `fermeture-non-renvoyes`): one window for the
    /// copies of F4 with changes their server does not have; `None` when it is not asked.
    pub close_unsent: Option<crate::state::CloseUnsent>,
    /// The remote kinds offered ([`OFFERED_KINDS`](crate::remote::OFFERED_KINDS)): a saved
    /// connection of another kind has no line in the drives' window (plan, « Inerte sur main »).
    pub offered_kinds: Vec<crate::remote::RemoteKind>,
    /// Paramètres › Connexions is there: « Nouvelle connexion… », « Gérer les connexions… » and
    /// F4 in the drives' window open it. `false` until its PR.
    pub connections_settings: bool,
    /// The operations: the copies window, its indicator, the question asked, undo and redo
    /// (lot 3).
    pub ops: OpsView,
    /// The « Agents » panel and its indicator; `None`, no indicator, until an agent comes.
    pub agents: Option<AgentsView>,
    /// The operation window open (Copier, Supprimer, Nouveau dossier…), if one is.
    pub dialog: Option<DialogView>,
    /// The quick view (Ctrl Q), while it is open: drawn in the place of the inactive pane, or
    /// at the right of the only one. `panes` and `split` stay those it hides.
    pub preview: Option<PreviewView>,
    /// Utilisation du disque (Ctrl Maj U), while it is open: in the place of the inactive
    /// pane, as the quick view, which it closes.
    pub disk_usage: Option<DiskUsageView>,
    /// Les doublons of the measure open (lot 8, PR 21): `None` until « Chercher les doublons »
    /// starts a search there, and again once the list is closed or the measure is.
    pub duplicates: Option<DuplicatesView>,
    /// The viewer (F3), while it is open.
    pub viewer: Option<ViewerView>,
    /// « Rechercher partout » (Ctrl F), while it has the cursor or a text (lot 5).
    pub search: Option<SearchView>,
    /// The tooltip of « Rechercher partout »: where the index stands; empty before the
    /// index says anything.
    pub index_tip: String,
    /// Alt F7's window, while it is open (lot 5).
    pub advanced: Option<AdvancedWindow>,
    /// Ctrl M's window, while it is open (lot 8): its lines come by slices
    /// ([`Core::multi_rename_lines`]).
    pub multi_rename: Option<crate::state::MultiRenameView>,
    /// La palette de commandes (Ctrl K), while it is open.
    pub palette: Option<crate::state::PaletteView>,
    /// Ctrl Maj F5's window, while it is open (lot 8).
    pub link: Option<crate::state::LinkView>,
    /// « Comparer les dossiers », while it is open (lot 8): its lines come by slices
    /// ([`Core::compare_lines`]).
    pub compare: Option<crate::state::CompareView>,
    /// « Comparer deux fichiers », while it is open (lot 8, PR 34): its rows come by slices
    /// ([`Core::compare_files_lines`]).
    pub compare_files: Option<crate::state::CompareFilesView>,
    /// The settings as the Settings window shows them: the file's state, the notes, the
    /// last change and the values (lot 6).
    pub settings: SettingsView,
    /// The theme, accent and text size both windows wear (lot 6).
    pub theme: crate::look::ThemeView,
    /// Couleurs des fichiers: the rules' colours, in their order, as a row's colour index
    /// reads them (`#C9A24A`); empty while the switch is off.
    pub file_colors: Vec<String>,
    /// The last paths or names the clipboard took: where they were taken lights up once.
    pub copied: Option<CopiedView>,
    /// The sidebar: its settings, Windows' folders, the recent folders and the row lit.
    pub sidebar: SidebarView,
    /// « Modifications non renvoyées » (PR 8b2): what F4 left to send back, editions with a
    /// journal first, the oldest change first, then folders without one. The Settings section
    /// shows them all; the window, one at a time.
    pub unsent: Vec<crate::state::UnsentView>,
    /// The window « Modifications non renvoyées » is shown.
    pub unsent_shown: bool,
    /// Its title: `Modifications non renvoyées (1 sur 3)`; `None` while it is not shown.
    pub unsent_title: Option<String>,
    /// The id of the item of `unsent` it shows; `None` while it is not shown.
    pub unsent_current: Option<String>,
}

/// The sidebar as the files window draws it (`Snapshot.sidebar`). The favourites and the
/// drives are the snapshot's own (`favorites`, `drives`): the bar does not copy them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarView {
    /// What `settings.json` says of it.
    pub settings: SidebarSettings,
    /// Windows' folders found and checked, in the spec's order, by their French names; empty
    /// until Windows has been read, off the window's thread.
    pub folders: Vec<SidebarFolderRow>,
    /// The recent folders, the most recent first, as many as `settings.recents`: the folders
    /// of the disk a tab arrived in, not those opened at launch.
    pub recents: Vec<SidebarRecentRow>,
    /// The folders of the connections folded in the bar, by their paths.
    pub connections_folded: Vec<String>,
    /// The row lit (`favorite:<tree path>`, `folder:<id>`, `drive:<root>`, `recent:<index>`):
    /// the first whose folder is the active pane's, in the order of the sections shown and
    /// unfolded, else its drive; `None` when no row of it is shown.
    pub lit: Option<String>,
}

/// The sidebar's settings, as the bar uses them: the known sections only, in their order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarSettings {
    /// Shown (Ctrl Maj B).
    pub visible: bool,
    /// Left or right.
    pub side: crate::settings::SidebarSide,
    /// In pixels at 100 %, 160 to 360.
    pub width: u16,
    /// The sections Hold knows, in their order: shown (Paramètres' box) and folded.
    pub sections: Vec<crate::settings::SidebarSection>,
    /// Windows' folders checked.
    pub folders: crate::settings::SidebarFolders,
    /// How a drive's room shows.
    pub drive_space: crate::settings::DriveSpace,
    /// How many recent folders show: 5, 10 or 15.
    pub recents: u8,
}

/// One of Windows' folders in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarFolderRow {
    /// Which.
    pub id: crate::settings::FolderId,
    /// As Windows names it (« Documents »).
    pub name: String,
    /// Where it is.
    pub path: String,
}

/// A recent folder in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarRecentRow {
    /// Its name (the last part of the path).
    pub name: String,
    /// Where it is.
    pub path: String,
}

/// Utilisation du disque (Ctrl Maj U), drawn in the place of the inactive pane as the quick
/// view: the folder seen, its map and its list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskUsageView {
    /// The folder seen: the one measured, or one below it.
    pub path: String,
    /// The walk goes on: « Mesure… N fichiers » and « Arrêter ».
    pub running: bool,
    /// Files found so far.
    pub files_so_far: u64,
    /// The folder seen: its total, files and folders below.
    pub total: u64,
    /// Files below the folder seen.
    pub files: u64,
    /// Folders below the folder seen, at every depth.
    pub folders: u64,
    /// Its entries, the biggest first ([`MAX_USAGE_ROWS`](crate::state::MAX_USAGE_ROWS) at most).
    pub rows: Vec<UsageRowView>,
    /// The map, in 0..1 both ways: one cell a row, the smallest in one last cell.
    pub cells: Vec<UsageCellView>,
    /// The row under the pane's cursor.
    pub cursor: u32,
    /// The pane has the keyboard (Tab).
    pub keys: bool,
    /// Retour arrière goes up: the folder seen is below the one measured.
    pub can_go_up: bool,
    /// Folders that could not be listed: « 3 dossiers illisibles : non comptés. »
    pub unreadable: u32,
    /// OneDrive files online only, counted by their size, never read.
    pub online_only: u32,
    /// The walk was stopped (Arrêter, or the drive went away): totals are what it found.
    pub stopped: bool,
    /// The drive went away during the walk.
    pub gone: bool,
    /// The entry asked for is gone: « « rushes » est introuvable : … »; empty otherwise.
    pub say: String,
}

/// A line of the measure's list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRowView {
    /// Its name.
    pub name: String,
    /// A file's size, a folder's total.
    pub size: u64,
    /// Its part of the folder seen, 0..1.
    pub share: f32,
    /// Files in it; 1 for a file.
    pub files: u64,
    /// A folder: Entrée goes into it.
    pub dir: bool,
}

/// A cell of the measure's map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageCellView {
    /// The row it draws; `None` for the cell of the smallest entries.
    pub row: Option<u32>,
    /// How many entries the last cell holds (« 50 autres »); 0 for a row's cell.
    pub rest: u32,
    /// Left, 0..1.
    pub x: f32,
    /// Top, 0..1.
    pub y: f32,
    /// Width, 0..1.
    pub w: f32,
    /// Height, 0..1.
    pub h: f32,
}

/// What the quick view or the viewer shows of an entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewView {
    /// What to ask the text or the bytes with.
    pub token: ViewToken,
    /// The entry's name; `..` on the parent row, empty when the cursor is on nothing.
    pub name: String,
    /// The folder it is in.
    pub folder: String,
    /// What to draw.
    pub content: Content,
    /// The details, label and value: `Type`, `Taille`, `Dimensions`…, `Modifié`.
    pub facts: Vec<[String; 2]>,
    /// The key of its picture for the `hold-icon` protocol, at the Icons view's size.
    pub icon: String,
}

/// The viewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewerView {
    /// The entry and its content.
    pub preview: PreviewView,
    /// Its place among the files of the list, `9 / 32`; `None` on a folder.
    pub position: Option<String>,
    /// There is a file before it.
    pub can_previous: bool,
    /// There is a file after it.
    pub can_next: bool,
    /// The open button's label.
    pub open_label: String,
}

/// A row of the favourites menu: a favourite, a group, or both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteView {
    /// Its name.
    pub name: String,
    /// The underlined letter that picks it, as an index among the name's characters (not
    /// UTF-16 units); `None` when every letter of the name is taken.
    pub accel: Option<u32>,
    /// The folder it opens, as Hold reads it (`%NAME%` expanded); as written when it is not
    /// a path. `None` for a group alone.
    pub path: Option<String>,
    /// The drive letter shown at its right (`D:`); `None` for a group alone and a share.
    pub drive: Option<String>,
    /// Its tip: the path, or `Projets : 3 favoris` for a group alone.
    pub tip: String,
    /// The panes shown whose folder it is: they show a check.
    pub panes: Vec<usize>,
    /// Its submenu; `None` without one.
    pub items: Option<Vec<FavoriteView>>,
    /// A group unfolded in the sidebar; kept from one launch to the next.
    pub unfolded: bool,
}

/// The function key bar's actions, left to right (the spec's « Libellés »).
const FUNCTION_KEYS: [Action; 7] = [
    Action::View,
    Action::Edit,
    Action::CopyToOther,
    Action::MoveToOther,
    Action::NewFolder,
    Action::Delete,
    Action::Quit,
];

/// A button of the function key bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionKey {
    /// What a click does: the action of its key.
    pub action: Action,
    /// Its key in the table in use, as a person reads it (`F3`, `Alt F4`); `None` when the
    /// action has none: the label shows alone.
    pub key: Option<String>,
    /// It works: all seven since lot 4.
    pub enabled: bool,
}

/// One pane: its tab bar, and its active tab in full.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneView {
    /// The tab bar, left to right.
    pub tabs: Vec<TabTitle>,
    /// The index of the active tab in `tabs`.
    pub active_tab: usize,
    /// The active tab: what the path line, the list and the summary show.
    pub tab: TabView,
}

/// A tab in the tab bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabTitle {
    /// The tab, for intents.
    pub id: TabId,
    /// The folder's name, or the drive (`D:`) for a root.
    pub title: String,
    /// Locked: a padlock before the title.
    pub locked: bool,
    /// A remote folder's kind: its icon before the title (sources distantes); `None` for a
    /// local folder and an SMB share.
    pub kind: Option<crate::remote::RemoteKind>,
}

/// One segment of the path line, clickable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crumb {
    /// What it shows: `D:`, a folder's name, `\\server\share`.
    pub name: String,
    /// The folder a click opens.
    pub path: String,
}

/// Where the listing of the tab stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListingState {
    /// Entries are coming in.
    Reading,
    /// The folder is listed.
    Ready,
    /// The folder could not be listed and there was nothing to go back to: no rows but `..`,
    /// no « Ce dossier est vide. », no summary; the alert says why.
    Failed,
}

/// The active tab of a pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabView {
    /// The tab, for intents and [`Core::rows`].
    pub id: TabId,
    /// Its folder: `D:\Projets\berth`.
    pub path: String,
    /// The drive's chip: `D:`, or `\\server\share`.
    pub drive: String,
    /// The path line's segments, root first; the last is the folder.
    pub crumbs: Vec<Crumb>,
    /// The free space at the right of the path line, `612,0 Go libres sur 1,8 To`, or
    /// `612,0 Go libres` in two panes or beside the quick view; `None` when the drive's size
    /// is not known, and inside an archive.
    pub free: Option<String>,
    /// Inside an archive, what is in the place of the free space: `archive zip, lecture seule`.
    pub archive: Option<String>,
    /// The sort, for the column headers' arrow.
    pub sort: SortSpec,
    /// Details or Icons.
    pub view: View,
    /// The path line is a field (Ctrl L).
    pub editing: bool,
    /// Back leads somewhere.
    pub can_back: bool,
    /// Forward leads somewhere.
    pub can_forward: bool,
    /// There is a parent folder.
    pub can_parent: bool,
    /// The list's first row is `..` (at a drive's or a share's root, it is the root's).
    pub parent_row: bool,
    /// How many rows the list has, that first one included.
    pub row_count: u32,
    /// The cursor's row.
    pub cursor: u32,
    /// The name of the entry under the cursor (`Cargo.toml`), for Ctrl Entrée and Ctrl Maj
    /// Entrée; `None` on `..` and in an empty list.
    pub cursor_name: Option<String>,
    /// The generation of the rows: [`Core::rows`] refuses any other.
    pub generation: u64,
    /// Reading, ready or failed.
    pub listing: ListingState,
    /// Entries received so far.
    pub received: u64,
    /// The folder is listed and has nothing to show: « Ce dossier est vide. » under `..`.
    /// Never while the quick filter is set: a filter that keeps nothing is not an empty
    /// folder.
    pub empty: bool,
    /// How many entries shown are marked.
    pub marked: u64,
    /// The line under the list, with the marks before it when there are some and the quick
    /// filter after it when it is set; empty when the listing failed.
    pub summary: String,
    /// The quick filter's text as typed (Ctrl S), while the list is filtered.
    pub filter: Option<String>,
    /// The folder is a favourite: the path line's star is full, and the menu offers
    /// « Retirer des favoris ».
    pub favorite: bool,
    /// The alert line above the list, until the next action.
    pub alert: Option<Alert>,
    /// « Réessayer » at the end of the alert line, when a connection did not open (the host
    /// does not answer, its name is not found): [`Core::alert_retry`].
    pub retry: Option<String>,
    /// The history popup (Alt ↓): the tab's last 20 distinct folders, the most recent at
    /// the top, the open one at step 0.
    pub history: Vec<HistoryPlace>,
    /// The entry being renamed in the list (Shift F6).
    pub rename: Option<RenameView>,
    /// The tab shows a search's results (lot 5): their line, status and gray line. The rows
    /// then have the « Dossier » column ([`RowsPage::folders`](crate::rows::RowsPage)), the
    /// sort may be by it ([`SortKey::Folder`](crate::sort::SortKey)), `path` is the results'
    /// own path, `drive` and `crumbs` are empty.
    pub results: Option<ResultsTab>,
    /// What the pane's line says of Git (lot 8, decision 109): the branch and how far it is,
    /// or « Git trop lent ici ». Absent outside a repository, without Git, and until known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<crate::state::GitLine>,
    /// « Regrouper par » (lot 8): the tab's grouping, for the check of its menu. Absent when
    /// the tab is not grouped.
    #[serde(default, skip_serializing_if = "crate::groups::GroupBy::is_none")]
    pub group_by: crate::groups::GroupBy,
    /// The rows of the groups' headers, in order (lot 8, decision 258): the Icons view lays
    /// them out as bands across its width. Empty, and absent, when the tab is not grouped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_rows: Vec<u32>,
    /// The tab shows its folder flat (Ctrl B): its rows are those of `results`' kind, with the
    /// « Dossier » column under the folder it started from; `path`, `drive` and `crumbs` are that
    /// folder's, and `results` is `None`.
    pub flat: Option<FlatTab>,
    /// A server is reached for this folder: the probe, the account, the shares (SMB), or the
    /// session it waits for (SFTP, FTP, S3). The pane shows it from 300 ms on. Absent
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connecting: Option<ConnectingView>,
}

/// « Connexion à nas… » in a pane, with the address and the step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectingView {
    /// « Connexion à srv.exemple.lan… ».
    pub title: String,
    /// `\\srv.exemple.lan\depot`, `deploy@vps-prod.exemple.fr:22`: in Geist Mono.
    pub target: String,
    /// « Sonde du serveur », « Windows demande des identifiants », « Lecture des partages »,
    /// or the session's (« Authentification par la clé id_ed25519 »); `None` before the first.
    pub step: Option<String>,
    /// The connection whose session it waits for, for « Annuler » (`remote_cancel`); `None` on
    /// an SMB server, where Back (`Action::Back`) leaves the folder and its listing.
    pub connection: Option<crate::remote::ConnectionId>,
}

/// What a flat view shows besides its list (spec `2026-12-26-hold-vue-a-plat-design.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatTab {
    /// The folder it started from.
    pub root: String,
    /// The gray line under the path, in three parts. Its name, in bold: `Lecture…`, `Vue à plat
    /// arrêtée`, `Vue à plat`.
    pub title: String,
    /// Its counts: `19 fichiers dans 10 dossiers · 3 marqués`. The folders skipped are not in
    /// it: they come after, [`skipped`](Self::skipped).
    pub status: String,
    /// The keys it ends with: `Ctrl B ou Retour arrière pour revenir`, `Échap arrête`.
    pub hint: String,
    /// It reads: the thin coral bar.
    pub reading: bool,
    /// Once read, the count of the folders skipped, the button that unfolds them: `2 dossiers
    /// illisibles, sautés`. `None` without any.
    pub skipped: Option<String>,
    /// The folders skipped, in the order met, each with why.
    pub skipped_folders: Vec<SkippedFolder>,
    /// Once read, without a single file: what the pane says in place of its list.
    pub empty: Option<FlatEmpty>,
}

/// A folder a flat view could not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFolder {
    /// Its whole path.
    pub path: String,
    /// `accès refusé`…
    pub reason: String,
}

/// A flat view without a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatEmpty {
    /// `Aucun fichier`.
    pub title: String,
    /// `« Vide » et ses 3 sous-dossiers ne contiennent aucun fichier.`
    pub text: String,
}

/// A folder of the history popup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPlace {
    /// Its name: `berth`, or the drive (`D:`) for a root.
    pub name: String,
    /// Its path: `D:\Projets\berth`.
    pub path: String,
    /// What to send to `history_go`: places back (negative) or forward (positive); 0 for
    /// the folder open, which has the check.
    pub step: i32,
}

/// A drive of the sidebar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveView {
    /// Its root, for `drive_open`: `C:\`.
    pub root: String,
    /// `Système (C:)`, `Disque local (D:)`.
    pub name: String,
    /// `188,0 Go libres sur 1,0 To`; `None` when the size is not known.
    pub free: Option<String>,
    /// Its icon in the drives popup.
    pub kind: DriveIcon,
    /// The share of it in use, 0 to 1, for the gauge.
    pub used: f32,
    /// The active tab is on this drive.
    pub current: bool,
}

/// The icon of a drive in the drives popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DriveIcon {
    /// A disk: fixed, optical, RAM, or not known.
    Disk,
    /// A removable drive.
    Usb,
    /// A network drive.
    Net,
    /// The Linux distributions of WSL.
    Wsl,
}

impl Core {
    /// The sidebar; `tree`, the favourites as `Snapshot.favorites` shows them.
    fn sidebar_view(&self, tree: &[Favorite]) -> SidebarView {
        let s = &self.prefs.sidebar;
        // (checked, and found: a folder Windows did not give has no row)
        let folders: Vec<SidebarFolderRow> = (FolderId::ALL.into_iter())
            .filter(|&id| s.folders.shown(id))
            .filter_map(|id| {
                let found = self.known_folders.iter().find(|k| k.id == id)?;
                Some(SidebarFolderRow {
                    id,
                    name: id.name().to_string(),
                    path: found.path.to_string_lossy().into_owned(),
                })
            })
            .collect();
        let recents: Vec<SidebarRecentRow> = (self.recent_folders.iter())
            .take(usize::from(s.recents))
            .map(|p| SidebarRecentRow {
                name: path::title(std::path::Path::new(p)),
                path: p.clone(),
            })
            .collect();
        let lit = self.sidebar_lit(tree, &folders, &recents);
        SidebarView {
            settings: SidebarSettings {
                visible: s.visible,
                side: s.side,
                width: s.width,
                sections: self.offered_sections(),
                folders: s.folders,
                drive_space: s.drive_space,
                recents: s.recents,
            },
            folders,
            recents,
            connections_folded: self.book.folded().to_vec(),
            lit,
        }
    }

    /// The known sections of the sidebar, Connexions left out while no remote kind is offered
    /// (spec of the sidebar: before, nothing shows it, neither the bar, its menu nor Paramètres).
    pub(crate) fn offered_sections(&self) -> Vec<SidebarSection> {
        let mut entries = self.prefs.sidebar.sections.clone();
        self.offered_entries(&mut entries);
        entries.iter().filter_map(SectionEntry::known).collect()
    }

    /// Connexions, once offered, in a file written before it: unchecked, at the end (where
    /// [`SectionId::ALL`] puts it), until a change of it writes it there.
    pub(crate) fn take_up_connections(&mut self, id: SectionId) {
        let missing =
            !(self.prefs.sidebar.known_sections().iter()).any(|s| s.id == SectionId::Connections);
        if id == SectionId::Connections && missing && !self.env.offered.is_empty() {
            (self.prefs.sidebar.sections)
                .push(SectionEntry::Known(SectionId::Connections.default_entry()));
        }
    }

    /// The known sections in the order a move works on, the sidebar's: with Connexions at the end,
    /// once offered, in a file written before it.
    pub(crate) fn movable_sections(&self) -> Vec<SidebarSection> {
        let mut known = self.prefs.sidebar.known_sections();
        if !self.env.offered.is_empty() && !known.iter().any(|s| s.id == SectionId::Connections) {
            known.push(SectionId::Connections.default_entry());
        }
        known
    }

    /// `sections` for a view, as [`offered_sections`](Self::offered_sections) leaves them.
    pub(crate) fn offered_entries(&self, sections: &mut Vec<SectionEntry>) {
        let has = |s: &[SectionEntry]| {
            s.iter()
                .any(|e| e.known().is_some_and(|k| k.id == SectionId::Connections))
        };
        if self.env.offered.is_empty() {
            sections.retain(|e| e.known().is_none_or(|k| k.id != SectionId::Connections));
        } else if !has(sections) {
            sections.push(SectionEntry::Known(SectionId::Connections.default_entry()));
        }
    }

    /// The sidebar's row lit: the first whose folder is the active pane's, in the order of
    /// the sections shown and unfolded; else the drive's, when Lecteurs is. `None`: no row of
    /// it is drawn.
    fn sidebar_lit(
        &self,
        tree: &[Favorite],
        folders: &[SidebarFolderRow],
        recents: &[SidebarRecentRow],
    ) -> Option<String> {
        let (ap, at) = self.active();
        let here = self.tab(ap, at).path();
        let is_here = |p: &str| path::same(std::path::Path::new(p), here);
        let open: Vec<SectionId> = (self.offered_sections().into_iter())
            .filter(|s| s.shown && !s.folded)
            .map(|s| s.id)
            .collect();
        for id in &open {
            let found = match id {
                SectionId::Favorites => {
                    (self.favorite_lit(tree, &mut Vec::new(), here)).map(|at| {
                        let at: Vec<String> = at.iter().map(usize::to_string).collect();
                        format!("favorite:{}", at.join("/"))
                    })
                }
                SectionId::Folders => (folders.iter().find(|f| is_here(&f.path)))
                    .map(|f| format!("folder:{}", f.id.key())),
                SectionId::Recents => {
                    (recents.iter().position(|r| is_here(&r.path))).map(|i| format!("recent:{i}"))
                }
                // (the connection the active pane is on: its own place, or for an SMB one, its
                // share or a folder under it, unless that share is a drive of LECTEURS)
                SectionId::Connections => crate::remote::RemoteLocation::from_path(here)
                    .map(|at| at.connection)
                    .or_else(|| self.smb_connection_at(here))
                    .map(|id| format!("connection:{id}")),
                // (the last resort, below)
                SectionId::Drives => None,
            };
            if found.is_some() {
                return found;
            }
        }
        if !open.contains(&SectionId::Drives) {
            return None;
        }
        let label = path::drive_label(here);
        (self.drives.iter())
            .find(|d| match d.kind {
                DriveKind::Wsl => path::is_wsl(here),
                _ => label.eq_ignore_ascii_case(&format!("{}:", d.letter)),
            })
            .map(|d| format!("drive:{}", d.root.to_string_lossy()))
    }

    /// The address in `level` of the first favourite, from the top down, that opens `here`;
    /// `at`, the address of `level` itself.
    fn favorite_lit(
        &self,
        level: &[Favorite],
        at: &mut Vec<usize>,
        here: &std::path::Path,
    ) -> Option<Vec<usize>> {
        for (i, f) in level.iter().enumerate() {
            at.push(i);
            let dir = f.path.as_deref().and_then(|p| self.favorite_path(p));
            if dir.is_some_and(|d| path::same(&d, here)) {
                return Some(at.clone());
            }
            if let Some(found) =
                (f.items.as_deref()).and_then(|items| self.favorite_lit(items, at, here))
            {
                return Some(found);
            }
            at.pop();
        }
        None
    }

    /// What the views render now.
    pub fn snapshot(&self) -> Snapshot {
        let (ap, at) = self.active();
        let current = path::drive_label(self.tab(ap, at).path());
        let tree = favorites::read(&self.favorites).0;
        Snapshot {
            panes: self.panes[..self.shown()]
                .iter()
                .map(|pane| PaneView {
                    tabs: pane
                        .tabs
                        .iter()
                        .map(|t| TabTitle {
                            id: t.id,
                            title: match t.place.results().filter(|_| t.shows_results()) {
                                Some(r) => r.title.clone(),
                                None => self
                                    .remote_pane(t.path())
                                    .map_or_else(|| path::title(t.path()), |r| r.title),
                            },
                            locked: t.locked,
                            kind: crate::remote::RemoteLocation::from_path(t.path())
                                .map(|l| l.kind),
                        })
                        .collect(),
                    active_tab: pane.active,
                    tab: self.tab_view(&pane.tabs[pane.active], &tree),
                })
                .collect(),
            active_pane: self.active_pane,
            split: self.shown() == 2,
            drives: self
                .drives
                .iter()
                .map(|d| DriveView {
                    root: d.root.to_string_lossy().into_owned(),
                    name: d.name_fr(),
                    free: (d.total > 0).then(|| free_of_fr(d.free, d.total)),
                    kind: match d.kind {
                        DriveKind::Removable => DriveIcon::Usb,
                        DriveKind::Network => DriveIcon::Net,
                        DriveKind::Wsl => DriveIcon::Wsl,
                        _ => DriveIcon::Disk,
                    },
                    used: d.used_fraction(),
                    current: match d.kind {
                        DriveKind::Wsl => path::is_wsl(self.tab(ap, at).path()),
                        _ => current.eq_ignore_ascii_case(&format!("{}:", d.letter)),
                    },
                })
                .collect(),
            show_hidden: self.show_hidden,
            keymap: self.keymap.clone(),
            update: self.update.clone(),
            whats_new: self.whats_new.view.clone(),
            prompt: {
                let tab = self.tab(ap, at);
                let dir = tab.results_folder();
                let dir = dir.as_deref().unwrap_or(tab.path());
                match self.remote_pane(dir) {
                    Some(r) => format!("{}>", r.address),
                    None => format!("{}>", dir.to_string_lossy()),
                }
            },
            letters: self.letters,
            function_bar: self.function_bar,
            function_keys: FUNCTION_KEYS
                .iter()
                .map(|&action| FunctionKey {
                    action,
                    key: self
                        .keymap
                        .iter()
                        .find(|b| b.action == action)
                        .map(|b| keymap::shown(&b.keys)),
                    enabled: true,
                })
                .collect(),
            shortcuts: self.shortcuts_view(),
            favorites: self.favorite_views(&tree, &favorites::RESERVED),
            connections: self.connections_view(),
            kept_old: self.kept_old_groups(),
            close_unsent: self.close_unsent_view(),
            offered_kinds: self.env.offered.to_vec(),
            connections_settings: crate::state::CONNECTIONS_SETTINGS,
            ops: self.ops_view(),
            agents: self.agents_view(),
            dialog: self.dialog_view(),
            preview: self.quick_view(),
            disk_usage: self.disk_usage_view(),
            duplicates: self.duplicates_view(),
            viewer: self.viewer_view(),
            search: self.search_view(),
            index_tip: self.index_tip(),
            advanced: self.advanced_view(),
            multi_rename: self.multi_rename_view(),
            palette: self.palette_view(),
            link: self.link_view(),
            compare: self.compare_window_view(),
            compare_files: self.compare_files_view(),
            settings: self.settings_view(),
            theme: crate::look::worn(
                &self.prefs,
                self.berth.as_ref(),
                self.windows_accent.as_ref(),
            ),
            copied: self.copied.clone(),
            sidebar: self.sidebar_view(&tree),
            unsent: self.unsent_views(),
            unsent_shown: self.unsent_current().is_some(),
            unsent_title: self.unsent_title(),
            unsent_current: self.unsent_current().map(str::to_string),
            file_colors: match self.prefs.display.color_rules.enabled {
                true => (self.prefs.display.color_rules.rules.iter())
                    .map(|r| r.color.clone())
                    .collect(),
                false => Vec::new(),
            },
        }
    }

    /// One level of the favourites menu; `reserved`, the letters its own rows keep.
    fn favorite_views(&self, level: &[Favorite], reserved: &[char]) -> Vec<FavoriteView> {
        let accels = favorites::accelerators(level.iter().map(|f| f.name.as_str()), reserved);
        level
            .iter()
            .zip(accels)
            .map(|(f, accel)| {
                let dir = f.path.as_deref().and_then(|p| self.favorite_path(p));
                let path = dir
                    .as_ref()
                    .map(|d| d.to_string_lossy().into_owned())
                    .or_else(|| f.path.clone());
                let drive = dir
                    .as_deref()
                    .map(path::drive_label)
                    .filter(|d| d.len() == 2 && d.ends_with(':'));
                let tip = match (&path, &f.items) {
                    (Some(p), _) => p.clone(),
                    (None, items) => {
                        messages::favorites_tip(&f.name, items.as_ref().map_or(0, Vec::len))
                    }
                };
                FavoriteView {
                    name: f.name.clone(),
                    accel: accel.map(|i| i as u32),
                    path,
                    drive,
                    tip,
                    panes: dir.as_deref().map_or_else(Vec::new, |d| {
                        (0..self.shown())
                            .filter(|&p| {
                                let pane = &self.panes[p];
                                path::same(pane.tabs[pane.active].path(), d)
                            })
                            .collect()
                    }),
                    items: f
                        .items
                        .as_ref()
                        .map(|items| self.favorite_views(items, &[])),
                    unfolded: f.unfolded,
                }
            })
            .collect()
    }

    /// The free space at the right of a drive's path line (`612,0 Go libres sur 1,8 To`, or
    /// `612,0 Go libres` in two panes or beside the quick view); `None` inside an archive or
    /// when the drive's size is not known.
    fn drive_free(&self, drive: &str, in_archive: bool) -> Option<String> {
        self.drives
            .iter()
            .filter(|_| !in_archive)
            .find(|d| d.total > 0 && drive.eq_ignore_ascii_case(&format!("{}:", d.letter)))
            .map(|d| {
                if self.shown() == 2 || self.preview.quick {
                    free_fr(d.free)
                } else {
                    free_of_fr(d.free, d.total)
                }
            })
    }

    /// A pane's active tab; `tree`, the favourites, for its star.
    fn tab_view(&self, tab: &Tab, tree: &[Favorite]) -> TabView {
        // (a flat view shows the folder it started from, not its results' path)
        let flat = tab.flat_root();
        let dir = flat.unwrap_or(tab.path());
        let results = self.results_view(tab).filter(|_| flat.is_none());
        // (a remote folder: its connection's chip, path line, side and summary's end)
        let remote = self.remote_pane(dir);
        let drive = match (&results, &remote) {
            (Some(_), _) => String::new(),
            (None, Some(r)) => r.name.clone(),
            (None, None) => path::drive_label(dir),
        };
        let archive = tab.place.archive();
        let up = tab.up();
        let list = &tab.list;
        let ready = list.state == ListState::Ready;
        let failed = list.state == ListState::Failed;
        let (marked, marked_bytes) = tab.marked();
        TabView {
            id: tab.id,
            path: dir.to_string_lossy().into_owned(),
            crumbs: match &remote {
                Some(r) => r
                    .crumbs
                    .iter()
                    .map(|(name, path)| Crumb {
                        name: name.clone(),
                        path: path.clone(),
                    })
                    .collect(),
                None => path::breadcrumb(dir)
                    .into_iter()
                    .map(|s| Crumb {
                        name: s.name,
                        path: s.path.to_string_lossy().into_owned(),
                    })
                    .collect(),
            },
            free: match &remote {
                Some(r) => Some(r.side.clone()),
                None => self.drive_free(&drive, archive.is_some()),
            },
            archive: archive
                .filter(|a| !a.kind.is_empty())
                .map(|a| messages::archive_label(&a.kind, a.editable)),
            drive,
            sort: tab.sort,
            view: tab.view,
            editing: tab.editing,
            can_back: tab.history.can_back(),
            can_forward: tab.history.can_forward(),
            can_parent: path::up(dir).is_some(),
            parent_row: up && !tab.root_row(),
            row_count: list.rows(up),
            cursor: tab.cursor.row,
            cursor_name: list
                .entry_at(tab.cursor.row, up)
                .map(|e| e.shown_name().to_string()),
            generation: tab.generation,
            listing: match list.state {
                ListState::Ready => ListingState::Ready,
                ListState::Failed => ListingState::Failed,
                ListState::Idle | ListState::Reading => ListingState::Reading,
            },
            received: list.entries.len() as u64,
            empty: ready && list.order.is_empty() && tab.filter.is_none(),
            marked,
            summary: if ready {
                let summary = match path::server(dir) {
                    _ if flat.is_some() => {
                        crate::state::flat::foot(list.files, marked, marked_bytes)
                    }
                    Some(server) => messages::summary_shares(list.dirs, &server, path::is_wsl(dir)),
                    None => messages::summary(list.dirs, list.files, list.bytes),
                };
                let summary = if marked > 0 && flat.is_none() {
                    messages::summary_marked(marked, list.dirs + list.files, marked_bytes, &summary)
                } else {
                    summary
                };
                let summary = match &tab.filter {
                    Some(f) => messages::summary_filtered(&summary, &f.text),
                    None => summary,
                };
                let summary = match &remote {
                    Some(r) => format!("{summary} · {}", r.tail),
                    None => summary,
                };
                match archive {
                    Some(_) => messages::summary_inside(&summary),
                    None => summary,
                }
            } else if failed {
                String::new()
            } else {
                messages::reading(list.entries.len() as u64)
            },
            filter: tab.filter.as_ref().map(|f| f.text.clone()),
            // (a server's folder by its connection's name, never `<sftp c1>`: acceptance 16:00Z)
            alert: tab.alert.as_ref().map(|a| crate::messages::Alert {
                before: self.with_addresses(&a.before),
                subject: self.with_addresses(&a.subject),
                after: self.with_addresses(&a.after),
            }),
            retry: Self::retry_button(tab),
            favorite: favorites::contains(tree, dir, &|p| self.favorite_path(p)),
            history: tab
                .history
                .places(history::PLACES)
                .into_iter()
                .filter_map(|h| {
                    // (a search's results: by their title and their search in words, only
                    // while the tab shows them)
                    let (name, path) = match crate::archive::results_id(&h.path) {
                        Some(_) => {
                            let r = tab.results.as_ref().filter(|_| h.step == 0)?;
                            (r.place.title.clone(), r.place.line.clone())
                        }
                        None => (path::title(&h.path), h.path.to_string_lossy().into_owned()),
                    };
                    Some(HistoryPlace {
                        name,
                        path,
                        step: h.step,
                    })
                })
                .collect(),
            rename: tab.rename.as_ref().and_then(|r| {
                // (through the groups' layout, when the list is grouped)
                let at = list.position(&r.name)?;
                let name = crate::entry::shown_name(&r.name);
                let (a, b) = names::selection(name, r.is_dir);
                Some(RenameView {
                    row: at + u32::from(up),
                    value: name.to_string(),
                    select: [a, b],
                    refusal: r.refusal.clone(),
                })
            }),
            results,
            git: tab.git.line(),
            group_by: tab.group_by,
            group_rows: tab
                .list
                .groups
                .as_ref()
                .map(|g| g.head_rows(up))
                .unwrap_or_default(),
            flat: self.flat_view(tab),
            connecting: self.connecting_view(tab),
        }
    }
}
