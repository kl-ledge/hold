//! The actions a key can do, and the default keys (Total Commander's), as `docs/shortcuts.md`
//! lists them. The views translate a key into an action with this table, which the
//! snapshot carries, so that lot 6 can make keys editable without touching the views.
//!
//! # The format of a combination
//!
//! `KeyBinding::keys` is the modifiers, in the order `Ctrl+Alt+Shift+`, then one key token:
//!
//! - `Digit1` … `Digit9`, `Digit0`: a digit key, by its place on the keyboard, whatever the
//!   layout types there. It matches `KeyboardEvent.code` `DigitN` (AZERTY's `&` key is
//!   `Digit1`), or `NumpadN` when the keypad types the digit (Num Lock on) and Ctrl is not
//!   held (`Ctrl+Digit0` is the main keys' 0 only: the keypad does not serve there).
//! - any other token matches `KeyboardEvent.key`: a key name (`Enter`, `ArrowLeft`, `F3`,
//!   `PageUp`) or the character typed, letters compared in upper case (`Ctrl+W` is the key
//!   that types W on the layout in use, `Ctrl+\` the key or chord that types `\`). Shift held to
//!   type a sign is not in the combination: `+` is AZERTY's Shift and `=`.
//! - `Space` is the space bar (`KeyboardEvent.key` ` `).
//! - `NumpadAdd`, `NumpadSubtract`, `NumpadMultiply`, `NumpadDivide`: the keypad's `+`, `-`,
//!   `*` and `/`, by their place (`KeyboardEvent.code`); the main keyboard's characters are
//!   not them, and type in the command line.
//!
//! # AltGr
//!
//! Windows sends AltGr as Ctrl and Alt together, a browser cannot tell AltGr from
//! Ctrl + AltGr, and Chromium may report AltGraph for a real left Ctrl Alt on a layout that has
//! AltGr. So when `getModifierState("AltGraph")` is true and the key types one character:
//!
//! - a character other than a plain letter A to Z (`\` and `@` on AZERTY, `€`) is typed text,
//!   no key of the table: it goes to the command line. AltGr 8 is not `Ctrl+\`, AltGr 2 not
//!   `Alt+Digit2`.
//! - the key's plain letter (AltGr has no character of its own there, or it was a real Ctrl
//!   Alt) is Ctrl Alt and the letter: the quick jump, never `Ctrl+A`.
//!
//! A named key (`ArrowLeft`) keeps every modifier.
//!
//! [`match_key`] applies these rules; the views apply the same ones, and its tests are the
//! cases they must give.
//!
//! # Changed keys
//!
//! The settings' `keymap` lists `{"action": …, "keys": [...]}`: each entry replaces every
//! default key of its action, and `"keys": []` leaves the action without a key. [`effective`]
//! builds the table from it; what it cannot use, it skips and says why, and Hold starts all
//! the same.

use serde::{Deserialize, Serialize};

mod catalog;
mod edit;
mod file;
mod scheme;

pub use catalog::{CATALOG, CatalogLine, KeyCategory, Parametric};
pub(crate) use edit::block_shown;
pub use edit::{
    KeyHolder, KeyResolve, KeySet, KeyTry, Refusal, all_actions, changed_lines, drop_changes,
    keys_by_action, refused, refused_raw, reset_line, scheme_switch, set_key, try_key,
};
pub use file::{
    EXPORT_FORMAT, EXPORT_VERSION, ImportChange, ImportIgnored, ImportPreview, ImportTaken,
    export_text, preview_import,
};
pub use scheme::{KeyScheme, all_defaults, default_keymap, scheme_diff};

/// What a key, a button or a menu does to the active pane. One per line of
/// `docs/shortcuts.md` (Page précédente / suivante is two, Alt 1…9 one with its number,
/// Ctrl Alt lettre one with its letter), plus the cursor's arrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Enter: into a folder, open a file, `..` goes up.
    Open,
    /// Backspace, Ctrl PgUp: the parent folder, the cursor on the folder left.
    Parent,
    /// Ctrl PgDn: into the folder under the cursor, or into the file, if its content is an
    /// archive, whatever its name (docx, jar, epub…); nothing on another file.
    EnterArchive,
    /// Alt F5: the « Compresser » window, the other pane's folder as destination.
    Compress,
    /// Alt F9: the « Extraire » window for whole archives: those marked, else the one under the
    /// cursor; inside one, that one.
    Unpack,
    /// Alt Shift F9: the same archives tested, nothing being written.
    CheckArchive,
    /// Alt ←: back in the tab's history.
    Back,
    /// Alt →: forward in the tab's history.
    Forward,
    /// Ctrl \: the drive's root.
    DriveRoot,
    /// Alt F1: the drives popup of the left pane (of the only pane, with one). The view opens
    /// it; the state does nothing.
    DrivesLeft,
    /// Alt F2: the drives popup of the right pane (of the only pane, with one).
    DrivesRight,
    /// Ctrl Shift F: closes the session of the active pane's connection, for all its tabs, as
    /// Total Commander does (sources distantes, decision 166).
    Disconnect,
    /// Ctrl L, Alt D: the path line becomes a field.
    EditPath,
    /// Ctrl R: list the folder again.
    Refresh,
    /// Home: the first row.
    First,
    /// End: the last row.
    Last,
    /// PgUp: a page up.
    PageUp,
    /// PgDn: a page down.
    PageDown,
    /// ↑: the row above; in Icons, the tile above.
    Up,
    /// ↓: the row below; in Icons, the tile below.
    Down,
    /// ←: in Icons, the tile on the left; nothing in Details.
    Left,
    /// →: in Icons, the tile on the right; nothing in Details.
    Right,
    /// Ctrl T: a new tab on the same folder.
    TabNew,
    /// Ctrl ↑: the folder under the cursor in a new tab.
    TabOpenUnderCursor,
    /// Ctrl W: close the tab (not the last, not a locked one).
    TabClose,
    /// Ctrl Shift W: close the other tabs but the locked ones.
    TabCloseOthers,
    /// Ctrl Shift T: reopen the last tab closed.
    TabReopen,
    /// Ctrl Tab: the next tab.
    TabNext,
    /// Ctrl Shift Tab: the previous tab.
    TabPrev,
    /// Alt 1 to Alt 9: tab n, Alt 9 the last.
    TabGo(u8),
    /// Lock or unlock the tab (no key: the tab's menu).
    TabLock,
    /// Ctrl F2: the Details view.
    ViewDetails,
    /// Ctrl F1: the Icons view.
    ViewIcons,
    /// Ctrl F3: sort by name.
    SortName,
    /// Ctrl F4: sort by extension.
    SortExt,
    /// Ctrl F5: sort by date, newest first.
    SortDate,
    /// Ctrl F6: sort by size, biggest first.
    SortSize,
    /// Ctrl F7: the disk's order.
    SortNone,
    /// Ctrl Shift F3: the other direction.
    SortReverse,
    /// Ctrl H: show or hide hidden files, in every tab.
    ToggleHidden,
    /// Alt F4: quit Hold.
    Quit,
    /// Tab: the other pane; nothing with one pane.
    OtherPane,
    /// Ctrl F11: show or hide the second pane.
    TwoPanes,
    /// Ctrl U: swap the panes' tabs; the active pane keeps its side.
    SwapPanes,
    /// Ctrl ←: the folder under the cursor (the active pane's own on a file or `..`) in the
    /// left pane.
    OpenLeft,
    /// Ctrl →: the same in the right pane, shown if it was not.
    OpenRight,
    /// Space: mark or unmark the entry under the cursor, which stays there; on a folder, also
    /// walk it for its size.
    Mark,
    /// Insert: mark or unmark the entry under the cursor, then the next one.
    MarkNoSize,
    /// Shift ↑: mark the entry under the cursor and go up; from a marked entry, unmark until
    /// Shift is let go.
    MarkUp,
    /// Shift ↓: the same, going down.
    MarkDown,
    /// Ctrl A, Ctrl Num+: mark every entry but `..`.
    MarkAll,
    /// Ctrl Shift A, Ctrl Num-: unmark every entry.
    UnmarkAll,
    /// Num+: the « Marquer » mask dialog. The view opens it; the state does nothing.
    MarkMask,
    /// Num-: the « Démarquer » mask dialog. The view opens it; the state does nothing.
    UnmarkMask,
    /// Num*: invert the files' marks; folders stay as they are.
    InvertMarks,
    /// Alt Num+: mark every file of the extension of the one under the cursor.
    MarkSameExt,
    /// Num/: the marks before the last collective change.
    RestoreMarks,
    /// Alt Shift Enter: walk every folder of the list for its size.
    FolderSizes,
    /// Ctrl D: the favourites menu of the active pane. The view opens it; the state does
    /// nothing.
    Favorites,
    /// Alt ↓: the history popup of the active tab, under the path line. The view opens it;
    /// the state does nothing.
    History,
    /// Ctrl Alt A to Ctrl Alt Z: the quick jump, its text starting with the letter. The view
    /// opens it (the badge, the text typed) and sends `quick_jump`; the state does nothing.
    QuickJump(char),
    /// Ctrl S: the quick jump's badge in « Filtre » mode, the list showing only the names
    /// that contain its text; in the badge, the other mode. The view opens it and sends
    /// `quick_filter`; the state does nothing.
    QuickFilter,
    /// Ctrl Q: the quick view in the place of the inactive pane, or that pane back; in the
    /// viewer, closes it.
    QuickView,
    /// Ctrl Maj U: Utilisation du disque, the folder under the cursor measured in the place of
    /// the inactive pane, or that pane back (lot 8). With the keyboard in the measure (Tab),
    /// the state takes ↑ ↓, Entrée, Retour arrière, Échap there.
    DiskUsage,
    /// « Chercher les doublons » (lot 8, PR 21), no key by default: the search in the measure
    /// open, as its button. Masked until the front's PR (decision 201).
    FindDuplicates,
    /// F3: the viewer on the entry under the cursor; nothing on `..`.
    View,
    /// F4: the file under the cursor in the editor; in the viewer, its file.
    Edit,
    /// F5: the « Copier » window, the other pane's folder as destination.
    CopyToOther,
    /// F6: the « Déplacer » window.
    MoveToOther,
    /// F7: the « Nouveau dossier » window.
    NewFolder,
    /// F8, Delete: the « Supprimer » window (to the recycle bin).
    Delete,
    /// Shift F4: the « Nouveau fichier texte » window; the file is made empty, then opens in the
    /// editor.
    NewFile,
    /// Shift F5: the « Dupliquer » window for one entry; several are copied in place at once.
    Duplicate,
    /// Shift F6, F2: the entry under the cursor renamed in the list.
    RenameInPlace,
    /// Shift Delete: the « Supprimer définitivement » window.
    DeletePermanent,
    /// Ctrl C: the selection into Windows' clipboard, to copy (task 8 wires it).
    ClipCopy,
    /// Ctrl X: the selection into the clipboard, to move (task 8).
    ClipCut,
    /// Ctrl V: pastes into the active pane's folder (task 8).
    ClipPaste,
    /// Ctrl Shift C: the selection's full paths into the clipboard, one per line (task 8).
    CopyPath,
    /// Ctrl Alt C: the selection's names alone into the clipboard (task 8).
    CopyNames,
    /// Alt Enter: Windows' properties of the selection (task 8).
    Properties,
    /// Shift F10, the Menu key: the context menu of the selection, under the cursor's row
    /// (task 8).
    ContextMenu,
    /// Ctrl Z: undoes the last operation done.
    Undo,
    /// Ctrl Y: does again the last operation undone.
    Redo,
    /// Ctrl J: shows or tucks away the copies window.
    ShowQueue,
    /// Ctrl Shift J: opens or closes the « Agents » panel, once an agent came. The view's.
    ShowAgents,
    /// Ctrl Alt P: pauses every operation under way, or resumes them all when all are paused.
    PauseAll,
    /// Cancels the first operation under way (no key).
    CancelCurrent,
    /// F2, in the Copy and Move windows only: « File d'attente ». The view does it.
    Queue,
    /// Ctrl Enter: the name under the cursor into the command line, quoted if it has a
    /// space, then a space. From the list too: the line takes the keyboard. The view does it.
    InsertName,
    /// Ctrl Shift Enter: the full path under the cursor into the command line. The view does it.
    InsertPath,
    /// Ctrl P: the active pane's folder into the command line. The view does it.
    InsertPanePath,
    /// Ctrl /: the command line takes the keyboard, its text kept. The view does it.
    CommandLine,
    /// Ctrl E, Ctrl ↓: the « COMMANDES » list of the commands run. The view opens it.
    CommandHistory,
    /// Tab, in the command line only: completes the name being typed from the open folder;
    /// Tab again, the next one. The view does it.
    Complete,
    /// Escape, in the command line only: empties it and gives the keyboard back to the list.
    /// The view does it.
    ClearLine,
    /// ← ↑, in the viewer: the file before, folders skipped.
    ViewerPrevious,
    /// → ↓, in the viewer: the file after.
    ViewerNext,
    /// Enter, in the viewer: the file with its default program.
    ViewerOpen,
    /// F3, Escape, in the viewer: closes it.
    ViewerClose,
    /// `+`, in the viewer: bigger. The view does it, as the zoom and the scroll below.
    ZoomIn,
    /// `-`, in the viewer: smaller.
    ZoomOut,
    /// `0`, in the viewer: the real size.
    ZoomReset,
    /// PgUp, in the viewer and the quick view: a page of the content up.
    ScrollPageUp,
    /// PgDn, Space, there: a page down.
    ScrollPageDown,
    /// Home, there: the content's start.
    ScrollTop,
    /// End, there: its end.
    ScrollBottom,
    /// Space, on a video or a sound in the quick view or the viewer: plays or pauses
    /// (decisions 185, 186). The view does it, as the four below.
    MediaPlay,
    /// ←, there: 5 seconds back.
    MediaBack,
    /// →, there: 5 seconds forward.
    MediaForward,
    /// M, there: the sound cut, or given back.
    MediaMute,
    /// Tab, Escape, in the quick view: the keyboard goes back to the list. (From the list, Tab
    /// is [`OtherPane`](Self::OtherPane), which the view reads as « to the quick view » while
    /// that is open.) The view does it.
    FocusPreview,
    /// Ctrl F, in the panes, the quick view and the viewer: the cursor in « Rechercher
    /// partout », what is in it selected (lot 5).
    SearchEverywhere,
    /// ↑, in the list of « Rechercher partout »: the result (or the past search) before.
    SearchUp,
    /// ↓, there: the result after.
    SearchDown,
    /// PgUp, there: 12 results up.
    SearchPageUp,
    /// PgDn, there: 12 results down.
    SearchPageDown,
    /// Enter, there: the result's folder in the active pane, the cursor on it; on a past
    /// search, that search again.
    SearchOpen,
    /// Ctrl Enter, there: the same in the other pane, two panes shown if need be.
    SearchOpenOther,
    /// Escape, there: empties the field if it has text, else gives the keyboard back to the
    /// pane.
    SearchClose,
    /// Gives the keyboard back to the pane, the text kept. No key by default.
    SearchLeave,
    /// Tab, there: everywhere instead of the open folder, or back.
    SearchScope,
    /// Delete, in the past searches (the field empty): takes the one chosen off the list.
    SearchForget,
    /// Shift Enter, in the list of « Rechercher partout »: every result in a results tab of the
    /// active pane.
    SearchAllToPane,
    /// Alt F7: the « Recherche avancée » window; in a results tab, filled with its search.
    AdvancedSearch,
    /// Alt Shift F7: the same window, the cursor in « Contenu ».
    AdvancedSearchContent,
    /// Escape, in a results tab: the search stops. Nothing elsewhere.
    SearchStop,
    /// Ctrl ,: the Settings window, or back to the front when it is open (lot 6).
    Settings,
    /// Ctrl Shift B: show or hide the sidebar (`sidebar.visible`), as Paramètres does.
    ToggleSidebar,
    /// Ctrl Alt T: the terminal of Ligne de commande in the active pane's folder (lot 6).
    OpenTerminal,
    /// Ctrl =: « Taille de l'interface » one step up (lot 6).
    UiScaleUp,
    /// Ctrl -: one step down.
    UiScaleDown,
    /// Ctrl 0: back to 100 %.
    UiScaleReset,
    // The actions `docs/shortcuts.md` announces and Hold does not do yet (decision 15): in the
    // catalogue, greyed, their keys reserved (decision 16), never in the table the views match.
    /// Renommage multiple (Ctrl M), not yet.
    MultiRename,
    /// Créer un lien (Ctrl Maj F5), not yet.
    CreateLink,
    /// Comparer deux fichiers par contenu (no key, decision 235): the two files marked, else the
    /// one under each pane's cursor (lot 8).
    CompareFiles,
    /// Arborescence (Ctrl F8), not yet.
    TreeView,
    /// Vue à plat, sous-dossiers compris (Ctrl B): done by `Core::act`, masked until its view
    /// is real (flat view spec, decision 9).
    FlatView,
    /// Plein écran (F11), not yet.
    FullScreen,
    /// Palette de commandes (Ctrl K, Ctrl Maj P).
    CommandPalette,
    /// Nouvelle fenêtre (Ctrl N), not yet.
    NewWindow,
    /// Comparer les dossiers (Maj F2): the window, its comparison started (lot 8).
    CompareFolders,
    /// Synchroniser les dossiers (Ctrl Maj S): the same window (lot 8).
    SyncFolders,
    /// Menu principal (F10), not yet.
    MainMenu,
    /// Aide (F1), not yet.
    Help,
    /// Regrouper par (no key): coded by PR 31, shown by PR 32 (decision 216), not yet.
    GroupBy,
    /// Étiquette (no key): the same, not yet.
    Tag,
}

