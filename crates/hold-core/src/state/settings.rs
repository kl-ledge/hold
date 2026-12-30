//! The settings as the Settings window sees them (lot 6): changing one setting and undoing
//! the last change, the settings file read again while Hold runs, and what the window is
//! told about the file and about entries it could not read.

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::favorites;
use crate::keymap::{KeyNote, Skip, effective_noted};
use crate::ops::pack::PackFormat;
use crate::settings::{
    Accent, DeleteTo, DriveSpace, EnterOpens, FolderId, Letters, NewTabAt, NewTabPath, NewTabSort,
    PackLevel, Prefs, RememberPasswords, SectionId, Settings, SidebarSection, SidebarSide,
    StartupPanes, StartupTabs, Terminal, ThemeChoice, UiScale, ViewerEncoding,
};
use crate::state::View;

/// One setting changed from the Settings window (`settings_apply`). Each lot 6 PR that
/// adds a setting adds a variant. Written `{ "key": "showHidden", "value": true }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", content = "value", rename_all = "camelCase")]
pub enum SettingChange {
    /// Hidden and system files shown (`showHidden`, Ctrl H).
    ShowHidden(bool),
    /// Where a letter typed in a pane goes (`letters`).
    Letters(Letters),
    /// The function key bar shown (`functionBar`).
    FunctionBar(bool),
    /// The toolbar of the shortcuts shown (`shortcutBar`).
    ShortcutBar(bool),
    /// Agents may connect (`agents`). On, it also ends [`Core::hold_agents`]; off while the file is
    /// broken, it is for this run.
    Agents(bool),
    /// The agents' access as it was, with what kept them out for this run: what Annuler puts back,
    /// and nothing written off for good that was not. Kept by the state only.
    #[serde(skip)]
    AgentsBack(AgentsAccess),
    /// The program F4 opens files in (`editor`); `None` for Windows' own.
    Editor(Option<String>),
    /// Thème (`theme`).
    Theme(ThemeChoice),
    /// Accent (`accent`); `None`: Berth's under « Comme Berth », else coral.
    Accent(Option<Accent>),
    /// À l'ouverture (`startup.tabs`).
    StartupTabs(StartupTabs),
    /// Volets at launch (`startup.panes`).
    StartupPanes(StartupPanes),
    /// Taille de l'interface (`display.uiScale`): `Ctrl =`, `Ctrl -` and `Ctrl 0` too.
    UiScale(UiScale),
    /// The Details view's columns shown, in their order (`display.columns`); kept as
    /// [`crate::settings::columns_kept`] says.
    Columns(Vec<crate::settings::Column>),
    /// Couleurs des fichiers (`display.colorRules`), the switch and the whole list; kept as
    /// [`crate::settings::color_rules_kept`] says.
    ColorRules(crate::settings::ColorRules),
    /// Vue d'un nouvel onglet (`panes.newTabView`).
    NewTabView(View),
    /// Tri d'un nouvel onglet (`panes.newTabSort`).
    NewTabSort(NewTabSort),
    /// Nouvel onglet, Ctrl T (`panes.newTabPath`).
    NewTabPath(NewTabPath),
    /// Position of a new tab (`panes.newTabAt`).
    NewTabAt(NewTabAt),
    /// The command line shown under the panes (`commandLine.visible`).
    CommandLine(bool),
    /// The terminal Ctrl Alt T opens (`commandLine.terminal`); `None`: the default.
    Terminal(Option<Terminal>),
    /// The command line's history (`commandHistory`): `[]` is « Effacer », and Annuler
    /// gives it back.
    CommandHistory(Vec<String>),
    /// F8 and Suppr: to the bin or for good (`delete.default`).
    DeleteDefault(DeleteTo),
    /// The Delete window asks before the bin (`delete.confirmRecycle`).
    ConfirmRecycle(bool),
    /// The fastest a copy may write, in MB/s (`copies.speedLimit`); `None` without limit. A
    /// value out of 1 to 10 000 changes nothing.
    SpeedLimit(Option<u32>),
    /// Each file copied is read back and compared (`copies.verify`).
    Verify(bool),
    /// The folders the index leaves out (`indexExcluded`): names and paths.
    IndexExcluded(Vec<String>),
    /// The drives indexed beside the defaults (`indexDrives`).
    IndexDrives(Vec<char>),
    /// The drives indexed by default that are not (`indexSkipped`).
    IndexSkipped(Vec<char>),
    /// A drive checked or unchecked in Recherche et index: `indexDrives` and `indexSkipped`
    /// follow, one change for Annuler.
    IndexDrive(DriveChoice),
    /// Entrée on an archive (`archives.enterOpens`).
    EnterOpens(EnterOpens),
    /// What Alt F5 proposes first (`archives.format`).
    ArchiveFormat(PackFormat),
    /// `archives.level`.
    ArchiveLevel(PackLevel),
    /// `archives.deleteAfter`.
    DeleteAfter(bool),
    /// `archives.rememberPasswords`: `never` forgets those kept now.
    RememberPasswords(RememberPasswords),
    /// F3's long lines go to the line (`viewer.wrap`).
    ViewerWrap(bool),
    /// `viewer.lineNumbers`.
    LineNumbers(bool),
    /// `viewer.encoding`.
    ViewerEncoding(ViewerEncoding),
    /// The searches kept (`searchHistory`, `advancedNames`): `{ searches: [], names: [] }`
    /// is Recherche et index's « Effacer », and Annuler gives them back.
    SearchHistory(SearchHistory),
    /// The sidebar shown (`sidebar.visible`): Ctrl Maj B too.
    SidebarVisible(bool),
    /// `sidebar.side`.
    SidebarSide(SidebarSide),
    /// The edge pulled (`sidebar.width`), brought into [`crate::settings::SIDEBAR_WIDTHS`]:
    /// kept, but no « last change » (the bottom line of Paramètres does not open for it).
    SidebarWidth(u16),
    /// A section's box in Paramètres (`sidebar.sections[].shown`).
    SidebarSectionShown(SectionSwitch),
    /// A section's title folded in the bar (`sidebar.sections[].folded`): kept, but no « last
    /// change ».
    SidebarSectionFolded(SectionSwitch),
    /// A folder of the connections folded in the bar (`connectionGroupsFolded`): kept, but no
    /// « last change ».
    SidebarConnectionsFolded(ConnectionsFold),
    /// A group of the favourites folded in the bar (its `unfolded` in `favorites`): kept, but no
    /// « last change ».
    SidebarFavoritesFolded(FavoritesFold),
    /// The section « Bastions » of Paramètres folded (`bastionsFolded`): kept, but no « last
    /// change ».
    BastionsFolded(bool),
    /// A section moved (`sidebar.sections`): one place up or down, past the known section
    /// beside it, or before or after another, as a drag drops it; one change, which Annuler
    /// undoes at once. A move that leaves the order as it is changes nothing.
    SidebarMove(SectionMove),
    /// The known sections, in their order, as they were: what Annuler and a reset put back.
    /// Kept by the state only.
    #[serde(skip)]
    SidebarSections(Vec<SidebarSection>),
    /// The known sections' order alone, as it was: what Annuler of a move puts back (a box
    /// checked or a title folded since stays). Kept by the state only.
    #[serde(skip)]
    SidebarOrder(Vec<SectionId>),
    /// One of Windows' folders checked or not (`sidebar.folders`).
    SidebarFolder(FolderSwitch),
    /// `sidebar.driveSpace`.
    SidebarDriveSpace(DriveSpace),
    /// How many recent folders show (`sidebar.recents`): 5, 10 or 15; another changes nothing.
    SidebarRecents(u8),
    /// « Rétablir cette rubrique »: every setting of the section back to its default, one
    /// change for Annuler.
    Reset(SettingsSection),
    /// Several settings at once: what a reset replaced, that Annuler puts back. Kept by the
    /// state only, never written nor sent by a view.
    #[serde(skip)]
    Several(Vec<SettingChange>),
    /// What a change of Paramètres › Favoris did (`favorite_edit`), for the bottom line: given
    /// by the state, never sent by a view.
    #[serde(skip_deserializing)]
    Favorite(crate::favorites::FavoriteDone),
    /// The whole of `favorites` as written: what Annuler puts back after a change of Favoris.
    /// Kept by the state only.
    #[serde(skip)]
    Favorites(serde_json::Value),
    /// What a change of Paramètres › Raccourcis clavier did (`keymap_set`, `keymap_reset`,
    /// `keymap_scheme`, the import and the export), for the bottom line: given by the state,
    /// never sent by a view. Written `{ "key": "keys", "value": { "kind": … } }`.
    #[serde(rename = "keys", skip_deserializing)]
    Key(super::keys::KeyDone),
    /// The scheme and the changes as they were: what Annuler puts back after a change of
    /// keys. Kept by the state only.
    #[serde(skip)]
    Keymap(super::keys::KeymapState),
}

/// One step of « Taille de l'interface » (`display.uiScale`): `Ctrl =`, `Ctrl -` and
/// `Ctrl 0`, in the files window (`act`) as in the Settings window (`ui_scale_step`).
/// Written `"up"`, `"down"` or `"reset"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiScaleStep {
    /// One step bigger (`Ctrl =`).
    Up,
    /// One step smaller (`Ctrl -`).
    Down,
    /// Back to 100 % (`Ctrl 0`).
    Reset,
}

/// A drive of Recherche et index, checked (`on`) or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveChoice {
    /// Its letter, `"E"`.
    pub letter: char,
    /// Indexed.
    pub on: bool,
}

/// A section of the sidebar, its box or its fold on (`on`) or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionSwitch {
    /// Which.
    pub id: SectionId,
    /// Checked, or folded.
    pub on: bool,
}

