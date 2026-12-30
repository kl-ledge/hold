/**
 * The snapshot Rust publishes (event `hold://snapshot`) and the rows the view asks for
 * (command `rows`), written by hand to mirror `crates/hold-core/src/snapshot.rs` and
 * `rows.rs`. Their JSON is pinned by `crates/hold-core/tests/fixtures/`, which the tests
 * here read too.
 */

/** A tab's id, the same for the tab's whole life. */
export type TabId = number;

/** The column a list is sorted by. */
export type SortKey = "name" | "ext" | "size" | "modified" | "unsorted" | "folder";

/** The direction of the sort. */
export type SortDir = "asc" | "desc";

/** How a list is sorted; folders stay first in both directions. */
export interface SortSpec {
  /** The column. */
  key: SortKey;
  /** The direction. */
  dir: SortDir;
}

/** How a tab shows its folder. */
export type View = "details" | "icons";

/** Where a tab's listing stands: `failed` when the folder could not be listed and there was nothing to go back to (no rows but `..`, no « Ce dossier est vide. », no summary). */
export type ListingState = "reading" | "ready" | "failed";

/** What a key, a button or a menu does to the active pane. */
export type Action =
  | "open"
  | "parent"
  | "enterArchive"
  | "compress"
  | "unpack"
  | "checkArchive"
  | "back"
  | "forward"
  | "driveRoot"
  | "drivesLeft"
  | "drivesRight"
  | "editPath"
  | "refresh"
  | "first"
  | "last"
  | "pageUp"
  | "pageDown"
  | "up"
  | "down"
  | "left"
  | "right"
  | "tabNew"
  | "tabOpenUnderCursor"
  | "tabClose"
  | "tabCloseOthers"
  | "tabReopen"
  | "tabNext"
  | "tabPrev"
  | { tabGo: number }
  | "tabLock"
  | "viewDetails"
  | "viewIcons"
  | "sortName"
  | "sortExt"
  | "sortDate"
  | "sortSize"
  | "sortNone"
  | "sortReverse"
  | "toggleHidden"
  | "quit"
  | "otherPane"
  | "twoPanes"
  | "swapPanes"
  | "openLeft"
  | "openRight"
  | "mark"
  | "markNoSize"
  | "markUp"
  | "markDown"
  | "markAll"
  | "unmarkAll"
  | "markMask"
  | "unmarkMask"
  | "invertMarks"
  | "markSameExt"
  | "restoreMarks"
  | "folderSizes"
  | "favorites"
  | "history"
  | { quickJump: string }
  | "quickFilter"
  | "view"
  | "edit"
  | "copyToOther"
  | "moveToOther"
  | "newFolder"
  | "delete"
  | "newFile"
  | "duplicate"
  | "renameInPlace"
  | "deletePermanent"
  | "clipCopy"
  | "clipCut"
  | "clipPaste"
  | "copyPath"
  | "copyNames"
  | "properties"
  | "contextMenu"
  | "undo"
  | "redo"
  | "disconnect"
  | "showQueue"
  | "showAgents"
  | "pauseAll"
  | "cancelCurrent"
  | "queue"
  | "insertName"
  | "insertPath"
  | "insertPanePath"
  | "commandLine"
  | "commandHistory"
  | "complete"
  | "clearLine"
  | "quickView"
  | "diskUsage"
  | "findDuplicates"
  | "viewerPrevious"
  | "viewerNext"
  | "viewerOpen"
  | "viewerClose"
  | "zoomIn"
  | "zoomOut"
  | "zoomReset"
  | "scrollPageUp"
  | "scrollPageDown"
  | "scrollTop"
  | "scrollBottom"
  | "mediaPlay"
  | "mediaBack"
  | "mediaForward"
  | "mediaMute"
  | "focusPreview"
  | "searchEverywhere"
  | "searchUp"
  | "searchDown"
  | "searchPageUp"
  | "searchPageDown"
  | "searchOpen"
  | "searchOpenOther"
  | "searchClose"
  | "searchLeave"
  | "searchScope"
  | "searchForget"
  | "searchAllToPane"
  | "advancedSearch"
  | "advancedSearchContent"
  | "searchStop"
  | "settings"
  /** Ctrl Maj B: the sidebar shown or hidden (`sidebar.visible`), in both schemes. */
  | "toggleSidebar"
  | "openTerminal"
  /** Ctrl =, Ctrl - and Ctrl 0: « Taille de l'interface » a step up, down, back to 100 %. */
  | "uiScaleUp"
  | "uiScaleDown"
  | "uiScaleReset"
  /** Announced by `docs/shortcuts.md`, not in Hold yet: only in Paramètres › Raccourcis clavier (greyed, keys reserved), never in `keymap`. */
  | "multiRename"
  | "createLink"
  | "compareFiles"
  | "treeView"
  | "flatView"
  | "fullScreen"
  | "commandPalette"
  | "newWindow"
  | "compareFolders"
  | "syncFolders"
  | "mainMenu"
  | "help"
  | "groupBy"
  | "tag";

/**
 * Where a key works: in the list (from the command line it gives the keyboard back to the list
 * first), in the command line only (Tab completes there), in both (Ctrl Entrée), in the Copy
 * and Move windows only (F2 « File d'attente »), in the quick view once it has the keyboard, or
 * in the viewer. An action that works in two places (F4, in the list and the viewer) has a
 * binding for each.
 */
export type KeyContext = "list" | "line" | "both" | "copyDialog" | "preview" | "viewer" | "search" | "media";

/** One key of the table: `Ctrl+Shift+F3`, `Alt+ArrowLeft`, `Alt+Digit1`. */
export interface KeyBinding {
  /**
   * Modifiers in the order `Ctrl+Alt+Shift+`, then a key token. `DigitN` matches `KeyboardEvent.code`
   * `DigitN`, or `NumpadN` when `key` is the digit and Ctrl is not held; `NumpadAdd`, `NumpadSubtract`, `NumpadMultiply` and
   * `NumpadDivide` match `code` (the keypad's, not the main keyboard's characters); `Space` is the `" "`
   * key; any other token matches `KeyboardEvent.key`, a single character compared in upper case. With `getModifierState("AltGraph")`, a one-character `key` other than a
   * plain letter is typed text, no key (AltGr 8 on AZERTY types `\\`), and a plain letter is Ctrl Alt and the letter. The rules and their cases: `match_key` in
   * `crates/hold-core/src/keymap.rs`.
   */
  keys: string;
  /** What it does. */
  action: Action;
  /** Where it works. */
  context: KeyContext;
}

/** The alert line: `before + subject + after`, the subject (a path, a name) in Geist Mono. */
export interface Alert {
  /** The words before the subject. */
  before: string;
  /** The path or name. */
  subject: string;
  /** The words after it. */
  after: string;
}

/** A tab in the tab bar. */
export interface TabTitle {
  /** The tab. */
  id: TabId;
  /** The folder's name, or `D:` for a root. */
  title: string;
  /** A padlock before the title. */
  locked: boolean;
  /** A remote folder's kind, its icon before the title (sources distantes); `null` for a local folder and an SMB share. */
  kind: RemoteKind | null;
}

/** A segment of the path line. */
export interface Crumb {
  /** `D:`, a folder's name, `\\server\share`. */
  name: string;
  /** The folder a click opens. */
  path: string;
}

/** The active tab of a pane. */
/** « Connexion à nas… » in a pane, with the address and the step. */
export interface ConnectingView {
  /** « Connexion à srv.exemple.lan… ». */
  title: string;
  /** `\\srv.exemple.lan\depot`, `deploy@vps-prod.exemple.fr:22`, in Geist Mono. */
  target: string;
  /** « Sonde du serveur », « Windows demande des identifiants », « Lecture des partages », or the session's; `null` before the first. */
  step: string | null;
  /** The connection whose session it waits for, for « Annuler » (`remote_cancel`); `null` on an SMB server, where Back leaves the folder. */
  connection: string | null;
}

/** Who holds the other account Windows is connected to a server with: Hold (« Fermer cet accès et réessayer ») or another program (« Ouvrir avec le compte déjà connecté »). */
export type AccountConflict = { kind: "hold"; user: string } | { kind: "other"; drive: string | null };

export interface TabView {
  /** The tab, for intents and `rows`. */
  id: TabId;
  /** `D:\Projets\berth`. */
  path: string;
  /** The drive's chip: `D:`. */
  drive: string;
  /** The path line's segments, root first. */
  crumbs: Crumb[];
  /** `612,0 Go libres sur 1,8 To` (`612,0 Go libres` in two panes), or `null` when unknown and inside an archive. */
  free: string | null;
  /** Inside an archive, `archive zip, lecture seule` in the place of the free space; else `null`. */
  archive: string | null;
  /** The sort. */
  sort: SortSpec;
  /** Details or Icons. */
  view: View;
  /** The path line is a field (Ctrl L). */
  editing: boolean;
  /** Back leads somewhere. */
  canBack: boolean;
  /** Forward leads somewhere. */
  canForward: boolean;
  /** There is a parent folder. */
  canParent: boolean;
  /** The first row is `..`. */
  parentRow: boolean;
  /** Rows of the list, `..` included. */
  rowCount: number;
  /** The cursor's row. */
  cursor: number;
  /** The name of the entry under the cursor, for Ctrl Entrée; `null` on `..` and in an empty list. */
  cursorName: string | null;
  /** The rows' generation: `rows` refuses any other. */
  generation: number;
  /** Reading, ready or failed. */
  listing: ListingState;
  /** Entries received so far. */
  received: number;
  /** Listed, and nothing to show: « Ce dossier est vide. ». */
  empty: boolean;
  /** How many entries shown are marked. */
  marked: number;
  /** The line under the list, the marks before it when there are some (`3 marqués sur 14, 1,2 Mo · …`), the quick filter after it when set (`… · filtre « rap »`); empty when the listing failed. */
  summary: string;
  /** The quick filter's text as typed (Ctrl S), while the list shows only the names that contain it. */
  filter: string | null;
  /** The folder is a favourite: the star is full, the menu offers « Retirer des favoris ». */
  favorite: boolean;
  /** The alert line, until the next action. */
  alert: Alert | null;
  /** « Réessayer » at the end of the alert line, when a connection did not open (the host does not answer, its name is not found). */
  retry: string | null;
  /** The history popup (Alt ↓): the tab's last 20 distinct folders, the most recent first, the open one at step 0. */
  history: HistoryPlace[];
  /** The entry being renamed in the list (Shift F6), or `null`. */
  rename: RenameView | null;
  /** The tab shows a search's results (lot 5): the rows then have the « Dossier » column, `drive` is empty. */
  results: ResultsTab | null;
  /** The tab shows its folder flat (Ctrl B): the rows have the « Chemin » column; `path`, `drive` and `crumbs` are the folder's it started from, `results` is `null`. */
  flat: FlatTab | null;
  /** Lot 8 (PR 30, decision 208): the pane line's Git part, beside the folder; absent without Git or out of a repository. */
  git?: GitLine;
  /** Lot 8: the tab's « Regrouper par », for the check of its menu; absent when it is not grouped. */
  groupBy?: GroupBy;
  /** Lot 8 (decision 258): the rows of the groups' headers, in order; the Icons view draws them as bands. Absent when it is not grouped. */
  groupRows?: number[];
  /** A server is reached for this folder (SMB steps, or the session it waits for); shown from 300 ms. Absent otherwise. */
  connecting?: ConnectingView;
}

/** Lot 8 (PR 30): a file's Git state, or a folder's from what it holds (decision 208). */
export type FileState = "modified" | "added" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted";

/** Lot 8 (PR 30): « main · 2 ↑ 1 ↓ », or « Git trop lent ici : état non montré » (decision 109). */
export type GitLine = { kind: "branch"; head: string; ahead: number; behind: number } | { kind: "slow" };

/** What a flat view (Ctrl B) shows besides its list. */
export interface FlatTab {
  /** The folder it started from. */
  root: string;
  /** The gray line's name, in bold: `Lecture…`, `Vue à plat arrêtée`, `Vue à plat`. */
  title: string;
  /** Its counts: `19 fichiers dans 10 dossiers · 3 marqués`. */
  status: string;
  /** The keys it ends with: `Ctrl B ou Retour arrière pour revenir`. */
  hint: string;
  /** It reads: the thin coral bar. */
  reading: boolean;
  /** Once read, the button that unfolds the folders skipped: `2 dossiers illisibles, sautés`; `null` without any. */
  skipped: string | null;
  /** The folders skipped, each with why: `accès refusé`. */
  skippedFolders: { path: string; reason: string }[];
  /** Once read, without a single file: said in the list's place. */
  empty: { title: string; text: string } | null;
}

/** A search's results tab (lot 5, Partie 3). */
export interface ResultsTab {
  /** The search in words, in the path line: `*.pdf · contenu « facture » · dans D:\Projets`. */
  line: string;
  /** The status line: `Recherche… 12 430 fichiers lus · 37 trouvés · D:\Projets\2024\…`, `Arrêtée : 37 trouvés`, the end line. */
  status: string;
  /** The search runs: the thin coral bar under the tabs. */
  running: boolean;
  /** The gray line of a search on « Tous les lecteurs indexés ». */
  excludedLine: string | null;
}

/** « Dans » of Alt F7. */
export type Places = { kind: "indexed" } | { kind: "folders"; paths: string[] };
/** « Contenu » of Alt F7. */
export interface ContentRule {
  text: string;
  /** « Respecter la casse ». */
  case: boolean;
  /** « Mots entiers ». */
  wholeWords: boolean;
  /** « Expression régulière ». */
  regex: boolean;
}
/** « Taille », in bytes, both bounds strict. */
export type SizeRule = { kind: "over" | "under"; bytes: number };
/** « Modifié »: since a date (Unix milliseconds), or the last days or months. */
export type DateRule = { kind: "since"; ms: number } | { kind: "last"; count: number; unit: "days" | "months" };