/// Where a key works: the rule of `docs/shortcuts.md` « Règles », a key of one context may
/// be a key of the other too, it applies only there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyContext {
    /// In the panes. Pressed in the command line, the key gives the keyboard back to the list
    /// first, where it acts.
    List,
    /// In the command line only (Tab completes there, and changes pane in the list).
    Line,
    /// In both: from the list, the command line takes the keyboard (Ctrl Enter).
    Both,
    /// In the Copy and Move windows only (F2 « File d'attente »): neither the list nor the
    /// command line.
    CopyDialog,
    /// In the quick view, once Tab gave it the keyboard. The list's other keys still act.
    Preview,
    /// In the viewer, where no other key acts.
    Viewer,
    /// In « Rechercher partout » (Ctrl F), while it has the cursor: no other key acts.
    Search,
    /// On a video or a sound, in the quick view that has the keyboard or in the viewer: looked
    /// at before their own keys, which act when none of these does (decision 185).
    Media,
}

impl KeyContext {
    /// Whether a key bound in `self` and in `other` would be one key for two actions.
    pub fn overlaps(self, other: KeyContext) -> bool {
        use KeyContext::{Both, Line, List};
        self == other || matches!((self, other), (Both, List | Line) | (List | Line, Both))
    }
}

impl Action {
    /// Where the action's keys work: one line of the table each.
    pub fn contexts(self) -> &'static [KeyContext] {
        match self {
            Action::Complete | Action::ClearLine => &[KeyContext::Line],
            Action::Queue => &[KeyContext::CopyDialog],
            Action::QuickView | Action::Edit | Action::Quit => {
                &[KeyContext::List, KeyContext::Viewer]
            }
            Action::FocusPreview => &[KeyContext::Preview],
            Action::SearchEverywhere => &[KeyContext::Both, KeyContext::Viewer],
            Action::SearchUp
            | Action::SearchDown
            | Action::SearchPageUp
            | Action::SearchPageDown
            | Action::SearchOpen
            | Action::SearchOpenOther
            | Action::SearchClose
            | Action::SearchLeave
            | Action::SearchScope
            | Action::SearchForget
            | Action::SearchAllToPane => &[KeyContext::Search],
            Action::AdvancedSearch | Action::AdvancedSearchContent => {
                &[KeyContext::List, KeyContext::Search]
            }
            Action::ScrollPageUp
            | Action::ScrollPageDown
            | Action::ScrollTop
            | Action::ScrollBottom => &[KeyContext::Preview, KeyContext::Viewer],
            Action::ViewerPrevious
            | Action::ViewerNext
            | Action::ViewerOpen
            | Action::ViewerClose
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::ZoomReset => &[KeyContext::Viewer],
            Action::MediaPlay | Action::MediaBack | Action::MediaForward | Action::MediaMute => {
                &[KeyContext::Media]
            }
            Action::InsertName
            | Action::InsertPath
            | Action::InsertPanePath
            | Action::CommandLine
            | Action::CommandHistory
            | Action::ToggleSidebar => &[KeyContext::Both],
            _ => &[KeyContext::List],
        }
    }

    /// Whether Hold does the action. The others are announced by `docs/shortcuts.md`: their
    /// keys are reserved, and they are never in the table the views match.
    pub fn is_coded(self) -> bool {
        !matches!(
            self,
            Action::TreeView
                // (done by `act`; masked until PR 5 makes its view real: flat view, decision 9)
                | Action::FlatView
                | Action::FullScreen
                | Action::NewWindow
                | Action::MainMenu
                | Action::Help
        )
    }

    /// Whether one key for this action and for `other` would be one key for two actions.
    pub(crate) fn shares_a_place(self, other: Action) -> bool {
        self.contexts().iter().any(|&c| other.works_in(c))
    }

    /// Whether the action's keys work somewhere `context`'s do.
    pub(crate) fn works_in(self, context: KeyContext) -> bool {
        self.contexts().iter().any(|c| c.overlaps(context))
    }
}

/// One key of the table: a combination and what it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBinding {
    /// The combination: modifiers in the order `Ctrl+Alt+Shift+`, then the key token (see
    /// the module: `Ctrl+Shift+F3`, `Alt+ArrowLeft`, `Ctrl+\`, `Alt+Digit1`).
    pub keys: String,
    /// What it does.
    pub action: Action,
    /// Where it works: one of the action's ([`Action::contexts`]).
    pub context: KeyContext,
}

impl KeyBinding {
    /// `keys` doing `action`, once for each place the action works in.
    pub fn each(keys: &str, action: Action) -> impl Iterator<Item = Self> + use<'_> {
        action.contexts().iter().map(move |&context| Self {
            keys: keys.to_string(),
            action,
            context,
        })
    }
}

/// Hold's default keys, Total Commander's, for the actions done so far: the « Hold » scheme
/// ([`scheme::default_keymap`] makes the bindings).
pub(crate) fn hold_pairs() -> Vec<(String, Action)> {
    use Action::*;
    let mut table: Vec<(String, Action)> = [
        ("Enter", Open),
        ("Backspace", Parent),
        ("Ctrl+PageUp", Parent),
        ("Ctrl+PageDown", EnterArchive),
        ("Alt+F5", Compress),
        ("Alt+F9", Unpack),
        ("Alt+Shift+F9", CheckArchive),
        ("Alt+ArrowLeft", Back),
        ("Alt+ArrowRight", Forward),
        ("Ctrl+\\", DriveRoot),
        ("Alt+F1", DrivesLeft),
        ("Alt+F2", DrivesRight),
        ("Ctrl+Shift+F", Disconnect),
        ("Ctrl+L", EditPath),
        ("Alt+D", EditPath),
        ("Home", First),
        ("End", Last),
        ("PageUp", PageUp),
        ("PageDown", PageDown),
        ("ArrowUp", Up),
        ("ArrowDown", Down),
        ("ArrowLeft", Left),
        ("ArrowRight", Right),
        ("Ctrl+T", TabNew),
        ("Ctrl+ArrowUp", TabOpenUnderCursor),
        ("Ctrl+W", TabClose),
        ("Ctrl+Shift+W", TabCloseOthers),
        ("Ctrl+Shift+T", TabReopen),
        ("Ctrl+Tab", TabNext),
        ("Ctrl+Shift+Tab", TabPrev),
        ("Ctrl+F2", ViewDetails),
        ("Ctrl+F1", ViewIcons),
        ("Ctrl+F3", SortName),
        ("Ctrl+F4", SortExt),
        ("Ctrl+F5", SortDate),
        ("Ctrl+F6", SortSize),
        ("Ctrl+F7", SortNone),
        ("Ctrl+Shift+F3", SortReverse),
        ("Ctrl+H", ToggleHidden),
        ("Ctrl+R", Refresh),
        ("Alt+F4", Quit),
        ("Tab", OtherPane),
        ("Ctrl+F11", TwoPanes),
        ("Ctrl+U", SwapPanes),
        ("Ctrl+ArrowLeft", OpenLeft),
        ("Ctrl+ArrowRight", OpenRight),
        ("Space", Mark),
        ("Insert", MarkNoSize),
        ("Shift+ArrowUp", MarkUp),
        ("Shift+ArrowDown", MarkDown),
        ("Ctrl+A", MarkAll),
        ("Ctrl+NumpadAdd", MarkAll),
        ("Ctrl+Shift+A", UnmarkAll),
        ("Ctrl+NumpadSubtract", UnmarkAll),
        ("NumpadAdd", MarkMask),
        ("NumpadSubtract", UnmarkMask),
        ("NumpadMultiply", InvertMarks),
        ("Alt+NumpadAdd", MarkSameExt),
        ("NumpadDivide", RestoreMarks),
        ("Alt+Shift+Enter", FolderSizes),
        ("Ctrl+D", Favorites),
        ("Alt+ArrowDown", History),
        ("Ctrl+S", QuickFilter),
        ("Ctrl+Q", QuickView),
        ("Ctrl+Shift+U", DiskUsage),
        ("F3", View),
        ("F4", Edit),
        ("F5", CopyToOther),
        ("F6", MoveToOther),
        ("F7", NewFolder),
        ("F8", Delete),
        ("Delete", Delete),
        ("Shift+F7", NewFile),
        ("Shift+F4", NewFile),
        ("Shift+F5", Duplicate),
        ("Shift+F6", RenameInPlace),
        ("F2", RenameInPlace),
        ("Ctrl+M", MultiRename),
        ("Ctrl+Shift+F5", CreateLink),
        ("Shift+Delete", DeletePermanent),
        ("Ctrl+C", ClipCopy),
        ("Ctrl+X", ClipCut),
        ("Ctrl+V", ClipPaste),
        ("Ctrl+Shift+C", CopyPath),
        ("Ctrl+Alt+C", CopyNames),
        ("Alt+Enter", Properties),
        ("Shift+F10", ContextMenu),
        ("ContextMenu", ContextMenu),
        ("Ctrl+Z", Undo),
        ("Ctrl+Y", Redo),
        ("Ctrl+J", ShowQueue),
        ("Ctrl+Shift+J", ShowAgents),
        ("Ctrl+Alt+P", PauseAll),
        ("F2", Queue),
        ("Ctrl+Enter", InsertName),
        ("Ctrl+Shift+Enter", InsertPath),
        ("Ctrl+P", InsertPanePath),
        ("Ctrl+/", CommandLine),
        ("Ctrl+K", CommandPalette),
        ("Ctrl+Shift+P", CommandPalette),
        ("Ctrl+,", Settings),
        ("Ctrl+Shift+B", ToggleSidebar),
        ("Shift+F2", CompareFolders),
        ("Ctrl+Shift+S", SyncFolders),
        ("Ctrl+Alt+T", OpenTerminal),
        ("Ctrl+=", UiScaleUp),
        ("Ctrl+-", UiScaleDown),
        ("Ctrl+Digit0", UiScaleReset),
        ("Ctrl+E", CommandHistory),
        ("Ctrl+ArrowDown", CommandHistory),
        ("Tab", Complete),
        ("Escape", ClearLine),
        ("Tab", FocusPreview),
        ("Escape", FocusPreview),
        ("F3", ViewerClose),
        ("Escape", ViewerClose),
        ("ArrowLeft", ViewerPrevious),
        ("ArrowUp", ViewerPrevious),
        ("ArrowRight", ViewerNext),
        ("ArrowDown", ViewerNext),
        ("Enter", ViewerOpen),
        ("+", ZoomIn),
        ("-", ZoomOut),
        ("Digit0", ZoomReset),
        ("PageUp", ScrollPageUp),
        ("PageDown", ScrollPageDown),
        ("Space", ScrollPageDown),
        ("Home", ScrollTop),
        ("End", ScrollBottom),
        ("Space", MediaPlay),
        ("ArrowLeft", MediaBack),
        ("ArrowRight", MediaForward),
        ("M", MediaMute),
        ("Ctrl+F", SearchEverywhere),
        ("ArrowUp", SearchUp),
        ("ArrowDown", SearchDown),
        ("PageUp", SearchPageUp),
        ("PageDown", SearchPageDown),
        ("Enter", SearchOpen),
        ("Ctrl+Enter", SearchOpenOther),
        ("Escape", SearchClose),
        ("Tab", SearchScope),
        ("Delete", SearchForget),
        ("Shift+Enter", SearchAllToPane),
        ("Alt+F7", AdvancedSearch),
        ("Alt+Shift+F7", AdvancedSearchContent),
        ("Escape", SearchStop),
    ]
    .into_iter()
    .map(|(k, a)| (k.to_string(), a))
    .collect();
    table.extend((1..=9).map(|n| (format!("Alt+Digit{n}"), TabGo(n))));
    table.extend(
        ('A'..='Z')
            .filter(|c| !TAKEN_FROM_QUICK_JUMP.contains(c))
            .map(|c| (format!("Ctrl+Alt+{c}"), QuickJump(c))),
    );
    table
}

/// The modifiers' names, in the order a combination writes them.
/// The letters whose `Ctrl Alt` another action of `docs/shortcuts.md` has, left out of the
/// quick jump: Ctrl Alt C copies the names, Ctrl Alt P pauses the copies (lot 3), Ctrl Alt T
/// opens a terminal (lot 6).
pub const TAKEN_FROM_QUICK_JUMP: [char; 3] = ['C', 'P', 'T'];

const MODIFIERS: [&str; 3] = ["Ctrl", "Alt", "Shift"];

/// The key names a combination may end with, besides a digit (`Digit0`…`Digit9`), a function
/// key (`F1`…`F24`) and a single character.
const NAMED_KEYS: &[&str] = &[
    "Enter",
    "Backspace",
    "Tab",
    "Escape",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Space",
    "NumpadAdd",
    "NumpadSubtract",
    "NumpadMultiply",
    "NumpadDivide",
    "ContextMenu",
];

/// The keypad's keys, matched by where they are (`KeyboardEvent.code`), so that the main
/// keyboard's `+`, `-`, `*` and `/` are not them.
const KEYPAD_KEYS: [&str; 4] = [
    "NumpadAdd",
    "NumpadSubtract",
    "NumpadMultiply",
    "NumpadDivide",
];