/// A folder of the connections, folded in the sidebar (`on`) or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionsFold {
    /// Its path (`Travail/Serveurs`).
    pub path: String,
    /// Folded.
    pub on: bool,
}

/// A group of the favourites, folded in the sidebar (`on`) or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FavoritesFold {
    /// Where it is in `Snapshot.favorites`, from the first level down.
    pub at: Vec<usize>,
    /// Folded.
    pub on: bool,
}

/// Where a section of the sidebar moves. Written `"up"`, `"down"`, `{ "before": "drives" }`
/// or `{ "after": "drives" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveTo {
    /// One place up (the keyboard).
    Up,
    /// One place down (the keyboard).
    Down,
    /// Just before this section (a drag dropped on its upper half).
    Before(SectionId),
    /// Just after this section (a drag dropped on its lower half).
    After(SectionId),
}

/// A section of the sidebar moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionMove {
    /// Which.
    pub id: SectionId,
    /// Where.
    pub to: MoveTo,
}

impl SectionMove {
    /// The known sections once moved, or `None` when the order stays as it is: a section at
    /// the top moved up, one dropped on itself or where it is.
    fn order(self, known: &[SidebarSection]) -> Option<Vec<SidebarSection>> {
        let at = known.iter().position(|s| s.id == self.id)?;
        let mut next = known.to_vec();
        let moved = next.remove(at);
        let to = match self.to {
            MoveTo::Up => at.checked_sub(1)?,
            MoveTo::Down => Some(at + 1).filter(|&to| to < known.len())?,
            MoveTo::Before(id) | MoveTo::After(id) if id == self.id => return None,
            MoveTo::Before(id) => next.iter().position(|s| s.id == id)?,
            MoveTo::After(id) => next.iter().position(|s| s.id == id)? + 1,
        };
        next.insert(to, moved);
        (next != known).then_some(next)
    }
}

/// One of Windows' folders of the sidebar, checked (`on`) or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSwitch {
    /// Which.
    pub id: FolderId,
    /// Shown.
    pub on: bool,
}

/// Whether agents may connect, and why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentsAccess {
    /// `agents`, which is written.
    pub(crate) on: bool,
    /// They may not for now, whatever `on` says ([`Core::hold_agents`]).
    pub(crate) held: bool,
    /// What the person chose while the file was broken, for this run: it goes before the others.
    pub(crate) for_run: Option<bool>,
}

impl AgentsAccess {
    /// They follow the setting `on`.
    pub(crate) fn new(on: bool) -> Self {
        Self {
            on,
            held: false,
            for_run: None,
        }
    }

    fn may_connect(self) -> bool {
        self.for_run.unwrap_or(self.on && !self.held)
    }

    /// The choice of this run is not what is written.
    fn only_for_run(self) -> bool {
        self.for_run.is_some_and(|on| on != self.on)
    }
}

/// The searches Hold keeps: Ctrl F's and Alt F7's names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHistory {
    /// `searchHistory`.
    pub searches: Vec<crate::settings::KeptSearch>,
    /// `advancedNames`.
    pub names: Vec<String>,
}

/// A section of the Settings window that « Rétablir cette rubrique » resets (Favoris has
/// none: its tree is not a setting with a default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSection {
    /// Général: theme, accent, startup tabs and panes (not the agents' access: a reset gives none).
    General,
    /// Affichage: the interface's size, hidden files.
    Display,
    /// Volets et onglets: the new tab's view, sort, path and position, the function key bar,
    /// a letter alone.
    Panes,
    /// Ligne de commande: shown, its terminal (not the history: « Effacer » is its own).
    CommandLine,
    /// Copies: where F8 sends, the bin's confirmation (PR 6 adds speed and verify).
    Copies,
    /// Recherche et index: the drives indexed, the folders left out (not the history).
    Search,
    /// Archives.
    Archives,
    /// Visionneuse: wrap, line numbers, encoding, F4's editor.
    Viewer,
    /// Barre latérale: shown, side, width, the sections' order, boxes and folds, Windows'
    /// folders, the drives' room, how many recents (not the recent folders: they are data).
    Sidebar,
}

impl SettingsSection {
    /// The settings of the section, each at its default.
    fn defaults(self) -> Vec<SettingChange> {
        let d = Settings::default();
        let p = d.prefs;
        match self {
            Self::General => vec![
                SettingChange::Theme(p.theme),
                SettingChange::Accent(p.accent),
                SettingChange::StartupTabs(p.startup.tabs),
                SettingChange::StartupPanes(p.startup.panes),
            ],
            Self::Display => vec![
                SettingChange::UiScale(p.display.ui_scale),
                SettingChange::ShowHidden(d.show_hidden),
                SettingChange::Columns(p.display.columns.clone()),
                SettingChange::ColorRules(p.display.color_rules.clone()),
            ],
            Self::Panes => vec![
                SettingChange::NewTabView(p.panes.new_tab_view),
                SettingChange::NewTabSort(p.panes.new_tab_sort),
                SettingChange::NewTabPath(p.panes.new_tab_path),
                SettingChange::NewTabAt(p.panes.new_tab_at),
                SettingChange::ShortcutBar(d.shortcut_bar),
                SettingChange::FunctionBar(d.function_bar),
                SettingChange::Letters(d.letters),
            ],
            Self::CommandLine => vec![
                SettingChange::CommandLine(p.command_line.visible),
                SettingChange::Terminal(p.command_line.terminal),
            ],
            Self::Copies => vec![
                SettingChange::SpeedLimit(p.copies.speed_limit),
                SettingChange::Verify(p.copies.verify),
                SettingChange::DeleteDefault(p.delete.default),
                SettingChange::ConfirmRecycle(p.delete.confirm_recycle),
            ],
            Self::Search => vec![
                SettingChange::IndexDrives(d.index_drives),
                SettingChange::IndexSkipped(p.index_skipped),
                SettingChange::IndexExcluded(p.index_excluded),
            ],
            Self::Archives => vec![
                SettingChange::EnterOpens(p.archives.enter_opens),
                SettingChange::ArchiveFormat(p.archives.format),
                SettingChange::ArchiveLevel(p.archives.level),
                SettingChange::DeleteAfter(p.archives.delete_after),
                SettingChange::RememberPasswords(p.archives.remember_passwords),
            ],
            Self::Viewer => vec![
                SettingChange::ViewerWrap(p.viewer.wrap),
                SettingChange::LineNumbers(p.viewer.line_numbers),
                SettingChange::ViewerEncoding(p.viewer.encoding),
                SettingChange::Editor(d.editor),
            ],
            Self::Sidebar => {
                let s = p.sidebar;
                let mut all = vec![
                    SettingChange::SidebarVisible(s.visible),
                    SettingChange::SidebarSide(s.side),
                    SettingChange::SidebarWidth(s.width),
                    SettingChange::SidebarSections(s.known_sections()),
                ];
                all.extend(FolderId::ALL.map(|id| {
                    SettingChange::SidebarFolder(FolderSwitch {
                        id,
                        on: s.folders.shown(id),
                    })
                }));
                all.push(SettingChange::SidebarDriveSpace(s.drive_space));
                all.push(SettingChange::SidebarRecents(s.recents));
                all
            }
        }
    }
}

/// How many settings of each section are not at their default: « Rétablir cette rubrique »
/// says it, and is greyed at 0.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotDefault {
    /// Général.
    pub general: usize,
    /// Affichage.
    pub display: usize,
    /// Volets et onglets.
    pub panes: usize,
    /// Ligne de commande.
    pub command_line: usize,
    /// Copies.
    pub copies: usize,
    /// Recherche et index.
    pub search: usize,
    /// Archives.
    pub archives: usize,
    /// Visionneuse.
    pub viewer: usize,
    /// Raccourcis clavier: the lines changed (« 2 modifiés »).
    pub keys: usize,
    /// Barre latérale (each of Windows' folders counts by itself, the sections' order,
    /// boxes and folds as one).
    pub sidebar: usize,
}

/// `indexExcluded` as kept: trimmed, empty entries and repeats (case ignored) left out.
fn excluded_kept(list: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in list {
        let e = e.trim().to_string();
        if !e.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&e)) {
            out.push(e);
        }
    }
    out
}

/// Drive letters as kept: upper case, letters only, once each.
fn letters_kept(list: Vec<char>) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for l in list.into_iter().map(|l| l.to_ascii_uppercase()) {
        if l.is_ascii_alphabetic() && !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

fn swap<T>(at: &mut T, value: T) -> T {
    std::mem::replace(at, value)
}

/// Where the settings file stands, for the Settings window's banners and bottom line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SettingsFile {
    /// Read and written as usual.
    #[default]
    Ok,
    /// Changed outside Hold and read again; `seq` grows at each reading, so that the
    /// window says it once per reading.
    Reloaded {
        /// The reading's number.
        seq: u64,
    },
    /// Changed outside Hold into something Hold cannot read: nothing is written until it
    /// reads again.
    Broken {
        /// Why, as the reader said it.
        reason: String,
    },
    /// Unreadable at launch, moved aside to `backup`; Hold started from the defaults.
    SetAside {
        /// Where the unreadable file now is.
        backup: String,
    },
    /// Not kept: no `%APPDATA%`, a newer Hold's file, or a file that could not be read.
    NotKept,
}

/// Why the settings could not be saved, five times running (spec « Les réglages qui ne
/// peuvent pas être enregistrés »): what Windows said, and its sort, from which the view words
/// the reason in French.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveFailure {
    /// The sort of the failure, for the reason the banner's title gives.
    pub kind: SaveFailKind,
    /// Windows' error code, when Windows gave one (`None` elsewhere).
    pub code: Option<i32>,
    /// The error as Windows wrote it, its code included: the banner's detail line.
    pub message: String,
    /// The settings file.
    pub path: String,
}