/** An advanced search (Alt F7), as the window fills it. */
export interface Advanced {
  /** « Rechercher » as typed; empty, all files. */
  text: string;
  places: Places;
  content: ContentRule | null;
  size: SizeRule | null;
  modified: DateRule | null;
  subfolders: boolean;
  inArchives: boolean;
  hidden: boolean;
  folders: boolean;
}

/** Alt F7's window, while it is open. */
export interface AdvancedWindow {
  /** What fills it. */
  rule: Advanced;
  /** Filled from a results tab's search. */
  filled: boolean;
  /** The cursor starts in « Contenu » (Alt Maj F7). */
  content: boolean;
  /** The line under « Dans »: `Choisissez où chercher.`… */
  placeError: string | null;
  /** The line under « Contenu »: a regular expression refused. */
  contentError: string | null;
  /** The line under « Modifié »: « Ces derniers 0 » refused. */
  dateError: string | null;
  /** « Dans »'s list, in its order. */
  places: PlaceChoice[];
  /** « Rechercher »'s list: the 20 last names, the most recent first. */
  names: string[];
  /** What « Effacer » puts back in « Dans »: the active pane's folder; in a results tab, the folder before the search. */
  home: string;
}

/** « Casse » of Ctrl M's window. */
export type Casing = "same" | "lower" | "upper" | "first";

/** What Ctrl M's window's fields say (lot 8), sent at each key (`multiRenameSet`). */
export interface RenameMask {
  /** The mask of the name: `[N]` when the window opens. */
  name: string;
  /** The mask of the extension: `[E]` when the window opens. */
  ext: string;
  /** « Chercher »; empty: nothing is replaced. */
  find: string;
  /** « Remplacer par ». */
  replace: string;
  /** « Majuscules et minuscules différentes ». */
  caseSensitive: boolean;
  /** « Expression régulière »: `find` is one, `$1` in `replace` its first group. */
  regex: boolean;
  /** « Casse ». */
  casing: Casing;
  /** The counter's first value (`[C]`). */
  start: number;
  /** What the counter adds from one entry to the next. */
  step: number;
  /** How many digits the counter takes at least, zeros in front (20 at most). */
  digits: number;
}

/** Ctrl M's window, while it is open (lot 8): its head; the lines come by slices (`multiRenameLines`). */
export interface MultiRenameView {
  /** The window's number, given back by its commands. */
  id: number;
  /** The mask the lines are of: a slice of an older version is asked again. */
  version: number;
  /** The fields. */
  mask: RenameMask;
  /** `Renommer 6 fichiers`. */
  title: string;
  /** How many lines. */
  count: number;
  /** How many are refused. */
  refused: number;
  /** The line at the bottom: `2 noms refusés : rien ne sera renommé tant qu’il en reste.`… */
  summary: string;
  /** The main button: `Renommer 5 fichiers`. */
  button: string;
  /** The button can be pressed: no refusal, and a name that changes. */
  canRename: boolean;
}

/** One line of Ctrl M's list. */
export interface RenameLineView {
  /** The name now. */
  from: string;
  /** The new one. */
  to: string;
  /** Why it is refused, in words. */
  refusal: string | null;
  /** The name changes. */
  changes: boolean;
}

/** A slice of Ctrl M's list. */
export interface RenameLines {
  /** The mask they are of (`MultiRenameView.version`). */
  version: number;
  /** The first one's place. */
  start: number;
  lines: RenameLineView[];
}

/** An action of the command palette (Ctrl K). */
export interface PaletteLine {
  /** What it runs. */
  action: Action;
  /** Its name. */
  label: string;
  /** Its category's title. */
  category: string;
  /** Its key of the moment as a person reads it (`Ctrl Maj U`); empty without one. */
  keys: string;
  /** Why it can do nothing here (« Un seul onglet »); empty when it can. */
  off: string;
}

/** The command palette: its text, its search and its cursor are the view's. */
export interface PaletteView {
  /** Every action, in the catalogue's order. */
  lines: PaletteLine[];
  /** The last actions run from it, the most recent first: their places in `lines`. */
  recent: number[];
  /** The programs of the toolbar, found by their name. */
  programs: ShortcutView[];
}

/** What a program of the toolbar is given: nothing, the folder, the marked entries, both folders, the person's own line. */
export type Give = "none" | "folder" | "marked" | "both" | "own";

/** A program of the toolbar, as it is kept. */
export interface Program {
  name: string;
  /** Its full path, as written. */
  program: string;
  give: Give;
  /** Its own line, for `own`. */
  line?: string;
}

/** A button of the toolbar. */
export interface ShortcutView {
  /** Its place in the written list, which intents name. */
  at: number;
  kind: "function" | "program" | "separator";
  /** Its name; empty for a separator. */
  name: string;
  /** What it will do. */
  does: string;
  /** Why it can do nothing here; empty when it can. */
  off: string;
  /** The function it runs. */
  action: Action | null;
  /** The program is no longer there. */
  missing: boolean;
  /** The key of the program's icon; `null` until it is known. */
  icon: string | null;
}

/** A function the window that adds a shortcut offers. */
export interface ShortcutFunction {
  action: Action;
  label: string;
  category: string;
  /** It is on the bar already. */
  there: boolean;
}

/** The window of the shortcuts open over the panes: the one that adds or changes one, or « … est introuvable ». */
export type ShortcutWindow =
  | { kind: "form"; id: number; at: number | null; before: number | null; program: Program | null; functions: ShortcutFunction[] }
  | { kind: "missing"; id: number; at: number; name: string; program: string };

/** The toolbar of the shortcuts. */
export interface ShortcutsView {
  shown: boolean;
  /** The buttons say their names. */
  names: boolean;
  /** Which list this is: an intent that names another one does nothing. */
  rev: number;
  items: ShortcutView[];
  window: ShortcutWindow | null;
}

/** A change of the toolbar's list. */
export type ShortcutEdit =
  | { kind: "add"; shortcut: { function: Action } | { separator: true } | Program; before: number | null }
  | { kind: "set"; at: number; program: Program }
  | { kind: "remove"; at: number }
  | { kind: "move"; at: number; before: number | null };

/** What the window says of the program being written. */
export interface ShortcutPreview {
  /** The command as it would run now; empty when it cannot. */
  command: string;
  /** Why it cannot run now; empty when it can. */
  off: string;
  /** It can be kept. */
  valid: boolean;
}

/** A kind of link of Ctrl Maj F5 (lot 8). */
export type LinkKind = "shortcut" | "symbolic" | "junction" | "hard";

/** A kind, as Ctrl Maj F5's window offers it. */
export interface LinkKindView {
  kind: LinkKind;
  /** `Raccourci (.lnk)`. */
  name: string;
  /** Its sentence. */
  says: string;
  /** Why it is greyed out; `null` when it can be chosen. Empty while what Windows allows is not known yet. */
  refusal: string | null;
}

/** An original and its link's name. */
export interface LinkLine {
  /** The original's name. */
  from: string;
  /** The link's name: `budget-2027 - Raccourci.lnk`. */
  to: string;
  /** « Ce nom existe déjà dans le dossier. », or another link of the list has the name; empty otherwise. */
  refusal: string;
}

/** Ctrl Maj F5's window, « Créer un lien », while it is open (lot 8). */
export interface LinkView {
  /** The window's number, given back by its commands. */
  id: number;
  /** `Créer un lien vers 2 éléments`. */
  title: string;
  /** « Dans »: the other pane's folder, shown, not to be typed in (decision 86). */
  dest: string;
  /** The kind chosen. */
  kind: LinkKind;
  /** The four kinds, in order. */
  kinds: LinkKindView[];
  lines: LinkLine[];
  /** The line at the bottom: `2 raccourcis dans E:\Sauvegarde. Ctrl Z les retire.`, or the names taken. */
  summary: string;
  /** `Créer 2 raccourcis`. */
  button: string;
  /** The button can be pressed: what Windows allows is known, the kind is allowed, no name is refused. */
  canCreate: boolean;
}

/** What a line's sign of « Comparer les dossiers » says is done about it: `→`, `←`, `≠`, `=`, `×` (to the recycle bin on the right), `·` (nothing, only ever a way chosen). */
export type Sign = "right" | "left" | "differs" | "equal" | "bin" | "nothing";

/** The options of « Comparer les dossiers » (lot 8), sent whole when one changes (`compareSet`). */
export interface CompareChoices {
  /** « Sous-dossiers ». */
  subfolders: boolean;
  /** « Par contenu (plus lent) ». */
  contents: boolean;
  /** « Ignorer la date ». */
  ignoreDate: boolean;
  /** « Asymétrique : à droite, supprimer ce qui manque à gauche »: unchecked at every opening. */
  asymmetric: boolean;
}

/** Which lines the list shows, by their starting sign (`compareFilter`): they never change what will be done. */
export interface CompareFilters {
  /** `→`. */
  right: boolean;
  /** `←`. */
  left: boolean;
  /** `≠`. */
  differs: boolean;
  /** `=`: hidden when the window opens. */
  equal: boolean;
  /** `×`. */
  bin: boolean;
  /** « Des deux côtés ». */
  bothSides: boolean;
  /** « D'un seul côté ». */
  oneSide: boolean;
}

/** How many lines start with each sign, « Asymétrique » counted (the filters' counts). */
export interface CompareCounts {
  right: number;
  left: number;
  differs: number;
  equal: number;
  bin: number;
}

/** How the last comparison ended. */
export interface CompareEndView {
  /** It was stopped (« Arrêter »): not everything was seen. */
  stopped: boolean;
  /** Places that could not be read. */
  unreadable: number;
  /** Pairs of folders not entered, being links. */
  linksNotEntered: number;
  /** Pairs of folders not entered for their depth. */
  tooDeep: number;
}

/** « Comparer les dossiers », while it is open (lot 8): its head; the lines come by slices (`compareLines`). */
export interface CompareDownload {
  /** « Pour comparer le contenu, Hold télécharge depuis … : ». */
  lead: string;
  /** `2 fichiers, 2,9 Mo.` */
  amount: string;
  /** « Ils sont lus puis jetés : rien n’est gardé sur ce PC. … ». */
  warning: string;
  /** `Télécharger 2,9 Mo et comparer` */
  button: string;
}

export interface CompareView {
  /** The window's number, given back by its commands. */
  id: number;
  /** The state the lines are of: a slice of an older version is asked again. */
  version: number;
  /** The left folder. */
  left: string;
  /** The right folder. */
  right: string;
  /** The options. */
  options: CompareChoices;
  /** The filters. */
  filters: CompareFilters;
  /** How many lines start with each sign. */
  counts: CompareCounts;
  /** How many lines the filters show. */
  shown: number;
  /** The bilan under the list, over every line with its way. */
  note: string;
  /** `Comparaison… 1 240 fichiers lus` while the comparison runs, or what it waits for. */
  busy: string | null;
  /** « Synchroniser… » can be pressed: something is copied or sent to the recycle bin. */
  canSync: boolean;
  /** A starting folder that could not be listed, in the alert line's words (`Accès refusé : E:\b`). */
  alert: string | null;
  /** How the last comparison ended; `null` while one runs. */
  end: CompareEndView | null;
  /** What the last comparison left aside, in words, after the bilan (« Comparaison arrêtée : tout n’a pas été vu. 2 emplacements illisibles. »); `null` when it saw everything, or while one runs. */
  endNote: string | null;
  /** What « Copier vers… » of « Comparer les fichiers » did, after the bilan (« logo.svg : copié vers la droite à la synchronisation. »); `null` from the next change of way or comparison. */
  said: string | null;
  /** « Synchroniser… »'s confirmation, while it is open. */
  confirm: SyncConfirmView | null;
  /** What to know of a server's dates, one sentence each. */
  info: string[];
  /** The download asked before contents are compared, while it waits for an answer. */
  download: CompareDownload | null;
}

/** A box of « Synchroniser… »'s confirmation (`compareSyncSet`): « Copier vers la droite », « Copier vers la gauche », « Envoyer à la corbeille, à droite ». */
export type SyncPart = "right" | "left" | "bin";

/** One box of « Synchroniser… »'s confirmation. */
export interface SyncPartView {
  /** `Copier vers la droite : 4 fichiers, 12,4 Mo`. */
  label: string;
  /** The small line under it (`Asymétrique : la gauche ne change pas.`). */
  extra: string | null;
  /** Checked (never while it is greyed). */
  on: boolean;
  /** It can be checked: greyed when there is nothing to do there, or in « Asymétrique » for the left. */
  enabled: boolean;
}

/** « Synchroniser… »'s confirmation. */
export interface SyncConfirmView {
  /** « Copier vers la droite ». */
  toRight: SyncPartView;
  /** « Copier vers la gauche ». */
  toLeft: SyncPartView;
  /** « Envoyer à la corbeille, à droite »; `null` when nothing goes there. */
  bin: SyncPartView | null;
  /** The items sent to the recycle bin, name by name: their whole paths, on the right. */
  binPaths: string[];
  /** What the recycle bin refuses, one sentence by drive. */
  notes: string[];
  /** The recycle bin has not answered yet: the button waits. */
  checking: boolean;
  /** « Synchroniser », or « Synchroniser et supprimer 2 fichiers ». */
  button: string;
  /** The button can be pressed: something to do, and the recycle bin has answered. */
  canGo: boolean;
}

/** One side of a line of « Comparer les dossiers ». */
export interface CompareSideView {
  /** The name on that side. */
  name: string;
  /** A folder. */
  dir: boolean;
  /** `58,2 Ko`; empty for a folder (not measured). */
  size: string;
  /** `24/12/2026 16:40`; empty when unknown. */
  date: string;
}