/// `keys` in the table's form: its modifiers once each, put in the order `Ctrl+Alt+Shift+`,
/// names written as the table writes them (`ctrl+pageup` is `Ctrl+PageUp`), a single letter
/// in upper case. `None` when it is not a combination Hold can match: an
/// unknown modifier or key name, no key, two keys. The space bar is `Space` (a bare ` `,
/// what `KeyboardEvent.key` gives, is read as `Space`).
pub fn parse_keys(keys: &str) -> Option<String> {
    let (mods, token) = match keys.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None if keys == "+" => ("", "+"),
        None => match keys.rsplit_once('+') {
            Some((mods, token)) => (mods, token),
            None => ("", keys),
        },
    };
    let mut held = [false; 3];
    if !mods.is_empty() {
        for m in mods.split('+') {
            let i = MODIFIERS.iter().position(|x| x.eq_ignore_ascii_case(m))?;
            if held[i] {
                return None;
            }
            held[i] = true;
        }
    }
    let lower = token.to_ascii_lowercase();
    let digit = lower
        .strip_prefix("digit")
        .filter(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit());
    let function = lower
        .strip_prefix('f')
        .filter(|n| !n.starts_with('0'))
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| (1..=24).contains(n));
    let token = if token == " " {
        "Space".to_string()
    } else if token.chars().count() == 1 {
        token.to_uppercase()
    } else if let Some(d) = digit {
        format!("Digit{d}")
    } else if let Some(n) = function {
        format!("F{n}")
    } else {
        NAMED_KEYS
            .iter()
            .find(|k| k.eq_ignore_ascii_case(token))?
            .to_string()
    };
    let mut out: String = MODIFIERS
        .iter()
        .zip(held)
        .filter(|(_, h)| *h)
        .map(|(m, _)| format!("{m}+"))
        .collect();
    out.push_str(&token);
    Some(out)
}

/// Why an entry of the settings' `keymap`, or one of its keys, is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Skip {
    /// `keymap` is not a list.
    NotAList,
    /// The entry is not an object, or its action is not one of this Hold.
    UnknownAction,
    /// The entry has no list of keys.
    NoKeys,
    /// A key is not a combination Hold can match ([`parse_keys`]).
    InvalidKey,
    /// A key Hold refuses ([`refused`]): Windows keeps it, Alt F4 is Quitter's, a key alone
    /// that types a character.
    Refused,
    /// A key an earlier entry took where both work.
    AlreadyBound,
    /// A third key for the action: two at most.
    ThirdKey,
    /// An export file's `scheme` that is not one of this Hold's (read as Hold's).
    UnknownScheme,
    /// An entry for Quitter without Alt F4, which stays Quitter's (ADR 0004): it is added,
    /// the user's key kept.
    QuitGetsAltF4,
}

/// An entry of the settings' `keymap`, or one of its keys, that Hold leaves out; the entry
/// stays in the file as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// Why.
    pub reason: Skip,
    /// The entry as written (JSON), or `keymap` itself when it is not a list.
    pub entry: String,
    /// The entry's action, when it reads.
    pub action: Option<Action>,
    /// The key left out, for a key (as written when it does not read).
    pub keys: Option<String>,
}

impl Skipped {
    /// The note for the log and the Settings window's banner (English).
    pub fn note(&self) -> String {
        let (entry, keys) = (&self.entry, self.keys.as_deref().unwrap_or_default());
        let action = self.action.map(|a| format!("{a:?}")).unwrap_or_default();
        match self.reason {
            Skip::NotAList => format!("keymap is not a list, left out: {entry}"),
            Skip::UnknownAction => format!("unknown action, entry skipped: {entry}"),
            Skip::NoKeys => format!("no list of keys, entry skipped: {entry}"),
            Skip::InvalidKey => format!("invalid key {keys:?}, skipped for {action}"),
            Skip::Refused => format!("{keys} cannot be given, skipped for {action}"),
            Skip::AlreadyBound => format!("{keys} already bound, skipped for {action}"),
            Skip::ThirdKey => format!("{keys} is a third key, skipped for {action}"),
            Skip::UnknownScheme => format!("unknown scheme, Hold's used: {entry}"),
            Skip::QuitGetsAltF4 => format!("Alt+F4 added to Quit: {entry}"),
        }
    }
}

/// A note on the settings' `keymap`, for the log and the Settings window's banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyNote {
    /// Why an entry or a key is left out, or completed ([`Skip::QuitGetsAltF4`]); `None`: a
    /// default key an entry took, its action no longer has it (« Ctrl+Q now does something
    /// else, not QuickView »).
    pub reason: Option<Skip>,
    /// What it says (English).
    pub text: String,
}

/// The entries of the settings' `keymap` this Hold reads: each action once, with its keys
/// (two at most, each a combination [`parse_keys`] reads, not [`refused`], not taken by an
/// earlier entry where both work), in the order written; a second entry for an action adds
/// to the first. What it cannot use, it skips and says.
pub fn read_entries(overrides: &serde_json::Value) -> (Vec<(Action, Vec<String>)>, Vec<Skipped>) {
    let (set, skipped) = read_entries_at(overrides);
    (set, skipped.into_iter().map(|(s, _)| s).collect())
}

/// Where a [`Skipped`] is in `keymap`: the entry's index, and the key's index in its `keys`
/// for a key; `None` for `keymap` itself when it is not a list.
type SkipAt = Option<(usize, Option<usize>)>;

/// The entries read: each action once, with its keys.
type ReadEntries = Vec<(Action, Vec<String>)>;

/// [`read_entries`], each thing skipped with its place in `keymap`.
fn read_entries_at(overrides: &serde_json::Value) -> (ReadEntries, Vec<(Skipped, SkipAt)>) {
    let mut skipped = Vec::new();
    let overrides: &[serde_json::Value] = match overrides {
        serde_json::Value::Null => &[],
        serde_json::Value::Array(list) => list,
        other => {
            skipped.push((
                Skipped {
                    reason: Skip::NotAList,
                    entry: other.to_string(),
                    action: None,
                    keys: None,
                },
                None,
            ));
            &[]
        }
    };
    let mut set: Vec<(Action, Vec<String>)> = Vec::new();
    for (at, entry) in overrides.iter().enumerate() {
        let skip = |reason, action, keys: Option<String>, key: Option<usize>| {
            (
                Skipped {
                    reason,
                    entry: entry.to_string(),
                    action,
                    keys,
                },
                Some((at, key)),
            )
        };
        let action = entry
            .get("action")
            .and_then(|a| serde_json::from_value::<Action>(a.clone()).ok());
        let Some(action) = action else {
            skipped.push(skip(Skip::UnknownAction, None, None, None));
            continue;
        };
        let Some(list) = entry.get("keys").and_then(|k| k.as_array()) else {
            skipped.push(skip(Skip::NoKeys, Some(action), None, None));
            continue;
        };
        let mut keys: Vec<String> = set
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, ks)| ks.clone())
            .unwrap_or_default();
        for (i, k) in list.iter().enumerate() {
            let Some(parsed) = k.as_str().and_then(parse_keys) else {
                let written = k.as_str().map_or_else(|| k.to_string(), str::to_string);
                skipped.push(skip(Skip::InvalidKey, Some(action), Some(written), Some(i)));
                continue;
            };
            let reason = if refused(action, &parsed).is_some() {
                Some(Skip::Refused)
            } else if keys.contains(&parsed)
                || set.iter().any(|(a, ks)| {
                    *a != action && action.shares_a_place(*a) && ks.contains(&parsed)
                })
            {
                Some(Skip::AlreadyBound)
            } else if keys.len() >= 2
                || (action == Action::Quit
                    && parsed != edit::QUIT_KEEPS
                    && !keys.iter().any(|k| k == edit::QUIT_KEEPS)
                    && !keys.is_empty())
            {
                Some(Skip::ThirdKey)
            } else {
                None
            };
            match reason {
                Some(reason) => skipped.push(skip(reason, Some(action), Some(parsed), Some(i))),
                None => keys.push(parsed),
            }
        }
        // Quitter keeps Alt F4 (ADR 0004): an entry without it (as 0.8.0 took it) keeps the
        // user's key and gets Alt F4 too
        if action == Action::Quit && !keys.iter().any(|k| k == edit::QUIT_KEEPS) {
            skipped.push(skip(Skip::QuitGetsAltF4, Some(action), None, None));
            keys.push(edit::QUIT_KEEPS.to_string());
        }
        match set.iter_mut().find(|(a, _)| *a == action) {
            Some((_, ks)) => *ks = keys,
            None => set.push((action, keys)),
        }
    }
    (set, skipped)
}

/// `keymap` without what this Hold did not understand in it (Paramètres › Raccourcis clavier,
/// « Retirer ces entrées »): the entries [`read_entries`] skips (`UnknownAction`, `NoKeys`), the
/// keys it skips in an entry it reads (`InvalidKey`, `Refused`, `AlreadyBound`, `ThirdKey`),
/// and all of `keymap` when it is not a list (`NotAList`: an empty list). Everything else stays
/// as written, in its order; a Quitter entry Alt F4 was added to (`QuitGetsAltF4`) was
/// understood, and stays. The table it gives is the same: what is dropped was never used.
pub fn drop_unread(overrides: &serde_json::Value) -> serde_json::Value {
    let (_, skipped) = read_entries_at(overrides);
    let mut entries: Vec<usize> = Vec::new();
    let mut keys: Vec<(usize, usize)> = Vec::new();
    for (s, at) in &skipped {
        match (s.reason, at) {
            (Skip::QuitGetsAltF4 | Skip::UnknownScheme, _) => {}
            (_, None) => return serde_json::Value::Array(Vec::new()),
            (_, Some((entry, None))) => entries.push(*entry),
            (_, Some((entry, Some(key)))) => keys.push((*entry, *key)),
        }
    }
    let serde_json::Value::Array(list) = overrides else {
        return overrides.clone();
    };
    let kept = list
        .iter()
        .enumerate()
        .filter(|(at, _)| !entries.contains(at))
        .map(|(at, entry)| {
            let mut entry = entry.clone();
            if let Some(list) = entry.get_mut("keys").and_then(|k| k.as_array_mut()) {
                let mut i = 0;
                list.retain(|_| {
                    i += 1;
                    !keys.contains(&(at, i - 1))
                });
            }
            entry
        })
        .collect();
    serde_json::Value::Array(kept)
}

/// The key table of `scheme` with the settings' `keymap` laid over it, the actions not done
/// yet included (their keys are reserved). An entry replaces every default key of its
/// action; `"keys": []` leaves the action without a key. A key an entry takes is taken from
/// the default action that had it where both work ([`KeyContext::overlaps`]: Tab given to
/// `clearLine`, of the command line, leaves Tab to `otherPane` in the list). What it cannot
/// use, [`read_entries`] skips.
/// # Returns
/// The table, and a note for each thing skipped and each default key taken.
pub fn effective_all(
    scheme: KeyScheme,
    overrides: &serde_json::Value,
) -> (Vec<KeyBinding>, Vec<KeyNote>) {
    let (set, skipped) = read_entries(overrides);
    let mut notes: Vec<KeyNote> = skipped
        .iter()
        .map(|s| KeyNote {
            reason: Some(s.reason),
            text: s.note(),
        })
        .collect();
    let taken = |b: &KeyBinding| {
        set.iter()
            .any(|(a, ks)| a.works_in(b.context) && ks.contains(&b.keys))
    };
    let mut table: Vec<KeyBinding> = Vec::new();
    let mut placed: Vec<Action> = Vec::new();
    for b in scheme::all_defaults(scheme) {
        match set.iter().find(|(a, _)| *a == b.action) {
            Some((action, keys)) => {
                if !placed.contains(action) {
                    placed.push(*action);
                    table.extend(keys.iter().flat_map(|k| KeyBinding::each(k, *action)));
                }
            }
            // (the keys of an action not done yet are reserved: one taken is no news)
            None if taken(&b) && !b.action.is_coded() => {}
            None if taken(&b) => notes.push(KeyNote {
                reason: None,
                text: format!("{} now does something else, not {:?}", b.keys, b.action),
            }),
            None => table.push(b),
        }
    }
    // actions without a default key (the tab's lock)
    for (action, keys) in &set {
        if !placed.contains(action) {
            table.extend(keys.iter().flat_map(|k| KeyBinding::each(k, *action)));
        }
    }
    (table, notes)
}

/// The table the views match keys with: [`effective_all`] without the actions not done yet.
pub fn effective(
    scheme: KeyScheme,
    overrides: &serde_json::Value,
) -> (Vec<KeyBinding>, Vec<String>) {
    let (table, notes) = effective_noted(scheme, overrides);
    (table, notes.into_iter().map(|n| n.text).collect())
}

/// [`effective`], each note with its reason.
pub fn effective_noted(
    scheme: KeyScheme,
    overrides: &serde_json::Value,
) -> (Vec<KeyBinding>, Vec<KeyNote>) {
    let (mut table, notes) = effective_all(scheme, overrides);
    table.retain(|b| b.action.is_coded());
    (table, notes)
}

/// A key press, with the fields of `KeyboardEvent` the matching reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyPress {
    /// `KeyboardEvent.key`: the key's name or the character typed.
    pub key: String,
    /// `KeyboardEvent.code`: the key's place on the keyboard.
    pub code: String,
    /// `ctrlKey`.
    pub ctrl: bool,
    /// `altKey`.
    pub alt: bool,
    /// `shiftKey`.
    pub shift: bool,
    /// `getModifierState("AltGraph")`.
    pub alt_graph: bool,
}

/// What `press` does in the list with `keymap`, by the rules of the module's documentation.
pub fn match_key(keymap: &[KeyBinding], press: &KeyPress) -> Option<Action> {
    match_key_in(keymap, press, KeyContext::List)
}

/// What `press` does with `keymap` where the keyboard is: in the list
/// ([`KeyContext::List`]) or in the command line ([`KeyContext::Line`]); a key of the
/// other context only is not seen.
pub fn match_key_in(
    keymap: &[KeyBinding],
    press: &KeyPress,
    context: KeyContext,
) -> Option<Action> {
    if is_alt_gr_character(press) {
        return None;
    }
    keymap
        .iter()
        .filter(|b| b.context.overlaps(context))
        .find(|b| matches(&b.keys, press))
        .map(|b| b.action)
}

/// Whether `press` is AltGr typing a character of its own (`\`, `@`, `€`): typed text. A plain
/// letter A to Z with AltGraph is not: AltGr has no character there, or it was a real Ctrl Alt.
fn is_alt_gr_character(press: &KeyPress) -> bool {
    let mut chars = press.key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => press.alt_graph && !c.is_ascii_alphabetic(),
        _ => false,
    }
}

/// A combination as Hold writes it for a person (the function key bar), as
/// `docs/shortcuts.md` does: `Alt F4`, `Ctrl Maj F3`, `Suppr`, `Ctrl Entrée`.
pub fn shown(keys: &str) -> String {
    let (mods, token) = match keys.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None if keys == "+" => ("", "+"),
        None => keys.rsplit_once('+').unwrap_or(("", keys)),
    };
    let mut words: Vec<&str> = mods
        .split('+')
        .filter(|m| !m.is_empty())
        .map(|m| if m == "Shift" { "Maj" } else { m })
        .collect();
    let token = match token {
        "Enter" => "Entrée",
        "Backspace" => "Retour arrière",
        "Escape" => "Échap",
        "Delete" => "Suppr",
        "Insert" => "Inser",
        "Home" => "Début",
        "End" => "Fin",
        "PageUp" => "PgPréc",
        "PageDown" => "PgSuiv",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "Space" => "Espace",
        "NumpadAdd" => "Num+",
        "NumpadSubtract" => "Num-",
        "NumpadMultiply" => "Num*",
        "NumpadDivide" => "Num/",
        "ContextMenu" => "Menu",
        other => other.strip_prefix("Digit").unwrap_or(other),
    };
    words.push(token);
    words.join(" ")
}