/// The sort of a failed save: one per line of the spec's table « Comment s'écrit la raison ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveFailKind {
    /// « le disque est plein ».
    DiskFull,
    /// « le support est protégé en écriture ».
    ReadOnlyMedia,
    /// « Windows refuse l'écriture du fichier ».
    AccessDenied,
    /// « un autre programme utilise le fichier ».
    InUse,
    /// « le dossier des réglages est introuvable ».
    FolderMissing,
    /// « erreur de Windows <code> », or « erreur inconnue » without a code.
    Other,
}

impl SaveFailKind {
    /// The sort of an error of `kind`, with Windows' error `code` when there is one.
    #[must_use]
    pub fn of(kind: std::io::ErrorKind, code: Option<i32>) -> Self {
        use std::io::ErrorKind as K;
        // (Windows' code first: it says more than the kind, as 32, a file in use, whose kind
        // is only « other »)
        match code {
            Some(112 | 39) => return SaveFailKind::DiskFull,
            Some(19) => return SaveFailKind::ReadOnlyMedia,
            Some(5) => return SaveFailKind::AccessDenied,
            Some(32 | 33) => return SaveFailKind::InUse,
            Some(3) => return SaveFailKind::FolderMissing,
            _ => {}
        }
        match kind {
            K::StorageFull => SaveFailKind::DiskFull,
            K::ReadOnlyFilesystem => SaveFailKind::ReadOnlyMedia,
            K::PermissionDenied => SaveFailKind::AccessDenied,
            K::NotFound => SaveFailKind::FolderMissing,
            _ => SaveFailKind::Other,
        }
    }
}

impl SaveFailure {
    /// The failure of a save of `path` that failed with `error`. Windows' code is kept under
    /// Windows only: elsewhere the same numbers mean other errors.
    #[must_use]
    pub fn new(error: &std::io::Error, path: &std::path::Path) -> Self {
        let code = if cfg!(windows) {
            error.raw_os_error()
        } else {
            None
        };
        SaveFailure {
            kind: SaveFailKind::of(error.kind(), code),
            code,
            message: error.to_string(),
            path: path.display().to_string(),
        }
    }
}

/// What a note is about: the section of the Settings window that shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoteTopic {
    /// An entry of `keymap` (Raccourcis clavier).
    Keymap,
    /// An entry of `favorites` (Favoris).
    Favorites,
    /// Another setting written by hand that took its default (Général).
    General,
}

/// What a [`SettingsNote`] says, for the window to sort the notes without reading their
/// English text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoteKind {
    /// `keymap` is not a list.
    NotAList,
    /// An entry of `keymap` that is not an object, or whose action is not one of this Hold.
    UnknownAction,
    /// An entry of `keymap` without a list of keys.
    NoKeys,
    /// A key of an entry Hold cannot match.
    InvalidKey,
    /// A key of an entry Hold refuses (Windows keeps it, Alt F4 is Quitter's, a key alone that
    /// types a character).
    Refused,
    /// A key of an entry an earlier entry took.
    AlreadyBound,
    /// A third key of an entry: two at most.
    ThirdKey,
    /// An export file's scheme that is not one of this Hold's (never in `settings.json`).
    UnknownScheme,
    /// A Quitter entry without Alt F4: understood, the user's key kept, Alt F4 added.
    QuitGetsAltF4,
    /// A default key an entry took: its action no longer has it (understood).
    Displaced,
    /// A favourite, or another setting, written by hand that Hold could not read (Favoris,
    /// Général).
    Unread,
}

impl From<Skip> for NoteKind {
    fn from(skip: Skip) -> Self {
        match skip {
            Skip::NotAList => Self::NotAList,
            Skip::UnknownAction => Self::UnknownAction,
            Skip::NoKeys => Self::NoKeys,
            Skip::InvalidKey => Self::InvalidKey,
            Skip::Refused => Self::Refused,
            Skip::AlreadyBound => Self::AlreadyBound,
            Skip::ThirdKey => Self::ThirdKey,
            Skip::UnknownScheme => Self::UnknownScheme,
            Skip::QuitGetsAltF4 => Self::QuitGetsAltF4,
        }
    }
}

impl From<&KeyNote> for NoteKind {
    fn from(note: &KeyNote) -> Self {
        note.reason.map_or(Self::Displaced, Self::from)
    }
}

/// A setting written by hand that Hold could not read as written; it stays in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsNote {
    /// Where it shows.
    pub topic: NoteTopic,
    /// What it says.
    pub kind: NoteKind,
    /// What was not understood (English, for the log and a detail line).
    pub text: String,
}

/// The last change made from the Settings window: the bottom line says it, with Annuler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastChange {
    /// The change made; once undone (`undone`), the value put back, or the reset undone.
    pub change: SettingChange,
    /// Grows at each change, and at Annuler: the window shows the line again for a new one.
    pub seq: u64,
    /// Whether Annuler still has something to undo.
    pub undoable: bool,
    /// Annuler undid it: the line says « Annulé : … », without the button.
    pub undone: bool,
}

/// The values the Settings window shows, one per setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsValues {
    /// `showHidden`.
    pub show_hidden: bool,
    /// `letters`.
    pub letters: Letters,
    /// `functionBar`.
    pub function_bar: bool,
    /// `shortcutBar`.
    pub shortcut_bar: bool,
    /// `agents`, but off while [`Core::hold_agents`] lasts: what the switch shows is what holds.
    pub agents: bool,
    /// `editor`.
    pub editor: Option<String>,
    /// `commandHistory`: how many commands it holds (« Effacer » is greyed at 0).
    pub command_history: usize,
    /// `indexDrives`: the drives added to the index's defaults.
    pub index_drives: Vec<char>,
    /// `searchHistory` and `advancedNames`: how many searches (Ctrl F) and names (Alt F7)
    /// they hold (Recherche et index's « Effacer » is greyed when both are 0).
    pub search_history: HistoryCount,
    /// The lot 6 settings, as `settings.json` writes them: `theme`, `accent`, `startup`,
    /// `display`, `panes`, `commandLine`, `delete`, `indexExcluded`, `indexSkipped`,
    /// `archives`, `viewer`.
    #[serde(flatten)]
    pub prefs: Prefs,
}

/// The settings in the snapshot (`Snapshot.settings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    /// Where the file stands.
    pub file: SettingsFile,
    /// The settings could not be saved, five times running: why, the last time. `None` once
    /// a save works, and while the file no longer reads (its own banner keeps the place).
    pub not_saved: Option<SaveFailure>,
    /// The entries written by hand that Hold could not read.
    pub notes: Vec<SettingsNote>,
    /// The last change, for the bottom line.
    pub last: Option<LastChange>,
    /// The agents' access shown was chosen while the file was broken, for this run: the file
    /// says the contrary.
    pub agents_for_run: bool,
    /// The values.
    pub values: SettingsValues,
    /// Each setting's default, as `values` writes it: « Rétablir cette rubrique » lists
    /// « before → after ».
    pub defaults: SettingsValues,
    /// The Settings window is open.
    pub open: bool,
    /// Berth's accent when Berth is installed (« Comme Berth » shows, and « Celui de
    /// Berth » says which); `None`: Berth is not installed.
    pub berth: Option<crate::look::BerthAccent>,
    /// The terminals and shells this PC has, for Ligne de commande's lists (one not there
    /// is shown « introuvable »); `None` until found.
    pub terminals: Option<crate::terminal::Installed>,
    /// How many settings of each section are not at their default.
    pub not_default: NotDefault,
    /// Favoris' tree, while the window is open (empty otherwise).
    pub favorites: Vec<crate::favorites::FavoriteRow>,
    /// Recherche et index's drives, while the window is open (empty otherwise).
    pub drives: Vec<DriveRow>,
    /// Raccourcis clavier, while the window is open (`None` otherwise).
    pub keys: Option<super::keys::KeysView>,
    /// Where the window is asked to go (the drives' window's « Nouvelle connexion… »,
    /// « Gérer les connexions… », F4), until it says it went there.
    pub go: Option<super::connections::SettingsGo>,
}

/// Looks at the favourites' folders, off the window's thread and the state's lock; the
/// answer comes back through [`Core::on_favorite_check`] with `check`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteCheckJob {
    /// Given back with the answer.
    pub check: u64,
    /// Each folder as written, and as Hold reads it (`None`: it reads as no path).
    pub paths: Vec<(String, Option<std::path::PathBuf>)>,
}

/// How many searches and names Recherche et index keeps: « 8 dans Ctrl F, 20 noms dans
/// Alt F7 ».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryCount {
    /// Ctrl F's searches kept (`searchHistory`).
    pub searches: usize,
    /// Alt F7's names kept (`advancedNames`).
    pub names: usize,
}

/// A drive of Paramètres › Recherche et index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveRow {
    /// `D`.
    pub letter: char,
    /// The volume's name; empty when it has none.
    pub label: String,
    /// Its file system; empty when not known.
    pub fs: String,
    /// The index takes it now (its box is checked).
    pub indexed: bool,
    /// The names its index holds; `None` while it has none.
    pub names: Option<u64>,
    /// Indexed without being asked for.
    pub by_default: bool,
    /// A USB stick, a disk in a USB enclosure, a card: « amovible » while not indexed.
    pub removable: bool,
    /// What it is on; `None` when not known.
    pub media: Option<crate::search::Media>,
    /// Its first walk is under way: how far, 0 to 100 (0 while not known yet), for
    /// « en construction · 62 % »; `None` otherwise.
    pub building: Option<u8>,
}