/** One line of « Comparer les dossiers ». */
export interface CompareLineView {
  /** Its place among all the lines, filtered or not: what `compareWay` takes. */
  index: number;
  /** The folder it is in, under the two folders compared (`Photos`, `""` for them). */
  folder: string;
  /** The left item. */
  left: CompareSideView | null;
  /** The right item. */
  right: CompareSideView | null;
  /** Its starting sign, « Asymétrique » counted. */
  base: Sign;
  /** Its way: the one chosen, else `base`. */
  way: Sign;
  /** A `←` held by « Asymétrique »: dimmed, not counted. */
  held: boolean;
  /** Why, in words. */
  why: string | null;
  /** A click on its sign changes nothing. */
  fixed: boolean;
}

/** A slice of the lines the filters show. */
export interface CompareLines {
  /** The state they are of (`CompareView.version`). */
  version: number;
  /** The first one's place among the lines shown. */
  start: number;
  /** How many lines are shown. */
  total: number;
  lines: CompareLineView[];
}

/** One side of « Comparer deux fichiers »'s header (lot 8, PR 34). */
export interface CompareFileSide {
  /** It is on a server: `path` is its address, and it does not change. */
  onServer: boolean;
  /** Its full path, in the monospace font. */
  path: string;
  /** Its name. */
  name: string;
  /** `24,0 Ko`; empty until read. */
  size: string;
  /** `26/12/2026 11:31`; empty until read. */
  date: string;
  /** `UTF-8 · LF`, `UTF-8 avec BOM · CRLF`: for a text only. */
  written: string | null;
  /** Windows' « lecture seule »: it compares, it does not change (decision 241). */
  readOnly: boolean;
  /** « ● modifié »: changed in the screen, not saved. */
  modified: boolean;
}

/** Why a verdict comes without the lines. */
export type CompareFilesWhy = "notText" | "tooBig";

/** The verdict alone (decisions 230, 232). */
export interface CompareFilesVerdict {
  /** « Identiques » or « Différents »; `null` when a file could not be read. */
  title: string | null;
  /** The sentence under it. */
  text: string;
  /** What it is; `null` for the same bytes or a file not read. */
  why: CompareFilesWhy | null;
  /** « Premier octet qui diffère : à la position 1 042 », when they differ. */
  firstDifference: string | null;
}

/** « Comparer deux fichiers », while it is open (lot 8): its rows come by slices (`compareFilesLines`). */
export interface CompareFilesView {
  /** The screen's number, which the answers give back. */
  id: number;
  /** The rows of this state: those of another are old (ask again). */
  version: number;
  /** « Comparer les fichiers : logo.svg ». */
  title: string;
  left: CompareFileSide;
  right: CompareFileSide;
  /** Reading, the lines, or the verdict alone. */
  state: "reading" | "lines" | "verdict";
  /** « 6 différences », « 4 différences, 2 d'espaces ignorées »: with the lines only. */
  counter: string | null;
  /** How many differences. */
  count: number;
  /** The difference the cursor is on (from 0); `null` when there is none. */
  current: number | null;
  /** « Différence 3 sur 6 ». */
  position: string | null;
  /** The row of each difference. */
  starts: number[];
  /** « Ignorer les espaces et fins de ligne », kept from one opening to the next. */
  ignoreSpaces: boolean;
  /** The verdict, when it is all the screen shows. */
  verdict: CompareFilesVerdict | null;
  /** Opened from « Comparer les dossiers », both files of the disk: « Copier vers… » are there (decision 229). */
  fromCompare: boolean;
  /** Why a file on a server does not change. */
  serverNote: string | null;
  /** The download under way, while the screen reads. */
  download: CompareFilesDownload | null;
}

/** The download of the files on a server, while they are read. */
export interface CompareFilesDownload {
  /** « Téléchargement depuis sauvegardes… ». */
  text: string;
  /** `6,1 Mo sur 9,4 Mo`; empty until the sizes are read. */
  amount: string;
  /** The bytes received, out of `total`. */
  done: number;
  /** 0 until the sizes are read. */
  total: number;
}

/** One side of a row: its line's number, its text, the parts changed (`[start, end)` in UTF-16 units, decision 236). */
export interface CompareFilesHalf {
  number: number;
  text: string;
  changed: [number, number][];
}

/** A row of the two files side by side: the same line, one side only, or a line changed. */
export interface CompareFilesRow {
  kind: "same" | "left" | "right" | "changed";
  left: CompareFilesHalf | null;
  right: CompareFilesHalf | null;
  /** The difference it belongs to (from 0); `null` for a row the same on both sides. */
  diff: number | null;
}

/** A slice of the rows (`compareFilesLines`). */
export interface CompareFilesLines {
  /** The state they are of (`CompareFilesView.version`). */
  version: number;
  /** The first one's place. */
  start: number;
  /** How many rows. */
  total: number;
  rows: CompareFilesRow[];
}

/**
 * What saving a side did (`compareFilesSave`, PR 34b): written; not written because the file changed on the disk since the
 * opening (`at`, its time on the disk: « 10:42 », or « 25/12/2026 10:42 » another day), or because its drive has no recycle
 * bin (decision 242); both asked, then saved again with `force`. Or refused, with why (the screen keeps the changes).
 */
export type CompareFilesSaved =
  { kind: "saved" } | { kind: "changedOnDisk"; at: string } | { kind: "noRecycleBin" } | { kind: "refused"; reason: string };

/** A line of « Dans »'s list: choosing it puts its `text` in the field. */
export interface PlaceChoice {
  kind: "indexed" | "drive" | "otherPane" | "selection";
  /** What the line puts in the field, in Geist Mono. */
  text: string;
  /** The gray label on its right: the volume's name, « Autre volet », « Sélection »; none for all the indexed drives. */
  note: string | null;
}

/** The rename field in the list: its row, the name, what is selected, the refusal's bubble. */
export interface RenameView {
  /** The row it covers. */
  row: number;
  /** The name now. */
  value: string;
  /** The selection, in UTF-16 units: the stem of a file, a folder's whole name. */
  select: [number, number];
  /** Why the name typed last is refused, or `null`. */
  refusal: string | null;
}

/** A folder of the history popup. */
export interface HistoryPlace {
  /** `berth`, or `D:` for a root. */
  name: string;
  /** `D:\Projets\berth`. */
  path: string;
  /** What `history_go` takes: places back (negative) or forward (positive); 0 for the open folder, checked. */
  step: number;
}

/** A pane: its tab bar and its active tab. */
export interface PaneView {
  /** The tab bar. */
  tabs: TabTitle[];
  /** Index of the active tab in `tabs`. */
  activeTab: number;
  /** The active tab. */
  tab: TabView;
}

/** A drive of the drives popup. */
export interface DriveView {
  /** `C:\`, or `\\wsl.localhost` for the Linux distributions, for `drive_open`. */
  root: string;
  /** `Système (C:)`. */
  name: string;
  /** `188,0 Go libres sur 1,0 To`, or `null` when unknown. */
  free: string | null;
  /** Its icon. */
  kind: "disk" | "usb" | "net" | "wsl";
  /** Share in use, 0 to 1. */
  used: number;
  /** The active tab is on it. */
  current: boolean;
}

/**
 * Where Hold's own update stands (ADR 0006): `ready` shows « Mise à jour prête » in the title bar,
 * `installing` « Installation de … ». `upToDate` is « nothing newer », `idle` « not checked yet ».
 */
export type UpdateView =
  | { state: "idle" }
  | { state: "checking" }
  | { state: "upToDate" }
  | { state: "downloading"; version: string }
  | { state: "ready"; version: string }
  | { state: "installing"; version: string }
  | { state: "failed" };

/** One new thing of a version: its clip and the words under it. */
export interface WhatsNewFeature {
  /** The name of the clip's files, unique in its version. */
  id: string;
  /** How long the clip lasts. */
  seconds: number;
  /** The title. */
  title: string;
  /** One or two sentences. */
  text: string;
}

/** The release notes of one version. */
export interface WhatsNewNotes {
  /** The version they are for. */
  version: string;
  /** Its new things, in the order they are shown. */
  features: WhatsNewFeature[];
}

/** « Quoi de neuf »: the page open at start, and the notes to show again by hand. */
export interface WhatsNewView {
  /** The page open at start, newest notes first; `from` is the version last seen, given with several. */
  open: { from: string | null; notes: WhatsNewNotes[] } | null;
  /** The newest notes of this Hold; `null` without any. */
  latest: WhatsNewNotes | null;
}

/** Everything the views render. */
export interface Snapshot {
  /** The panes shown, left to right: one, or two with `split`. */
  panes: PaneView[];
  /** Two panes shown (Ctrl F11, « Deux volets »). */
  split: boolean;
  /** Index of the active pane. */
  activePane: number;
  /** The drives. */
  drives: DriveView[];
  /** Hidden files are shown. */
  showHidden: boolean;
  /** Which key does what. */
  keymap: KeyBinding[];
  /** Where Hold's own update stands. */
  update: UpdateView;
  /** « Quoi de neuf ». */
  whatsNew: WhatsNewView;
  /** The command line's prompt: the active pane's folder and `>`. */
  prompt: string;
  /** Where letters typed in a pane go: the quick filter, the command line, or the quick jump. */
  letters: Letters;
  /** The function key bar is shown. */
  functionBar: boolean;
  /** The function key bar's seven buttons, left to right. */
  functionKeys: FunctionKey[];
  /** The toolbar of the shortcuts, under the title bar. */
  shortcuts: ShortcutsView;
  /** The favourites menu (Ctrl D, the star), first level first. */
  favorites: FavoriteView[];
  /** The saved remote connections and their groups (sources distantes): nothing shows them yet. Never a secret. */
  connections: ConnectionsView;
  /** The remote kinds offered: a saved connection of another kind has no line in the drives' window. */
  offeredKinds: RemoteKind[];
  /** Paramètres › Connexions is there: « Nouvelle connexion… », « Gérer les connexions… » and F4 in the drives' window open it. */
  connectionsSettings: boolean;
  /** Paramètres › « Anciens fichiers gardés » (PR 8b3): by server, the most recent first. */
  keptOld?: KeptOldGroup[];
  /**
   * Paramètres › « Modifications non renvoyées » (PR 8b2): what F4 left to send back, editions with a journal first, the
   * oldest change first, then folders without one.
   */
  unsent?: UnsentView[];
  /** The operations: the copies window, its indicator, the question asked, undo and redo. */
  ops: OpsView;
  /** The « Agents » panel and its indicator, or `null` until an agent came: no indicator then. */
  agents: AgentsView | null;
  /** The operation window open (Copier, Supprimer, Nouveau dossier…), or `null`. */
  dialog: DialogView | null;
  /** The quick view (Ctrl Q), or `null` while closed: in the place of the inactive pane, or at the right of the only one. `panes` keeps the pane it hides. */
  preview: PreviewView | null;
  /** Utilisation du disque (Ctrl Maj U, lot 8), or `null` while closed: in the place of the inactive pane, as the quick view, which it closes. */
  diskUsage: DiskUsageView | null;
  /** Les doublons of the measure open (lot 8, PR 21), or `null` until « Chercher les doublons » starts a search there, and again once the list is closed (`duplicatesClose`) or the measure is. */
  duplicates: DuplicatesView | null;
  /** The viewer (F3), or `null` while closed. */
  viewer: ViewerView | null;
  /** « Rechercher partout » (Ctrl F), while it has the cursor or a text; `null` otherwise. */
  search: SearchView | null;
  /** The tooltip of « Rechercher partout »: where the index stands; empty before the index says anything. */
  indexTip: string;
  /** Alt F7's window, while it is open (lot 5). */
  advanced: AdvancedWindow | null;
  /** Ctrl M's window, while it is open (lot 8): its lines come by slices (`multiRenameLines`). */
  multiRename: MultiRenameView | null;
  /** La palette de commandes (Ctrl K), while it is open. */
  palette: PaletteView | null;
  /** Ctrl Maj F5's window, while it is open (lot 8). */
  link: LinkView | null;
  /** « Comparer les dossiers », while it is open (lot 8): its lines come by slices (`compareLines`). */
  compare: CompareView | null;
  /** « Comparer deux fichiers », while it is open (lot 8): its rows come by slices (`compareFilesLines`). */
  compareFiles: CompareFilesView | null;
  /** The settings as the Settings window shows them (lot 6). */
  settings: SettingsView;
  /** The theme, accent and text size both windows wear (lot 6). */
  theme: ThemeView;
  /** Couleurs des fichiers: the rules' colours, in their order (`#C9A24A`), as a row's `color` index reads them; empty while the switch is off. */
  fileColors: string[];
  /** The last paths or names the clipboard took (Ctrl Maj C, Ctrl Alt C, the menu): where they were taken lights up once. */
  copied: Copied | null;
  /** The sidebar: its settings, Windows' folders, the recent folders and the row lit. The favourites and the drives are `favorites` and `drives`: the bar does not copy them. */
  sidebar: SidebarView;
}

/** What of a tab was copied as text: a row, the marked entries, or the open folder. */
export type CopiedWhat = { kind: "row"; row: number } | { kind: "marked" } | { kind: "folder" };

/** A text the clipboard took. */
export interface Copied {
  /** Goes up with each copy. */
  seq: number;
  /** The tab it was taken from. */
  tab: TabId;
  /** What of it. */
  what: CopiedWhat;
}

// ---- Lot 6: the Settings window ----