fn matches(keys: &str, press: &KeyPress) -> bool {
    let mut parts: Vec<&str> = keys.split('+').collect();
    // `+` and `Ctrl++` bind the + key
    let token = if keys == "+" || keys.ends_with("++") {
        parts.truncate(parts.len() - 2);
        "+"
    } else {
        parts.pop().unwrap_or_default()
    };
    let has = |m: &str| parts.contains(&m);
    // a sign may need Shift to be typed (`+` on AZERTY and QWERTY): it is not in the combination
    let sign = token.chars().count() == 1 && !token.chars().all(char::is_alphanumeric);
    let shift = has("Shift") == press.shift || (sign && press.shift);
    if has("Ctrl") != press.ctrl || has("Alt") != press.alt || !shift {
        return false;
    }
    match token.strip_prefix("Digit") {
        Some(d) if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) => {
            // (with Ctrl, the main keys only: the keypad does not serve there, spec l. 398)
            press.code == token
                || (!press.ctrl && press.code == format!("Numpad{d}") && press.key == d)
        }
        _ if KEYPAD_KEYS.contains(&token) => press.code == token,
        _ if token == "Space" => press.key == " ",
        _ if token.chars().count() == 1 => press.key.to_uppercase() == token.to_uppercase(),
        _ => press.key == token,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// The lines of `docs/shortcuts.md` lots 1 to 4 do, by their label, and their action.
    /// `PageUp`, `Up`, `Left`, `Mark`, `MarkUp` and `ZoomIn` stand for a line of two keys, the
    /// second one `PageDown`'s, `Down`'s, `Right`'s, `MarkNoSize`'s, `MarkDown`'s and
    /// `ZoomOut`'s; `TabGo(1)` for
    /// « Aller à l'onglet 1 à 9 », `QuickJump('A')` for « Saut rapide par nom ».
    const DONE: &[(&str, Action)] = &[
        ("Palette de commandes", Action::CommandPalette),
        ("Étiquette", Action::Tag),
        ("Regrouper par", Action::GroupBy),
        ("Comparer deux fichiers par contenu", Action::CompareFiles),
        ("Ouvrir le fichier ou entrer dans le dossier", Action::Open),
        ("Dossier parent", Action::Parent),
        ("Entrer dans l’archive ou le dossier", Action::EnterArchive),
        ("Compresser la sélection", Action::Compress),
        ("Extraire", Action::Unpack),
        ("Tester l’archive", Action::CheckArchive),
        ("Précédent dans l’historique", Action::Back),
        ("Suivant dans l’historique", Action::Forward),
        ("Racine du lecteur", Action::DriveRoot),
        ("Choisir le lecteur, volet gauche", Action::DrivesLeft),
        ("Choisir le lecteur, volet droit", Action::DrivesRight),
        ("Se déconnecter de la source du volet", Action::Disconnect),
        ("Aller à la barre d’adresse", Action::EditPath),
        ("Première entrée", Action::First),
        ("Dernière entrée", Action::Last),
        ("Page précédente / suivante", Action::PageUp),
        ("Entrée au-dessus / en dessous", Action::Up),
        ("Entrée à gauche / à droite (vue Icônes)", Action::Left),
        ("Nouvel onglet", Action::TabNew),
        (
            "Ouvrir le dossier sous le curseur dans un onglet",
            Action::TabOpenUnderCursor,
        ),
        ("Fermer l’onglet", Action::TabClose),
        ("Fermer les autres onglets", Action::TabCloseOthers),
        ("Rouvrir l’onglet fermé", Action::TabReopen),
        ("Onglet suivant", Action::TabNext),
        ("Onglet précédent", Action::TabPrev),
        ("Aller à l’onglet 1 à 9", Action::TabGo(1)),
        ("Verrouiller l’onglet", Action::TabLock),
        ("Vue détails", Action::ViewDetails),
        ("Vue icônes", Action::ViewIcons),
        ("Trier par nom", Action::SortName),
        ("Trier par extension", Action::SortExt),
        ("Trier par date", Action::SortDate),
        ("Trier par taille", Action::SortSize),
        ("Sans tri", Action::SortNone),
        ("Inverser l’ordre du tri", Action::SortReverse),
        ("Afficher les fichiers cachés", Action::ToggleHidden),
        ("Actualiser", Action::Refresh),
        ("Quitter", Action::Quit),
        ("Passer à l’autre volet", Action::OtherPane),
        ("Un volet / deux volets", Action::TwoPanes),
        ("Échanger les volets", Action::SwapPanes),
        (
            "Ouvrir le dossier sous le curseur dans le volet gauche",
            Action::OpenLeft,
        ),
        (
            "Ouvrir le dossier sous le curseur dans le volet droit",
            Action::OpenRight,
        ),
        ("Marquer le fichier sous le curseur", Action::Mark),
        ("Étendre la sélection", Action::MarkUp),
        ("Tout sélectionner", Action::MarkAll),
        ("Tout désélectionner", Action::UnmarkAll),
        ("Sélectionner par masque", Action::MarkMask),
        ("Désélectionner par masque", Action::UnmarkMask),
        ("Inverser la sélection", Action::InvertMarks),
        ("Sélectionner la même extension", Action::MarkSameExt),
        ("Restaurer la sélection précédente", Action::RestoreMarks),
        ("Calculer la taille des dossiers", Action::FolderSizes),
        ("Dossiers favoris", Action::Favorites),
        ("Historique des dossiers", Action::History),
        ("Saut rapide par nom", Action::QuickJump('A')),
        ("Filtrer le volet", Action::QuickFilter),
        ("Aperçu rapide", Action::QuickView),
        ("Utilisation du disque", Action::DiskUsage),
        ("Chercher les doublons", Action::FindDuplicates),
        ("Voir", Action::View),
        ("Modifier", Action::Edit),
        ("Copier vers l’autre volet", Action::CopyToOther),
        ("Déplacer vers l’autre volet", Action::MoveToOther),
        ("Nouveau dossier", Action::NewFolder),
        ("Supprimer (corbeille)", Action::Delete),
        ("Nouveau fichier texte", Action::NewFile),
        ("Dupliquer sur place", Action::Duplicate),
        ("Renommer sur place", Action::RenameInPlace),
        ("Renommage multiple", Action::MultiRename),
        ("Créer un lien", Action::CreateLink),
        ("Supprimer définitivement", Action::DeletePermanent),
        ("Copier dans le presse-papiers", Action::ClipCopy),
        ("Couper", Action::ClipCut),
        ("Coller", Action::ClipPaste),
        ("Copier le chemin complet", Action::CopyPath),
        ("Copier les noms seuls", Action::CopyNames),
        ("Propriétés", Action::Properties),
        ("Menu contextuel", Action::ContextMenu),
        ("Annuler", Action::Undo),
        ("Rétablir", Action::Redo),
        ("Mettre en file d’attente (fenêtre de copie)", Action::Queue),
        ("Afficher la file d’attente", Action::ShowQueue),
        ("Afficher le panneau des agents", Action::ShowAgents),
        ("Mettre en pause ou reprendre", Action::PauseAll),
        ("Annuler la copie en cours", Action::CancelCurrent),
        ("Aller à la ligne de commande", Action::CommandLine),
        ("Insérer le nom sous le curseur", Action::InsertName),
        ("Insérer le chemin complet", Action::InsertPath),
        ("Insérer le chemin du volet", Action::InsertPanePath),
        ("Historique des commandes", Action::CommandHistory),
        ("Compléter (dans la ligne de commande)", Action::Complete),
        ("Vider la ligne", Action::ClearLine),
        (
            "Donner le clavier à l’aperçu rapide, le rendre à la liste",
            Action::FocusPreview,
        ),
        ("Fermer la visionneuse", Action::ViewerClose),
        ("Fichier précédent", Action::ViewerPrevious),
        ("Fichier suivant", Action::ViewerNext),
        ("Ouvrir le fichier montré", Action::ViewerOpen),
        ("Zoom avant / arrière", Action::ZoomIn),
        ("Taille réelle", Action::ZoomReset),
        ("Page du contenu précédente", Action::ScrollPageUp),
        ("Page du contenu suivante", Action::ScrollPageDown),
        ("Début du contenu", Action::ScrollTop),
        ("Fin du contenu", Action::ScrollBottom),
        (
            "Lire une vidéo ou un son, la mettre en pause",
            Action::MediaPlay,
        ),
        ("Reculer de 5 secondes", Action::MediaBack),
        ("Avancer de 5 secondes", Action::MediaForward),
        ("Couper le son, le rendre", Action::MediaMute),
        (
            "Rechercher dans le dossier ou partout",
            Action::SearchEverywhere,
        ),
        ("Résultat précédent", Action::SearchUp),
        ("Résultat suivant", Action::SearchDown),
        ("Page de résultats précédente", Action::SearchPageUp),
        ("Page de résultats suivante", Action::SearchPageDown),
        ("Ouvrir le dossier du résultat", Action::SearchOpen),
        (
            "Ouvrir le dossier du résultat dans l’autre volet",
            Action::SearchOpenOther,
        ),
        (
            "Vider le champ, puis rendre le clavier au volet",
            Action::SearchClose,
        ),
        ("Rendre le clavier au volet", Action::SearchLeave),
        (
            "Passer du dossier à partout, et retour",
            Action::SearchScope,
        ),
        (
            "Retirer une recherche de l’historique",
            Action::SearchForget,
        ),
        (
            "Mettre tous les résultats dans un onglet",
            Action::SearchAllToPane,
        ),
        ("Recherche avancée", Action::AdvancedSearch),
        ("Paramètres", Action::Settings),
        (
            "Afficher ou masquer la barre latérale",
            Action::ToggleSidebar,
        ),
        ("Ouvrir un terminal ici", Action::OpenTerminal),
        ("Agrandir l’interface", Action::UiScaleUp),
        ("Réduire l’interface", Action::UiScaleDown),
        ("Interface à 100 %", Action::UiScaleReset),
        ("Rechercher dans le contenu", Action::AdvancedSearchContent),
        ("Arrêter la recherche", Action::SearchStop),
        ("Comparer les dossiers", Action::CompareFolders),
        ("Synchroniser les dossiers", Action::SyncFolders),
    ];

    /// A key of `docs/shortcuts.md` (`Ctrl Maj F3`, `Retour arrière`) in the table's form.
    fn from_md(md: &str) -> String {
        let md = md.replace("Retour arrière", "Backspace");
        let mut mods = Vec::new();
        let mut key = String::new();
        for word in md.split(' ') {
            match word {
                "Ctrl" => mods.push("Ctrl"),
                "Alt" => mods.push("Alt"),
                "Maj" => mods.push("Shift"),
                other => {
                    key = match other {
                        "Entrée" => "Enter",
                        "PgPréc" => "PageUp",
                        "PgSuiv" => "PageDown",
                        "Début" => "Home",
                        "Fin" => "End",
                        "←" => "ArrowLeft",
                        "→" => "ArrowRight",
                        "↑" => "ArrowUp",
                        "↓" => "ArrowDown",
                        "Espace" => "Space",
                        "Suppr" => "Delete",
                        "Échap" => "Escape",
                        "Num+" => "NumpadAdd",
                        "Num-" => "NumpadSubtract",
                        "Num*" => "NumpadMultiply",
                        "Num/" => "NumpadDivide",
                        "Menu" => "ContextMenu",
                        d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
                            return mods_then(&mods, &format!("Digit{d}"));
                        }
                        k => k,
                    }
                    .to_string()
                }
            }
        }
        mods_then(&mods, &key)
    }

    /// Modifiers in the table's order, then the key.
    fn mods_then(mods: &[&str], key: &str) -> String {
        let mut mods = mods.to_vec();
        let order = |m: &&str| ["Ctrl", "Alt", "Shift"].iter().position(|x| x == m);
        mods.sort_by_key(order);
        mods.iter().map(|m| format!("{m}+")).collect::<String>() + key
    }

    /// The label and the keys of every line of the tables of `docs/shortcuts.md`.
    fn shortcuts_md() -> BTreeMap<String, Vec<String>> {
        let text = include_str!("../../../../docs/shortcuts.md");
        let mut lines = BTreeMap::new();
        for line in text.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if cells.len() < 5 || cells[1] == "Action" || cells[1].starts_with("---") {
                continue;
            }
            let keys = cells[2..4]
                .iter()
                .filter(|c| !c.is_empty())
                .map(|c| c.trim_matches('`').to_string())
                .collect();
            lines.insert(cells[1].to_string(), keys);
        }
        lines
    }

    #[test]
    fn group_by_tag_and_compare_files_are_coded_without_keys() {
        // decision 216, unmasked by PR 32 (decision 256), and decision 235: coded, to assign,
        // no key by default
        for (action, label) in [
            (Action::GroupBy, "Regrouper par"),
            (Action::Tag, "Étiquette"),
            (Action::CompareFiles, "Comparer deux fichiers par contenu"),
        ] {
            assert!(action.is_coded(), "{label}");
            let line = CatalogLine::of(action).expect(label);
            assert_eq!(line.label, label);
            assert!(!line.not_yet(), "{label}");
            assert!(shortcuts_md().contains_key(label), "{label}");
            for scheme in [KeyScheme::Hold, KeyScheme::Explorer] {
                assert!(
                    default_keymap(scheme).iter().all(|b| b.action != action),
                    "{label}: no key by default"
                );
            }
        }
    }

    #[test]
    fn shortcuts_md_counts_its_actions() {
        let text = include_str!("../../../../docs/shortcuts.md");
        assert!(text.contains("141 actions au total."));
        assert_eq!(shortcuts_md().len(), 141, "one line per action");
        for label in ["Annuler", "Rétablir", "Menu contextuel"] {
            assert!(shortcuts_md().contains_key(label), "{label}");
        }
        let keys = |a: Action| -> Vec<String> {
            default_keymap(KeyScheme::Hold)
                .into_iter()
                .filter(|b| b.action == a)
                .map(|b| b.keys)
                .collect()
        };
        assert_eq!(keys(Action::Undo), ["Ctrl+Z"]);
        assert_eq!(keys(Action::Redo), ["Ctrl+Y"]);
        assert_eq!(keys(Action::ContextMenu), ["Shift+F10", "ContextMenu"]);
        assert_eq!(shown("ContextMenu"), "Menu");
        assert_eq!(parse_keys("contextmenu").as_deref(), Some("ContextMenu"));
        assert!(keys(Action::CancelCurrent).is_empty());
    }

    #[test]
    fn f2_renames_in_the_list_and_queues_in_the_copy_window() {
        let table = default_keymap(KeyScheme::Hold);
        let f2: Vec<(Action, KeyContext)> = table
            .iter()
            .filter(|b| b.keys == "F2")
            .map(|b| (b.action, b.context))
            .collect();
        assert_eq!(
            f2,
            [
                (Action::RenameInPlace, KeyContext::List),
                (Action::Queue, KeyContext::CopyDialog)
            ]
        );
        let press = KeyPress {
            key: "F2".into(),
            code: "F2".into(),
            ..KeyPress::default()
        };
        assert_eq!(match_key(&table, &press), Some(Action::RenameInPlace));
        assert_eq!(keys_of(&table, Action::RenameInPlace), ["Shift+F6", "F2"]);
        assert_eq!(keys_of(&table, Action::Refresh), ["Ctrl+R"]);
        assert_eq!(
            match_key_in(&table, &press, KeyContext::CopyDialog),
            Some(Action::Queue)
        );
        assert!(!KeyContext::Both.overlaps(KeyContext::CopyDialog));
        assert_eq!(
            serde_json::to_value(KeyContext::CopyDialog).unwrap(),
            serde_json::json!("copyDialog")
        );
        // Ctrl Alt C and P are lot 3's, not the quick jump's
        let ctrl_alt = |key: &str| KeyPress {
            key: key.into(),
            code: format!("Key{}", key.to_uppercase()),
            ctrl: true,
            alt: true,
            ..KeyPress::default()
        };
        assert_eq!(match_key(&table, &ctrl_alt("c")), Some(Action::CopyNames));
        assert_eq!(match_key(&table, &ctrl_alt("p")), Some(Action::PauseAll));
        assert_eq!(
            match_key(&table, &ctrl_alt("d")),
            Some(Action::QuickJump('D'))
        );
    }

    #[test]
    fn keymap_matches_shortcuts_md() {
        let md = shortcuts_md();
        let table = default_keymap(KeyScheme::Hold);
        let keys_of = |a: Action| -> BTreeSet<String> {
            table
                .iter()
                .filter(|b| b.action == a)
                .map(|b| b.keys.clone())
                .collect()
        };
        let mut covered = BTreeSet::new();
        for &(label, action) in DONE {
            let md_keys = md
                .get(label)
                .unwrap_or_else(|| panic!("« {label} » is not a line of docs/shortcuts.md"));
            // a line of two keys, one action each
            let pair = match action {
                Action::PageUp => Some(Action::PageDown),
                Action::Up => Some(Action::Down),
                Action::Left => Some(Action::Right),
                Action::Mark => Some(Action::MarkNoSize),
                Action::MarkUp => Some(Action::MarkDown),
                Action::ZoomIn => Some(Action::ZoomOut),
                _ => None,
            };
            let (actions, want): (Vec<Action>, Vec<BTreeSet<String>>) = match (action, pair) {
                (_, Some(second)) => (
                    vec![action, second],
                    md_keys
                        .iter()
                        .map(|k| BTreeSet::from([from_md(k)]))
                        .collect(),
                ),
                (Action::TabGo(_), _) => {
                    assert_eq!(md_keys, &["Alt 1…9"]);
                    (
                        (1..=9).map(Action::TabGo).collect(),
                        (1..=9)
                            .map(|n| BTreeSet::from([format!("Alt+Digit{n}")]))
                            .collect(),
                    )
                }
                (Action::QuickJump(_), _) => {
                    assert_eq!(md_keys, &["Ctrl Alt lettre"]);
                    let letters = || ('A'..='Z').filter(|c| !TAKEN_FROM_QUICK_JUMP.contains(c));
                    (
                        letters().map(Action::QuickJump).collect(),
                        letters()
                            .map(|c| BTreeSet::from([format!("Ctrl+Alt+{c}")]))
                            .collect(),
                    )
                }
                _ => (
                    vec![action],
                    vec![md_keys.iter().map(|k| from_md(k)).collect()],
                ),
            };
            for (a, want) in actions.into_iter().zip(want) {
                assert_eq!(keys_of(a), want, "{a:?}, « {label} »");
                covered.insert(format!("{a:?}"));
            }
        }
        for b in &table {
            assert!(
                covered.contains(&format!("{:?}", b.action)),
                "{b:?} has no line in docs/shortcuts.md"
            );
        }
        // the catalogue is the document's lines, in its order and its categories
        let lines = shortcuts_md_lines();
        assert_eq!(CATALOG.len(), lines.len(), "one catalogue line per line");
        for (line, (category, label)) in CATALOG.iter().zip(&lines) {
            assert_eq!(line.label, label);
            assert_eq!(line.category.label(), category, "« {label} »");
        }
        for &(label, action) in DONE {
            assert_eq!(CatalogLine::of(action).map(|l| l.label), Some(label));
            assert!(action.is_coded(), "{action:?}");
        }
        // the lines not done yet: greyed, their keys those of the document, reserved
        let all = all_defaults(KeyScheme::Hold);
        let not_yet: Vec<&CatalogLine> = CATALOG.iter().filter(|l| l.not_yet()).collect();
        assert_eq!(not_yet.len(), lines.len() - DONE.len());
        for line in not_yet {
            let want: BTreeSet<String> = md[line.label].iter().map(|k| from_md(k)).collect();
            let got: BTreeSet<String> = all
                .iter()
                .filter(|b| b.action == line.action)
                .map(|b| b.keys.clone())
                .collect();
            assert_eq!(got, want, "« {} »", line.label);
            assert!(!table.iter().any(|b| b.action == line.action));
        }
    }

    /// The keys of a cell of `docs/shortcuts.md`: what is between backquotes.
    fn md_keys(cell: &str) -> Vec<String> {
        cell.split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    }

    /// The category and the label of every line of the tables of `docs/shortcuts.md`, in
    /// its order.
    fn shortcuts_md_lines() -> Vec<(String, String)> {
        let text = include_str!("../../../../docs/shortcuts.md");
        let mut category = String::new();
        let mut out = Vec::new();
        for line in text.lines() {
            if let Some(title) = line.strip_prefix("## ") {
                category = title.trim().to_string();
            }
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if cells.len() < 5 || cells[1] == "Action" || cells[1].starts_with("---") {
                continue;
            }
            out.push((category.clone(), cells[1].to_string()));
        }
        out
    }

    /// The « Explorateur » column of `docs/shortcuts.md`, by label: `None` when empty (as
    /// Hold), the keys else (`—`: none).
    fn shortcuts_md_explorer() -> BTreeMap<String, Option<Vec<String>>> {
        let text = include_str!("../../../../docs/shortcuts.md");
        let mut lines = BTreeMap::new();
        for line in text.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if cells.len() < 5 || cells[1] == "Action" || cells[1].starts_with("---") {
                continue;
            }
            let cell = cells.get(4).copied().unwrap_or_default();
            let keys = match cell {
                "" => None,
                "—" => Some(Vec::new()),
                c => Some(md_keys(c)),
            };
            lines.insert(cells[1].to_string(), keys);
        }
        lines
    }

    #[test]
    fn explorer_keymap_matches_shortcuts_md() {
        let md = shortcuts_md();
        let explorer = shortcuts_md_explorer();
        assert_eq!(explorer.len(), md.len(), "every line has the column");
        let table = default_keymap(KeyScheme::Explorer);
        let keys_of = |a: Action| -> Vec<String> {
            let mut out: Vec<String> = Vec::new();
            for b in table.iter().filter(|b| b.action == a) {
                if !out.contains(&b.keys) {
                    out.push(b.keys.clone());
                }
            }
            out
        };
        for line in CATALOG.iter().filter(|l| !l.not_yet()) {
            if line.parametric().is_some() {
                // (Alt 1…9 and Ctrl Alt lettre: Hold's in both)
                assert_eq!(explorer[line.label], None, "« {} »", line.label);
                continue;
            }
            let want: Vec<String> = explorer[line.label]
                .clone()
                .unwrap_or_else(|| md[line.label].clone())
                .iter()
                .map(|k| from_md(k))
                .collect();
            let mut got = keys_of(line.action);
            if let Some(second) = line.second {
                got.extend(keys_of(second));
            }
            assert_eq!(got, want, "« {} »", line.label);
            assert!(got.len() <= 2, "two keys at most: « {} »", line.label);
        }
        // decision 6: four lines differ, F5 copies in both
        assert_eq!(scheme_diff().len(), 4);
        assert_eq!(keys_of(Action::CopyToOther), ["F5"]);
        assert_eq!(keys_of(Action::Parent), ["Backspace", "Alt+ArrowUp"]);
        assert_eq!(
            default_keymap(KeyScheme::Hold)
                .iter()
                .filter(|b| b.action == Action::TabGo(3))
                .count(),
            table
                .iter()
                .filter(|b| b.action == Action::TabGo(3))
                .count()
        );
    }

    /// The keys of `action` in `scheme` with `overrides`, those not done yet included.
    fn now(scheme: KeyScheme, overrides: &serde_json::Value, action: Action) -> Vec<String> {
        keys_by_action(scheme, overrides)
            .into_iter()
            .find(|(a, _)| *a == action)
            .map(|(_, k)| k)
            .unwrap_or_default()
    }

    const HOLD: KeyScheme = KeyScheme::Hold;

    #[test]
    fn two_keys_at_most() {
        let (table, notes) = effective(
            HOLD,
            &serde_json::json!([{ "action": "tabNew", "keys": ["Ctrl+N", "Ctrl+Shift+F12", "F12"] }]),
        );
        assert_eq!(
            keys_of(&table, Action::TabNew),
            ["Ctrl+N", "Ctrl+Shift+F12"]
        );
        assert!(notes.iter().any(|n| n.contains("third key")), "{notes:?}");
        // a second entry adds to the first, up to two
        let (set, skipped) = read_entries(&serde_json::json!([
            { "action": "refresh", "keys": ["F9"] },
            { "action": "refresh", "keys": ["Shift+F9", "Ctrl+F9"] },
        ]));
        assert_eq!(
            set,
            [(Action::Refresh, vec!["F9".into(), "Shift+F9".into()])]
        );
        assert_eq!(skipped[0].reason, Skip::ThirdKey);
        // there are two cells: a third is none
        let v = serde_json::Value::Null;
        assert!(matches!(
            try_key(HOLD, &v, Action::Refresh, 2, "F9"),
            KeyTry::Refused {
                reason: Refusal::Slot,
                ..
            }
        ));
        // the second cell of an action with one key adds a second
        let set = set_key(HOLD, &v, Action::Refresh, 1, Some("F9"), KeyResolve::Take).unwrap();
        assert_eq!(now(HOLD, &set.overrides, Action::Refresh), ["Ctrl+R", "F9"]);
        let set = set_key(
            HOLD,
            &set.overrides,
            Action::Refresh,
            0,
            Some("Shift+F9"),
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(
            now(HOLD, &set.overrides, Action::Refresh),
            ["Shift+F9", "F9"]
        );
        // Retour arrière takes one away
        let set = set_key(
            HOLD,
            &set.overrides,
            Action::Refresh,
            0,
            None,
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(now(HOLD, &set.overrides, Action::Refresh), ["F9"]);
    }

    #[test]
    fn refused_keys() {
        let v = serde_json::Value::Null;
        let reason = |action, keys: &str| match try_key(HOLD, &v, action, 0, keys) {
            KeyTry::Refused { reason, shown } => Some((reason, shown)),
            _ => None,
        };
        assert_eq!(
            reason(Action::TabNew, "Meta+E"),
            Some((Refusal::Windows, "Win E".to_string()))
        );
        for keys in [
            "Alt+Tab",
            "Ctrl+Escape",
            "Alt+Escape",
            "Ctrl+Shift+Escape",
            "Ctrl+Alt+Delete",
            "PrintScreen",
        ] {
            assert_eq!(
                reason(Action::TabNew, keys).map(|r| r.0),
                Some(Refusal::Windows),
                "{keys}"
            );
        }
        assert_eq!(
            reason(Action::TabNew, "Alt+F4").map(|r| r.0),
            Some(Refusal::Quit)
        );
        assert_eq!(reason(Action::Quit, "Alt+F4"), None, "Quitter's own");
        for keys in ["A", "Shift+A", "Digit1", "\\", "Shift+Digit2"] {
            assert_eq!(
                reason(Action::TabNew, keys).map(|r| r.0),
                Some(Refusal::Character),
                "{keys}"
            );
        }
        // a key alone that types nothing, or where nothing is typed (the viewer), may be given
        assert_eq!(reason(Action::TabNew, "F9"), None);
        assert_eq!(reason(Action::ZoomReset, "Z"), None);
        assert_eq!(
            reason(Action::TabNew, "Ctrl+Teleport").map(|r| r.0),
            Some(Refusal::Invalid)
        );
        assert_eq!(
            reason(Action::Help, "F9").map(|r| r.0),
            Some(Refusal::NotYet)
        );
        // nothing changes on a refusal
        assert!(
            set_key(
                HOLD,
                &v,
                Action::TabNew,
                0,
                Some("Alt+Tab"),
                KeyResolve::Take
            )
            .is_err()
        );
        // written by hand: left out and said
        let (table, notes) = effective(
            HOLD,
            &serde_json::json!([{ "action": "tabNew", "keys": ["Alt+Tab", "X", "Ctrl+N"] }]),
        );
        assert_eq!(keys_of(&table, Action::TabNew), ["Ctrl+N"]);
        assert_eq!(
            notes
                .iter()
                .filter(|n| n.contains("cannot be given"))
                .count(),
            2,
            "{notes:?}"
        );
    }

    #[test]
    fn take_and_swap() {
        let v = serde_json::Value::Null;
        let KeyTry::Taken {
            by, swap, shown, ..
        } = try_key(HOLD, &v, Action::Favorites, 0, "Alt+ArrowDown")
        else {
            panic!("Alt ↓ is History's");
        };
        assert_eq!(shown, "Alt ↓");
        assert_eq!(by.len(), 1);
        assert_eq!(by[0].action, Action::History);
        assert_eq!(by[0].label, "Historique des dossiers");
        assert!(swap, "Favoris had Ctrl D");
        // Prendre la touche
        let set = set_key(
            HOLD,
            &v,
            Action::Favorites,
            0,
            Some("Alt+ArrowDown"),
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(
            now(HOLD, &set.overrides, Action::Favorites),
            ["Alt+ArrowDown"]
        );
        assert!(now(HOLD, &set.overrides, Action::History).is_empty());
        assert_eq!(set.taken, [(Action::History, vec![])]);
        let (table, _) = effective(HOLD, &set.overrides);
        assert_eq!(keys_of(&table, Action::History), Vec::<&str>::new());
        // Échanger
        let set = set_key(
            HOLD,
            &v,
            Action::Favorites,
            0,
            Some("Alt+ArrowDown"),
            KeyResolve::Swap,
        )
        .unwrap();
        assert_eq!(
            now(HOLD, &set.overrides, Action::Favorites),
            ["Alt+ArrowDown"]
        );
        assert_eq!(now(HOLD, &set.overrides, Action::History), ["Ctrl+D"]);
        assert_eq!(set.swapped, Some(Action::History));
        // no Échanger for an action without a key there
        let KeyTry::Taken { swap, .. } = try_key(HOLD, &v, Action::TabLock, 0, "Ctrl+D") else {
            panic!("Ctrl D is Favoris'");
        };
        assert!(!swap);
        assert!(
            set_key(
                HOLD,
                &v,
                Action::TabLock,
                0,
                Some("Ctrl+D"),
                KeyResolve::Swap
            )
            .is_err()
        );
        // the file keeps the shape it had: entries of the actions changed, all their keys
        assert_eq!(
            set.overrides,
            serde_json::json!([
                { "action": "history", "keys": ["Ctrl+D"] },
                { "action": "favorites", "keys": ["Alt+ArrowDown"] },
            ])
        );
        // an entry the change does not touch stays as written
        let kept = serde_json::json!([{ "action": "teleport", "keys": 3 }]);
        let set = set_key(
            HOLD,
            &kept,
            Action::Refresh,
            1,
            Some("F9"),
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(set.overrides[0], kept[0]);
        // and an action back to its keys has no entry left
        let set = set_key(
            HOLD,
            &set.overrides,
            Action::Refresh,
            1,
            None,
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(set.overrides, kept);
    }

    #[test]
    fn same_key_in_separate_contexts_is_no_conflict() {
        let v = serde_json::Value::Null;
        // F5 copies in the list; the viewer is apart
        assert!(matches!(
            try_key(HOLD, &v, Action::ViewerOpen, 1, "F5"),
            KeyTry::Free { .. }
        ));
        // F2 renames in the list; the command line is apart, not « both »
        assert!(matches!(
            try_key(HOLD, &v, Action::Complete, 1, "F2"),
            KeyTry::Free { .. }
        ));
        let KeyTry::Taken { by, .. } = try_key(HOLD, &v, Action::InsertName, 1, "F2") else {
            panic!("the list and the line: F2 is Renommer's there");
        };
        assert_eq!(by[0].action, Action::RenameInPlace);
        // Tab, given to an action of both, is taken from the list's and the line's
        let KeyTry::Taken { by, swap, .. } = try_key(HOLD, &v, Action::InsertName, 0, "Tab") else {
            panic!("Tab is taken");
        };
        let mut by: Vec<Action> = by.iter().map(|h| h.action).collect();
        by.sort_by_key(|a| format!("{a:?}"));
        assert_eq!(by, [Action::Complete, Action::OtherPane]);
        assert!(!swap, "two others: no Échanger");
    }

    /// Review C1: an action not yet in Hold is never changed by « Échanger »; only
    /// « Prendre la touche » is offered (decision 16).
    #[test]
    fn no_swap_with_an_action_not_yet_in_hold() {
        let v = serde_json::Value::Null;
        let KeyTry::Taken { by, swap, .. } = try_key(HOLD, &v, Action::TabNew, 0, "F1") else {
            panic!("F1 is Aide's, reserved");
        };
        let by: Vec<Action> = by.iter().map(|b| b.action).collect();
        assert_eq!(by, [Action::Help]);
        assert!(!swap, "only « Prendre la touche »");
        assert!(
            set_key(HOLD, &v, Action::TabNew, 0, Some("F1"), KeyResolve::Swap).is_err(),
            "a forced swap is refused"
        );
    }

    /// Review C2: Quitter's cell holding Alt F4 is fixed (ADR 0004); its other cell is free.
    #[test]
    fn quit_keeps_alt_f4() {
        let v = serde_json::Value::Null;
        let quit = |r: &KeyTry| {
            matches!(
                r,
                KeyTry::Refused {
                    reason: Refusal::Quit,
                    ..
                }
            )
        };
        let cell = now(HOLD, &v, Action::Quit)
            .iter()
            .position(|k| k == "Alt+F4")
            .expect("Alt F4 is Quitter's");
        let other = 1 - cell;
        // Retour arrière
        let err = set_key(HOLD, &v, Action::Quit, cell, None, KeyResolve::Take).unwrap_err();
        assert!(quit(&err), "{err:?}");
        // another key in its place
        let tried = try_key(HOLD, &v, Action::Quit, cell, "Ctrl+Shift+Q");
        assert!(quit(&tried), "{tried:?}");
        let err = set_key(
            HOLD,
            &v,
            Action::Quit,
            cell,
            Some("Ctrl+Shift+Q"),
            KeyResolve::Take,
        )
        .unwrap_err();
        assert!(quit(&err), "{err:?}");
        // the other cell stays free
        let set = set_key(
            HOLD,
            &v,
            Action::Quit,
            other,
            Some("Ctrl+Shift+Q"),
            KeyResolve::Take,
        )
        .unwrap();
        let keys = now(HOLD, &set.overrides, Action::Quit);
        assert!(keys.contains(&"Alt+F4".to_string()), "{keys:?}");
        assert!(keys.contains(&"Ctrl+Shift+Q".to_string()), "{keys:?}");
        let set = set_key(
            HOLD,
            &set.overrides,
            Action::Quit,
            other,
            None,
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(now(HOLD, &set.overrides, Action::Quit), ["Alt+F4"]);
        // review C5: an entry without Alt F4 (as 0.8.0 took it) keeps the user's key and gets
        // Alt F4, with a note; a key too many is a third key
        for (hand, keys, skips) in [
            (
                serde_json::json!([{ "action": "quit", "keys": ["Ctrl+Q"] }]),
                vec!["Ctrl+Q", "Alt+F4"],
                vec![Skip::QuitGetsAltF4],
            ),
            (
                serde_json::json!([{ "action": "quit", "keys": ["Ctrl+Q", "Ctrl+W"] }]),
                vec!["Ctrl+Q", "Alt+F4"],
                vec![Skip::ThirdKey, Skip::QuitGetsAltF4],
            ),
            (
                serde_json::json!([{ "action": "quit", "keys": ["Ctrl+Q", "Ctrl+W", "Alt+F4"] }]),
                vec!["Ctrl+Q", "Alt+F4"],
                vec![Skip::ThirdKey],
            ),
            (
                serde_json::json!([{ "action": "quit", "keys": [] }]),
                vec!["Alt+F4"],
                vec![Skip::QuitGetsAltF4],
            ),
        ] {
            assert_eq!(now(HOLD, &hand, Action::Quit), keys, "{hand}");
            let skipped = read_entries(&hand).1;
            let reasons: Vec<Skip> = skipped.iter().map(|s| s.reason).collect();
            assert_eq!(reasons, skips, "{hand}");
            if skips.len() == 2 {
                assert_eq!(skipped[0].keys.as_deref(), Some("Ctrl+W"));
            }
            let (_, notes) = effective(HOLD, &hand);
            assert_eq!(
                notes.iter().any(|n| n.starts_with("Alt+F4 added to Quit")),
                skips.contains(&Skip::QuitGetsAltF4),
                "{notes:?}"
            );
        }
        // with Alt F4, it reads as written
        let hand = serde_json::json!([{ "action": "quit", "keys": ["Ctrl+Shift+Q", "Alt+F4"] }]);
        assert_eq!(now(HOLD, &hand, Action::Quit), ["Ctrl+Shift+Q", "Alt+F4"]);
        assert!(read_entries(&hand).1.is_empty());
        // and by the import of a 0.8.0 file: the user's key is a change, Alt F4 an information
        let text = br#"{ "format": "hold-keymap", "version": 1, "exportedBy": "0.8.0",
            "keymap": [ { "action": "quit", "keys": ["Ctrl+Q"] } ] }"#;
        let ImportPreview::Ready {
            ignored,
            changes,
            taken,
            ..
        } = preview_import("k.json", text, HOLD, &v)
        else {
            panic!("a keys file");
        };
        let reasons: Vec<Skip> = ignored.iter().map(|i| i.reason).collect();
        assert_eq!(reasons, [Skip::QuitGetsAltF4]);
        let quit = changes.iter().find(|c| c.action == Action::Quit);
        assert_eq!(
            quit.map(|c| c.keys.clone()),
            Some(vec!["Ctrl Q".into(), "Alt F4".into()])
        );
        // (Ctrl Q was Aperçu rapide's: it loses it, in amber)
        let from: Vec<Action> = taken.iter().map(|t| t.from).collect();
        assert_eq!(from, [Action::QuickView], "{taken:?}");
    }

    /// Review C3: the import's preview says, in amber, a key it takes from an action not yet
    /// in Hold (its keys are reserved).
    #[test]
    fn the_import_says_a_reserved_key_it_takes() {
        let text = br#"{ "format": "hold-keymap", "version": 1,
            "keymap": [ { "action": "tabNew", "keys": ["Ctrl+N"] } ] }"#;
        let ImportPreview::Ready { taken, .. } =
            preview_import("k.json", text, HOLD, &serde_json::Value::Null)
        else {
            panic!("a keys file");
        };
        assert!(
            taken
                .iter()
                .any(|t| t.from == Action::NewWindow && t.from_label == "Nouvelle fenêtre"),
            "{taken:?}"
        );
    }

    /// Review C4: a file written by hand without `version` is version 1, not « plus récent »;
    /// one that does not read still is.
    #[test]
    fn a_file_without_version_is_version_one() {
        let newer =
            |text: &[u8]| match preview_import("k.json", text, HOLD, &serde_json::Value::Null) {
                ImportPreview::Ready { newer, .. } => newer,
                other => panic!("{other:?}"),
            };
        assert!(!newer(br#"{"format":"hold-keymap","keymap":[]}"#));
        assert!(newer(
            br#"{"format":"hold-keymap","version":"x","keymap":[]}"#
        ));
    }

    #[test]
    fn the_keys_of_actions_not_yet_in_hold_are_reserved() {
        let v = serde_json::Value::Null;
        let KeyTry::Taken { by, .. } = try_key(HOLD, &v, Action::TabNew, 0, "F1") else {
            panic!("F1 is Aide's, reserved");
        };
        assert_eq!(by[0].action, Action::Help);
        assert_eq!(by[0].label, "Aide");
        let set = set_key(HOLD, &v, Action::TabNew, 0, Some("F1"), KeyResolve::Take).unwrap();
        assert!(now(HOLD, &set.overrides, Action::Help).is_empty());
        let (table, _) = effective(HOLD, &set.overrides);
        assert_eq!(keys_of(&table, Action::TabNew), ["F1"]);
        assert!(
            table.iter().all(|b| b.action.is_coded()),
            "never in the views' table"
        );
        // their own keys are not changed from the window
        assert!(set_key(HOLD, &v, Action::Help, 0, None, KeyResolve::Take).is_err());
    }

    #[test]
    fn parametric_keys_change_as_a_block() {
        let v = serde_json::Value::Null;
        assert_eq!(
            try_key(HOLD, &v, Action::TabGo(1), 0, "Ctrl+Digit3"),
            KeyTry::Free {
                keys: "Ctrl+Digit3".into(),
                shown: "Ctrl 1…9".into()
            }
        );
        let set = set_key(
            HOLD,
            &v,
            Action::TabGo(4),
            0,
            Some("Ctrl+Digit3"),
            KeyResolve::Take,
        )
        .unwrap();
        assert!(set.block);
        for n in 1..=9 {
            assert_eq!(
                now(HOLD, &set.overrides, Action::TabGo(n)),
                [format!("Ctrl+Digit{n}")]
            );
        }
        assert!(matches!(
            try_key(HOLD, &v, Action::TabGo(1), 0, "Ctrl+F3"),
            KeyTry::Refused {
                reason: Refusal::Parametric,
                ..
            }
        ));
        assert!(matches!(
            try_key(HOLD, &v, Action::TabGo(1), 1, "Ctrl+Digit3"),
            KeyTry::Refused {
                reason: Refusal::Slot,
                ..
            }
        ));
        assert!(matches!(
            try_key(HOLD, &v, Action::TabGo(1), 0, "Digit3"),
            KeyTry::Refused {
                reason: Refusal::Character,
                ..
            }
        ));
        // a block over keys taken: each said, no Échanger
        let KeyTry::Taken {
            by, swap, shown, ..
        } = try_key(HOLD, &v, Action::QuickJump('A'), 0, "Ctrl+Shift+A")
        else {
            panic!("Ctrl Maj A is Tout désélectionner's");
        };
        assert_eq!(shown, "Ctrl Maj lettre");
        assert!(!swap);
        let by: Vec<Action> = by.iter().map(|h| h.action).collect();
        assert!(
            by.contains(&Action::UnmarkAll) && by.contains(&Action::TabCloseOthers),
            "{by:?}"
        );
        let set = set_key(
            HOLD,
            &v,
            Action::QuickJump('A'),
            0,
            Some("Ctrl+Shift+A"),
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(
            now(HOLD, &set.overrides, Action::QuickJump('W')),
            ["Ctrl+Shift+W"]
        );
        assert_eq!(
            now(HOLD, &set.overrides, Action::UnmarkAll),
            ["Ctrl+NumpadSubtract"]
        );
        // Retour arrière empties the block
        let set = set_key(
            HOLD,
            &set.overrides,
            Action::QuickJump('A'),
            0,
            None,
            KeyResolve::Take,
        )
        .unwrap();
        assert!(now(HOLD, &set.overrides, Action::QuickJump('B')).is_empty());
    }

    #[test]
    fn kept_changes_win_over_the_scheme() {
        let v = serde_json::Value::Null;
        let set = set_key(
            HOLD,
            &v,
            Action::History,
            0,
            Some("Alt+ArrowUp"),
            KeyResolve::Take,
        )
        .unwrap();
        let ex = KeyScheme::Explorer;
        let (kept, displaced) = scheme_switch(ex, &set.overrides, true);
        assert_eq!(displaced, 1, "Explorer's Alt ↑ for Dossier parent");
        assert_eq!(now(ex, &kept, Action::History), ["Alt+ArrowUp"]);
        assert_eq!(now(ex, &kept, Action::Parent), ["Backspace"]);
        assert_eq!(
            changed_lines(ex, &kept).len(),
            2,
            "History, and Parent displaced"
        );
        // given up: the scheme's keys
        let (dropped, displaced) = scheme_switch(ex, &set.overrides, false);
        assert_eq!((dropped.clone(), displaced), (serde_json::json!([]), 0));
        assert_eq!(
            now(ex, &dropped, Action::Parent),
            ["Backspace", "Alt+ArrowUp"]
        );
        assert_eq!(now(ex, &dropped, Action::History), ["Alt+ArrowDown"]);
    }

    #[test]
    fn a_line_and_all_lines_go_back_to_the_scheme() {
        let v = serde_json::Value::Null;
        let set = set_key(
            HOLD,
            &v,
            Action::Favorites,
            0,
            Some("Alt+ArrowDown"),
            KeyResolve::Take,
        )
        .unwrap();
        let set = set_key(
            HOLD,
            &set.overrides,
            Action::PageDown,
            0,
            Some("F9"),
            KeyResolve::Take,
        )
        .unwrap();
        assert_eq!(changed_lines(HOLD, &set.overrides).len(), 3);
        // a line of two keys is one line
        let (o, taken) = reset_line(HOLD, &set.overrides, Action::PageUp);
        assert!(taken.is_empty());
        assert_eq!(now(HOLD, &o, Action::PageDown), ["PageDown"]);
        // History back: Favoris loses Alt ↓ it took
        let (o, taken) = reset_line(HOLD, &o, Action::History);
        assert_eq!(now(HOLD, &o, Action::History), ["Alt+ArrowDown"]);
        assert_eq!(taken, [(Action::Favorites, vec![])]);
        let all = drop_changes(&serde_json::json!([
            { "action": "teleport", "keys": [] },
            { "action": "refresh", "keys": ["F9"] },
        ]));
        assert_eq!(
            all,
            serde_json::json!([{ "action": "teleport", "keys": [] }])
        );
    }

    #[test]
    fn export_reads_back_identical() {
        let keymap = serde_json::json!([
            { "action": "favorites", "keys": ["Ctrl+Shift+D"] },
            { "action": "history", "keys": [] },
        ]);
        let text = export_text(KeyScheme::Explorer, &keymap, "0.6.0");
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(doc["format"], "hold-keymap");
        assert_eq!(doc["version"], 1);
        assert_eq!(doc["exportedBy"], "0.6.0");
        assert_eq!(doc["scheme"], "explorer");
        assert_eq!(doc["keymap"], keymap);
        let ImportPreview::Ready {
            scheme,
            keymap: read,
            newer,
            changes,
            ignored,
            ..
        } = preview_import(
            "hold-raccourcis.json",
            text.as_bytes(),
            HOLD,
            &serde_json::Value::Null,
        )
        else {
            panic!("a keys file");
        };
        assert_eq!(
            (scheme, read, newer),
            (KeyScheme::Explorer, keymap.clone(), false)
        );
        assert!(ignored.is_empty());
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().all(|c| c.new));
        // the same changes now: nothing new
        let ImportPreview::Ready { changes, .. } =
            preview_import("x.json", text.as_bytes(), KeyScheme::Explorer, &keymap)
        else {
            panic!("a keys file");
        };
        assert!(changes.iter().all(|c| !c.new));
        // the keys it takes are said
        let ImportPreview::Ready { taken, .. } = preview_import(
            "x.json",
            export_text(
                HOLD,
                &serde_json::json!([{ "action": "favorites", "keys": ["Alt+ArrowDown"] }]),
                "0.6.0",
            )
            .as_bytes(),
            HOLD,
            &serde_json::Value::Null,
        ) else {
            panic!("a keys file");
        };
        assert_eq!(taken.len(), 1);
        assert_eq!(
            (taken[0].keys.as_str(), taken[0].from),
            ("Alt ↓", Action::History)
        );
    }

    #[test]
    fn unknown_action_in_import_is_ignored_and_said() {
        let text = r#"{ "format": "hold-keymap", "version": 2, "exportedBy": "0.9.0", "scheme": "hold",
            "keymap": [ { "action": "teleport", "keys": ["F9"] },
                        { "action": "refresh", "keys": ["Ctrl+Teleport", "F9"] } ] }"#;
        let ImportPreview::Ready {
            newer,
            ignored,
            changes,
            ..
        } = preview_import("k.json", text.as_bytes(), HOLD, &serde_json::Value::Null)
        else {
            panic!("a keys file");
        };
        assert!(
            newer,
            "« Ce fichier vient d'une version plus récente de Hold »"
        );
        let reasons: Vec<Skip> = ignored.iter().map(|i| i.reason).collect();
        assert_eq!(reasons, [Skip::UnknownAction, Skip::InvalidKey]);
        assert!(ignored[0].entry.contains("teleport"));
        assert_eq!(ignored[1].keys.as_deref(), Some("Ctrl+Teleport"));
        assert_eq!(changes.len(), 1, "Actualiser: F9");
        assert_eq!(
            preview_import(
                "k.json",
                b"{ \"keymap\": [] }",
                HOLD,
                &serde_json::Value::Null
            ),
            ImportPreview::NotKeymap
        );
        assert_eq!(
            preview_import(
                "k.json",
                b"\xff\xfenot json",
                HOLD,
                &serde_json::Value::Null
            ),
            ImportPreview::NotKeymap
        );
    }

    #[test]
    fn a_wincmd_ini_is_recognised_not_read() {
        let v = serde_json::Value::Null;
        assert_eq!(
            preview_import("WINCMD.INI", b"", HOLD, &v),
            ImportPreview::TotalCommander
        );
        let utf16: Vec<u8> = "\u{feff}[Configuration]\r\nShowHiddenSystem=1\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(
            preview_import("tc.ini", &utf16, HOLD, &v),
            ImportPreview::TotalCommander
        );
        assert_eq!(
            preview_import("tc.ini", b"[Shortcuts]\r\nCS+N=cm_MkDir\r\n", HOLD, &v),
            ImportPreview::TotalCommander
        );
        assert_eq!(
            preview_import("notes.txt", b"[x]\n", HOLD, &v),
            ImportPreview::NotKeymap
        );
    }

    /// A key press: `key` and `code` as `KeyboardEvent` gives them, then Ctrl, Alt, Shift,
    /// AltGraph.
    fn press(
        key: &str,
        code: &str,
        ctrl: bool,
        alt: bool,
        shift: bool,
        alt_graph: bool,
    ) -> Option<Action> {
        match_key(
            &default_keymap(KeyScheme::Hold),
            &KeyPress {
                key: key.into(),
                code: code.into(),
                ctrl,
                alt,
                shift,
                alt_graph,
            },
        )
    }

    /// « Taille de l'interface »: `=` and `-` by the character typed (AZERTY's `-` is on the
    /// 6 key, its `=` right of `)`), `0` by its place on the main keys; the keypad does not
    /// serve (spec l. 398), its `-` and `+` keep Total Commander's marks.
    #[test]
    fn the_interface_size_keys_match_on_azerty_and_qwerty() {
        use Action::{UiScaleDown, UiScaleReset, UiScaleUp, UnmarkAll};
        // QWERTY
        assert_eq!(
            press("=", "Equal", true, false, false, false),
            Some(UiScaleUp)
        );
        assert_eq!(
            press("-", "Minus", true, false, false, false),
            Some(UiScaleDown)
        );
        assert_eq!(
            press("0", "Digit0", true, false, false, false),
            Some(UiScaleReset)
        );
        // AZERTY
        assert_eq!(
            press("=", "Equal", true, false, false, false),
            Some(UiScaleUp)
        );
        assert_eq!(
            press("-", "Digit6", true, false, false, false),
            Some(UiScaleDown)
        );
        assert_eq!(
            press("à", "Digit0", true, false, false, false),
            Some(UiScaleReset)
        );
        // not the keypad (spec l. 398): Ctrl Num0 does nothing, Ctrl Num- unmarks all
        assert_eq!(press("0", "Numpad0", true, false, false, false), None);
        assert_eq!(
            press("-", "NumpadSubtract", true, false, false, false),
            Some(UnmarkAll)
        );
        // without Ctrl, nothing of the sort
        assert_eq!(press("=", "Equal", false, false, false, false), None);
    }

    #[test]
    fn digits_match_by_their_physical_key() {
        // QWERTY
        assert_eq!(
            press("1", "Digit1", false, true, false, false),
            Some(Action::TabGo(1))
        );
        // AZERTY: Alt and the 1 key gives `&`
        assert_eq!(
            press("&", "Digit1", false, true, false, false),
            Some(Action::TabGo(1))
        );
        assert_eq!(
            press("ç", "Digit9", false, true, false, false),
            Some(Action::TabGo(9))
        );
        // the keypad, Num Lock on
        assert_eq!(
            press("4", "Numpad4", false, true, false, false),
            Some(Action::TabGo(4))
        );
        // the keypad, Num Lock off, is not a digit
        assert_eq!(press("End", "Numpad1", false, true, false, false), None);
        assert_eq!(
            press("End", "Numpad1", false, false, false, false),
            Some(Action::Last)
        );
        // without Alt a digit does nothing
        assert_eq!(press("1", "Digit1", false, false, false, false), None);
    }

    #[test]
    fn altgr_characters_are_typed_text() {
        // QWERTY: the \ key
        assert_eq!(
            press("\\", "Backslash", true, false, false, false),
            Some(Action::DriveRoot)
        );
        // AZERTY: AltGr 8 types \ (Windows reports AltGr as Ctrl and Alt): typed text, for
        // the command line, not Ctrl \
        assert_eq!(press("\\", "Digit8", true, true, false, true), None);
        assert_eq!(press("€", "KeyE", true, true, false, true), None);
        assert_eq!(press("@", "Digit0", true, true, false, true), None);
        // AltGr does not make Alt: AltGr 2 is not Alt 2
        assert_eq!(press("~", "Digit2", true, true, false, true), None);
    }

    #[test]
    fn ctrl_alt_letter_opens_the_quick_jump_and_altgr_does_not() {
        assert_eq!(
            press("a", "KeyA", true, true, false, false),
            Some(Action::QuickJump('A'))
        );
        // AZERTY: the A of the layout is where QWERTY has Q
        assert_eq!(
            press("a", "KeyQ", true, true, false, false),
            Some(Action::QuickJump('A'))
        );
        assert_eq!(
            press("Z", "KeyZ", true, true, true, false),
            None,
            "Shift is not in the combination"
        );
        // AltGr E types € on AZERTY: a character, not the quick jump
        assert_eq!(press("€", "KeyE", true, true, false, true), None);
        // AltGr on a key it types nothing special on (it types the key's own letter): Ctrl
        // Alt and the letter, the quick jump; never Ctrl A
        assert_eq!(
            press("a", "KeyQ", true, true, false, true),
            Some(Action::QuickJump('A'))
        );
        // a real left Ctrl Alt A that Chromium reports with AltGraph, on an AltGr layout
        assert_eq!(
            press("a", "KeyA", true, true, false, true),
            Some(Action::QuickJump('A'))
        );
        // Alt ↓ is the history popup; Ctrl ↓ stays the commands'
        assert_eq!(
            press("ArrowDown", "ArrowDown", false, true, false, false),
            Some(Action::History)
        );
        assert_eq!(
            press("ArrowDown", "ArrowDown", true, false, false, false),
            Some(Action::CommandHistory)
        );
    }

    #[test]
    fn quick_jump_reads_and_writes_as_tab_go_does() {
        let a = serde_json::to_value(Action::QuickJump('A')).unwrap();
        assert_eq!(a, serde_json::json!({ "quickJump": "A" }));
        let back: Action = serde_json::from_value(a).unwrap();
        assert_eq!(back, Action::QuickJump('A'));
        assert_eq!(
            serde_json::to_value(Action::History).unwrap(),
            serde_json::json!("history")
        );
    }

    #[test]
    fn ctrl_s_is_the_quick_filter_and_can_be_moved() {
        let table = default_keymap(KeyScheme::Hold);
        let b = table
            .iter()
            .find(|b| b.keys == "Ctrl+S")
            .expect("Ctrl+S bound");
        assert_eq!(b.action, Action::QuickFilter);
        assert_eq!(
            serde_json::to_value(Action::QuickFilter).unwrap(),
            serde_json::json!("quickFilter")
        );
        let (moved, notes) = effective(
            KeyScheme::Hold,
            &serde_json::json!([
                { "action": "quickFilter", "keys": ["Ctrl+Shift+K"] }
            ]),
        );
        assert!(notes.is_empty(), "{notes:?}");
        let keys: Vec<&str> = moved
            .iter()
            .filter(|b| b.action == Action::QuickFilter)
            .map(|b| b.keys.as_str())
            .collect();
        assert_eq!(keys, ["Ctrl+Shift+K"]);
    }

    #[test]
    fn ctrl_slash_goes_to_the_command_line() {
        // QWERTY, AZERTY (typed with Shift), the keypad
        for (code, shift) in [("Slash", false), ("Period", true), ("NumpadDivide", false)] {
            assert_eq!(
                press("/", code, true, false, shift, false),
                Some(Action::CommandLine),
                "{code}"
            );
        }
        assert_eq!(
            press("/", "NumpadDivide", false, false, false, false),
            Some(Action::RestoreMarks)
        );
        assert_eq!(
            serde_json::to_value(Action::CommandLine).unwrap(),
            serde_json::json!("commandLine")
        );
    }

    #[test]
    fn altgr_left_is_not_alt_left() {
        // Windows: AltGr is Ctrl and Alt, so AltGr ← is Ctrl Alt ←, which is not bound
        assert_eq!(
            press("ArrowLeft", "ArrowLeft", true, true, false, true),
            None
        );
        // AltGr held, Alt kept: a named key never drops Alt, only a typed character does
        assert_eq!(
            press("ArrowLeft", "ArrowLeft", false, true, false, true),
            Some(Action::Back)
        );
    }

    #[test]
    fn letters_follow_the_layout_and_named_keys_their_name() {
        // AZERTY: the W of the layout is where QWERTY has Z
        assert_eq!(
            press("w", "KeyZ", true, false, false, false),
            Some(Action::TabClose)
        );
        // the Z of the layout is Ctrl Z, undo, wherever it is
        assert_eq!(
            press("z", "KeyW", true, false, false, false),
            Some(Action::Undo)
        );
        assert_eq!(
            press("q", "KeyA", true, false, false, false),
            Some(Action::QuickView)
        );
        assert_eq!(press("g", "KeyG", true, false, false, false), None);
        assert_eq!(
            press("W", "KeyZ", true, false, true, false),
            Some(Action::TabCloseOthers)
        );
        assert_eq!(
            press("T", "KeyT", true, false, true, false),
            Some(Action::TabReopen)
        );
        assert_eq!(
            press("F3", "F3", true, false, true, false),
            Some(Action::SortReverse)
        );
        assert_eq!(
            press("Enter", "Enter", false, false, false, false),
            Some(Action::Open)
        );
        assert_eq!(
            press("ArrowLeft", "ArrowLeft", false, true, false, false),
            Some(Action::Back)
        );
        assert_eq!(
            press("Tab", "Tab", true, false, true, false),
            Some(Action::TabPrev)
        );
        assert_eq!(
            press("F5", "F5", false, false, false, false),
            Some(Action::CopyToOther)
        );
        assert_eq!(press("F9", "F9", false, false, false, false), None);
        assert_eq!(press("a", "KeyQ", false, false, false, false), None);
    }

    #[test]
    fn the_keypad_is_told_from_the_main_keys() {
        assert_eq!(
            press("+", "NumpadAdd", false, false, false, false),
            Some(Action::MarkMask)
        );
        assert_eq!(
            press("-", "NumpadSubtract", false, false, false, false),
            Some(Action::UnmarkMask)
        );
        assert_eq!(
            press("*", "NumpadMultiply", false, false, false, false),
            Some(Action::InvertMarks)
        );
        assert_eq!(
            press("/", "NumpadDivide", false, false, false, false),
            Some(Action::RestoreMarks)
        );
        assert_eq!(
            press("+", "NumpadAdd", true, false, false, false),
            Some(Action::MarkAll)
        );
        assert_eq!(
            press("-", "NumpadSubtract", true, false, false, false),
            Some(Action::UnmarkAll)
        );
        assert_eq!(
            press("+", "NumpadAdd", false, true, false, false),
            Some(Action::MarkSameExt)
        );
        // the main keyboard's + and * type in the command line (task 4): no action here
        assert_eq!(press("+", "Equal", false, false, true, false), None);
        assert_eq!(press("+", "BracketRight", false, false, false, false), None);
        assert_eq!(press("*", "Backslash", false, false, false, false), None);
        assert_eq!(press("-", "Digit6", false, false, false, false), None);
        assert_eq!(press("/", "Slash", false, false, true, false), None);
        // Ctrl and the main - is « Taille de l'interface » (lot 6), not Ctrl Num-
        assert_eq!(
            press("-", "Minus", true, false, false, false),
            Some(Action::UiScaleDown)
        );
    }

    #[test]
    fn alt_shift_enter_computes_folder_sizes() {
        assert_eq!(
            press("Enter", "Enter", false, true, true, false),
            Some(Action::FolderSizes)
        );
        assert_eq!(
            press("Enter", "Enter", false, false, false, false),
            Some(Action::Open)
        );
    }

    #[test]
    fn space_insert_and_shift_arrows_mark() {
        assert_eq!(
            press(" ", "Space", false, false, false, false),
            Some(Action::Mark)
        );
        assert_eq!(
            press("Insert", "Insert", false, false, false, false),
            Some(Action::MarkNoSize)
        );
        assert_eq!(
            press("ArrowDown", "ArrowDown", false, false, true, false),
            Some(Action::MarkDown)
        );
        assert_eq!(
            press("ArrowUp", "ArrowUp", false, false, true, false),
            Some(Action::MarkUp)
        );
        assert_eq!(
            press("a", "KeyQ", true, false, false, false),
            Some(Action::MarkAll)
        );
        assert_eq!(
            press("A", "KeyQ", true, false, true, false),
            Some(Action::UnmarkAll)
        );
        assert_eq!(parse_keys(" ").as_deref(), Some("Space"));
        assert_eq!(parse_keys("ctrl+space").as_deref(), Some("Ctrl+Space"));
        assert_eq!(
            parse_keys("alt+numpadadd").as_deref(),
            Some("Alt+NumpadAdd")
        );
    }

    #[test]
    fn no_combination_is_bound_twice_where_it_works() {
        let table = default_keymap(KeyScheme::Hold);
        for (i, a) in table.iter().enumerate() {
            for b in &table[i + 1..] {
                assert!(
                    a.keys != b.keys || !a.context.overlaps(b.context),
                    "{a:?} and {b:?}"
                );
            }
        }
    }

    /// A press without modifiers, in `context`.
    fn plain_in(key: &str, context: KeyContext) -> Option<Action> {
        match_key_in(
            &default_keymap(KeyScheme::Hold),
            &KeyPress {
                key: key.into(),
                code: key.into(),
                ..KeyPress::default()
            },
            context,
        )
    }

    #[test]
    fn tab_completes_in_the_line_and_changes_pane_in_the_list() {
        assert_eq!(plain_in("Tab", KeyContext::List), Some(Action::OtherPane));
        assert_eq!(plain_in("Tab", KeyContext::Line), Some(Action::Complete));
        assert_eq!(
            plain_in("Escape", KeyContext::Line),
            Some(Action::ClearLine)
        );
        // (in the list, Escape stops a results tab's search, and does nothing elsewhere)
        assert_eq!(
            plain_in("Escape", KeyContext::List),
            Some(Action::SearchStop)
        );
        // the line's own keys never reach the list's: Enter there is not Open
        assert_eq!(plain_in("Enter", KeyContext::Line), None);
        assert_eq!(plain_in("ArrowDown", KeyContext::Line), None);
        // Ctrl Enter works in both
        let ctrl_enter = KeyPress {
            key: "Enter".into(),
            code: "Enter".into(),
            ctrl: true,
            ..KeyPress::default()
        };
        for context in [KeyContext::List, KeyContext::Line] {
            assert_eq!(
                match_key_in(&default_keymap(KeyScheme::Hold), &ctrl_enter, context),
                Some(Action::InsertName)
            );
        }
        assert_eq!(
            serde_json::to_value(KeyBinding::each("Tab", Action::Complete).collect::<Vec<_>>())
                .unwrap(),
            serde_json::json!([{"keys": "Tab", "action": "complete", "context": "line"}])
        );
    }

    #[test]
    fn a_key_of_the_line_taken_leaves_the_list_s_key_alone() {
        let (table, notes) = effective(
            KeyScheme::Hold,
            &serde_json::json!([
                {"action": "complete", "keys": ["Ctrl+Space"]},
                {"action": "clearLine", "keys": ["Tab"]},
            ]),
        );
        assert_eq!(keys_of(&table, Action::OtherPane), ["Tab"]);
        assert_eq!(keys_of(&table, Action::ClearLine), ["Tab"]);
        assert!(notes.is_empty(), "{notes:?}");
        // a key of both contexts is taken from the list's action
        let (table, notes) = effective(
            KeyScheme::Hold,
            &serde_json::json!([
                {"action": "insertName", "keys": ["Ctrl+T"]},
            ]),
        );
        assert!(keys_of(&table, Action::TabNew).is_empty());
        assert_eq!(notes, ["Ctrl+T now does something else, not TabNew"]);
    }

    #[test]
    fn the_viewer_has_its_own_keys_and_a_few_of_the_list_s() {
        let viewer = |key: &str| plain_in(key, KeyContext::Viewer);
        assert_eq!(viewer("F3"), Some(Action::ViewerClose));
        assert_eq!(viewer("Escape"), Some(Action::ViewerClose));
        assert_eq!(viewer("ArrowDown"), Some(Action::ViewerNext));
        assert_eq!(viewer("Enter"), Some(Action::ViewerOpen));
        assert_eq!(viewer("F4"), Some(Action::Edit));
        assert_eq!(viewer(" "), Some(Action::ScrollPageDown));
        for key in ["F5", "F8", "Delete", "Tab", "Insert"] {
            assert_eq!(viewer(key), None, "{key} does not reach the panes");
        }
        let with = |key: &str, code: &str, shift, ctrl| {
            match_key_in(
                &default_keymap(KeyScheme::Hold),
                &KeyPress {
                    key: key.into(),
                    code: code.into(),
                    shift,
                    ctrl,
                    ..KeyPress::default()
                },
                KeyContext::Viewer,
            )
        };
        assert_eq!(with("q", "KeyA", false, true), Some(Action::QuickView));
        assert_eq!(with("+", "NumpadAdd", false, false), Some(Action::ZoomIn));
        assert_eq!(with("+", "Equal", true, false), Some(Action::ZoomIn));
        assert_eq!(with("-", "Digit6", false, false), Some(Action::ZoomOut));
        assert_eq!(with("à", "Digit0", false, false), Some(Action::ZoomReset));
        // the quick view with the keyboard
        let quick = |key: &str| plain_in(key, KeyContext::Preview);
        assert_eq!(quick("Tab"), Some(Action::FocusPreview));
        assert_eq!(quick("Escape"), Some(Action::FocusPreview));
        assert_eq!(quick("End"), Some(Action::ScrollBottom));
        assert_eq!(quick("F5"), None);
        // the list keeps its own
        assert_eq!(
            plain_in("Escape", KeyContext::List),
            Some(Action::SearchStop)
        );
        assert_eq!(plain_in("Tab", KeyContext::List), Some(Action::OtherPane));
        assert_eq!(plain_in("F3", KeyContext::List), Some(Action::View));
    }

    #[test]
    fn a_changed_key_follows_its_action_in_the_viewer() {
        let (table, notes) = effective(
            KeyScheme::Hold,
            &serde_json::json!([
                {"action": "edit", "keys": ["F9"]},
                {"action": "viewerNext", "keys": ["Ctrl+Q"]},
            ]),
        );
        let of = |action, context| -> Vec<&str> {
            table
                .iter()
                .filter(|b| b.action == action && b.context == context)
                .map(|b| b.keys.as_str())
                .collect()
        };
        assert_eq!(of(Action::Edit, KeyContext::List), ["F9"]);
        assert_eq!(of(Action::Edit, KeyContext::Viewer), ["F9"]);
        assert_eq!(of(Action::QuickView, KeyContext::List), ["Ctrl+Q"]);
        assert!(of(Action::QuickView, KeyContext::Viewer).is_empty());
        assert_eq!(notes, ["Ctrl+Q now does something else, not QuickView"]);
    }

    #[test]
    fn keys_are_shown_as_shortcuts_md_writes_them() {
        assert_eq!(shown("F3"), "F3");
        assert_eq!(shown("Alt+F4"), "Alt F4");
        assert_eq!(shown("Ctrl+Shift+F3"), "Ctrl Maj F3");
        assert_eq!(shown("Delete"), "Suppr");
        assert_eq!(shown("Ctrl+Enter"), "Ctrl Entrée");
        assert_eq!(shown("Alt+Digit1"), "Alt 1");
        assert_eq!(shown("Ctrl+ArrowDown"), "Ctrl ↓");
        assert_eq!(shown("Ctrl+\\"), "Ctrl \\");
        assert_eq!(shown("Ctrl++"), "Ctrl +");
        assert_eq!(shown("+"), "+");
        assert_eq!(shown("NumpadAdd"), "Num+");
    }

    #[test]
    fn combinations_are_read_in_any_order_and_checked() {
        assert_eq!(
            parse_keys("shift+ctrl+f3").as_deref(),
            Some("Ctrl+Shift+F3")
        );
        assert_eq!(parse_keys("alt+pageup").as_deref(), Some("Alt+PageUp"));
        assert_eq!(
            parse_keys("Shift+Ctrl+F3").as_deref(),
            Some("Ctrl+Shift+F3")
        );
        assert_eq!(parse_keys("Alt+n").as_deref(), Some("Alt+N"));
        assert_eq!(parse_keys("Ctrl+\\").as_deref(), Some("Ctrl+\\"));
        assert_eq!(parse_keys("Ctrl++").as_deref(), Some("Ctrl++"));
        assert_eq!(parse_keys("+").as_deref(), Some("+"));
        assert_eq!(parse_keys("Alt+Digit3").as_deref(), Some("Alt+Digit3"));
        assert_eq!(parse_keys("F24").as_deref(), Some("F24"));
        for bad in [
            "",
            "Ctrl+",
            "Ctrl+Ctrl+A",
            "Meta+A",
            "F25",
            "F0",
            "Ctrl+AB",
            "Digit10",
        ] {
            assert_eq!(parse_keys(bad), None, "{bad:?}");
        }
    }

    fn keys_of(table: &[KeyBinding], action: Action) -> Vec<&str> {
        table
            .iter()
            .filter(|b| b.action == action)
            .map(|b| b.keys.as_str())
            .collect()
    }

    #[test]
    fn an_override_replaces_the_action_s_keys_and_takes_them_from_others() {
        let (table, notes) = effective(
            KeyScheme::Hold,
            &serde_json::json!([
                {"action": "tabNew", "keys": ["Ctrl+N", "ctrl+r"]},
                {"action": "editPath", "keys": []},
                {"action": "tabLock", "keys": ["Ctrl+K"]},
            ]),
        );
        assert_eq!(keys_of(&table, Action::TabNew), ["Ctrl+N", "Ctrl+R"]);
        assert!(keys_of(&table, Action::EditPath).is_empty());
        assert_eq!(keys_of(&table, Action::TabLock), ["Ctrl+K"]);
        // Ctrl R was Refresh's, its only key: Refresh has none left
        assert!(keys_of(&table, Action::Refresh).is_empty());
        assert_eq!(
            notes,
            [
                "Ctrl+R now does something else, not Refresh",
                "Ctrl+K now does something else, not CommandPalette"
            ]
        );
        let press = |key: &str| {
            match_key(
                &table,
                &KeyPress {
                    key: key.into(),
                    code: format!("Key{}", key.to_uppercase()),
                    ctrl: true,
                    ..KeyPress::default()
                },
            )
        };
        assert_eq!(press("r"), Some(Action::TabNew));
        assert_eq!(press("t"), None);
        assert_eq!(press("l"), None);
    }

    #[test]
    fn a_user_keymap_can_give_f2_back_to_refresh() {
        let (table, notes) = effective(
            KeyScheme::Hold,
            &serde_json::json!([
                {"action": "refresh", "keys": ["Ctrl+R", "F2"]},
            ]),
        );
        assert_eq!(keys_of(&table, Action::Refresh), ["Ctrl+R", "F2"]);
        // taken from Rename, which keeps Shift F6
        assert_eq!(keys_of(&table, Action::RenameInPlace), ["Shift+F6"]);
        assert_eq!(notes, ["F2 now does something else, not RenameInPlace"]);
        let press = KeyPress {
            key: "F2".into(),
            code: "F2".into(),
            ..KeyPress::default()
        };
        assert_eq!(match_key(&table, &press), Some(Action::Refresh));
        // the Copy window's F2 is another context's: untouched
        assert_eq!(
            match_key_in(&table, &press, KeyContext::CopyDialog),
            Some(Action::Queue)
        );
    }

    /// Maj F7 makes a new file as Maj F4 does (decision 145); a user keymap that gives it to
    /// something else keeps it, and the new file keeps Maj F4.
    #[test]
    fn shift_f7_makes_a_file_unless_a_user_keymap_takes_it() {
        let shift_f7 = KeyPress {
            key: "F7".into(),
            code: "F7".into(),
            shift: true,
            ..KeyPress::default()
        };
        let (table, notes) = effective(KeyScheme::Hold, &serde_json::json!([]));
        assert_eq!(keys_of(&table, Action::NewFile), ["Shift+F7", "Shift+F4"]);
        assert_eq!(match_key(&table, &shift_f7), Some(Action::NewFile));
        assert!(notes.is_empty());
        let (table, notes) = effective(
            KeyScheme::Explorer,
            &serde_json::json!([{"action": "refresh", "keys": ["Ctrl+R", "Shift+F7"]}]),
        );
        assert_eq!(match_key(&table, &shift_f7), Some(Action::Refresh));
        assert_eq!(keys_of(&table, Action::NewFile), ["Shift+F4"]);
        assert_eq!(notes, ["Shift+F7 now does something else, not NewFile"]);
        // F7 stays the new folder's, Alt Maj F7 the content search's
        let f7 = KeyPress {
            shift: false,
            ..shift_f7.clone()
        };
        assert_eq!(match_key(&table, &f7), Some(Action::NewFolder));
        let alt_shift_f7 = KeyPress {
            alt: true,
            ..shift_f7
        };
        assert_eq!(
            match_key(&table, &alt_shift_f7),
            Some(Action::AdvancedSearchContent)
        );
    }

    #[test]
    fn what_cannot_be_used_is_skipped_and_said() {
        let (table, notes) = effective(
            KeyScheme::Hold,
            &serde_json::json!([
                {"action": "teleport", "keys": ["Ctrl+G"]},
                "tabNew",
                {"action": "tabNew", "keys": "Ctrl+N"},
                {"action": "tabClose", "keys": ["Hyper+W", 7, "Ctrl+G"]},
                {"action": {"tabGo": 1}, "keys": ["Ctrl+G"]},
            ]),
        );
        assert_eq!(keys_of(&table, Action::TabNew), ["Ctrl+T"]);
        assert_eq!(keys_of(&table, Action::TabClose), ["Ctrl+G"]);
        assert_eq!(keys_of(&table, Action::TabGo(1)), Vec::<&str>::new());
        assert_eq!(keys_of(&table, Action::TabGo(2)), ["Alt+Digit2"]);
        assert_eq!(notes.len(), 6, "{notes:#?}");
        assert!(notes[0].starts_with("unknown action"));
        assert!(notes[3].starts_with("invalid key \"Hyper+W\""));
        assert!(notes[5].starts_with("Ctrl+G already bound"));
        assert_eq!(
            effective(KeyScheme::Hold, &serde_json::Value::Null).0,
            default_keymap(KeyScheme::Hold)
        );
        let (table, notes) = effective(KeyScheme::Hold, &serde_json::json!({"tabNew": "Ctrl+N"}));
        assert_eq!(table, default_keymap(KeyScheme::Hold));
        assert!(notes[0].starts_with("keymap is not a list"));
    }

    #[test]
    fn actions_serialize_for_the_views() {
        assert_eq!(
            serde_json::to_string(&Action::SortReverse).unwrap(),
            r#""sortReverse""#
        );
        assert_eq!(
            serde_json::to_string(&Action::TabGo(3)).unwrap(),
            r#"{"tabGo":3}"#
        );
        let a: Action = serde_json::from_str(r#""tabOpenUnderCursor""#).unwrap();
        assert_eq!(a, Action::TabOpenUnderCursor);
    }
}
