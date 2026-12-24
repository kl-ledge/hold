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
    /// Ctrl Alt T: the terminal of Ligne de commande in the active pane's folder (lot 6).
    OpenTerminal,
    /// Ctrl =: « Taille de l'interface » one step up (lot 6).
    UiScaleUp,
    /// Ctrl -: one step down.
    UiScaleDown,
    /// Ctrl 0: back to 100 %.
    UiScaleReset,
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
            Action::InsertName
            | Action::InsertPath
            | Action::InsertPanePath
            | Action::CommandLine
            | Action::CommandHistory => &[KeyContext::Both],
            _ => &[KeyContext::List],
        }
    }

    /// Whether one key for this action and for `other` would be one key for two actions.
    fn shares_a_place(self, other: Action) -> bool {
        self.contexts().iter().any(|&c| other.works_in(c))
    }

    /// Whether the action's keys work somewhere `context`'s do.
    fn works_in(self, context: KeyContext) -> bool {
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

/// Hold's default keys, Total Commander's, for the actions done so far.
pub fn default_keymap() -> Vec<KeyBinding> {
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
        ("F3", View),
        ("F4", Edit),
        ("F5", CopyToOther),
        ("F6", MoveToOther),
        ("F7", NewFolder),
        ("F8", Delete),
        ("Delete", Delete),
        ("Shift+F4", NewFile),
        ("Shift+F5", Duplicate),
        ("Shift+F6", RenameInPlace),
        ("F2", RenameInPlace),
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
        ("Ctrl+Alt+P", PauseAll),
        ("F2", Queue),
        ("Ctrl+Enter", InsertName),
        ("Ctrl+Shift+Enter", InsertPath),
        ("Ctrl+P", InsertPanePath),
        ("Ctrl+/", CommandLine),
        ("Ctrl+,", Settings),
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
        .iter()
        .flat_map(|(keys, action)| KeyBinding::each(keys, *action))
        .collect()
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

/// The key table: the defaults, with the settings' `keymap` laid over them. An entry
/// replaces every default key of its action; `"keys": []` leaves the action without a key.
/// A key an entry takes is taken from the default action that had it where both work
/// ([`KeyContext::overlaps`]: Tab given to `clearLine`, of the command line, leaves Tab to
/// `otherPane` in the list). An entry this Hold cannot use (not an object, an unknown
/// action, `keys` not a list) is skipped, and so is a key that is not a combination
/// ([`parse_keys`]) or that an earlier entry already took where both work.
/// # Returns
/// The table, and one line for each thing skipped, for the log.
pub fn effective(overrides: &serde_json::Value) -> (Vec<KeyBinding>, Vec<String>) {
    let mut notes = Vec::new();
    let overrides: &[serde_json::Value] = match overrides {
        serde_json::Value::Null => &[],
        serde_json::Value::Array(list) => list,
        other => {
            notes.push(format!("keymap is not a list, left out: {other}"));
            &[]
        }
    };
    let mut set: Vec<(Action, Vec<String>)> = Vec::new();
    for entry in overrides {
        let action = entry
            .get("action")
            .and_then(|a| serde_json::from_value::<Action>(a.clone()).ok());
        let Some(action) = action else {
            notes.push(format!("unknown action, entry skipped: {entry}"));
            continue;
        };
        let Some(list) = entry.get("keys").and_then(|k| k.as_array()) else {
            notes.push(format!("no list of keys, entry skipped: {entry}"));
            continue;
        };
        let mut keys = Vec::new();
        for k in list {
            match k.as_str().and_then(parse_keys) {
                Some(k)
                    if !keys.contains(&k)
                        && !set
                            .iter()
                            .any(|(a, ks)| action.shares_a_place(*a) && ks.contains(&k)) =>
                {
                    keys.push(k)
                }
                Some(k) => notes.push(format!("{k} already bound, skipped for {action:?}")),
                None => notes.push(format!("invalid key {k}, skipped for {action:?}")),
            }
        }
        match set.iter_mut().find(|(a, _)| *a == action) {
            // a second entry for an action adds to the first
            Some((_, ks)) => ks.extend(keys),
            None => set.push((action, keys)),
        }
    }
    let taken = |b: &KeyBinding| {
        set.iter()
            .any(|(a, ks)| a.works_in(b.context) && ks.contains(&b.keys))
    };
    let mut table: Vec<KeyBinding> = Vec::new();
    let mut placed: Vec<Action> = Vec::new();
    for b in default_keymap() {
        match set.iter().find(|(a, _)| *a == b.action) {
            Some((action, keys)) => {
                if !placed.contains(action) {
                    placed.push(*action);
                    table.extend(keys.iter().flat_map(|k| KeyBinding::each(k, *action)));
                }
            }
            None if taken(&b) => notes.push(format!(
                "{} now does something else, not {:?}",
                b.keys, b.action
            )),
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
        ("Voir", Action::View),
        ("Modifier", Action::Edit),
        ("Copier vers l’autre volet", Action::CopyToOther),
        ("Déplacer vers l’autre volet", Action::MoveToOther),
        ("Nouveau dossier", Action::NewFolder),
        ("Supprimer (corbeille)", Action::Delete),
        ("Nouveau fichier texte", Action::NewFile),
        ("Dupliquer sur place", Action::Duplicate),
        ("Renommer sur place", Action::RenameInPlace),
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
        ("Ouvrir un terminal ici", Action::OpenTerminal),
        ("Agrandir l’interface", Action::UiScaleUp),
        ("Réduire l’interface", Action::UiScaleDown),
        ("Interface à 100 %", Action::UiScaleReset),
        ("Rechercher dans le contenu", Action::AdvancedSearchContent),
        ("Arrêter la recherche", Action::SearchStop),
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
                        "0" => "Digit0",
                        k => k,
                    }
                    .to_string()
                }
            }
        }
        let order = |m: &&str| ["Ctrl", "Alt", "Shift"].iter().position(|x| x == m);
        mods.sort_by_key(order);
        mods.iter().map(|m| format!("{m}+")).collect::<String>() + &key
    }

    /// The label and the keys of every line of the tables of `docs/shortcuts.md`.
    fn shortcuts_md() -> BTreeMap<String, Vec<String>> {
        let text = include_str!("../../../docs/shortcuts.md");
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
    fn shortcuts_md_counts_its_actions() {
        let text = include_str!("../../../docs/shortcuts.md");
        assert!(text.contains("130 actions au total."));
        assert_eq!(shortcuts_md().len(), 130, "one line per action");
        for label in ["Annuler", "Rétablir", "Menu contextuel"] {
            assert!(shortcuts_md().contains_key(label), "{label}");
        }
        let keys = |a: Action| -> Vec<String> {
            default_keymap()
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
        let table = default_keymap();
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
        let table = default_keymap();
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
            &default_keymap(),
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
        let table = default_keymap();
        let b = table
            .iter()
            .find(|b| b.keys == "Ctrl+S")
            .expect("Ctrl+S bound");
        assert_eq!(b.action, Action::QuickFilter);
        assert_eq!(
            serde_json::to_value(Action::QuickFilter).unwrap(),
            serde_json::json!("quickFilter")
        );
        let (moved, notes) = effective(&serde_json::json!([
            { "action": "quickFilter", "keys": ["Ctrl+Shift+F"] }
        ]));
        assert!(notes.is_empty(), "{notes:?}");
        let keys: Vec<&str> = moved
            .iter()
            .filter(|b| b.action == Action::QuickFilter)
            .map(|b| b.keys.as_str())
            .collect();
        assert_eq!(keys, ["Ctrl+Shift+F"]);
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
        let table = default_keymap();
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
            &default_keymap(),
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
                match_key_in(&default_keymap(), &ctrl_enter, context),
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
        let (table, notes) = effective(&serde_json::json!([
            {"action": "complete", "keys": ["Ctrl+Space"]},
            {"action": "clearLine", "keys": ["Tab"]},
        ]));
        assert_eq!(keys_of(&table, Action::OtherPane), ["Tab"]);
        assert_eq!(keys_of(&table, Action::ClearLine), ["Tab"]);
        assert!(notes.is_empty(), "{notes:?}");
        // a key of both contexts is taken from the list's action
        let (table, notes) = effective(&serde_json::json!([
            {"action": "insertName", "keys": ["Ctrl+T"]},
        ]));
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
                &default_keymap(),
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
        let (table, notes) = effective(&serde_json::json!([
            {"action": "edit", "keys": ["F9"]},
            {"action": "viewerNext", "keys": ["Ctrl+Q"]},
        ]));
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
        let (table, notes) = effective(&serde_json::json!([
            {"action": "tabNew", "keys": ["Ctrl+N", "ctrl+r"]},
            {"action": "editPath", "keys": []},
            {"action": "tabLock", "keys": ["Ctrl+K"]},
        ]));
        assert_eq!(keys_of(&table, Action::TabNew), ["Ctrl+N", "Ctrl+R"]);
        assert!(keys_of(&table, Action::EditPath).is_empty());
        assert_eq!(keys_of(&table, Action::TabLock), ["Ctrl+K"]);
        // Ctrl R was Refresh's, its only key: Refresh has none left
        assert!(keys_of(&table, Action::Refresh).is_empty());
        assert_eq!(notes, ["Ctrl+R now does something else, not Refresh"]);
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
        let (table, notes) = effective(&serde_json::json!([
            {"action": "refresh", "keys": ["Ctrl+R", "F2"]},
        ]));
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

    #[test]
    fn what_cannot_be_used_is_skipped_and_said() {
        let (table, notes) = effective(&serde_json::json!([
            {"action": "teleport", "keys": ["Ctrl+G"]},
            "tabNew",
            {"action": "tabNew", "keys": "Ctrl+N"},
            {"action": "tabClose", "keys": ["Hyper+W", 7, "Ctrl+G"]},
            {"action": {"tabGo": 1}, "keys": ["Ctrl+G"]},
        ]));
        assert_eq!(keys_of(&table, Action::TabNew), ["Ctrl+T"]);
        assert_eq!(keys_of(&table, Action::TabClose), ["Ctrl+G"]);
        assert_eq!(keys_of(&table, Action::TabGo(1)), Vec::<&str>::new());
        assert_eq!(keys_of(&table, Action::TabGo(2)), ["Alt+Digit2"]);
        assert_eq!(notes.len(), 6, "{notes:#?}");
        assert!(notes[0].starts_with("unknown action"));
        assert!(notes[3].starts_with("invalid key \"Hyper+W\""));
        assert!(notes[5].starts_with("Ctrl+G already bound"));
        assert_eq!(effective(&serde_json::Value::Null).0, default_keymap());
        let (table, notes) = effective(&serde_json::json!({"tabNew": "Ctrl+N"}));
        assert_eq!(table, default_keymap());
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