/** One setting changed from the Settings window: `settings_apply`'s argument. A variant per setting. */
export type SettingChange =
  | { key: "showHidden"; value: boolean }
  | { key: "letters"; value: Letters }
  | { key: "functionBar"; value: boolean }
  | { key: "shortcutBar"; value: boolean }
  /** Agents may connect; off, those connected are gone at once. */
  | { key: "agents"; value: boolean }
  | { key: "editor"; value: string | null }
  | { key: "theme"; value: ThemeChoice }
  /** `null`: Berth's under « Comme Berth », else coral. */
  | { key: "accent"; value: AccentName | null }
  | { key: "startupTabs"; value: StartupTabs }
  | { key: "startupPanes"; value: StartupPanes }
  | { key: "uiScale"; value: UiScale }
  /** The Details view's columns shown, in their order, the whole list. Hold keeps Nom (first when it is missing), each column once, widths within 24 to 2000. */
  | { key: "columns"; value: Column[] }
  /** Couleurs des fichiers, the switch and the whole list. Hold keeps a rule with masks (not blank) or an attribute, not both, and a colour `#` and six hex digits; it drops the others. */
  | { key: "colorRules"; value: ColorRules }
  | { key: "newTabView"; value: View }
  | { key: "newTabSort"; value: NewTabSort }
  | { key: "newTabPath"; value: NewTabPath }
  | { key: "newTabAt"; value: NewTabAt }
  /** The command line shown under the panes. */
  | { key: "commandLine"; value: boolean }
  /** `null`: none chosen, the default there opens (Windows Terminal and PowerShell 7, else the console and Windows PowerShell). */
  | { key: "terminal"; value: Terminal | null }
  /** `[]` is « Effacer » (Annuler gives the history back). */
  | { key: "commandHistory"; value: string[] }
  /** F8 and Suppr: to the bin or for good (Maj Suppr is always for good). */
  | { key: "deleteDefault"; value: DeleteTo }
  /** Off: F8 sends to the bin without the window, which still opens when an item cannot go there. */
  | { key: "confirmRecycle"; value: boolean }
  /** The fastest a copy may write, in MB/s (1 to 10 000; another value changes nothing); `null` without limit. It holds at once for the copies and moves under way. */
  | { key: "speedLimit"; value: number | null }
  /** Each copy is read back and compared with its original, from the next copy on. */
  | { key: "verify"; value: boolean }
  /** The folders the index leaves out, the whole list: a name (`node_modules`, anywhere) or a path (`D:\Projets\x`, with `\`, `/` or `:`). */
  | { key: "indexExcluded"; value: string[] }
  /** The drives added to the defaults, the whole list (letters, upper case). */
  | { key: "indexDrives"; value: string[] }
  /** The drives indexed by default that are left out, the whole list. */
  | { key: "indexSkipped"; value: string[] }
  /** A drive's box in Recherche et index: `indexDrives` and `indexSkipped` follow, one step for Annuler. Send this one. */
  | { key: "indexDrive"; value: { letter: string; on: boolean } }
  | { key: "enterOpens"; value: EnterOpens }
  /** What Alt F5 proposes first. */
  | { key: "archiveFormat"; value: PackFormat }
  | { key: "archiveLevel"; value: PackLevel }
  /** The files compressed go to the bin once the archive is made whole. */
  | { key: "deleteAfter"; value: boolean }
  /** `never`: those kept now are forgotten once no archive is in use. */
  | { key: "rememberPasswords"; value: RememberPasswords }
  | { key: "viewerWrap"; value: boolean }
  | { key: "lineNumbers"; value: boolean }
  | { key: "viewerEncoding"; value: ViewerEncoding }
  /** `{ searches: [], names: [] }` is Recherche et index's « Effacer » (Annuler gives them back). */
  | { key: "searchHistory"; value: SearchHistory }
  /** The section « Bastions » of Paramètres › Connexions, folded by its title: kept without a last change, as `sidebarSectionFolded`. */
  | { key: "bastionsFolded"; value: boolean }
  /** « Rétablir cette rubrique »: one step for Annuler; `last.change` is this too. */
  | { key: "reset"; value: SettingsSection }
  /** Only in `last.change`, never sent: what a change of Favoris did (`favoriteEdit`). Once `undone`, it stays this. */
  | { key: "favorite"; value: FavoriteDone }
  /** Only in `last.change`, never sent: what a change of Raccourcis clavier did (`keymapSet`, `keymapReset`, `keymapScheme`, the import, the export). Once `undone`, it stays this. */
  | { key: "keys"; value: KeyDone }
  /** Barre latérale (Paramètres and the bar itself). */
  | SidebarChange;

/** A section « Rétablir cette rubrique » resets (Favoris has none). */
export type SettingsSection = "general" | "display" | "panes" | "sidebar" | "commandLine" | "copies" | "search" | "archives" | "viewer";
/** How many settings of each section are not at their default (« Rétablir cette rubrique » greyed at 0). */
export type NotDefault = Record<SettingsSection, number> & {
  /** Raccourcis clavier: the lines changed (« 2 modifiés »). */
  keys: number;
  /** Barre latérale: each of Windows' folders counts by itself; the sections' order, boxes and folds as one. */
  sidebar: number;
};

/** Thème: « Comme Berth », « Comme Windows », Clair, Sombre. */
export type ThemeChoice = "berth" | "system" | "light" | "dark";
/** Hold's five accents (`Parametres.dc.html`). */
export type AccentName = "coral" | "amber" | "sage" | "blue" | "lavender";
/** À l'ouverture: the tabs of last time, or one tab on the personal folder. */
export type StartupTabs = "restore" | "home";
/** The panes at launch: one, two, or as they were. */
export type StartupPanes = "one" | "two" | "last";
/** Taille de l'interface, in percent: the whole of both windows, on top of Windows' own scale. */
export type UiScale = 100 | 125 | 150 | 175 | 200;

/** A column of the Details view. */
export type ColumnId = "name" | "ext" | "size" | "modified" | "attributes" | "git";

/** A column shown (`display.columns`). */
export interface Column {
  id: ColumnId;
  /** Pulled in the pane, in pixels; `null`: the view's own. */
  width: number | null;
}

/** The attribute of a colour rule: Caché, Système, Lecture seule, Compressé, Chiffré. */
export type ColorAttribute = "hidden" | "system" | "readonly" | "compressed" | "encrypted";

/** A rule of Couleurs des fichiers: by `masks` or by `attribute`, never both. */
export interface ColorRule {
  /** As typed (« Archives »); may be empty. */
  name: string;
  /** Split by spaces (`*.exe *.msi`): `*` and `?`, without case; a mask without a dot is the whole name; a mask ending in `\` takes folders, the others files. */
  masks?: string;
  /** Takes files and folders. */
  attribute?: ColorAttribute;
  /** `#` and six hex digits, as written (`#C9A24A`). */
  color: string;
}

/** Couleurs des fichiers (`display.colorRules`): the first rule that takes an entry colours its name, while `enabled`. */
export interface ColorRules {
  enabled: boolean;
  rules: ColorRule[];
}
/** Tri d'un nouvel onglet: the column. */
export type NewTabSortBy = "name" | "ext" | "modified" | "size";
/** Tri d'un nouvel onglet: the column, and descending or not. */
export interface NewTabSort {
  by: NewTabSortBy;
  desc: boolean;
}
/** Ctrl T: « Sur le même dossier » (a copy of the tab) or « Sur le dossier personnel ». */
export type NewTabPath = "same" | "home";
/** Where a new tab goes: after the active one, or at the end. */
export type NewTabAt = "afterActive" | "end";
/** The side the sidebar is on. */
export type SidebarSide = "left" | "right";
/** How a drive's room shows in the sidebar: a gauge and the numbers, the numbers, nothing. */
export type DriveSpace = "gauge" | "number" | "none";
/** A section of the sidebar Hold knows; an id Hold does not know (a newer Hold's `connections`) stays in `settings.json` and is shown nowhere. */
/** The kinds of remote connections. */
export type RemoteKind = "smb" | "sftp" | "ftp" | "s3";

/** A saved connection, as the drives' window and Paramètres list it. */
export interface ConnectionView {
  /** Its identifier (`c1`). */
  id: string;
  name: string;
  kind: RemoteKind;
  /** Its group, or `null` among those without one. */
  group: string | null;
  /** Its line under the name in the drives' window (`deploy@vps-prod.exemple.fr`, `photos-famille · eu-west-3`). Never a secret. */
  address: string;
  /** An SMB share's drive letter (`Z:`), shown with its kind; `null` otherwise. */
  letter: string | null;
  /** Windows has that letter on the share: a drive of LECTEURS, not in CONNEXIONS (spec l. 82). */
  inDrives: boolean;
  /** An FTP connection that encrypts (FTPS explicit or implicit): « FTPS »; « FTP » for plain FTP. */
  ftps: boolean;
  /** The bastion chosen for it, by its name (« SFTP · par Bastion prod »), or « Bastion introuvable »; `null` without one. Never a `ProxyJump`. */
  via: string | null;
}

/** How a remote connection's session is: connecting at a step (as the kind words it), open, slow, lost with the tries made (3: only « Reconnecter » is left). */
export type SessionState = { kind: "connecting"; step: string | null } | { kind: "open" } | { kind: "slow" } | { kind: "lost"; tries: number };

/** A connection's session, open or opening: what the tabs on it show. Never a secret. */
export interface SessionView {
  /** The connection (`c1`, or `t1` for an address typed without a connection). */
  id: string;
  name: string;
  state: SessionState;
  /** « Connexion à vps-prod… », while it connects. */
  title: string | null;
  /** `deploy@vps-prod.exemple.fr:22`, in Geist Mono, while it connects. */
  target: string | null;
  /** The alert line of a lost session (« La connexion à vps-prod est perdue. Nouvel essai dans 5 s. »). */
  line: string | null;
  /** « · vps-prod répond lentement », after the listing's count. */
  note: string | null;
  /** « Reconnecter », while it is lost. */
  button: string | null;
  /** What it asks, answered by an intent with its `attempt`. */
  question: RemoteQuestion | null;
  /** « Garder vps-prod.exemple.fr comme connexion », once an address typed without a connection has opened. */
  keep: string | null;
  /** It runs on settings « Appliquer » has changed since (decision 49): « connectée · anciens réglages ». */
  oldSettings: boolean;
}

/** What a session asks: a secret (« Se connecter à vps-prod »), a new host's key, a key that changed. */
export type RemoteQuestionKind = "secret" | "hostNew" | "keyChanged" | "certificate" | "leave";

/** A line of the keys' box (« Hôte », « Clé », « Connue », « Reçue »), the value in Geist Mono. */
export interface KeyLine {
  label: string;
  value: string;
  /** The key received when it changed. */
  coral: boolean;
  /** The value is not data of the certificate (« Noms illisibles », no name read): the normal
   * font and the secondary ink, never in coral. */
  muted: boolean;
}

/** What a session asks the person, as its window shows it. The secret typed is never in it. */
export interface RemoteQuestion {
  kind: RemoteQuestionKind;
  /** Given back with the answer. */
  attempt: number;
  title: string;
  /** The coral triangle: the key changed. */
  warn: boolean;
  /** The sentence, its subject in Geist Mono. */
  text: Alert;
  keys: KeyLine[];
  /** The line under the box (« Faire confiance l'ajoute à … »). */
  note: Alert | null;
  /** A password field under the sentence. */
  field: boolean;
  /** « Mot de passe refusé par vps-prod. », in coral. */
  refusal: string | null;
  /** « Retenir … », or `null` for a connection of a day. */
  remember: { label: string; checked: boolean } | null;
  /** « Connexion à vps-prod… » while the answer is tried. */
  busy: string | null;
  confirm: string;
  cancel: string;
  /** Enter and Escape give up. */
  cancelDefault: boolean;
  /** The answering button is red (« Remplacer »). */
  danger: boolean;
}

/** The saved connections, those without a group first, then each group in its order; the groups, empty ones included; and the sessions open or opening. */
export interface ConnectionsView {
  list: ConnectionView[];
  groups: string[];
  sessions: SessionView[];
  /** « Tester » in the form, and its line. */
  trial: TrialView | null;
  /** The S3 component, hold-s3.exe (PR 10, dev-back2): its texts come from Rust; absent until Rust gives it. */
  s3?: ComponentView;
  /** The saved bastions, in their order. */
  bastions: BastionView[];
  /** Their section of Paramètres is folded. */
  bastionsFolded: boolean;
  /** « Tester » in the form of a bastion. */
  bastionTrial: BastionTrialView | null;
}

/** How SSH signs in, to a server or to a bastion. */
export type SshAuth = "agent" | "key" | "password";

/** A saved bastion, as Paramètres lists it. */
export interface BastionView {
  /** Its identifier (`b1`). */
  id: string;
  name: string;
  /** `alice@bastion.exemple.fr`, `:2222` when not 22. */
  address: string;
  /** How it signs in. */
  auth: SshAuth;
  /** The saved connections that choose it, in the order they are shown. */
  usedBy: string[];
}

/** « Tester » in a bastion's form. */
export interface BastionTrialView {
  /** The button and the line, as a connection's. */
  trial: TrialView;
  /** What it asks: the key to check, or the secret. */
  question: RemoteQuestion | null;
}

/** Which way a connection or a bastion goes, for its form: all empty, directly or by the bastion chosen. */
export interface RouteView {
  /** The bastion of the `ProxyJump` of `~/.ssh/config`, followed as no other was chosen. */
  jump: string | null;
  /** The program of the `ProxyCommand` of `~/.ssh/config` that reaches it (`connect.exe`). */
  program: string | null;
  /** Why it goes nowhere, under the field in refusal colour: the bastion chosen gone, several in `~/.ssh/config`, or a `ProxyJump` or `ProxyCommand` that does not read. */
  line: string | null;
}

/** What « Supprimer… » shows for a bastion: the names of the connections that go through it, or the question. */
export type BastionDelete = { kind: "used"; names: string[] } | { kind: "confirm"; text: string };