/// The Settings window's part of the state.
#[derive(Debug, Default)]
pub(crate) struct SettingsState {
    pub(crate) file: SettingsFile,
    /// Where the window is asked to go ([`SettingsView::go`]).
    pub(crate) go: Option<super::connections::SettingsGo>,
    /// The last [`SettingsGo::seq`] given.
    pub(crate) go_seq: u64,
    /// The settings could not be saved, five times running ([`SettingsView::not_saved`]).
    pub(crate) not_saved: Option<SaveFailure>,
    /// Notes on settings that took their default when the file was read last.
    pub(crate) read_notes: Vec<String>,
    /// Notes on `keymap`, kept from the last time it was read.
    pub(crate) keymap_notes: Vec<KeyNote>,
    pub(crate) last: Option<LastChange>,
    /// The change that puts back what the last change replaced.
    pub(crate) undo: Option<SettingChange>,
    pub(crate) seq: u64,
    /// The last check of the favourites' folders asked, and what it found not there.
    favorite_check: u64,
    favorites_missing: Vec<String>,
    /// The last keys file read asked (« Importer… »), and its preview.
    pub(crate) keymap_read: u64,
    pub(crate) keymap_preview: Option<super::keys::KeymapPreview>,
}

impl SettingChange {
    /// The setting's name in `settings.json`, as the change is written.
    pub fn key(&self) -> &'static str {
        match self {
            Self::ShowHidden(_) => "showHidden",
            Self::Letters(_) => "letters",
            Self::FunctionBar(_) => "functionBar",
            Self::ShortcutBar(_) => "shortcutBar",
            Self::Agents(_) | Self::AgentsBack(_) => "agents",
            Self::Editor(_) => "editor",
            Self::Theme(_) => "theme",
            Self::Accent(_) => "accent",
            Self::StartupTabs(_) => "startupTabs",
            Self::StartupPanes(_) => "startupPanes",
            Self::UiScale(_) => "uiScale",
            Self::Columns(_) => "columns",
            Self::ColorRules(_) => "colorRules",
            Self::NewTabView(_) => "newTabView",
            Self::NewTabSort(_) => "newTabSort",
            Self::NewTabPath(_) => "newTabPath",
            Self::NewTabAt(_) => "newTabAt",
            Self::CommandLine(_) => "commandLine",
            Self::Terminal(_) => "terminal",
            Self::CommandHistory(_) => "commandHistory",
            Self::DeleteDefault(_) => "deleteDefault",
            Self::ConfirmRecycle(_) => "confirmRecycle",
            Self::SpeedLimit(_) => "speedLimit",
            Self::Verify(_) => "verify",
            Self::IndexExcluded(_) => "indexExcluded",
            Self::IndexDrives(_) => "indexDrives",
            Self::IndexSkipped(_) => "indexSkipped",
            Self::IndexDrive(_) => "indexDrive",
            Self::EnterOpens(_) => "enterOpens",
            Self::ArchiveFormat(_) => "archiveFormat",
            Self::ArchiveLevel(_) => "archiveLevel",
            Self::DeleteAfter(_) => "deleteAfter",
            Self::RememberPasswords(_) => "rememberPasswords",
            Self::ViewerWrap(_) => "viewerWrap",
            Self::LineNumbers(_) => "lineNumbers",
            Self::ViewerEncoding(_) => "viewerEncoding",
            Self::SearchHistory(_) => "searchHistory",
            Self::SidebarVisible(_) => "sidebarVisible",
            Self::SidebarSide(_) => "sidebarSide",
            Self::SidebarWidth(_) => "sidebarWidth",
            Self::SidebarSectionShown(_)
            | Self::SidebarSectionFolded(_)
            | Self::SidebarMove(_)
            | Self::SidebarSections(_)
            | Self::SidebarOrder(_) => "sidebarSections",
            Self::SidebarConnectionsFolded(_) => "sidebarConnectionsFolded",
            Self::SidebarFavoritesFolded(_) => "sidebarFavoritesFolded",
            Self::BastionsFolded(_) => "bastionsFolded",
            Self::SidebarFolder(_) => "sidebarFolders",
            Self::SidebarDriveSpace(_) => "sidebarDriveSpace",
            Self::SidebarRecents(_) => "sidebarRecents",
            Self::Reset(_) => "reset",
            Self::Several(_) => "several",
            Self::Favorite(_) | Self::Favorites(_) => "favorites",
            Self::Key(_) | Self::Keymap(_) => "keymap",
        }
    }

    /// The settings the change touches, by their names: several for a reset.
    fn keys(&self) -> Vec<&'static str> {
        match self {
            Self::Reset(section) => section.defaults().iter().map(Self::key).collect(),
            Self::IndexDrive(_) => vec!["indexDrives", "indexSkipped"],
            Self::Key(_) | Self::Keymap(_) => vec!["keymap", "keyScheme"],
            Self::Several(all) => all.iter().flat_map(Self::keys).collect(),
            one => vec![one.key()],
        }
    }

    /// The change as it is kept: an editor left blank is Windows' own.
    fn kept(self) -> Self {
        match self {
            Self::Editor(e) => Self::Editor(e.filter(|p| !p.trim().is_empty())),
            Self::CommandHistory(mut h) => {
                h.truncate(crate::settings::COMMAND_HISTORY);
                Self::CommandHistory(h)
            }
            Self::SidebarWidth(w) => Self::SidebarWidth(w.clamp(
                *crate::settings::SIDEBAR_WIDTHS.start(),
                *crate::settings::SIDEBAR_WIDTHS.end(),
            )),
            other => other,
        }
    }

    /// Kept, but said nowhere and not undone: the sidebar's edge pulled, a title folded.
    fn quiet(&self) -> bool {
        matches!(
            self,
            Self::SidebarWidth(_)
                | Self::SidebarSectionFolded(_)
                | Self::SidebarConnectionsFolded(_)
                | Self::SidebarFavoritesFolded(_)
                | Self::BastionsFolded(_)
        )
    }
}

impl Core {
    /// Steps « Taille de l'interface » from the state's own value, so that two quick steps
    /// give two. At a bound, or at 100 % already for `Reset`, nothing changes and Annuler
    /// stays as it was; else the step is a change like any, which Annuler puts back.
    pub fn ui_scale_step(&mut self, step: UiScaleStep) -> Effects {
        let now = self.prefs.display.ui_scale;
        let to = match step {
            UiScaleStep::Up => now.up(),
            UiScaleStep::Down => now.down(),
            UiScaleStep::Reset => UiScale::default(),
        };
        if to == now {
            return Effects::default();
        }
        self.apply_setting(SettingChange::UiScale(to))
    }

    /// A column's width, pulled by its header in the pane (`display.columns`): kept, saved,
    /// said nowhere and not undone. A column not shown, or a width the same, changes nothing.
    pub fn column_width(&mut self, id: crate::settings::ColumnId, width: u32) -> Effects {
        let width = width.clamp(
            *crate::settings::COLUMN_WIDTHS.start(),
            *crate::settings::COLUMN_WIDTHS.end(),
        );
        if let Some(c) = self.prefs.display.columns.iter_mut().find(|c| c.id == id) {
            c.width = Some(width);
        }
        Effects::default()
    }

    /// Says where the settings file stands and the notes of its reading, at launch.
    pub fn set_settings_file(&mut self, file: SettingsFile, read_notes: Vec<String>) {
        self.settings_state.file = file;
        self.settings_state.read_notes = read_notes;
    }

    /// The settings file there at launch could not be used: the person may have turned `agents`
    /// off in it, so none connects until a file is read ([`reload_settings`](Self::reload_settings))
    /// or the person turns them on ([`SettingChange::Agents`]). The setting itself, which is written,
    /// does not change.
    pub fn hold_agents(&mut self) {
        self.agents_access.held = true;
    }

    /// Whether agents may connect now.
    pub fn agents_may_connect(&self) -> bool {
        self.agents_access.may_connect()
    }

    /// Applies one setting changed in the Settings window; the hub then saves the settings
    /// as after any change. Annuler puts back the value it replaced.
    pub fn apply_setting(&mut self, change: SettingChange) -> Effects {
        let mut fx = Effects::default();
        let change = change.kept();
        // (a move that leaves the order as it is: no change, and Annuler stays as it was)
        if let SettingChange::SidebarMove(m) = change
            && m.order(&self.movable_sections()).is_none()
        {
            return fx;
        }
        if change.quiet() {
            self.set_setting(change, &mut fx);
            return fx;
        }
        let before = self.set_setting(change.clone(), &mut fx);
        let s = &mut self.settings_state;
        s.seq += 1;
        s.undo = Some(before);
        s.last = Some(LastChange {
            change,
            seq: s.seq,
            undoable: true,
            undone: false,
        });
        fx
    }

    /// Puts back the value the last change replaced, and only it: a change made since in
    /// another way (Ctrl H in the files window) is not undone. A second time does nothing.
    pub fn undo_setting(&mut self) -> Effects {
        let mut fx = Effects::default();
        let Some(undo) = self.settings_state.undo.take() else {
            return fx;
        };
        let put_back = match &undo {
            SettingChange::AgentsBack(access) => SettingChange::Agents(access.may_connect()),
            other => other.clone(),
        };
        // (`Several` cannot be sent to the views: a drive's box put back says the box)
        let several = matches!(put_back, SettingChange::Several(_));
        let reset = (self.settings_state.last.as_ref())
            .map(|l| l.change.clone())
            .filter(|c| {
                several
                    || matches!(
                        c,
                        SettingChange::Reset(_)
                            | SettingChange::Favorite(_)
                            | SettingChange::Key(_)
                            // (the order put back is the state's own: the views get the move)
                            | SettingChange::SidebarMove(_)
                    )
            });
        self.set_setting(undo, &mut fx);
        let s = &mut self.settings_state;
        s.seq += 1;
        s.last = Some(LastChange {
            // (a reset undone says the section, a favourite's change what it did; another
            // change, the value put back)
            change: reset.unwrap_or(put_back),
            seq: s.seq,
            undoable: false,
            undone: true,
        });
        fx
    }