/** A server's group of « Anciens fichiers gardés ». */
export interface KeptOldGroup {
  /** Its connection's identifier: `c1`. */
  connection: string;
  /** Its connection's name, the group's title: `vps-prod`. */
  name: string;
  /** Its connection was deleted: « Supprimer… » and « Ouvrir le dossier » do nothing. */
  connectionGone: boolean;
  /** The most recent first. */
  items: KeptOldView[];
}

/** An old file Hold kept on a server when it replaced it. */
export interface KeptOldView {
  /** For `keptOldDelete` and `keptOldOpenFolder`. */
  id: string;
  /** `.nginx.conf.hold-3f9a-ancien`. */
  name: string;
  /** What it replaced: `sftp://vps-prod/etc/nginx/nginx.conf`. */
  replaced: string;
  /** When it was put aside: `27/12/2026 à 10:31`. */
  at: string;
}

/** An item of « Modifications non renvoyées »: an edition whose journal reads, or a folder without one. */
export type UnsentView =
  | {
      kind: "edition";
      id: string;
      /** `nginx.conf`. */
      file: string;
      /** `09:41`, or `26/12/2026 09:41` if not today. */
      modified: string;
      /** `sftp://vps-prod/etc/nginx/nginx.conf`; the path alone once its connection is gone. */
      to: string;
      /** The copy's path. */
      copy: string;
      /** The send may have happened. */
      maybeSent: boolean;
      /** « Renvoyer… » started it and it is going. */
      sending: boolean;
      /** Its connection was deleted: nowhere to send it. */
      connectionGone: boolean;
      /** The copy is no longer in its folder: nothing to send. */
      copyMissing: boolean;
      /** The launch window's text. */
      text: string;
    }
  | {
      kind: "orphan";
      id: string;
      /** The folder's path. */
      folder: string;
      /** Five at most, newest first: `nginx.conf · modifié le 26/12/2026 à 09:41`. */
      files: string[];
      /** `et 3 autres fichiers`, or `null`. */
      more: string | null;
      /** The launch window's text. */
      text: string;
    };

/** A component of Hold that a kind of connection needs (hold-s3.exe): what to say when it is not there or does not answer. */
export interface ComponentView {
  state: "present" | "missing" | "mute";
  /** In place of the example on the type's card (not shown in v0.9.12: the S3 card is never greyed, design-ux). */
  card: string | null;
  /** In coral under the address of a connection of its kind. */
  line: string | null;
  /** What « Tester » says. */
  short: string | null;
}

/** « Tester » and its line: « Test… » while it tries, then what it found (in coral when it did not do). */
export interface TrialView {
  button: string;
  busy: boolean;
  line: Alert | null;
  /** The SMB lines in pieces, the server, the account and the letter in Geist Mono (design-ux, PR 5): shown in place of `line` when there. */
  spans?: Span[];
  failed: boolean;
}

/** A piece of a status line, in Geist Mono when `mono` (`hold_core::messages::Span`). */
export interface Span {
  text: string;
  mono: boolean;
}

/** Where Paramètres › Connexions is asked to go: a new connection (« Nouvelle connexion… »), the list (« Gérer les connexions… »), one connection (F4). */
export type ConnectionsGo = { kind: "new" } | { kind: "list" } | { kind: "connection"; id: string };

/** `SettingsView.go`: where the drives' window asks the Settings window to go, until `settingsWent(seq)` says it went. */
export interface SettingsGo {
  seq: number;
  to: ConnectionsGo;
}

/** A field of the connection form a refusal goes under. */
export type FormField = "name" | "host" | "port" | "user" | "share" | "address" | "group";

/** A refusal under a field of the form (« Ce nom est déjà pris. »), in coral; the form stays open. */
export interface FieldError {
  field: FormField;
  text: string;
}

/** What « Créer » and « Appliquer » answer: the connection created, the line (« Appliqué. »), the refusals under the fields, or `gone` for a connection removed meanwhile. */
export interface FormAnswer {
  id: string | null;
  line: string | null;
  /** The line Windows gives after « Créer » or « Appliquer » (owner, e91df7b6, B), in pieces: shown in place of `line` when there. */
  spans?: Span[];
  refusals: FieldError[];
  gone: boolean;
}

/** What « Ajouter » and « Appliquer » of a bastion answer, as `FormAnswer`. */
export type BastionAnswer = Omit<FormAnswer, "spans">;

export type SectionId = "favorites" | "folders" | "drives" | "recents" | "connections";
/** One of Windows' folders the sidebar may show. */
export type FolderId = "desktop" | "documents" | "downloads" | "pictures" | "music" | "videos";
/** A section of the sidebar: Paramètres' box (`shown`) and its title folded in the bar. */
export interface SidebarSection {
  id: SectionId;
  shown: boolean;
  folded: boolean;
}
/** Windows' folders checked. */
export type SidebarFolders = Record<FolderId, boolean>;
/** The sidebar as `settings.json` writes it (`values.sidebar`, `defaults.sidebar`). */
export interface SidebarPrefs {
  visible: boolean;
  side: SidebarSide;
  /** In pixels at 100 %, 160 to 360. */
  width: number;
  /** As written: the known sections, and the entries Hold does not know, kept in their place. Use `Snapshot.sidebar.settings.sections` to draw. */
  sections: Array<SidebarSection | Record<string, unknown>>;
  folders: SidebarFolders;
  driveSpace: DriveSpace;
  /** 5, 10 or 15. */
  recents: 5 | 10 | 15;
}
/** The sidebar's settings as the bar uses them (`Snapshot.sidebar.settings`): the known sections only, in their order. */
export interface SidebarSettings extends Omit<SidebarPrefs, "sections"> {
  sections: SidebarSection[];
}
/** One of Windows' folders in the sidebar. */
export interface SidebarFolderRow {
  id: FolderId;
  /** Its French name (« Téléchargements »). */
  name: string;
  path: string;
}
/** A recent folder in the sidebar. */
export interface SidebarRecentRow {
  /** The last part of the path. */
  name: string;
  path: string;
}
/** `Snapshot.sidebar`. */
export interface SidebarView {
  settings: SidebarSettings;
  /** Windows' folders found and checked, in the spec's order, by their French names; empty until Windows has been read. */
  folders: SidebarFolderRow[];
  /** The recent folders, the most recent first, as many as `settings.recents`: the folders a tab arrived in, not those opened at launch. */
  recents: SidebarRecentRow[];
  /** The folders of the connections folded in the bar, by their paths; kept from one launch to the next. */
  connectionsFolded: string[];
  /** The row lit: `favorite:<tree path>`, `folder:<id>`, `drive:<root>`, `recent:<index>`; the first whose folder is the active pane's, in the order of the sections shown and unfolded, else its drive; `null` when no row of it is shown. A favourite inside a group the view keeps folded lights the group's title (the front's business). */
  lit: string | null;
}
/**
 * Where a section moves: one place up or down, past the known section beside it (the keyboard), or
 * just before or after another section (a drag dropped on its upper or lower half).
 */
export type SectionMoveTo = "up" | "down" | { before: SectionId } | { after: SectionId };
/**
 * What `settings_apply` takes for the sidebar, as a `SettingChange` does (`{ key, value }`).
 * Part of `SettingChange`; only Paramètres sends them, so `last.change` is one of these (or
 * `{ key: "reset", value: "sidebar" }`) only once it does. Ctrl Maj B is no last change, as Ctrl H is not.
 * `sidebarWidth` and a fold (`sidebarSectionFolded`, `sidebarConnectionsFolded`, `sidebarFavoritesFolded`) are kept without a last change, and Annuler skips them.
 * Undone, a change says the value put back (a box: `on` as it was), and a move says the move.
 */
export type SidebarChange =
  | { key: "sidebarVisible"; value: boolean }
  | { key: "sidebarSide"; value: SidebarSide }
  /** Brought into 160 to 360. */
  | { key: "sidebarWidth"; value: number }
  | { key: "sidebarSectionShown"; value: { id: SectionId; on: boolean } }
  | { key: "sidebarSectionFolded"; value: { id: SectionId; on: boolean } }
  /** A folder of the connections folded in the bar, by its path. */
  | { key: "sidebarConnectionsFolded"; value: { path: string; on: boolean } }
  /** A group of the favourites folded in the bar, by its address in `Snapshot.favorites`. */
  | { key: "sidebarFavoritesFolded"; value: { at: number[]; on: boolean } }
  /** One change, which Annuler undoes at once. A move that leaves the order as it is changes nothing. */
  | { key: "sidebarMove"; value: { id: SectionId; to: SectionMoveTo } }
  | { key: "sidebarFolder"; value: { id: FolderId; on: boolean } }
  | { key: "sidebarDriveSpace"; value: DriveSpace }
  /** 5, 10 or 15; another changes nothing. */
  | { key: "sidebarRecents"; value: 5 | 10 | 15 };

/** « Terminal Windows » or « Console Windows ». */
export type TerminalHost = "wt" | "console";
/** PowerShell 7, Windows PowerShell, Invite de commandes, a WSL distribution. */
export type Shell = "pwsh" | "powershell" | "cmd" | "wsl";
/** The terminal Ctrl Alt T opens. */
export interface Terminal {
  host: TerminalHost;
  shell: Shell;
  /** With `shell: "wsl"`: the distribution; `null` for the default one. */
  distro: string | null;
}

/** F8 and Suppr: Corbeille, Définitivement. */
export type DeleteTo = "recycle" | "permanent";
/** Entrée on an archive: « L'ouvre comme un dossier », « L'ouvre avec son programme ». */
export type EnterOpens = "folder" | "program";
/** Niveau de compression. */
export type PackLevel = "fast" | "normal" | "strong";
/** Mots de passe des archives: retenus jusqu'à la fermeture, jamais retenus. */
export type RememberPasswords = "session" | "never";
/** Encodage par défaut: detected, or one forced. */
export type ViewerEncoding = "auto" | "utf8" | "utf16Le" | "utf16Be" | "windows1252";
/** A search of « Rechercher partout » kept: its text, and when a result was last opened (ms since 1970). */
export interface KeptSearch {
  text: string;
  at: number;
}
/** The searches and names kept. */
export interface SearchHistory {
  searches: KeptSearch[];
  names: string[];
}

/** The lot 6 settings, as `settings.json` writes them. */
export interface Prefs {
  theme: ThemeChoice;
  /** `null`: none chosen (Berth's under « Comme Berth », else coral). */
  accent: AccentName | null;
  startup: { tabs: StartupTabs; panes: StartupPanes };
  display: { uiScale: UiScale; columns: Column[]; colorRules: ColorRules };
  panes: { newTabView: View; newTabSort: NewTabSort; newTabPath: NewTabPath; newTabAt: NewTabAt };
  /** `terminal`: `null` until one is chosen (the default there opens, without alert). */
  commandLine: { visible: boolean; terminal: Terminal | null };
  delete: { default: DeleteTo; confirmRecycle: boolean };
  /** `speedLimit`: MB/s, `null` without limit. */
  copies: { speedLimit: number | null; verify: boolean };
  /** By default rustyfiles' list (`defaults.indexExcluded`): an entry not in it is « ajouté ». */
  indexExcluded: string[];
  /** Letters. */
  indexSkipped: string[];
  archives: {
    enterOpens: EnterOpens;
    format: PackFormat;
    level: PackLevel;
    deleteAfter: boolean;
    rememberPasswords: RememberPasswords;
  };
  viewer: { wrap: boolean; lineNumbers: boolean; encoding: ViewerEncoding };
  keyScheme: KeyScheme;
  sidebar: SidebarPrefs;
}

/** Berth's accent, when Berth is installed. */
export type BerthAccent = "coral" | "amber" | "sage" | "blue" | "lavender" | "windows" | "custom";

/** The terminals and shells this PC has (Console Windows, Windows PowerShell and the command prompt always are). */
export interface Installed {
  /** Windows Terminal. */
  wt: boolean;
  /** PowerShell 7. */
  pwsh: boolean;
  /** The WSL distributions, by name. */
  distros: string[];
}

/** The accent both windows wear. */
export type AccentWorn =
  /** One of Hold's five. */
  | { kind: "hold"; name: AccentName }
  /** Berth's, followed: its colour for each theme as `#rrggbb`; `windows` when it is Windows' accent colour. */
  | { kind: "berth"; light: string; dark: string; windows: boolean }
  /** Berth's accent is Windows' colour and Hold could not read it: coral meanwhile. */
  | { kind: "berthWindowsUnread" };

/** `Snapshot.theme`: what both windows wear. */
export interface ThemeView {
  /** `auto` follows Windows' app theme. */
  theme: "auto" | "light" | "dark";
  accent: AccentWorn;
  uiScale: UiScale;
}

/** Where `settings.json` stands. */
export type SettingsFile =
  /** Read and written as usual. */
  | { state: "ok" }
  /** Changed outside Hold and read again: « settings.json a été modifié hors de Hold : réglages relus. » `seq` grows at each reading. */
  | { state: "reloaded"; seq: number }
  /** Changed outside Hold into something unreadable: nothing is written until it reads again (the red banner). */
  | { state: "broken"; reason: string }
  /** Unreadable at launch, moved aside to `backup` (Général's banner, « Ouvrir le dossier »). */
  | { state: "setAside"; backup: string }
  /** Not kept: no %APPDATA%, a newer Hold's file. */
  | { state: "notKept" };

/**
 * Why the settings could not be saved, five saves running (« Les réglages ne peuvent pas être enregistrés : <raison>. »).
 * `kind` gives the reason, one per line of the spec's table: diskFull « le disque est plein », readOnlyMedia « le support
 * est protégé en écriture », accessDenied « Windows refuse l'écriture du fichier », inUse « un autre programme utilise le
 * fichier », folderMissing « le dossier des réglages est introuvable », other « erreur de Windows <code> » (« erreur
 * inconnue » when `code` is null). The detail line is `path · message`.
 */
export interface SaveFailure {
  kind: "diskFull" | "readOnlyMedia" | "accessDenied" | "inUse" | "folderMissing" | "other";
  /** Windows' error code; null when Windows gave none. */
  code: number | null;
  /** The error as Windows wrote it, its code included: « There is not enough space on the disk. (os error 112) ». */
  message: string;
  /** The settings file. */
  path: string;
}

/** An entry written by hand that Hold could not read; it stays in the file. `topic` is the section that shows it. */
export interface SettingsNote {
  topic: "keymap" | "favorites" | "general";
  /** What it says, to sort the notes without reading `text`. */
  kind: NoteKind;
  /** What was not understood (English, a detail line). */
  text: string;
}

/**
 * What a settings note says. `keymap`: an entry or a key not understood (`notAList` … `thirdKey`; `unknownScheme` only
 * in an export file), or understood and only completed (`quitGetsAltF4`), or a default key an entry took
 * (`displaced`, « Ctrl+Q now does something else, not QuickView »). `favorites` and `general`: `unread`.
 */
export type NoteKind =
  | "notAList"
  | "unknownAction"
  | "noKeys"
  | "invalidKey"
  | "refused"
  | "alreadyBound"
  | "thirdKey"
  | "unknownScheme"
  | "quitGetsAltF4"
  | "displaced"
  | "unread";

/** The last change, for the bottom line and its « Annuler ». */
export interface LastChange {
  /** The change made; once `undone`, the value put back (`{ key: "theme", value: "dark" }`), or the reset undone. */
  change: SettingChange;
  /** Grows at each change, and at « Annuler »: a new one shows the line again for 8 s. */
  seq: number;
  /** « Annuler » still has something to undo. */
  undoable: boolean;
  /** « Annuler » undid it: the line says « Annulé : … », without the button. */
  undone: boolean;
}

/** The values the Settings window shows, one per setting (the lot 6 ones as `settings.json` writes them). */
export interface SettingsValues extends Prefs {
  showHidden: boolean;
  letters: Letters;
  functionBar: boolean;
  shortcutBar: boolean;
  /** Agents may connect to this Hold. */
  agents: boolean;
  /** The program F4 opens files in; `null` for Windows' own. */
  editor: string | null;
  /** How many commands the history holds (« Effacer » is greyed at 0). */
  commandHistory: number;
  /** The drives added to the defaults (letters). */
  indexDrives: string[];
  /** How many searches (Ctrl F) and names (Alt F7) Recherche et index keeps (« Effacer » is greyed when both are 0). */
  searchHistory: { searches: number; names: number };
}

/** `Snapshot.settings`. */
export interface SettingsView {
  file: SettingsFile;
  /** The settings could not be saved, five saves running: the amber banner, above the others, in Paramètres only. null once a save works, and while the file is broken (its red banner keeps the place). */
  notSaved: SaveFailure | null;
  notes: SettingsNote[];
  last: LastChange | null;
  /** The agents' access shown was chosen while the file was broken, for this run: the file says the contrary. */
  agentsForRun: boolean;
  values: SettingsValues;
  /** Each setting's default, as `values` writes it (« Rétablir cette rubrique » lists « before → after »). */
  defaults: SettingsValues;
  /** The Settings window is open. */
  open: boolean;
  /** Berth's accent when Berth is installed (« Comme Berth » is offered); `null`: not installed. */
  berth: BerthAccent | null;
  /** What this PC has, for Ligne de commande's lists (a choice not there shows « introuvable »); `null` until found. */
  terminals: Installed | null;
  /** How many settings of each section are not at their default. */
  notDefault: NotDefault;
  /** Favoris' tree while the window is open (`[]` otherwise), in the order of the star's menu. */
  favorites: FavoriteRow[];
  /** Recherche et index's drives while the window is open (`[]` otherwise). */
  drives: DriveRow[];
  /** Raccourcis clavier while the window is open (`null` otherwise). */
  keys: KeysView | null;
  /** Where the drives' window asks the window to go (Connexions), until it says it went there. */
  go: SettingsGo | null;
}

/** Where a row is in `favorites` as written: its index in each list, down through `items`. Entries Hold cannot read count, so indexes may skip. */
export type FavoriteAddress = number[];

/** A row of Favoris. */
export interface FavoriteRow {
  at: FavoriteAddress;
  name: string;
  /** Its folder as written; `null` for a group. */
  path: string | null;
  /** The folder is not there: « introuvable » (known a moment after the window opens or the row changes). */
  missing: boolean;
  /** A group's rows; `null` for a favourite. */
  items: FavoriteRow[] | null;
}

/** `favoriteEdit`'s argument. */
export type FavoriteEdit =
  /** F2. An empty name changes nothing. */
  | { op: "rename"; at: FavoriteAddress; name: string }
  /** The card's « Dossier ». Empty changes nothing. */
  | { op: "setPath"; at: FavoriteAddress; path: string }
  /** Into the group `to` (`[]`: first level), before the row at `index` there as the list is now (its length: last). Into itself: nothing. */
  | { op: "move"; at: FavoriteAddress; to: FavoriteAddress; index: number }
  /** Suppr (a group's rows with it: the view asks first). */
  | { op: "remove"; at: FavoriteAddress }
  /** « Nouveau groupe »: after the row `after` in its list, `null` last of the first level. */
  | { op: "newGroup"; after: FavoriteAddress | null; name: string }
  /** « Ajouter un dossier… », « Ajouter le dossier du volet »: named by its last segment, after `after`. A favourite already: `kind: "already"`. */
  | { op: "add"; path: string; after: FavoriteAddress | null };

/** What a change of Favoris did: the bottom line says it (`last.change`). */
export interface FavoriteDone {
  kind: "added" | "renamed" | "pathChanged" | "moved" | "removed" | "groupCreated" | "already";
  /** The row's name. */
  name: string;
  /** The row is a group. */
  group: boolean;
  /** Where the row is now, to select it (`groupCreated`: the row to rename like F2; `already`: the favourite's row); where it was for `removed`. */
  at: FavoriteAddress;
  /** `moved`: the group it went into; `null` on the first level. */
  into: string | null;
  /** A group's favourites, at every level (« Groupe retiré : Travail, avec 3 favoris. »); 0 for a favourite. */
  count: number;
}

/** A drive of Recherche et index (WSL's row and an empty card reader are not). */
export interface DriveRow {
  letter: string;
  /** The volume's name; empty when it has none. */
  label: string;
  /** NTFS, exFAT…; empty when not known. */
  fs: string;
  /** The index takes it now: its box is checked. */
  indexed: boolean;
  /** The names its index holds; `null` while it has none. */
  names: number | null;
  /** Indexed without being asked for. */
  byDefault: boolean;
  /** A USB stick, a USB disk, a card: « amovible » while not indexed. */
  removable: boolean;
  /** What it is on; `null` for a share, a disc, or a disk that did not say. `card` is not given yet: a card in a reader comes as `usb` (Windows calls both removable). */
  media: "ssd" | "hdd" | "usb" | "card" | null;
  /** Its first walk is under way: 0 to 100 (0 until known), for « en construction · 62 % »; `null` otherwise. */
  building: number | null;
}

/** A row of the list of « Rechercher partout ». */
export interface SearchRow {
  name: string;
  /** The coral parts of `name`: `[start, end)` in UTF-16 code units, as `slice` takes them. */
  highlight: [number, number][];
  /** The folder it is in, whole. */
  folder: string;
  isDir: boolean;
  /** The key of its icon for the `hold-icon` protocol. */
  icon: string;
  /** « Dossier », or the size once read. */
  size: string | null;
  /** The date once read. */
  modified: string | null;
}

/** A button after the index line. */
export type IndexNotice = { kind: "addDrive"; letter: string; label: string } | { kind: "retry"; letter: string; label: string };

/** « Rechercher partout » (lot 5). */
export interface SearchView {
  /** The field has the cursor: the list shows. */
  open: boolean;
  text: string;
  /** The results shown, 12 at most, from `first` on; never an older list than `text`. */
  rows: SearchRow[];
  first: number;
  total: number;
  /** Among the results, or among `history` while `text` is empty. */
  chosen: number | null;
  countLine: string | null;
  indexLine: string;
  /** The first walk's share: the thin coral bar. */
  building: number | null;
  notice: IndexNotice | null;
  excludedLine: string | null;
  emptyLine: string | null;
  history: { text: string; date: string }[];
  /** The keys under the list, each with what it does: `["Entrée", "ouvrir"]`; the view puts the « · » between them. */
  footer: [key: string, text: string][] | null;
  /** « Chercher aussi dans le contenu » when no name is found (Alt Maj F7). */
  contentToo: string | null;
  /** Where it searches: the open folder (its name, its path whole) or « Partout ». Tab changes it. */
  scope: { everywhere: boolean; label: string; path: string | null };
}

/** What a preview shows; the text and the bytes are asked for with its token. */
export type Content =
  /** « Lecture… ». */
  | { kind: "reading" }
  /** Text; `note`: `Début du fichier : 2 Mo sur 480 Mo`, when it is not whole. */
  | { kind: "text"; note: string | null }
  /** An image, its size in pixels when known. */
  | { kind: "image"; width: number | null; height: number | null }
  /** A PDF: the width and height of each page. */
  | { kind: "pdf"; pages: [width: number, height: number][] }
  /** Only the icon and the facts, with a sentence or not. */
  | { kind: "info"; line: string | null }
  /** A video or a sound (lot 8, PR 16): `mime`, its container read off its bytes; the bytes by pieces at `previewMediaUrl`. Whether the WebView plays it is the front's (`canPlayType`). */
  | { kind: "media"; mime: string; video: boolean }
  /** It could not be read: the whole sentence. */
  | { kind: "failed"; message: string };

/** What « Ouvrir dans le volet » opens in the measure: a row (or its cell), a copy of the doublons, or what is under its cursor. */
export type UsageItem = { kind: "row"; row: number } | { kind: "copy"; group: number; copy: number } | { kind: "cursor" };

/** Utilisation du disque (lot 8): the folder seen, its map and its list. Tab gives it the keyboard (decision 70), which Rust routes. */
export interface DiskUsageView {
  /** The entry asked for is gone from the disk: « « rushes » est introuvable : … »; empty otherwise. */
  say: string;
  /** The folder seen: the one measured, or one below it. */
  path: string;
  /** The walk goes on: « Mesure… N fichiers » and « Arrêter ». */
  running: boolean;
  /** Files found so far. */
  filesSoFar: number;
  /** The folder seen: its total in bytes. */
  total: number;
  /** Files below the folder seen. */
  files: number;
  /** Folders below the folder seen, at every depth. */
  folders: number;
  /** Its entries, the biggest first (500 at most). */
  rows: UsageRowView[];
  /** The map, in 0..1 both ways: one cell a row, the smallest entries in one last cell. */
  cells: UsageCellView[];
  /** The row under the pane's cursor. */
  cursor: number;
  /** The pane has the keyboard (Tab). */
  keys: boolean;
  /** Retour arrière goes up: the folder seen is below the one measured. */
  canGoUp: boolean;
  /** Folders that could not be listed: « 3 dossiers illisibles : non comptés. » */
  unreadable: number;
  /** OneDrive files online only, counted by their size, never read. */
  onlineOnly: number;
  /** The walk was stopped (Arrêter, or the drive went away): the totals are what it found. */
  stopped: boolean;
  /** The drive went away during the walk. */
  gone: boolean;
}

/** Les doublons (lot 8, PR 21), in the measure's pane: every text already written by Rust. Fixture: `crates/hold-core/tests/fixtures/duplicates.json`. */
export interface DuplicatesView {
  /** The folder searched: the one measured. */
  path: string;
  /** The minimum size, in bytes. */
  min: number;
  /** The minimum size as the field « Taille minimale » writes it: « 1 Mo ». */
  minText: string;
  /** The files are being read: « Lecture… » and « Arrêter ». */
  running: boolean;
  /** Bytes read so far. */
  read: number;
  /** Bytes to read. */
  toRead: number;
  /** « Lecture… 1,2 Go sur 8,4 Go ». */
  readingText: string;
  /** Arrêter, or the search could not run: nothing is shown. */
  cancelled: boolean;
  /** The groups, the biggest waste first. */
  groups: DupGroupView[];
  /** « 3 groupes · 417,6 Mo à gagner »; empty while it reads or when it found nothing. */
  summary: string;
  /** « 3 fichiers illisibles : sautés. »; empty when none was. */
  skippedText: string;
  /** « Aucun doublon de 1 Mo ou plus dans C: »; empty unless it found nothing. */
  noneText: string;
  /** The refusal or the warning said, until the next gesture: « Gardez au moins un exemplaire de IMG_2041.jpg. »; empty when none. */
  say: string;
  /** « 2 exemplaires marqués · 7,6 Mo · F8 les envoie à la corbeille », or « Espace marque un exemplaire. ». */
  footer: string;
  /** Copies marked. */
  marked: number;
  /** Bytes the marks free. */
  markedBytes: number;
  /** The copy under the cursor: [group, copy]. */
  cursor: [number, number];
}

/** A group of copies of one content. */
export interface DupGroupView {
  /** « 4 exemplaires de IMG_2041.jpg, 3,8 Mo chacun · 11,4 Mo à gagner ». */
  title: string;
  /** The name of its first copy. */
  name: string;
  /** The size of each copy, in bytes. */
  size: number;
  /** What it wastes, in bytes. */
  wasted: number;
  /** Its copies, the oldest first, then by path. */
  copies: DupCopyView[];
}