    /// The current value of the setting `like` changes, as a change.
    fn current(&self, like: &SettingChange) -> SettingChange {
        let p = &self.prefs;
        match like {
            SettingChange::ShowHidden(_) => SettingChange::ShowHidden(self.show_hidden),
            SettingChange::Letters(_) => SettingChange::Letters(self.letters),
            SettingChange::FunctionBar(_) => SettingChange::FunctionBar(self.function_bar),
            SettingChange::ShortcutBar(_) => SettingChange::ShortcutBar(self.toolbar.shown),
            // (what holds now, which the switch shows)
            SettingChange::Agents(_) => SettingChange::Agents(self.agents_may_connect()),
            SettingChange::Editor(_) => SettingChange::Editor(self.editor.clone()),
            SettingChange::CommandHistory(_) => {
                SettingChange::CommandHistory(self.command_history.clone())
            }
            SettingChange::Theme(_) => SettingChange::Theme(p.theme),
            SettingChange::Accent(_) => SettingChange::Accent(p.accent),
            SettingChange::StartupTabs(_) => SettingChange::StartupTabs(p.startup.tabs),
            SettingChange::StartupPanes(_) => SettingChange::StartupPanes(p.startup.panes),
            SettingChange::UiScale(_) => SettingChange::UiScale(p.display.ui_scale),
            SettingChange::Columns(_) => SettingChange::Columns(p.display.columns.clone()),
            SettingChange::ColorRules(_) => {
                SettingChange::ColorRules(p.display.color_rules.clone())
            }
            SettingChange::NewTabView(_) => SettingChange::NewTabView(p.panes.new_tab_view),
            SettingChange::NewTabSort(_) => SettingChange::NewTabSort(p.panes.new_tab_sort),
            SettingChange::NewTabPath(_) => SettingChange::NewTabPath(p.panes.new_tab_path),
            SettingChange::NewTabAt(_) => SettingChange::NewTabAt(p.panes.new_tab_at),
            SettingChange::CommandLine(_) => SettingChange::CommandLine(p.command_line.visible),
            SettingChange::Terminal(_) => SettingChange::Terminal(p.command_line.terminal.clone()),
            SettingChange::DeleteDefault(_) => SettingChange::DeleteDefault(p.delete.default),
            SettingChange::ConfirmRecycle(_) => {
                SettingChange::ConfirmRecycle(p.delete.confirm_recycle)
            }
            SettingChange::SpeedLimit(_) => SettingChange::SpeedLimit(p.copies.speed_limit),
            SettingChange::Verify(_) => SettingChange::Verify(p.copies.verify),
            SettingChange::IndexExcluded(_) => {
                SettingChange::IndexExcluded(p.index_excluded.clone())
            }
            SettingChange::IndexDrives(_) => {
                SettingChange::IndexDrives(self.search.index_drives.clone())
            }
            SettingChange::IndexSkipped(_) => SettingChange::IndexSkipped(p.index_skipped.clone()),
            SettingChange::EnterOpens(_) => SettingChange::EnterOpens(p.archives.enter_opens),
            SettingChange::ArchiveFormat(_) => SettingChange::ArchiveFormat(p.archives.format),
            SettingChange::ArchiveLevel(_) => SettingChange::ArchiveLevel(p.archives.level),
            SettingChange::DeleteAfter(_) => SettingChange::DeleteAfter(p.archives.delete_after),
            SettingChange::RememberPasswords(_) => {
                SettingChange::RememberPasswords(p.archives.remember_passwords)
            }
            SettingChange::ViewerWrap(_) => SettingChange::ViewerWrap(p.viewer.wrap),
            SettingChange::LineNumbers(_) => SettingChange::LineNumbers(p.viewer.line_numbers),
            SettingChange::ViewerEncoding(_) => SettingChange::ViewerEncoding(p.viewer.encoding),
            SettingChange::SearchHistory(_) => SettingChange::SearchHistory(SearchHistory {
                searches: self.search.history.clone(),
                names: self.advanced_names.clone(),
            }),
            SettingChange::Favorites(_) => SettingChange::Favorites(self.favorites.clone()),
            SettingChange::Keymap(_) => SettingChange::Keymap(self.keymap_state()),
            SettingChange::SidebarVisible(_) => SettingChange::SidebarVisible(p.sidebar.visible),
            SettingChange::SidebarSide(_) => SettingChange::SidebarSide(p.sidebar.side),
            SettingChange::SidebarWidth(_) => SettingChange::SidebarWidth(p.sidebar.width),
            SettingChange::BastionsFolded(_) => SettingChange::BastionsFolded(self.bastions_folded),
            SettingChange::SidebarSections(_) => {
                SettingChange::SidebarSections(p.sidebar.known_sections())
            }
            SettingChange::SidebarOrder(_) => SettingChange::SidebarOrder(
                (p.sidebar.known_sections().iter()).map(|s| s.id).collect(),
            ),
            SettingChange::SidebarFolder(f) => SettingChange::SidebarFolder(FolderSwitch {
                id: f.id,
                on: p.sidebar.folders.shown(f.id),
            }),
            SettingChange::SidebarDriveSpace(_) => {
                SettingChange::SidebarDriveSpace(p.sidebar.drive_space)
            }
            SettingChange::SidebarRecents(_) => SettingChange::SidebarRecents(p.sidebar.recents),
            other @ (SettingChange::AgentsBack(_)
            | SettingChange::Reset(_)
            | SettingChange::Several(_)
            | SettingChange::IndexDrive(_)
            | SettingChange::Favorite(_)
            | SettingChange::Key(_)
            | SettingChange::SidebarSectionShown(_)
            | SettingChange::SidebarSectionFolded(_)
            | SettingChange::SidebarConnectionsFolded(_)
            | SettingChange::SidebarFavoritesFolded(_)
            | SettingChange::SidebarMove(_)) => other.clone(),
        }
    }

    /// How many settings of `section` are not at their default, as the Settings window shows
    /// them: a value shown as the default counts as the default (m1 of the PR 3 review), with
    /// the same reading as Rétablir's list (`facts.ts`).
    fn not_default(&self, section: SettingsSection) -> usize {
        (section.defaults().iter())
            .filter(|d| self.as_shown(self.current(d)) != self.as_shown((*d).clone()))
            .count()
    }

    /// `change` as the Settings window shows it: « Comme Berth » without Berth is « Comme
    /// Windows »; no accent is Corail unless Berth is followed (« Comme Berth », Berth there:
    /// Berth's then); no terminal is the default one shown, from the terminals found (the
    /// console and Windows PowerShell while none are). Any other setting as it is.
    fn as_shown(&self, change: SettingChange) -> SettingChange {
        let follows_berth = self.prefs.theme == ThemeChoice::Berth && self.berth.is_some();
        match change {
            SettingChange::Theme(ThemeChoice::Berth) if self.berth.is_none() => {
                SettingChange::Theme(ThemeChoice::System)
            }
            SettingChange::Accent(None) if !follows_berth => {
                SettingChange::Accent(Some(Accent::Coral))
            }
            SettingChange::Terminal(None) => SettingChange::Terminal(Some(
                self.terminals
                    .clone()
                    .unwrap_or_default()
                    .default_terminal(),
            )),
            other => other,
        }
    }