/** A copy of a group. */
export interface DupCopyView {
  /** Its folder. */
  folder: string;
  /** Its full path. */
  path: string;
  /** Its date, as the panes write it. */
  date: string;
  /** Its last write time, in Unix milliseconds. */
  modifiedMs: number;
  /** Marked for the recycle bin (`aria-pressed`). */
  marked: boolean;
  /** Windows' or a program's: shown, never marked (« Fichier de Windows ou d’un programme : à laisser. »). */
  protected: boolean;
  /** Other names of this very file (hard links): not copies. */
  links: number;
}

/** A line of the measure's list. */
export interface UsageRowView {
  name: string;
  /** A file's size, a folder's total, in bytes. */
  size: number;
  /** Its part of the folder seen, 0..1. */
  share: number;
  /** Files in it; 1 for a file. */
  files: number;
  /** A folder: Entrée goes into it. */
  dir: boolean;
}

/** A cell of the measure's map, in 0..1. */
export interface UsageCellView {
  /** The row it draws; `null` for the cell of the smallest entries. */
  row: number | null;
  /** How many entries the last cell holds (« 50 autres »); 0 for a row's cell. */
  rest: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What the quick view or the viewer shows of an entry. */
export interface PreviewView {
  /** What to ask the text or the bytes with. */
  token: number;
  /** The entry's name; `..` on the parent row, empty when the cursor is on nothing. */
  name: string;
  /** The folder it is in. */
  folder: string;
  /** What to draw. */
  content: Content;
  /** The details, label and value: `Type`, `Taille`, `Dimensions`…, `Modifié`. */
  facts: [label: string, value: string][];
  /** The key of its picture, at the Icons view's size. */
  icon: string;
}

/** The viewer. */
export interface ViewerView {
  /** The entry and its content. */
  preview: PreviewView;
  /** Its place among the files of the list, `9 / 32`; `null` on a folder. */
  position: string | null;
  /** There is a file before it. */
  canPrevious: boolean;
  /** There is a file after it. */
  canNext: boolean;
  /** The open button's label. */
  openLabel: string;
}

/** The copies window: open, tucked away in the title bar (the indicator), or closed. */
export type OpsWindow = "closed" | "open" | "minimized";

/** Where the right-click menu opens (lot 3): a row, under the rows, or the selection (Maj F10). */
/** `tag` and `groupBy` (lot 8, decision 256): the actions « Étiquette » and « Regrouper par », their rows alone. */
export type MenuAt = { row: number } | "background" | "selection" | "tag" | "groupBy";

/** What a card shows. */
export type CardState = "running" | "paused" | "waiting" | "asking" | "done" | "cancelled" | "errors";

/** An item an operation could not do. */
export interface Failure {
  /** Its name. */
  name: string;
  /** Windows' message, or the sentence of a check that failed. */
  message: string;
  /** The copy failed its check (`copies.verify`): it stays where it is; a move keeps its original. */
  check: "differs" | "unreadable" | null;
}

/** A card of the copies window. */
export interface OpCard {
  /** The operation, for `op_pause`, `op_cancel`… */
  id: number;
  /** `rapport.pdf → E:\Sauvegarde`. */
  title: string;
  /** What it shows. */
  state: CardState;
  /** The bar, 0 to 100. */
  percent: number;
  /** At the right: `62 %`, `fini`, `en attente`… */
  status: string;
  /** Under the bar: speed and time left, `préparation…`, the reason it waits… */
  detail: string;
  /** What could not be done, for « Détails ». */
  errors: Failure[];
  /** It stays until « Fermer », which it shows: an error, the result of a test, or a card with an action. */
  close: boolean;
  /** The end line under the detail, plain text that wraps: what a copy with a server kept there, the files sent again from their start; `null` when none. */
  end: string | null;
  /** Its buttons left of « Fermer », in this order: delete the sources kept, then the old files. */
  actions: CardAction[];
}

/** What a copy with a server left there for the person to delete. */
export type KeptKind = "sources" | "olds";

/** A button of a finished card (« Supprimer les sources sur vps-prod… »), which opens « Supprimer définitivement » with the server's limit. */
export interface CardAction {
  kind: KeptKind;
  label: string;
}

/** A copy Hold stopped in the middle of (lot 8, decision 26): it waits for « Reprendre » or « Abandonner ». */
export interface CutCard {
  /** For `cut_resume` and `cut_discard`: not an operation's number. */
  id: number;
  /** `1 248 fichiers → E:\Sauvegarde\Photos`. */
  title: string;
  /** At the right, in coral: `coupée`. */
  status: string;
  /** The bar, 0 to 100: what is already copied. */
  percent: number;
  /** `812 sur 1 248 fichiers · coupée le 25/12 à 10:58`. */
  detail: string;
  /** The coral line, `F: n’est pas branché : branchez-le pour reprendre.`; `null` while every disk is there. */
  missing: string | null;
  /** « Reprendre » greyed, with this tip: `F: n’est pas branché`; `null` while it can resume. */
  resumeOff: string | null;
  /** Why its last « Reprendre » did nothing, the card having come back (decision 138), in coral: `E:\Photos est introuvable : rien n’a été repris, la copie reste coupée.`; `null` when it was not resumed. */
  refused: string | null;
}

/** The indicator in the title bar, while the window is tucked away. */
export interface Indicator {
  /** 0 to 100. */
  percent: number;
  /** `62 %`. */
  percentText: string;
  /** `1:12`, `en pause`, or `null` while unknown. */
  time: string | null;
  /** `+2` for the waiting ones, or `null`. */
  more: string | null;
  /** What a screen reader says. */
  label: string;
}

/** The question asked: a name that exists, not enough room, extra data a move would lose, or the permanent deletion an agent asks for. */
export type QuestionView =
  | {
      kind: "conflict";
      op: number;
      /** Its place among those the operation asked about: an answer gives it back. */
      at: number;
      text: string;
      newLine: string;
      existingLine: string;
      canReplace: boolean;
      replaceTip: string | null;
      freeName: string;
      forRest: string | null;
      refusal: string | null;
    }
  | { kind: "room"; op: number; text: string }
  | { kind: "streams"; op: number; text: string }
  /**
   * « Remplacer sur ovh-perso » (maquette `remplacer-sans-condition`): « Remplacer » toward a server that cannot promise it, asked
   * once for the files of a copy. `files`: one file with its size and date, or the names (5 at most past 6), `more` after them.
   * Buttons: `replace`, « Garder les deux » when `keepBoth`, « Annuler », the default. `ask`: the box of a send back of F4.
   */
  | {
      kind: "replaceConfirm";
      op: number;
      title: string;
      text: string;
      files: string[];
      more: string | null;
      replace: string;
      keepBoth: boolean;
      ask: string | null;
    }
  /**
   * « Renvoyer nginx.conf → vps-prod » (F4 on a server's file, PR 8b1): the file may have changed there. `why`: it changed, or
   * Hold cannot know (`note` says why, in secondary ink). Buttons: `replace`, « Garder les deux » (under `freeName`), « Annuler »,
   * the default.
   */
  | {
      kind: "sendBack";
      op: number;
      why: "changed" | "cannotKnow";
      title: string;
      text: string;
      note: string | null;
      replace: string;
      freeName: string;
    }
  /** `items`: every one of them. */
  | { kind: "delete"; op: number; count: number; items: ApprovalItem[] }
  /** A synchronisation an agent asks; `erased`: what would be lost for good, a sentence a drive; it is then not `undoable`. */
  | { kind: "agentSync"; op: number; left: string; right: string; parts: SyncAskPart[]; erased: string[]; undoable: boolean }
  /**
   * « Abandonner les modifications de nginx.conf ? » or « Supprimer ce dossier d'édition ? » (« Modifications non renvoyées »,
   * PR 8b2): the window « Supprimer définitivement »'s, « Annuler » the default, `confirm` in red; `mono`, the address in `text`,
   * in Geist Mono. Answered with `answerUnsentAbandon(id, confirmed)`. No `op`: it is not an operation's.
   */
  | { kind: "unsentAbandon"; id: string; title: string; text: string; mono: string | null; confirm: string };

/** One thing a synchronisation an agent asks would do. */
export interface SyncAskPart {
  /** `Copier vers la droite`. */
  label: string;
  /** `128 fichiers, 2,1 Go`. */
  what: string;
  /** All of those replaced or thrown away, the first of those copied. */
  items: ApprovalItem[];
  more: number;
  /** These are replaced or thrown away: they show at once. */
  lost: boolean;
}

/** An item of what an agent asks to allow. */
export interface ApprovalItem {
  /** Its whole path, what could disguise it written out. */
  path: string;
  /** A folder: all it holds goes too. */
  folder: boolean;
}

/** The operations' part of the snapshot. */
export interface OpsView {
  window: OpsWindow;
  /** `Copies · 1 sur 3`. */
  header: string;
  cards: OpCard[];
  /** The queue's cards, under « File d'attente (N) ». */
  waiting: OpCard[];
  waitingButton: string | null;
  /** The copies cut short by Hold's stop, after the cards; empty without one. */
  cut: CutCard[];
  /** Above them: `Hold s’est arrêté pendant ces copies…`; `null` while `cut` is empty. */
  cutNote: string | null;
  /** Shown while the window is tucked away. */
  indicator: Indicator | null;
  /** One window at a time, in order. */
  question: QuestionView | null;
  /** The agent whose question it is; missing for the person's own. */
  askedBy?: string;
  /** What that agent does, after its name: `copie 12 fichiers vers E:\Sauvegarde`; missing for a permanent deletion. */
  askedFor?: string;
  canUndo: boolean;
  canRedo: boolean;
}

/** Where a line of the « Agents » panel stands. */
export type AgentRowState = "approval" | "asking" | "running" | "waiting" | "done" | "undone" | "stopped" | "refused" | "errors";

/** What an agent's operation does; the panel tells a permanent deletion by it, never by its words. */
export type AgentOpKind =
  | "copy"
  | "move"
  | "duplicate"
  | "recycle"
  | "deletePermanently"
  | "rename"
  | "newFolder"
  | "newFile"
  | "link"
  | "extract"
  | "compress"
  | "check"
  | "undo";

/** An operation of an agent, as a line of the panel. */
export interface AgentOpView {
  /** Its number, for the buttons. */
  id: number;
  /** What it does. */
  kind: AgentOpKind;
  /** `Déplacer 12 fichiers → D:\Factures`. */
  title: string;
  /** The same, nothing cut: the tooltip. */
  titleTip: string;
  /** What it does, without where, with how many were not done or were before it stopped: `Déplacer 12 fichiers`, `Copier 12 fichiers, 2 non copiés`. */
  action: string;
  /** The same, nothing cut. */
  actionTip: string;
  /** The folder it acts in or takes from, whole; `null` when that is several. */
  from: string | null;
  /** The folder it puts things in, whole, when that is another. */
  to: string | null;
  /** When it ended, in milliseconds since 1970; `null` before. */
  endedAt: number | null;
  state: AgentRowState;
  /** The state in words, at the right: `attend votre réponse`, `62 %`, `attend son tour`; empty once done. */
  status: string;
  /** The bar, 0 to 100, while it is under way. */
  percent: number | null;
  /** The line under the title. */
  detail: string;
  /** The same, nothing cut. */
  detailTip: string;
  /** « Détails »: what was not done, and the links left out. */
  errors: Failure[];
  /** How many more there are. */
  errorsMore: number;
  /** « Annuler » is offered. */
  canUndo: boolean;
  /** « Montrer » is offered. */
  canShow: boolean;
}

/** A harness whose logo Hold draws. */
export type Harness = "claude" | "codex" | "cursor" | "omp";

/** An agent and its operations: the requests, what is under way, then the rest, the latest first. */
export interface AgentView {
  /** Its name: `client`, and its number from the second session on (`claude-code 2`). */
  name: string;
  /** The name its MCP client gives, as it gives it: `claude-code`. */
  client: string;
  /** The harness recognised in that name; `null` for another, drawn with its initials. */
  harness: Harness | null;
  /** Its number from the second session of one name on: 2, 3…; `null` for the first. */
  nth: number | null;
  /** What the panel calls it: `Claude Code`, or `client` for another. */
  display: string;
  connected: boolean;
  ops: AgentOpView[];
}

/** The deletion or the synchronisation on screen: the first items of a deletion (100 at most) and how many more there are. */
export interface ApprovalView {
  op: number;
  agent: string;
  /** `Supprimer définitivement 100 éléments`. */
  title: string;
  items: ApprovalItem[];
  more: number;
}

/** What the « Agents » panel shows, and its indicator. */
export interface AgentsView {
  agents: AgentView[];
  /** How many requests wait for an answer. */
  asking: number;
  /** How many operations are under way, or wait for their turn. */
  running: number;
  /** The indicator's label and tip: `Agents : 1 demande, 1 opération en cours`. */
  label: string;
  approval: ApprovalView | null;
}

/** « Si un fichier existe ». */
export type OnConflict = "ask" | "replace" | "skip" | "keepBoth";

/** Which operation window. */
export type DialogKind =
  "copy" | "move" | "duplicate" | "newFolder" | "newFile" | "recycle" | "delete" | "quit" | "password" | "account" | "compress" | "unpack";

/** What a new archive is. */
export type PackFormat = "zip" | "sevenZ" | "tarGz" | "tarZst";

/** What the Copy or Move window opened from a flat view (Ctrl B) adds. */
export interface FlatCopyView {
  /** « Garder les sous-dossiers » is checked: never when the window opens. */
  keep: boolean;
  /** The line under it: which subfolders it makes again. */
  help: string;
  /** The first files, each with its subfolder (`2025\\Énergie`, `""` for one right in the folder). */
  files: { name: string; folder: string }[];
  /** `et 1 148 autres fichiers`, or `null`. */
  more: string | null;
  /** Two files of one name to one folder, when « demander » is chosen; or `null`. */
  twins: string | null;
  /** The last line otherwise. */
  undo: string;
}

/** An operation window: its texts, its field, its buttons. */
export interface DialogView {
  kind: DialogKind;
  title: string;
  text: string;
  /** The field and what is selected in it (UTF-16 units), or `null`. */
  field: { value: string; select: [number, number] } | null;
  /** The field is a password's: masked, never filled from here, sent with `password_submit`. */
  secret: boolean;
  /** The fields of « Se connecter à nas », sent with `account_submit`, or `null`. The password is never there. */
  account: { user: string; remember: boolean; conflict: AccountConflict | null } | null;
  /** `Vérification…`: what was asked is being looked at, the window waiting for the answer; or `null`. */
  busy: string | null;
  /** « Si un fichier existe » of the Copy, Move and Unpack windows, or `null`. */
  onConflict: OnConflict | null;
  /** The « Compresser » window's formats, in order, as they are shown (`tar.gz`); empty in the others. */
  formats: { format: PackFormat; label: string }[];
  /** The one chosen, or `null` in the other windows. */
  format: PackFormat | null;
  /** The sentence under the field, or `null`. */
  refusal: string | null;
  button: string;
  cancel: string;
  /** The main button is red. */
  danger: boolean;
  /** « Ces éléments ne peuvent pas aller à la corbeille… », which archives get a folder, or `null`. */
  note: string | null;
  /** The names the note lists. */
  names: string[];
  /** Copy or Move from a flat view: where each file goes and « Garder les sous-dossiers »; `null` in the others. */
  flat: FlatCopyView | null;
  /** The window's own number, the same as long as it is open. */
  id: number;
  /** What the window says, as a number: sent back with the main button, which counts only for the window drawn. */
  shown: number;
}

/** A row of the favourites menu: a favourite (`path`), a group (`items`), or both. */
export interface FavoriteView {
  /** Its name. */
  name: string;
  /** The underlined letter, as an index among the name's characters (code points, not UTF-16 units); `null` when none is free. */
  accel: number | null;
  /** The folder it opens, as Hold reads it; `null` for a group alone. */
  path: string | null;
  /** The drive letter at its right (`D:`); `null` for a group alone and a share. */
  drive: string | null;
  /** Its tip: the path, or `Projets : 3 favoris`. */
  tip: string;
  /** The panes shown whose folder it is: they show a check. */
  panes: number[];
  /** Its submenu, or `null`. */
  items: FavoriteView[] | null;
  /** A group unfolded in the sidebar; kept from one launch to the next. */
  unfolded: boolean;
}

/** Where letters typed in a pane go (`letters` in `settings.json`). */
export type Letters = "quickFilter" | "commandLine" | "quickJump";

/** Where the quick jump looks: the first name with its text, or the next or previous one from the cursor (↓ ↑). */
export type JumpFrom = "first" | "next" | "previous";

/** A button of the function key bar. */
export interface FunctionKey {
  /** What a click does. */
  action: Action;
  /** Its key as a person reads it (`F3`, `Alt F4`), or `null`: the label shows alone. */
  key: string | null;
  /** It works: all seven since lot 4. */
  enabled: boolean;
}

/** What a row is: `group`, a group's header (« Regrouper par », lot 8): its label in `name`, its count in `size`, the other cells empty. */
export type RowKind = "up" | "root" | "dir" | "file" | "group";

/** Flag of a row: hidden, written in secondary text. */
export const ROW_HIDDEN = 1;
/** Flag of a row: a link or a junction. */
export const ROW_LINK = 2;
/** Flag of a row: marked, written in coral, weight 600. */
export const ROW_MARKED = 4;
/** Flag of a group's header (lot 8): the group is folded. */
export const ROW_FOLDED = 8;
/** Flag of a folder (`dir`) on S3: a prefix, drawn as a dashed folder (mockup `Distant.dc.html`, scene s3). */
export const ROW_PREFIX = 16;

/** « Regrouper par » (lot 8): a tab's grouping, `none` when not grouped. */
export type GroupBy = "none" | "type" | "date" | "size" | "tag" | "git";

/** One row: name, ext., size, modified, kind, icon key (`null` until icons come), flags. */
/** `attributes`: while the Attr. column is shown, `L` read-only, `C` hidden, `S` system, `A` archive (empty without any, and for `..`); `null` otherwise. With Ext. not shown, `name` keeps its extension and `ext` is empty. When the columns shown or their order change, every tab's rows get a new generation (the rows kept are dropped); a width alone changes no row. `color`: the index in `display.colorRules.rules` of the first rule that takes the entry, its colour at that index of the snapshot's `fileColors`; `null` when none does, while the switch is off, and for `..`. When the switch, or the rules' masks and attributes (their count and order too) change, every tab's rows get a new generation; a colour or a name alone changes no row. */
export type Row = [
  name: string,
  ext: string,
  size: string,
  modified: string,
  kind: RowKind,
  icon: string | null,
  flags: number,
  attributes: string | null,
  color: number | null,
];

/** A page of rows. */
export interface RowsPage {
  /** The generation the rows belong to. */
  generation: number;
  /** The first row's index. */
  start: number;
  /** The rows. */
  rows: Row[];
  /** In a results tab and a flat view: the « Dossier » or « Chemin » column of each row, `[shown, whole]`; the whole path is the tip. */
  folders?: [shown: string, whole: string][];
  /** Once the view asked for them (`tags_show`, lot 8): each row's colour tags, in the menu's order; empty for `..` and an untagged row. */
  tags?: TagColor[][];
  /** Lot 8 (PR 30): each row's Git state, `null` for a clean one; absent while it is not known (decision 208). */
  git?: (FileState | null)[];
}

/** One of the six colour tags (lot 8), in the order of the « Étiquette » menu. */
export type TagColor = "red" | "orange" | "yellow" | "green" | "blue" | "purple";

/** Why `rows` gave nothing: the generation is old, or the tab is closed. */
export type Refusal = "stale" | "unknownTab";

// ---- Lot 6: Paramètres › Raccourcis clavier (PR 9) ----

/** The base keys the user's changes are laid over (`keyScheme`): Hold (Total Commander's), or Hold plus Windows Explorer's that take no key of Hold's. */
export type KeyScheme = "hold" | "explorer";

/** A category of `docs/shortcuts.md`, in its order. */
export type KeyCategory =
  "navigation" | "tabs" | "selection" | "files" | "archives" | "display" | "search" | "commandLine" | "copies" | "preview" | "windowTools";

/** A line whose keys change as a block, by their modifier: `Alt 1…9` (a modifier and a digit), `Ctrl Alt lettre` (a modifier and a letter). */
export type Parametric = "tabGo" | "quickJump";

/** A combination cell of a line: what `keymapTry` and `keymapSet` take is its `action` and `slot`. */
export interface KeyCell {
  /** The action the cell's key does: the line's, or the second key's on a line of two (« Page précédente / suivante »: `pageDown`, slot 0). */
  action: Action;
  /** 0 or 1. */
  slot: number;
  /** In the table's form (`Ctrl+Shift+C`); for a block its first (`Alt+Digit1`); `null`: « Non attribué ». */
  keys: string | null;
  /** As Hold writes it: `Ctrl Maj C`, `Alt 1…9`, `Ctrl Alt lettre`. */
  shown: string | null;
}

/** A line of Paramètres › Raccourcis clavier. */
export interface KeyRow {
  /** The line's action: `keymapReset` takes it. */
  action: Action;
  label: string;
  category: KeyCategory;
  /** « Pas encore dans Hold »: greyed, keys at half opacity, cells not clickable, no Rétablir. */
  notYet: boolean;
  /** Not the scheme's keys: the coral dot after the name, Rétablir active. */
  changed: boolean;
  parametric: Parametric | null;
  /** « Raccourci » and « Autre combinaison »; one cell for a block. */
  cells: KeyCell[];
}

/** A category's pill. */
export interface KeyCategoryView {
  id: KeyCategory;
  /** Its title (« Fenêtre et outils »). */
  label: string;
  /** Its lines. */
  count: number;
  /** Its lines not in Hold yet (« 6 actions de cette catégorie ne sont pas encore dans Hold… »). */
  notYet: number;
}

/** An action the two schemes give differently: what « Passer au schéma Explorateur ? » says the scheme changes. */
export interface SchemeDiffRow {
  action: Action;
  label: string;
  /** Its keys in Hold, as Hold writes them. */
  hold: string[];
  /** Its keys in Explorateur. */
  explorer: string[];
}

/** Why an entry of `keymap`, or one of its keys, is left out. */
export type KeySkip =
  "notAList" | "unknownAction" | "noKeys" | "invalidKey" | "refused" | "alreadyBound" | "thirdKey" | "unknownScheme" | "quitGetsAltF4";

/** A change an import file holds, by line. */
export interface ImportChange {
  action: Action;
  label: string;
  /** The line's keys in the file, as Hold writes them. */
  keys: string[];
  /** Not one of the user's changes now. */
  new: boolean;
}

/** A key an import file's change takes from another action (in amber). */
export interface ImportTaken {
  /** As Hold writes it. */
  keys: string;
  action: Action;
  label: string;
  from: Action;
  fromLabel: string;
}

/** What an import file holds that this Hold leaves out (« action inconnue de cette version, touche invalide »). */
export interface ImportIgnored {
  /** The entry as written (JSON). */
  entry: string;
  reason: KeySkip;
  /** The key left out, for a key. */
  keys: string | null;
}

/** The import's preview, from `keymapPreview`. */
export type KeymapPreview =
  | { state: "reading"; path: string }
  /** `reason`: Windows' message. */
  | { state: "unreadable"; path: string; reason: string }
  /** « Ce fichier n'est pas un fichier de raccourcis de Hold. » */
  | { state: "notKeymap"; path: string }
  /** A `wincmd.ini`, Total Commander's: Hold says so and refuses it as a keymap. */
  | { state: "totalCommander"; path: string }
  | {
      state: "ready";
      path: string;
      scheme: KeyScheme;
      /** Written by a newer Hold: « Ce fichier vient d'une version plus récente de Hold : 2 entrées ignorées. » (`ignored.length`). */
      newer: boolean;
      changes: ImportChange[];
      /** 0: « Rien de nouveau : ces 2 changements sont déjà les vôtres. », Importer greyed. */
      new: number;
      taken: ImportTaken[];
      ignored: ImportIgnored[];
    };

/** Paramètres › Raccourcis clavier (`Snapshot.settings.keys`, while the Settings window is open). */
export interface KeysView {
  scheme: KeyScheme;
  /** Lines changed: « + 2 changements ». */
  changes: number;
  categories: KeyCategoryView[];
  /** The 133 lines, in order. */
  rows: KeyRow[];
  schemeDiff: SchemeDiffRow[];
  /** From the last `keymapPreview`; `null` before one, after an import, once the window closes. */
  preview: KeymapPreview | null;
}

/** An action that lost a combination to a change, with what it has left (empty: « n'a plus de touche »). */
export interface KeyLoser {
  action: Action;
  label: string;
  left: string[];
}

/** What a change of keys did: the bottom line says it (`last.change` is `{ key: "keys", value }`). Keys as Hold writes them. */
export type KeyDone =
  /** « Copier : Ctrl Maj C. »; `keys: null`, one taken away (« Copier : non attribué. » when `now` is empty). */
  | { kind: "set"; action: Action; label: string; keys: string | null; now: string[] }
  /** « Alt ↓ va à Favoris ; Historique des dossiers n'a plus de touche. » */
  | { kind: "taken"; action: Action; label: string; keys: string; from: KeyLoser[] }
  /** « Favoris et Historique des dossiers ont échangé leurs touches. » */
  | { kind: "swapped"; action: Action; label: string; other: Action; otherLabel: string }
  /** « Copier : touches par défaut. » */
  | { kind: "reset"; action: Action; label: string; from: KeyLoser[] }
  /** « Raccourcis rétablis : 2 changements effacés. » */
  | { kind: "resetAll"; changes: number }
  /** « Retirer ces entrées »: the banner's notes gone with the entries taken out of settings.json. */
  | { kind: "dropped"; count: number }
  /** « Schéma : Explorateur. »; `displaced`: the scheme's keys the changes kept took. */
  | { kind: "scheme"; scheme: KeyScheme; kept: number; displaced: number }
  /** « Importé : 5 changements, dont 2 nouveaux. » */
  | { kind: "imported"; changes: number; new: number }
  /** « Exporté dans <path> : schéma Hold et 2 changements. » (« …, sans changement. » at 0). Not undoable. */
  | { kind: "exported"; path: string; scheme: KeyScheme; changes: number }
  /** « Impossible d'enregistrer dans <path> : <reason>. » */
  | { kind: "exportFailed"; path: string; reason: string };

/** Why a combination cannot be given. */
export type KeyRefusal = "windows" | "quit" | "character" | "invalid" | "notYet" | "slot" | "parametric";

/** An action that has a combination wanted for another. */
export interface KeyHolder {
  action: Action;
  label: string;
  keys: string;
  shown: string;
}

/** What `keymapTry` answers. */
export type KeyTry =
  /** Taken at once: send `keymapSet(…, "take")`. */
  | { kind: "free"; keys: string; shown: string }
  /** The conflict banner: « Alt ↓ est déjà pris par « Historique des dossiers ». »; a block lists each key. `swap`: « Échanger » offered. */
  | { kind: "taken"; keys: string; shown: string; by: KeyHolder[]; swap: boolean }
  /** « Windows garde Win E pour lui. » (`shown`). */
  | { kind: "refused"; shown: string; reason: KeyRefusal };

/** The banner's choice: « Prendre la touche » (also for a free key), or « Échanger ». */
export type KeyResolve = "take" | "swap";