    /// The columns were `before`: when the ones shown or their order changed, every tab's rows
    /// do (an extension in the name, the attributes), so they get a new generation and the
    /// view asks for them again. A width alone changes no row.
    fn columns_changed(&mut self, before: &[crate::settings::Column]) {
        let ids = |c: &[crate::settings::Column]| c.iter().map(|c| c.id).collect::<Vec<_>>();
        if ids(before) == ids(&self.prefs.display.columns) {
            return;
        }
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                self.rows_changed(p, t);
            }
        }
    }

    /// The colour rules were `before`: when the switch, or the masks and attributes of the
    /// rules (their count and order too), changed while on, every tab's rows do (a rule's
    /// index), so they get a new generation. A colour or a name alone changes no row: the
    /// colours are the snapshot's (`file_colors`).
    fn color_rules_changed(&mut self, before: &crate::settings::ColorRules) {
        let matching = |c: &crate::settings::ColorRules| {
            c.enabled.then(|| {
                (c.rules.iter())
                    .map(|r| (r.masks.clone(), r.attribute))
                    .collect::<Vec<_>>()
            })
        };
        if matching(before) == matching(&self.prefs.display.color_rules) {
            return;
        }
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                self.rows_changed(p, t);
            }
        }
    }

    /// Sets one setting; gives the change that puts the old value back.
    fn set_setting(&mut self, change: SettingChange, fx: &mut Effects) -> SettingChange {
        match change {
            SettingChange::ShowHidden(on) => {
                let before = SettingChange::ShowHidden(self.show_hidden);
                if self.show_hidden != on {
                    self.toggle_hidden(fx);
                }
                before
            }
            SettingChange::Letters(l) => {
                SettingChange::Letters(std::mem::replace(&mut self.letters, l))
            }
            SettingChange::FunctionBar(on) => {
                SettingChange::FunctionBar(std::mem::replace(&mut self.function_bar, on))
            }
            SettingChange::ShortcutBar(on) => {
                SettingChange::ShortcutBar(std::mem::replace(&mut self.toolbar.shown, on))
            }
            SettingChange::Agents(on) => {
                let access = &mut self.agents_access;
                let before = *access;
                let broken = matches!(self.settings_state.file, SettingsFile::Broken { .. });
                if broken {
                    // (nothing is written: the file mended says again what holds)
                    access.for_run = Some(on);
                } else {
                    // (the person says it: no need to wait for the file)
                    *access = AgentsAccess::new(on);
                }
                fx.agents = true;
                SettingChange::AgentsBack(before)
            }
            SettingChange::AgentsBack(access) => {
                fx.agents = true;
                SettingChange::AgentsBack(std::mem::replace(&mut self.agents_access, access))
            }
            SettingChange::Editor(e) => {
                SettingChange::Editor(std::mem::replace(&mut self.editor, e))
            }
            SettingChange::CommandHistory(h) => {
                SettingChange::CommandHistory(std::mem::replace(&mut self.command_history, h))
            }
            SettingChange::Reset(section) => {
                let changed: Vec<SettingChange> = (section.defaults().into_iter())
                    .filter(|d| self.current(d) != *d)
                    .collect();
                let back = changed
                    .into_iter()
                    .map(|d| self.set_setting(d, fx))
                    .collect();
                SettingChange::Several(back)
            }
            SettingChange::Favorite(done) => SettingChange::Favorite(done),
            SettingChange::Key(done) => SettingChange::Key(done),
            SettingChange::Keymap(state) => SettingChange::Keymap(self.set_keymap_state(state)),
            SettingChange::Favorites(v) => {
                let before = swap(&mut self.favorites, v);
                self.check_favorites(fx);
                SettingChange::Favorites(before)
            }
            SettingChange::Several(all) => {
                SettingChange::Several(all.into_iter().map(|c| self.set_setting(c, fx)).collect())
            }
            SettingChange::Theme(v) => SettingChange::Theme(swap(&mut self.prefs.theme, v)),
            SettingChange::Accent(v) => SettingChange::Accent(swap(&mut self.prefs.accent, v)),
            SettingChange::StartupTabs(v) => {
                SettingChange::StartupTabs(swap(&mut self.prefs.startup.tabs, v))
            }
            SettingChange::StartupPanes(v) => {
                SettingChange::StartupPanes(swap(&mut self.prefs.startup.panes, v))
            }
            SettingChange::Columns(v) => {
                let v = crate::settings::columns_kept(v);
                let before = swap(&mut self.prefs.display.columns, v);
                self.columns_changed(&before);
                SettingChange::Columns(before)
            }
            SettingChange::ColorRules(v) => {
                let v = crate::settings::color_rules_kept(v);
                let before = swap(&mut self.prefs.display.color_rules, v);
                self.color_rules_changed(&before);
                SettingChange::ColorRules(before)
            }
            SettingChange::UiScale(v) => {
                SettingChange::UiScale(swap(&mut self.prefs.display.ui_scale, v))
            }
            SettingChange::NewTabView(v) => {
                SettingChange::NewTabView(swap(&mut self.prefs.panes.new_tab_view, v))
            }
            SettingChange::NewTabSort(v) => {
                SettingChange::NewTabSort(swap(&mut self.prefs.panes.new_tab_sort, v))
            }
            SettingChange::NewTabPath(v) => {
                SettingChange::NewTabPath(swap(&mut self.prefs.panes.new_tab_path, v))
            }
            SettingChange::NewTabAt(v) => {
                SettingChange::NewTabAt(swap(&mut self.prefs.panes.new_tab_at, v))
            }
            SettingChange::CommandLine(v) => {
                SettingChange::CommandLine(swap(&mut self.prefs.command_line.visible, v))
            }
            SettingChange::Terminal(v) => {
                SettingChange::Terminal(swap(&mut self.prefs.command_line.terminal, v))
            }
            SettingChange::DeleteDefault(v) => {
                SettingChange::DeleteDefault(swap(&mut self.prefs.delete.default, v))
            }
            SettingChange::ConfirmRecycle(v) => {
                SettingChange::ConfirmRecycle(swap(&mut self.prefs.delete.confirm_recycle, v))
            }
            SettingChange::SpeedLimit(v) => {
                let v = match v {
                    Some(n) if !crate::settings::SPEED_LIMITS.contains(&n) => {
                        self.prefs.copies.speed_limit
                    }
                    v => v,
                };
                let before = swap(&mut self.prefs.copies.speed_limit, v);
                fx.copies = Some(self.prefs.copies);
                SettingChange::SpeedLimit(before)
            }
            SettingChange::Verify(v) => {
                let before = swap(&mut self.prefs.copies.verify, v);
                fx.copies = Some(self.prefs.copies);
                SettingChange::Verify(before)
            }
            SettingChange::SidebarVisible(v) => {
                SettingChange::SidebarVisible(swap(&mut self.prefs.sidebar.visible, v))
            }
            SettingChange::SidebarSide(v) => {
                SettingChange::SidebarSide(swap(&mut self.prefs.sidebar.side, v))
            }
            SettingChange::SidebarWidth(v) => {
                SettingChange::SidebarWidth(swap(&mut self.prefs.sidebar.width, v))
            }
            SettingChange::BastionsFolded(v) => {
                SettingChange::BastionsFolded(swap(&mut self.bastions_folded, v))
            }
            // (Annuler puts back this box alone: a title folded since stays folded)
            SettingChange::SidebarSectionShown(sw) => {
                self.take_up_connections(sw.id);
                let s = self.prefs.sidebar.section_mut(sw.id);
                let before = s.map_or(sw.on, |s| swap(&mut s.shown, sw.on));
                SettingChange::SidebarSectionShown(SectionSwitch {
                    id: sw.id,
                    on: before,
                })
            }
            SettingChange::SidebarSectionFolded(sw) => {
                self.take_up_connections(sw.id);
                let s = self.prefs.sidebar.section_mut(sw.id);
                let before = s.map_or(sw.on, |s| swap(&mut s.folded, sw.on));
                SettingChange::SidebarSectionFolded(SectionSwitch {
                    id: sw.id,
                    on: before,
                })
            }
            SettingChange::SidebarConnectionsFolded(ConnectionsFold { path, on }) => {
                let before = self.book.folded().contains(&path);
                self.book.fold(&path, on);
                SettingChange::SidebarConnectionsFolded(ConnectionsFold { path, on: before })
            }
            SettingChange::SidebarFavoritesFolded(FavoritesFold { at, on }) => {
                let before = favorites::fold(&mut self.favorites, &at, on).unwrap_or(on);
                SettingChange::SidebarFavoritesFolded(FavoritesFold { at, on: before })
            }
            SettingChange::SidebarMove(m) => {
                // (any move that changes the order: Connexions has its place in it, review PR 6)
                self.take_up_connections(SectionId::Connections);
                let known = self.prefs.sidebar.known_sections();
                let before = known.iter().map(|s| s.id).collect();
                if let Some(next) = m.order(&known) {
                    self.prefs.sidebar.set_known_sections(&next);
                }
                SettingChange::SidebarOrder(before)
            }
            SettingChange::SidebarOrder(order) => {
                let known = self.prefs.sidebar.known_sections();
                let before = known.iter().map(|s| s.id).collect();
                // (each section as it is now, in the order given)
                let put: Vec<SidebarSection> = (order.iter())
                    .filter_map(|id| known.iter().find(|s| s.id == *id).copied())
                    .collect();
                if put.len() == known.len() {
                    self.prefs.sidebar.set_known_sections(&put);
                }
                SettingChange::SidebarOrder(before)
            }
            SettingChange::SidebarSections(known) => {
                let before = self.prefs.sidebar.known_sections();
                self.prefs.sidebar.set_known_sections(&known);
                SettingChange::SidebarSections(before)
            }
            SettingChange::SidebarFolder(f) => {
                let before = swap(self.prefs.sidebar.folders.shown_mut(f.id), f.on);
                SettingChange::SidebarFolder(FolderSwitch {
                    id: f.id,
                    on: before,
                })
            }
            SettingChange::SidebarDriveSpace(v) => {
                SettingChange::SidebarDriveSpace(swap(&mut self.prefs.sidebar.drive_space, v))
            }
            SettingChange::SidebarRecents(v) => {
                let v = if crate::settings::SIDEBAR_RECENTS.contains(&v) {
                    v
                } else {
                    self.prefs.sidebar.recents
                };
                SettingChange::SidebarRecents(swap(&mut self.prefs.sidebar.recents, v))
            }
            SettingChange::IndexExcluded(v) => {
                let v = excluded_kept(v);
                fx.index_excluded = Some(v.clone());
                SettingChange::IndexExcluded(swap(&mut self.prefs.index_excluded, v))
            }
            SettingChange::IndexDrives(v) => {
                let v = letters_kept(v);
                let before = swap(&mut self.search.index_drives, v);
                fx.index_roots = Some(self.index_roots());
                SettingChange::IndexDrives(before)
            }
            SettingChange::IndexSkipped(v) => {
                let v = letters_kept(v);
                let before = swap(&mut self.prefs.index_skipped, v);
                fx.index_roots = Some(self.index_roots());
                SettingChange::IndexSkipped(before)
            }
            SettingChange::IndexDrive(DriveChoice { letter, on }) => {
                let letter = letter.to_ascii_uppercase();
                let (mut added, mut skipped) = (
                    self.search.index_drives.clone(),
                    self.prefs.index_skipped.clone(),
                );
                added.retain(|l| *l != letter);
                skipped.retain(|l| *l != letter);
                // (on: added unless the index takes it by default; off: skipped unless it does
                // not. Not known yet: both ways, which holds whatever the default.)
                let by_default = self.by_default(letter);
                if on && by_default != Some(true) {
                    added.push(letter);
                }
                if !on && by_default != Some(false) {
                    skipped.push(letter);
                }
                SettingChange::Several(vec![
                    self.set_setting(SettingChange::IndexDrives(added), fx),
                    self.set_setting(SettingChange::IndexSkipped(skipped), fx),
                ])
            }
            SettingChange::EnterOpens(v) => {
                SettingChange::EnterOpens(swap(&mut self.prefs.archives.enter_opens, v))
            }
            SettingChange::ArchiveFormat(v) => {
                SettingChange::ArchiveFormat(swap(&mut self.prefs.archives.format, v))
            }
            SettingChange::ArchiveLevel(v) => {
                SettingChange::ArchiveLevel(swap(&mut self.prefs.archives.level, v))
            }
            SettingChange::DeleteAfter(v) => {
                SettingChange::DeleteAfter(swap(&mut self.prefs.archives.delete_after, v))
            }
            SettingChange::RememberPasswords(v) => {
                // (`never`: the engine forgets them once nothing uses an archive,
                // `Core::forgets_passwords`)
                SettingChange::RememberPasswords(swap(
                    &mut self.prefs.archives.remember_passwords,
                    v,
                ))
            }
            SettingChange::ViewerWrap(v) => {
                SettingChange::ViewerWrap(swap(&mut self.prefs.viewer.wrap, v))
            }
            SettingChange::LineNumbers(v) => {
                SettingChange::LineNumbers(swap(&mut self.prefs.viewer.line_numbers, v))
            }
            SettingChange::ViewerEncoding(v) => {
                let before = swap(&mut self.prefs.viewer.encoding, v);
                if before != self.prefs.viewer.encoding {
                    self.reread_preview(fx);
                }
                SettingChange::ViewerEncoding(before)
            }
            SettingChange::SearchHistory(SearchHistory { searches, names }) => {
                SettingChange::SearchHistory(SearchHistory {
                    searches: swap(&mut self.search.history, searches),
                    names: swap(&mut self.advanced_names, names),
                })
            }
        }
    }

    /// The settings file was changed outside Hold and read again: applies the settings
    /// the file changed from `before` (what it held as Hold last wrote or read it; `None`,
    /// all of them), and only those: a change made in the window and not yet written, or
    /// made while the file did not read, stays for the others, and is written next (plan,
    /// point 3). The tabs and the window's place are not read again: those of the window
    /// open prevail.
    pub fn reload_settings(
        &mut self,
        before: Option<Settings>,
        read: Settings,
        read_notes: Vec<String>,
    ) -> Effects {
        let mut fx = Effects::default();
        let read = read.clamped();
        // (the file changed this setting: it held another value before, or nothing)
        macro_rules! changed {
            ($field:ident) => {
                before.as_ref().is_none_or(|b| b.$field != read.$field)
            };
        }
        let mut touched: Vec<&str> = Vec::new();
        if changed!(show_hidden) {
            touched.push("showHidden");
            if self.show_hidden != read.show_hidden {
                self.toggle_hidden(&mut fx);
            }
        }
        let keys_changed = changed!(keymap)
            || before
                .as_ref()
                .is_none_or(|b| b.prefs.key_scheme != read.prefs.key_scheme);
        if keys_changed {
            touched.push("keymap");
            touched.push("keyScheme");
            self.prefs.key_scheme = read.prefs.key_scheme;
            self.set_keymap(read.keymap.clone());
        }
        if changed!(letters) {
            touched.push("letters");
            self.letters = read.letters;
        }
        if changed!(function_bar) {
            touched.push("functionBar");
            self.function_bar = read.function_bar;
        }
        if changed!(shortcut_bar) {
            touched.push("shortcutBar");
            self.toolbar.shown = read.shortcut_bar;
        }
        if changed!(shortcut_names) {
            self.toolbar.names = read.shortcut_names;
        }
        if changed!(shortcuts) {
            self.set_shortcuts(read.shortcuts.clone(), &mut fx);
        }
        if changed!(agents) {
            touched.push("agents");
            self.agents_access.on = read.agents;
            // (turned off by hand since the last reading: at once, whatever was chosen for the run)
            if !read.agents && before.is_some() {
                self.agents_access.for_run = None;
            }
            fx.agents = true;
        }
        // (a file is read at last: what it says holds)
        fx.agents |= std::mem::take(&mut self.agents_access.held);
        // (what the file says holds, a version higher, lower or removed: the next save must
        // not write the one from before over it)
        if changed!(last_seen_version) {
            self.whats_new.seen = read.last_seen_version.clone();
        }
        if changed!(editor) {
            touched.push("editor");
            self.editor = read.editor.clone();
        }
        if changed!(command_history) {
            touched.push("commandHistory");
            self.command_history = read.command_history.clone();
        }
        if changed!(favorites) {
            touched.push("favorites");
            self.favorites = read.favorites.clone();
            self.check_favorites(&mut fx);
        }
        if changed!(connections) || changed!(connection_groups) || changed!(next_connection_id) {
            touched.push("connections");
            self.book = crate::remote::Book::read(&read);
        } else if changed!(connection_groups_folded) {
            self.book.read_folded(&read);
        }
        if changed!(bastions) || changed!(next_bastion_id) {
            touched.push("bastions");
            self.bastions = crate::remote::Bastions::read(&read);
        }
        if changed!(bastions_folded) {
            self.bastions_folded = read.bastions_folded;
        }
        if changed!(advanced_names) {
            touched.push("searchHistory");
            self.advanced_names = read.advanced_names.clone();
        }
        if changed!(search_history) {
            touched.push("searchHistory");
            self.search.history = read.search_history.clone();
        }
        if changed!(index_drives) {
            touched.push("indexDrives");
            self.search.index_drives = read.index_drives.clone();
        }
        // (the lot 6 settings, each by itself)
        macro_rules! pref {
            ($key:literal, $($field:ident).+) => {
                if before.as_ref().is_none_or(|b| b.prefs.$($field).+ != read.prefs.$($field).+) {
                    touched.push($key);
                    self.prefs.$($field).+ = read.prefs.$($field).+.clone();
                }
            };
        }
        pref!("theme", theme);
        pref!("accent", accent);
        pref!("startupTabs", startup.tabs);
        pref!("startupPanes", startup.panes);
        pref!("uiScale", display.ui_scale);
        let columns = self.prefs.display.columns.clone();
        pref!("columns", display.columns);
        self.columns_changed(&columns);
        let color_rules = self.prefs.display.color_rules.clone();
        pref!("colorRules", display.color_rules);
        self.color_rules_changed(&color_rules);
        pref!("newTabView", panes.new_tab_view);
        pref!("newTabSort", panes.new_tab_sort);
        pref!("newTabPath", panes.new_tab_path);
        pref!("newTabAt", panes.new_tab_at);
        pref!("commandLine", command_line.visible);
        pref!("terminal", command_line.terminal);
        pref!("deleteDefault", delete.default);
        pref!("confirmRecycle", delete.confirm_recycle);
        pref!("speedLimit", copies.speed_limit);
        pref!("verify", copies.verify);
        pref!("indexExcluded", index_excluded);
        pref!("indexSkipped", index_skipped);
        pref!("enterOpens", archives.enter_opens);
        pref!("archiveFormat", archives.format);
        pref!("archiveLevel", archives.level);
        pref!("deleteAfter", archives.delete_after);
        pref!("rememberPasswords", archives.remember_passwords);
        pref!("viewerWrap", viewer.wrap);
        pref!("lineNumbers", viewer.line_numbers);
        pref!("viewerEncoding", viewer.encoding);
        pref!("sidebarVisible", sidebar.visible);
        pref!("sidebarSide", sidebar.side);
        pref!("sidebarWidth", sidebar.width);
        pref!("sidebarSections", sidebar.sections);
        pref!("sidebarFolders", sidebar.folders);
        pref!("sidebarDriveSpace", sidebar.drive_space);
        pref!("sidebarRecents", sidebar.recents);
        // (data, not a setting: nothing to undo goes with it)
        if changed!(recent_folders) {
            self.recent_folders = read.recent_folders.clone();
        }
        if touched.contains(&"viewerEncoding") {
            self.reread_preview(&mut fx);
        }
        // (what the engine follows)
        if touched.contains(&"speedLimit") || touched.contains(&"verify") {
            fx.copies = Some(self.prefs.copies);
        }
        if touched.contains(&"indexExcluded") {
            fx.index_excluded = Some(self.prefs.index_excluded.clone());
        }
        if touched.contains(&"indexDrives") || touched.contains(&"indexSkipped") {
            fx.index_roots = Some(self.index_roots());
        }
        let s = &mut self.settings_state;
        s.read_notes = read_notes;
        s.seq += 1;
        s.file = SettingsFile::Reloaded { seq: s.seq };
        // (what Annuler would put back is gone when the file changed the same setting)
        if (s.undo.as_ref()).is_some_and(|u| u.keys().iter().any(|k| touched.contains(k))) {
            s.undo = None;
            if let Some(last) = &mut s.last {
                last.undoable = false;
            }
        }
        fx
    }

    /// Berth's settings read again (`None`: Berth's file is gone or unreadable), and Windows'
    /// accent colour: what « Comme Berth » wears follows.
    pub fn set_look(
        &mut self,
        berth: Option<crate::look::BerthLook>,
        windows_accent: Option<(String, String)>,
    ) -> Effects {
        self.berth = berth;
        self.windows_accent = windows_accent;
        Effects::default()
    }

    /// The Settings window opened or closed: opened, the terminals are found again (one
    /// may have been installed meanwhile), and the favourites' folders looked at. Closed, the
    /// test of a bastion is let go, with the secret typed in it.
    pub fn settings_window_open(&mut self, open: bool) -> Effects {
        self.settings_open = open;
        if !open {
            self.settings_state.keymap_preview = None;
            self.settings_state.go = None;
            self.bastion_test_clear();
        }
        let mut fx = Effects {
            find_terminals: open,
            ..Effects::default()
        };
        self.check_favorites(&mut fx);
        fx
    }

    /// A change made in Paramètres › Favoris, saved at once; Annuler puts the list back as it
    /// was. A folder that is a favourite already changes nothing: the bottom line says so,
    /// without Annuler. A row no longer there (the file changed meanwhile) does nothing.
    pub fn favorite_edit(&mut self, edit: crate::favorites::FavoriteEdit) -> Effects {
        let mut fx = Effects::default();
        let before = self.favorites.clone();
        let vars = self.env.vars.clone();
        let resolve = move |text: &str| crate::path::clean(&vars.expand(text.trim()));
        let Some(done) = favorites::edit(&mut self.favorites, edit, &resolve) else {
            return fx;
        };
        let already = done.kind == crate::favorites::FavoriteDoneKind::Already;
        if !already {
            self.check_favorites(&mut fx);
        }
        let s = &mut self.settings_state;
        s.seq += 1;
        s.undo = (!already).then_some(SettingChange::Favorites(before));
        s.last = Some(LastChange {
            change: SettingChange::Favorite(done),
            seq: s.seq,
            undoable: !already,
            undone: false,
        });
        fx
    }

    /// While the Settings window is open: the favourites' folders to look at, off the
    /// window's thread ([`Effects::favorite_check`]).
    /// Paramètres' Annuler of a change to the favourites is given up (they changed since in
    /// another way); the bottom line keeps saying what was done.
    pub(super) fn drop_favorites_undo(&mut self) {
        let s = &mut self.settings_state;
        if matches!(s.undo, Some(SettingChange::Favorites(_))) {
            s.undo = None;
            if let Some(last) = &mut s.last {
                last.undoable = false;
            }
        }
    }

    pub(super) fn check_favorites(&mut self, fx: &mut Effects) {
        if !self.settings_open {
            return;
        }
        fn paths(rows: &[crate::favorites::FavoriteRow], out: &mut Vec<String>) {
            for r in rows {
                out.extend(r.path.clone());
                paths(r.items.as_deref().unwrap_or_default(), out);
            }
        }
        let mut written = Vec::new();
        paths(&favorites::rows(&self.favorites), &mut written);
        written.sort();
        written.dedup();
        let s = &mut self.settings_state;
        s.favorite_check += 1;
        fx.favorite_check = Some(FavoriteCheckJob {
            check: s.favorite_check,
            paths: written
                .into_iter()
                .map(|w| {
                    let path = self.favorite_path(&w);
                    (w, path)
                })
                .collect(),
        });
    }

    /// The favourites' folders that are not there, as written: « introuvable ». A late
    /// answer (another check asked since) is dropped.
    pub fn on_favorite_check(&mut self, check: u64, missing: Vec<String>) {
        let s = &mut self.settings_state;
        if s.favorite_check == check {
            s.favorites_missing = missing;
        }
    }

    /// The terminals and shells this PC has, found.
    pub fn set_terminals(&mut self, installed: crate::terminal::Installed) -> Effects {
        self.terminals = Some(installed);
        Effects::default()
    }

    /// Where the Settings window is, kept with the settings.
    pub fn set_settings_window(&mut self, place: crate::settings::WindowPlace) {
        self.settings_window = Some(place);
    }

    /// The settings file no longer reads (`Broken`), or reads again after it was (`Ok`).
    pub fn settings_file_changed(&mut self, file: SettingsFile) {
        // (the broken file's banner keeps the place: Hold writes nothing then)
        if matches!(file, SettingsFile::Broken { .. }) {
            self.settings_state.not_saved = None;
        }
        self.settings_state.file = file;
    }

    /// The settings could not be saved, five times running, the last time for `reason`; a
    /// newer reason replaces the one said.
    pub fn settings_save_failed(&mut self, reason: SaveFailure) {
        if !matches!(self.settings_state.file, SettingsFile::Broken { .. }) {
            self.settings_state.not_saved = Some(reason);
        }
    }

    /// A save worked: the settings are on disk again.
    pub fn settings_saved(&mut self) {
        self.settings_state.not_saved = None;
    }

    /// The keys changed from the defaults, as written; the table follows at once.
    pub(crate) fn set_keymap(&mut self, overrides: serde_json::Value) {
        let (table, notes) = effective_noted(self.prefs.key_scheme, &overrides);
        self.keymap = table;
        self.keymap_overrides = overrides;
        self.settings_state.keymap_notes = notes;
    }

    /// The settings as the Settings window shows them.
    pub(crate) fn settings_view(&self) -> SettingsView {
        let s = &self.settings_state;
        let mut notes: Vec<SettingsNote> = Vec::new();
        let mut note = |topic, kind, text: &String| {
            notes.push(SettingsNote {
                topic,
                kind,
                text: text.clone(),
            });
        };
        for n in &s.keymap_notes {
            note(NoteTopic::Keymap, NoteKind::from(n), &n.text);
        }
        for n in &favorites::read(&self.favorites).1 {
            note(NoteTopic::Favorites, NoteKind::Unread, n);
        }
        for n in &crate::shortcuts::read(&self.toolbar.written).1 {
            note(NoteTopic::General, NoteKind::Unread, n);
        }
        for n in &s.read_notes {
            note(NoteTopic::General, NoteKind::Unread, n);
        }
        SettingsView {
            file: s.file.clone(),
            not_saved: s.not_saved.clone(),
            notes,
            last: s.last.clone(),
            agents_for_run: self.agents_access.only_for_run(),
            values: SettingsValues {
                show_hidden: self.show_hidden,
                letters: self.letters,
                function_bar: self.function_bar,
                shortcut_bar: self.toolbar.shown,
                agents: self.agents_may_connect(),
                editor: self.editor.clone(),
                command_history: self.command_history.len(),
                index_drives: self.search.index_drives.clone(),
                search_history: HistoryCount {
                    searches: self.search.history.len(),
                    names: self.advanced_names.len(),
                },
                prefs: {
                    let mut prefs = self.prefs.clone();
                    self.offered_entries(&mut prefs.sidebar.sections);
                    prefs
                },
            },
            defaults: {
                let mut d = Settings::default();
                self.offered_entries(&mut d.prefs.sidebar.sections);
                SettingsValues {
                    show_hidden: d.show_hidden,
                    letters: d.letters,
                    function_bar: d.function_bar,
                    shortcut_bar: d.shortcut_bar,
                    agents: d.agents,
                    editor: d.editor,
                    command_history: 0,
                    index_drives: d.index_drives,
                    search_history: HistoryCount::default(),
                    prefs: d.prefs,
                }
            },
            open: self.settings_open,
            berth: self.berth.as_ref().map(|b| b.accent),
            terminals: self.terminals.clone(),
            not_default: NotDefault {
                general: self.not_default(SettingsSection::General),
                display: self.not_default(SettingsSection::Display),
                panes: self.not_default(SettingsSection::Panes),
                command_line: self.not_default(SettingsSection::CommandLine),
                copies: self.not_default(SettingsSection::Copies),
                search: self.not_default(SettingsSection::Search),
                archives: self.not_default(SettingsSection::Archives),
                viewer: self.not_default(SettingsSection::Viewer),
                keys: self.keys_not_default(),
                sidebar: self.not_default(SettingsSection::Sidebar),
            },
            favorites: if self.settings_open {
                self.favorite_rows()
            } else {
                Vec::new()
            },
            drives: if self.settings_open {
                self.drive_rows()
            } else {
                Vec::new()
            },
            keys: self.settings_open.then(|| self.keys_view()),
            go: s.go.clone(),
        }
    }

    /// Favoris' tree, each folder not there marked.
    fn favorite_rows(&self) -> Vec<crate::favorites::FavoriteRow> {
        fn mark(rows: &mut [crate::favorites::FavoriteRow], missing: &[String]) {
            for r in rows {
                r.missing = r.path.as_ref().is_some_and(|p| missing.contains(p));
                if let Some(items) = &mut r.items {
                    mark(items, missing);
                }
            }
        }
        let mut rows = favorites::rows(&self.favorites);
        mark(&mut rows, &self.settings_state.favorites_missing);
        rows
    }

    /// Recherche et index's drives: those Windows has, but WSL's row and an empty reader.
    fn drive_rows(&self) -> Vec<DriveRow> {
        let root = |letter: char| {
            self.search
                .roots()
                .iter()
                .find(|(root, _)| crate::search::root_letter(root) == Some(letter))
                .map(|(_, state)| *state)
        };
        self.drives
            .iter()
            .filter(|d| d.kind != crate::drive::DriveKind::Wsl && d.letter != ' ' && !d.no_media)
            .map(|d| {
                let letter = d.letter.to_ascii_uppercase();
                let facts = self.search.drive_facts.iter().find(|f| f.letter == letter);
                DriveRow {
                    letter,
                    label: d.label.clone(),
                    fs: facts.map(|f| f.fs.clone()).unwrap_or_default(),
                    indexed: root(letter).is_some(),
                    building: match root(letter) {
                        Some(crate::search::RootState::Building { percent }) => {
                            Some(percent.unwrap_or(0))
                        }
                        _ => None,
                    },
                    media: facts.and_then(|f| f.media),
                    names: facts.and_then(|f| f.names),
                    by_default: facts.is_some_and(|f| f.by_default),
                    removable: d.kind == crate::drive::DriveKind::Removable
                        || facts.is_some_and(|f| f.removable),
                }
            })
            .collect()
    }

    /// Whether the index takes drive `letter` without being asked for; `None` while the
    /// index has not said.
    fn by_default(&self, letter: char) -> Option<bool> {
        let f = self
            .search
            .drive_facts
            .iter()
            .find(|f| f.letter == letter)?;
        Some(f.by_default)
    }
}
