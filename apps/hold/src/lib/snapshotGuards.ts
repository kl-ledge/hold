// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth packages/widgets/src/snapshotGuards.ts at fde6d58, adapted for Hold.

/**
 * Runtime checks that a value received over IPC has the shape of the {@link Snapshot}
 * or the {@link RowsPage} mirrored in `./snapshot`.
 */

import type {
  Advanced,
  AdvancedWindow,
  Action,
  AgentsView,
  ApprovalItem,
  Alert,
  CompareFileSide,
  CompareFilesHalf,
  CompareFilesLines,
  CompareFilesRow,
  CompareFilesSaved,
  CompareFilesView,
  CompareLines,
  CompareLineView,
  CompareView,
  SyncConfirmView,
  SyncPartView,
  Content,
  Crumb,
  CutCard,
  DialogView,
  FlatCopyView,
  FlatTab,
  DriveView,
  BastionTrialView,
  BastionView,
  ConnectionView,
  ComponentView,
  KeptOldGroup,
  UnsentView,
  ConnectionsView,
  KeyLine,
  RemoteQuestion,
  SessionState,
  SessionView,
  TrialView,
  FavoriteView,
  FileState,
  FunctionKey,
  GitLine,
  GroupBy,
  HistoryPlace,
  Indicator,
  KeyBinding,
  OpCard,
  OpsView,
  PaneView,
  PreviewView,
  DiskUsageView,
  DupCopyView,
  DupGroupView,
  DuplicatesView,
  UsageRowView,
  UsageCellView,
  QuestionView,
  RenameView,
  ResultsTab,
  Row,
  RowsPage,
  TagColor,
  SearchView,
  Sign,
  Snapshot,
  SortSpec,
  TabTitle,
  TabView,
  UpdateView,
  ViewerView,
} from "./snapshot";

/**
 * Whether `value` is a non-null object, so its keys can be read.
 * @param value - Anything received over IPC.
 * @returns `true` when `value` is a record.
 */
function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

const isCount = (value: unknown): value is number => typeof value === "number" && Number.isInteger(value) && value >= 0;
const isNullableString = (value: unknown) => value === null || typeof value === "string";

const SORT_KEYS: readonly string[] = ["name", "ext", "size", "modified", "unsorted", "folder"];
const UNIT_ACTIONS: readonly string[] = [
  "open",
  "parent",
  "enterArchive",
  "compress",
  "unpack",
  "checkArchive",
  "back",
  "forward",
  "driveRoot",
  "drivesLeft",
  "drivesRight",
  "disconnect",
  "editPath",
  "refresh",
  "first",
  "last",
  "pageUp",
  "pageDown",
  "up",
  "down",
  "left",
  "right",
  "tabNew",
  "tabOpenUnderCursor",
  "tabClose",
  "tabCloseOthers",
  "tabReopen",
  "tabNext",
  "tabPrev",
  "tabLock",
  "viewDetails",
  "viewIcons",
  "sortName",
  "sortExt",
  "sortDate",
  "sortSize",
  "sortNone",
  "sortReverse",
  "toggleHidden",
  "quit",
  "otherPane",
  "twoPanes",
  "swapPanes",
  "openLeft",
  "openRight",
  "mark",
  "markNoSize",
  "markUp",
  "markDown",
  "markAll",
  "unmarkAll",
  "markMask",
  "unmarkMask",
  "invertMarks",
  "markSameExt",
  "restoreMarks",
  "folderSizes",
  "favorites",
  "history",
  "quickFilter",
  "view",
  "edit",
  "copyToOther",
  "moveToOther",
  "newFolder",
  "delete",
  "newFile",
  "duplicate",
  "renameInPlace",
  "deletePermanent",
  "clipCopy",
  "clipCut",
  "clipPaste",
  "copyPath",
  "copyNames",
  "properties",
  "contextMenu",
  "undo",
  "redo",
  "showQueue",
  "showAgents",
  "pauseAll",
  "cancelCurrent",
  "queue",
  "insertName",
  "insertPath",
  "insertPanePath",
  "commandLine",
  "commandHistory",
  "complete",
  "clearLine",
  "quickView",
  "diskUsage",
  "findDuplicates",
  "viewerPrevious",
  "viewerNext",
  "viewerOpen",
  "viewerClose",
  "zoomIn",
  "zoomOut",
  "zoomReset",
  "scrollPageUp",
  "scrollPageDown",
  "scrollTop",
  "scrollBottom",
  "mediaPlay",
  "mediaBack",
  "mediaForward",
  "mediaMute",
  "focusPreview",
  "searchEverywhere",
  "searchUp",
  "searchDown",
  "searchPageUp",
  "searchPageDown",
  "searchOpen",
  "searchOpenOther",
  "searchClose",
  "searchLeave",
  "searchScope",
  "searchForget",
  "searchAllToPane",
  "advancedSearch",
  "advancedSearchContent",
  "searchStop",
  "settings",
  "toggleSidebar",
  "openTerminal",
  "uiScaleUp",
  "uiScaleDown",
  "uiScaleReset",
  "multiRename",
  "createLink",
  "compareFiles",
  "treeView",
  "flatView",
  "fullScreen",
  "commandPalette",
  "newWindow",
  "compareFolders",
  "syncFolders",
  "mainMenu",
  "help",
  "groupBy",
  "tag",
];

const KEY_CONTEXTS: readonly unknown[] = ["list", "line", "both", "copyDialog", "preview", "viewer", "search", "media"];

function isSort(value: unknown): value is SortSpec {
  return isRecord(value) && typeof value.key === "string" && SORT_KEYS.includes(value.key) && (value.dir === "asc" || value.dir === "desc");
}

/**
 * Whether `value` is an action of the key table.
 * @param value - Anything received over IPC.
 * @returns `true` for a known action.
 */
export function isAction(value: unknown): value is Action {
  if (typeof value === "string") return UNIT_ACTIONS.includes(value);
  if (!isRecord(value) || Object.keys(value).length !== 1) return false;
  if ("quickJump" in value) return typeof value.quickJump === "string" && [...value.quickJump].length === 1;
  return isCount(value.tabGo) && value.tabGo >= 1 && value.tabGo <= 9;
}

function isBinding(value: unknown): value is KeyBinding {
  return isRecord(value) && typeof value.keys === "string" && value.keys.length > 0 && isAction(value.action) && KEY_CONTEXTS.includes(value.context);
}

function isFunctionKey(value: unknown): value is FunctionKey {
  return isRecord(value) && isAction(value.action) && isNullableString(value.key) && typeof value.enabled === "boolean";
}

const REMOTE_KINDS = ["smb", "sftp", "ftp", "s3"];

function isConnection(value: unknown): value is ConnectionView {
  return (
    isRecord(value) &&
    typeof value.id === "string" &&
    typeof value.name === "string" &&
    typeof value.kind === "string" &&
    REMOTE_KINDS.includes(value.kind) &&
    isNullableString(value.group) &&
    typeof value.address === "string" &&
    isNullableString(value.via)
  );
}

function isBastion(value: unknown): value is BastionView {
  return (
    isRecord(value) &&
    typeof value.id === "string" &&
    typeof value.name === "string" &&
    typeof value.address === "string" &&
    (value.auth === "agent" || value.auth === "key" || value.auth === "password") &&
    Array.isArray(value.usedBy) &&
    value.usedBy.every((id) => typeof id === "string")
  );
}

function isBastionTrial(value: unknown): value is BastionTrialView {
  return isRecord(value) && isTrial(value.trial) && (value.question === null || isRemoteQuestion(value.question));
}

function isSessionState(value: unknown): value is SessionState {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "connecting":
      return isNullableString(value.step);
    case "open":
    case "slow":
      return true;
    case "lost":
      return typeof value.tries === "number";
    default:
      return false;
  }
}

const REMOTE_QUESTION_KINDS = ["secret", "hostNew", "keyChanged", "certificate", "leave"];

function isKeyLine(value: unknown): value is KeyLine {
  return (
    isRecord(value) &&
    typeof value.label === "string" &&
    typeof value.value === "string" &&
    typeof value.coral === "boolean" &&
    typeof value.muted === "boolean"
  );
}

function isRemoteQuestion(value: unknown): value is RemoteQuestion {
  return (
    isRecord(value) &&
    typeof value.kind === "string" &&
    REMOTE_QUESTION_KINDS.includes(value.kind) &&
    typeof value.attempt === "number" &&
    typeof value.title === "string" &&
    typeof value.warn === "boolean" &&
    isAlert(value.text) &&
    Array.isArray(value.keys) &&
    value.keys.every(isKeyLine) &&
    (value.note === null || isAlert(value.note)) &&
    typeof value.field === "boolean" &&
    isNullableString(value.refusal) &&
    (value.remember === null ||
      (isRecord(value.remember) && typeof value.remember.label === "string" && typeof value.remember.checked === "boolean")) &&
    isNullableString(value.busy) &&
    typeof value.confirm === "string" &&
    typeof value.cancel === "string" &&
    typeof value.cancelDefault === "boolean" &&
    typeof value.danger === "boolean"
  );
}

function isSession(value: unknown): value is SessionView {
  return (
    isRecord(value) &&
    typeof value.id === "string" &&
    typeof value.name === "string" &&
    isSessionState(value.state) &&
    isNullableString(value.title) &&
    isNullableString(value.target) &&
    isNullableString(value.line) &&
    isNullableString(value.note) &&
    isNullableString(value.button) &&
    (value.question === null || isRemoteQuestion(value.question)) &&
    isNullableString(value.keep)
  );
}

function isConnections(value: unknown): value is ConnectionsView {
  return (
    isRecord(value) &&
    Array.isArray(value.list) &&
    value.list.every(isConnection) &&
    Array.isArray(value.groups) &&
    value.groups.every((g) => typeof g === "string") &&
    Array.isArray(value.sessions) &&
    value.sessions.every(isSession) &&
    (value.trial === null || isTrial(value.trial)) &&
    (value.s3 === undefined || isComponent(value.s3)) &&
    Array.isArray(value.bastions) &&
    value.bastions.every(isBastion) &&
    typeof value.bastionsFolded === "boolean" &&
    (value.bastionTrial === null || isBastionTrial(value.bastionTrial))
  );
}

function isKeptOldGroup(value: unknown): value is KeptOldGroup {
  return (
    isRecord(value) &&
    typeof value.connection === "string" &&
    typeof value.name === "string" &&
    typeof value.connectionGone === "boolean" &&
    Array.isArray(value.items) &&
    value.items.every(
      (i) => isRecord(i) && typeof i.id === "string" && typeof i.name === "string" && typeof i.replaced === "string" && typeof i.at === "string",
    )
  );
}

function isUnsent(value: unknown): value is UnsentView {
  if (!isRecord(value) || typeof value.id !== "string" || typeof value.text !== "string") return false;
  if (value.kind === "edition") {
    return (
      typeof value.file === "string" &&
      typeof value.modified === "string" &&
      typeof value.to === "string" &&
      typeof value.copy === "string" &&
      typeof value.maybeSent === "boolean" &&
      typeof value.sending === "boolean" &&
      typeof value.connectionGone === "boolean" &&
      typeof value.copyMissing === "boolean"
    );
  }
  return (
    value.kind === "orphan" &&
    typeof value.folder === "string" &&
    Array.isArray(value.files) &&
    value.files.every((f) => typeof f === "string") &&
    (value.more === null || typeof value.more === "string")
  );
}

function isComponent(value: unknown): value is ComponentView {
  const text = (v: unknown) => v === null || typeof v === "string";
  return (
    isRecord(value) &&
    (value.state === "present" || value.state === "missing" || value.state === "mute") &&
    text(value.card) &&
    text(value.line) &&
    text(value.short)
  );
}

function isTrial(value: unknown): value is TrialView {
  return (
    isRecord(value) &&
    typeof value.button === "string" &&
    typeof value.busy === "boolean" &&
    (value.line === null || isAlert(value.line)) &&
    (value.spans === undefined || (Array.isArray(value.spans) && value.spans.every(isLinePiece))) &&
    typeof value.failed === "boolean"
  );
}

/** A piece of a status line (`hold_core::messages::Span`): its text, in Geist Mono when `mono`. */
function isLinePiece(value: unknown): boolean {
  return isRecord(value) && typeof value.text === "string" && typeof value.mono === "boolean";
}

function isFavorite(value: unknown): value is FavoriteView {
  return (
    isRecord(value) &&
    typeof value.name === "string" &&
    (value.accel === null || isCount(value.accel)) &&
    isNullableString(value.path) &&
    isNullableString(value.drive) &&
    typeof value.tip === "string" &&
    Array.isArray(value.panes) &&
    value.panes.every(isCount) &&
    (value.items === null || (Array.isArray(value.items) && value.items.every(isFavorite))) &&
    typeof value.unfolded === "boolean"
  );
}

function isHistoryPlace(value: unknown): value is HistoryPlace {
  return isRecord(value) && typeof value.name === "string" && typeof value.path === "string" && Number.isInteger(value.step);
}

function isAlert(value: unknown): value is Alert {
  return isRecord(value) && typeof value.before === "string" && typeof value.subject === "string" && typeof value.after === "string";
}

function isCrumb(value: unknown): value is Crumb {
  return isRecord(value) && typeof value.name === "string" && typeof value.path === "string";
}

function isTabTitle(value: unknown): value is TabTitle {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    typeof value.title === "string" &&
    typeof value.locked === "boolean" &&
    (value.kind === null || REMOTE_KINDS.includes(value.kind as string))
  );
}

function isTabView(value: unknown): value is TabView {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    typeof value.path === "string" &&
    typeof value.drive === "string" &&
    Array.isArray(value.crumbs) &&
    value.crumbs.every(isCrumb) &&
    isNullableString(value.free) &&
    isNullableString(value.archive) &&
    isSort(value.sort) &&
    (value.view === "details" || value.view === "icons") &&
    typeof value.editing === "boolean" &&
    typeof value.canBack === "boolean" &&
    typeof value.canForward === "boolean" &&
    typeof value.canParent === "boolean" &&
    typeof value.parentRow === "boolean" &&
    isCount(value.rowCount) &&
    isCount(value.cursor) &&
    isNullableString(value.cursorName) &&
    isCount(value.generation) &&
    (value.listing === "reading" || value.listing === "ready" || value.listing === "failed") &&
    isCount(value.received) &&
    typeof value.empty === "boolean" &&
    isCount(value.marked) &&
    typeof value.summary === "string" &&
    isNullableString(value.filter) &&
    typeof value.favorite === "boolean" &&
    (value.alert === null || isAlert(value.alert)) &&
    isNullableString(value.retry) &&
    Array.isArray(value.history) &&
    value.history.every(isHistoryPlace) &&
    (value.rename === null || isRename(value.rename)) &&
    (value.results === null || isResultsTab(value.results)) &&
    (value.flat === null || isFlatTab(value.flat)) &&
    (value.git === undefined || isGitLine(value.git)) &&
    (value.groupBy === undefined || isGroupBy(value.groupBy))
  );
}

const FILE_STATES: readonly string[] = ["modified", "added", "deleted", "renamed", "untracked", "ignored", "conflicted"];

/** A row's Git state (lot 8, PR 30), `null` for a clean row. */
function isFileStateOrClean(value: unknown): value is FileState | null {
  return value === null || (typeof value === "string" && FILE_STATES.includes(value));
}

/** The pane line's Git part (lot 8, PR 30): the branch, or too slow. */
const GROUP_BYS: readonly string[] = ["none", "type", "date", "size", "tag", "git"];

function isGroupBy(value: unknown): value is GroupBy {
  return typeof value === "string" && GROUP_BYS.includes(value);
}

function isGitLine(value: unknown): value is GitLine {
  if (!isRecord(value)) return false;
  if (value.kind === "slow") return true;
  return value.kind === "branch" && typeof value.head === "string" && isCount(value.ahead) && isCount(value.behind);
}

/** A flat view: its gray line, its bar, the folders skipped, its empty state. */
function isFlatTab(value: unknown): value is FlatTab {
  return (
    isRecord(value) &&
    [value.root, value.title, value.status, value.hint].every((v) => typeof v === "string") &&
    typeof value.reading === "boolean" &&
    isNullableString(value.skipped) &&
    Array.isArray(value.skippedFolders) &&
    value.skippedFolders.every((f) => isRecord(f) && typeof f.path === "string" && typeof f.reason === "string") &&
    (value.empty === null || (isRecord(value.empty) && typeof value.empty.title === "string" && typeof value.empty.text === "string"))
  );
}

/** A results tab: its line, status, bar and gray line. */
function isResultsTab(value: unknown): value is ResultsTab {
  return (
    isRecord(value) &&
    typeof value.line === "string" &&
    typeof value.status === "string" &&
    typeof value.running === "boolean" &&
    isNullableString(value.excludedLine)
  );
}

const isFlag = (value: unknown) => typeof value === "boolean";

/** « Dans »: all the indexed drives, or folders. */
function isPlaces(value: unknown): boolean {
  if (!isRecord(value)) return false;
  if (value.kind === "indexed") return true;
  return value.kind === "folders" && Array.isArray(value.paths) && value.paths.every((p) => typeof p === "string");
}

/** « Contenu ». */
function isContentRule(value: unknown): boolean {
  return isRecord(value) && typeof value.text === "string" && isFlag(value.case) && isFlag(value.wholeWords) && isFlag(value.regex);
}

/** « Taille ». */
function isSizeRule(value: unknown): boolean {
  return isRecord(value) && (value.kind === "over" || value.kind === "under") && isCount(value.bytes);
}

/** « Modifié ». */
function isDateRule(value: unknown): boolean {
  if (!isRecord(value)) return false;
  if (value.kind === "since") return typeof value.ms === "number";
  return value.kind === "last" && isCount(value.count) && (value.unit === "days" || value.unit === "months");
}

/** An advanced search, as Alt F7's window fills it. */
function isAdvanced(value: unknown): value is Advanced {
  return (
    isRecord(value) &&
    typeof value.text === "string" &&
    isPlaces(value.places) &&
    (value.content === null || isContentRule(value.content)) &&
    (value.size === null || isSizeRule(value.size)) &&
    (value.modified === null || isDateRule(value.modified)) &&
    isFlag(value.subfolders) &&
    isFlag(value.inArchives) &&
    isFlag(value.hidden) &&
    isFlag(value.folders)
  );
}

/** Ctrl M's window (lot 8). */
const CASINGS: readonly string[] = ["same", "lower", "upper", "first"];
const isInteger = (value: unknown) => typeof value === "number" && Number.isInteger(value);
function isRenameMask(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.name === "string" &&
    typeof value.ext === "string" &&
    typeof value.find === "string" &&
    typeof value.replace === "string" &&
    isFlag(value.caseSensitive) &&
    isFlag(value.regex) &&
    typeof value.casing === "string" &&
    CASINGS.includes(value.casing) &&
    isInteger(value.start) &&
    isInteger(value.step) &&
    isCount(value.digits)
  );
}
function isMultiRename(value: unknown): boolean {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    isCount(value.version) &&
    isRenameMask(value.mask) &&
    typeof value.title === "string" &&
    isCount(value.count) &&
    isCount(value.refused) &&
    typeof value.summary === "string" &&
    typeof value.button === "string" &&
    isFlag(value.canRename)
  );
}

/** Ctrl Maj F5's window. */
const LINK_KINDS: readonly string[] = ["shortcut", "symbolic", "junction", "hard"];
const isLinkKind = (value: unknown) => typeof value === "string" && LINK_KINDS.includes(value);
const isLinkKindView = (value: unknown) =>
  isRecord(value) && isLinkKind(value.kind) && typeof value.name === "string" && typeof value.says === "string" && isNullableString(value.refusal);
const isLinkLine = (value: unknown) =>
  isRecord(value) && typeof value.from === "string" && typeof value.to === "string" && typeof value.refusal === "string";

const isPaletteLine = (value: unknown): boolean =>
  isRecord(value) &&
  isAction(value.action) &&
  typeof value.label === "string" &&
  typeof value.category === "string" &&
  typeof value.keys === "string" &&
  typeof value.off === "string";

function isPaletteView(value: unknown): boolean {
  return (
    isRecord(value) &&
    Array.isArray(value.lines) &&
    value.lines.every(isPaletteLine) &&
    Array.isArray(value.recent) &&
    value.recent.every(isCount) &&
    Array.isArray(value.programs) &&
    value.programs.every(isShortcut)
  );
}

const isProgram = (value: unknown): boolean =>
  isRecord(value) &&
  typeof value.name === "string" &&
  typeof value.program === "string" &&
  typeof value.give === "string" &&
  ["none", "folder", "marked", "both", "own"].includes(value.give) &&
  (value.line === undefined || typeof value.line === "string");

const isShortcut = (value: unknown): boolean =>
  isRecord(value) &&
  isCount(value.at) &&
  (value.kind === "function" ? isAction(value.action) : (value.kind === "program" || value.kind === "separator") && value.action === null) &&
  typeof value.name === "string" &&
  typeof value.does === "string" &&
  typeof value.off === "string" &&
  typeof value.missing === "boolean" &&
  isNullableString(value.icon);

const isShortcutFunction = (value: unknown): boolean =>
  isRecord(value) &&
  isAction(value.action) &&
  typeof value.label === "string" &&
  typeof value.category === "string" &&
  typeof value.there === "boolean";

function isShortcutWindow(value: unknown): boolean {
  if (!isRecord(value) || !isCount(value.id)) return false;
  if (value.kind === "missing") return isCount(value.at) && typeof value.name === "string" && typeof value.program === "string";
  return (
    value.kind === "form" &&
    (value.at === null || isCount(value.at)) &&
    (value.before === null || isCount(value.before)) &&
    (value.program === null || isProgram(value.program)) &&
    Array.isArray(value.functions) &&
    value.functions.every(isShortcutFunction)
  );
}

const isShortcuts = (value: unknown): boolean =>
  isRecord(value) &&
  typeof value.shown === "boolean" &&
  typeof value.names === "boolean" &&
  isCount(value.rev) &&
  Array.isArray(value.items) &&
  value.items.every(isShortcut) &&
  (value.window === null || isShortcutWindow(value.window));

function isLinkView(value: unknown): boolean {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    typeof value.title === "string" &&
    typeof value.dest === "string" &&
    isLinkKind(value.kind) &&
    Array.isArray(value.kinds) &&
    value.kinds.every(isLinkKindView) &&
    Array.isArray(value.lines) &&
    value.lines.every(isLinkLine) &&
    typeof value.summary === "string" &&
    typeof value.button === "string" &&
    isFlag(value.canCreate)
  );
}

/** Alt F7's window. */
const PLACE_KINDS: readonly string[] = ["indexed", "drive", "otherPane", "selection"];
const isPlaceChoice = (value: unknown) =>
  isRecord(value) &&
  typeof value.kind === "string" &&
  PLACE_KINDS.includes(value.kind) &&
  typeof value.text === "string" &&
  isNullableString(value.note);

function isAdvancedWindow(value: unknown): value is AdvancedWindow {
  return (
    isRecord(value) &&
    isAdvanced(value.rule) &&
    isFlag(value.filled) &&
    isFlag(value.content) &&
    isNullableString(value.placeError) &&
    isNullableString(value.contentError) &&
    isNullableString(value.dateError) &&
    Array.isArray(value.places) &&
    value.places.every(isPlaceChoice) &&
    Array.isArray(value.names) &&
    value.names.every((n) => typeof n === "string") &&
    typeof value.home === "string"
  );
}

/** « Comparer les dossiers » (lot 8). */
const SIGNS: readonly string[] = ["right", "left", "differs", "equal", "bin", "nothing"] satisfies Sign[];
const isSign = (value: unknown): value is Sign => typeof value === "string" && SIGNS.includes(value);
const isCompareChoices = (value: unknown) =>
  isRecord(value) && isFlag(value.subfolders) && isFlag(value.contents) && isFlag(value.ignoreDate) && isFlag(value.asymmetric);
const isCompareFilters = (value: unknown) =>
  isRecord(value) &&
  isFlag(value.right) &&
  isFlag(value.left) &&
  isFlag(value.differs) &&
  isFlag(value.equal) &&
  isFlag(value.bin) &&
  isFlag(value.bothSides) &&
  isFlag(value.oneSide);
const isCompareCounts = (value: unknown) =>
  isRecord(value) && isCount(value.right) && isCount(value.left) && isCount(value.differs) && isCount(value.equal) && isCount(value.bin);
const isCompareEnd = (value: unknown) =>
  isRecord(value) && isFlag(value.stopped) && isCount(value.unreadable) && isCount(value.linksNotEntered) && isCount(value.tooDeep);
const isSyncPart = (value: unknown): value is SyncPartView =>
  isRecord(value) && typeof value.label === "string" && isNullableString(value.extra) && isFlag(value.on) && isFlag(value.enabled);
const isSyncConfirm = (value: unknown): value is SyncConfirmView =>
  isRecord(value) &&
  isSyncPart(value.toRight) &&
  isSyncPart(value.toLeft) &&
  (value.bin === null || isSyncPart(value.bin)) &&
  isStrings(value.binPaths) &&
  isStrings(value.notes) &&
  isFlag(value.checking) &&
  typeof value.button === "string" &&
  isFlag(value.canGo);
const isCompareDownload = (value: unknown) =>
  isRecord(value) &&
  typeof value.lead === "string" &&
  typeof value.amount === "string" &&
  typeof value.warning === "string" &&
  typeof value.button === "string";
export function isCompareView(value: unknown): value is CompareView {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    isCount(value.version) &&
    typeof value.left === "string" &&
    typeof value.right === "string" &&
    isCompareChoices(value.options) &&
    isCompareFilters(value.filters) &&
    isCompareCounts(value.counts) &&
    isCount(value.shown) &&
    typeof value.note === "string" &&
    isNullableString(value.busy) &&
    isFlag(value.canSync) &&
    isNullableString(value.alert) &&
    (value.end === null || isCompareEnd(value.end)) &&
    isNullableString(value.endNote) &&
    isNullableString(value.said) &&
    (value.confirm === null || isSyncConfirm(value.confirm)) &&
    Array.isArray(value.info) &&
    value.info.every((line) => typeof line === "string") &&
    (value.download === null || isCompareDownload(value.download))
  );
}
const isCompareSide = (value: unknown) =>
  value === null ||
  (isRecord(value) && typeof value.name === "string" && isFlag(value.dir) && typeof value.size === "string" && typeof value.date === "string");
const isCompareLine = (value: unknown): value is CompareLineView =>
  isRecord(value) &&
  isCount(value.index) &&
  typeof value.folder === "string" &&
  isCompareSide(value.left) &&
  isCompareSide(value.right) &&
  isSign(value.base) &&
  isSign(value.way) &&
  isFlag(value.held) &&
  isNullableString(value.why) &&
  isFlag(value.fixed);
/** A slice of « Comparer les dossiers »'s lines (`compareLines`). */
export function isCompareLines(value: unknown): value is CompareLines {
  return (
    isRecord(value) &&
    isCount(value.version) &&
    isCount(value.start) &&
    isCount(value.total) &&
    Array.isArray(value.lines) &&
    value.lines.every(isCompareLine)
  );
}

/** « Comparer deux fichiers » (lot 8, PR 34). */
const isFileSide = (value: unknown): value is CompareFileSide =>
  isRecord(value) &&
  typeof value.path === "string" &&
  typeof value.name === "string" &&
  typeof value.size === "string" &&
  typeof value.date === "string" &&
  isNullableString(value.written) &&
  isFlag(value.readOnly) &&
  isFlag(value.onServer) &&
  isFlag(value.modified);
const isFilesVerdict = (value: unknown) =>
  isRecord(value) &&
  isNullableString(value.title) &&
  typeof value.text === "string" &&
  (value.why === null || value.why === "notText" || value.why === "tooBig") &&
  isNullableString(value.firstDifference);
const isFilesDownload = (value: unknown) =>
  isRecord(value) && typeof value.text === "string" && typeof value.amount === "string" && isCount(value.done) && isCount(value.total);
export function isCompareFilesView(value: unknown): value is CompareFilesView {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    isCount(value.version) &&
    typeof value.title === "string" &&
    isFileSide(value.left) &&
    isFileSide(value.right) &&
    (value.state === "reading" || value.state === "lines" || value.state === "verdict") &&
    isNullableString(value.counter) &&
    isCount(value.count) &&
    (value.current === null || isCount(value.current)) &&
    isNullableString(value.position) &&
    Array.isArray(value.starts) &&
    value.starts.every(isCount) &&
    isFlag(value.ignoreSpaces) &&
    (value.verdict === null || isFilesVerdict(value.verdict)) &&
    isFlag(value.fromCompare) &&
    isNullableString(value.serverNote) &&
    (value.download === null || isFilesDownload(value.download))
  );
}
const isFilesHalf = (value: unknown): value is CompareFilesHalf | null =>
  value === null ||
  (isRecord(value) &&
    isCount(value.number) &&
    typeof value.text === "string" &&
    Array.isArray(value.changed) &&
    value.changed.every((span) => Array.isArray(span) && span.length === 2 && span.every(isCount)));
const FILE_ROWS: readonly unknown[] = ["same", "left", "right", "changed"];
const isFilesRow = (value: unknown): value is CompareFilesRow =>
  isRecord(value) &&
  FILE_ROWS.includes(value.kind) &&
  isFilesHalf(value.left) &&
  isFilesHalf(value.right) &&
  (value.diff === null || isCount(value.diff));
/** A slice of « Comparer deux fichiers »'s rows (`compareFilesLines`). */
export function isCompareFilesLines(value: unknown): value is CompareFilesLines {
  return (
    isRecord(value) &&
    isCount(value.version) &&
    isCount(value.start) &&
    isCount(value.total) &&
    Array.isArray(value.rows) &&
    value.rows.every(isFilesRow)
  );
}

/**
 * What saving a side did (PR 34b).
 * @param value - The answer to `compare_files_save`.
 * @returns Whether it is a `CompareFilesSaved`.
 */
export function isCompareFilesSaved(value: unknown): value is CompareFilesSaved {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "saved":
    case "noRecycleBin":
      return true;
    case "changedOnDisk":
      return typeof value.at === "string";
    case "refused":
      return typeof value.reason === "string";
    default:
      return false;
  }
}

const isSelect = (value: unknown) => Array.isArray(value) && value.length === 2 && value.every(isCount);
const isStrings = (value: unknown) => Array.isArray(value) && value.every((s) => typeof s === "string");

function isRename(value: unknown): value is RenameView {
  return isRecord(value) && isCount(value.row) && typeof value.value === "string" && isSelect(value.select) && isNullableString(value.refusal);
}

const CARD_STATES: readonly unknown[] = ["running", "paused", "waiting", "asking", "done", "cancelled", "errors"];

function isFailure(value: unknown): boolean {
  return isRecord(value) && typeof value.name === "string" && typeof value.message === "string";
}

function isCard(value: unknown): value is OpCard {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    typeof value.title === "string" &&
    CARD_STATES.includes(value.state) &&
    isCount(value.percent) &&
    value.percent <= 100 &&
    typeof value.status === "string" &&
    typeof value.detail === "string" &&
    Array.isArray(value.errors) &&
    value.errors.every(isFailure) &&
    typeof value.close === "boolean" &&
    isNullableString(value.end) &&
    Array.isArray(value.actions) &&
    value.actions.every((a) => isRecord(a) && (a.kind === "sources" || a.kind === "olds") && typeof a.label === "string")
  );
}

function isCut(value: unknown): value is CutCard {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    typeof value.title === "string" &&
    typeof value.status === "string" &&
    isCount(value.percent) &&
    value.percent <= 100 &&
    typeof value.detail === "string" &&
    isNullableString(value.missing) &&
    isNullableString(value.resumeOff) &&
    isNullableString(value.refused)
  );
}

function isIndicator(value: unknown): value is Indicator {
  return (
    isRecord(value) &&
    isCount(value.percent) &&
    typeof value.percentText === "string" &&
    isNullableString(value.time) &&
    isNullableString(value.more) &&
    typeof value.label === "string"
  );
}

function isApprovalItems(value: unknown): value is ApprovalItem[] {
  return Array.isArray(value) && value.every((item) => isRecord(item) && typeof item.path === "string" && typeof item.folder === "boolean");
}

function isQuestion(value: unknown): value is QuestionView {
  if (!isRecord(value)) return false;
  // (the only question without an operation: Rust's `UnsentAbandon`)
  if (value.kind === "unsentAbandon")
    return (
      typeof value.id === "string" &&
      typeof value.title === "string" &&
      typeof value.text === "string" &&
      isNullableString(value.mono) &&
      typeof value.confirm === "string"
    );
  if (!isCount(value.op)) return false;
  if (value.kind === "delete") return isCount(value.count) && isApprovalItems(value.items);
  if (value.kind === "agentSync")
    return (
      typeof value.left === "string" &&
      typeof value.right === "string" &&
      Array.isArray(value.parts) &&
      value.parts.every(
        (part) =>
          isRecord(part) &&
          typeof part.label === "string" &&
          typeof part.what === "string" &&
          isApprovalItems(part.items) &&
          isCount(part.more) &&
          typeof part.lost === "boolean",
      ) &&
      Array.isArray(value.erased) &&
      value.erased.every((line) => typeof line === "string") &&
      typeof value.undoable === "boolean"
    );
  if (typeof value.text !== "string") return false;
  if (value.kind === "room" || value.kind === "streams") return true;
  if (value.kind === "replaceConfirm")
    return (
      typeof value.title === "string" &&
      Array.isArray(value.files) &&
      value.files.every((file) => typeof file === "string") &&
      isNullableString(value.more) &&
      typeof value.replace === "string" &&
      typeof value.keepBoth === "boolean" &&
      isNullableString(value.ask)
    );
  if (value.kind === "sendBack")
    return (
      (value.why === "changed" || value.why === "cannotKnow") &&
      typeof value.title === "string" &&
      isNullableString(value.note) &&
      typeof value.replace === "string" &&
      typeof value.freeName === "string"
    );
  return (
    value.kind === "conflict" &&
    isCount(value.at) &&
    typeof value.newLine === "string" &&
    typeof value.existingLine === "string" &&
    typeof value.canReplace === "boolean" &&
    isNullableString(value.replaceTip) &&
    typeof value.freeName === "string" &&
    isNullableString(value.forRest) &&
    isNullableString(value.refusal)
  );
}

function isOps(value: unknown): value is OpsView {
  return (
    isRecord(value) &&
    (value.window === "closed" || value.window === "open" || value.window === "minimized") &&
    typeof value.header === "string" &&
    Array.isArray(value.cards) &&
    value.cards.every(isCard) &&
    Array.isArray(value.waiting) &&
    value.waiting.every(isCard) &&
    isNullableString(value.waitingButton) &&
    Array.isArray(value.cut) &&
    value.cut.every(isCut) &&
    isNullableString(value.cutNote) &&
    (value.indicator === null || isIndicator(value.indicator)) &&
    (value.question === null || isQuestion(value.question)) &&
    (value.askedBy === undefined || typeof value.askedBy === "string") &&
    (value.askedFor === undefined || typeof value.askedFor === "string") &&
    typeof value.canUndo === "boolean" &&
    typeof value.canRedo === "boolean"
  );
}

const AGENT_ROW_STATES: readonly unknown[] = ["approval", "asking", "running", "waiting", "done", "undone", "stopped", "refused", "errors"];

const AGENT_OP_KINDS: readonly unknown[] = [
  "copy",
  "move",
  "duplicate",
  "recycle",
  "deletePermanently",
  "rename",
  "newFolder",
  "newFile",
  "link",
  "extract",
  "compress",
  "check",
  "undo",
];

function isAgentOp(value: unknown): boolean {
  return (
    isRecord(value) &&
    isCount(value.id) &&
    AGENT_OP_KINDS.includes(value.kind) &&
    typeof value.title === "string" &&
    typeof value.titleTip === "string" &&
    typeof value.action === "string" &&
    typeof value.actionTip === "string" &&
    isNullableString(value.from) &&
    isNullableString(value.to) &&
    (value.endedAt === null || isCount(value.endedAt)) &&
    AGENT_ROW_STATES.includes(value.state) &&
    typeof value.status === "string" &&
    (value.percent === null || (isCount(value.percent) && value.percent <= 100)) &&
    typeof value.detail === "string" &&
    typeof value.detailTip === "string" &&
    Array.isArray(value.errors) &&
    value.errors.every(isFailure) &&
    isCount(value.errorsMore) &&
    typeof value.canUndo === "boolean" &&
    typeof value.canShow === "boolean"
  );
}

const HARNESSES: readonly unknown[] = ["claude", "codex", "cursor", "omp"];

function isAgent(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.name === "string" &&
    typeof value.client === "string" &&
    (value.harness === null || HARNESSES.includes(value.harness)) &&
    (value.nth === null || (isCount(value.nth) && value.nth >= 2)) &&
    typeof value.display === "string" &&
    typeof value.connected === "boolean" &&
    Array.isArray(value.ops) &&
    value.ops.every(isAgentOp)
  );
}

function isAgents(value: unknown): value is AgentsView {
  return (
    isRecord(value) &&
    Array.isArray(value.agents) &&
    value.agents.every(isAgent) &&
    isCount(value.asking) &&
    isCount(value.running) &&
    typeof value.label === "string" &&
    (value.approval === null ||
      (isRecord(value.approval) &&
        isCount(value.approval.op) &&
        typeof value.approval.agent === "string" &&
        typeof value.approval.title === "string" &&
        isApprovalItems(value.approval.items) &&
        isCount(value.approval.more)))
  );
}

const DIALOG_KINDS: readonly unknown[] = [
  "copy",
  "move",
  "duplicate",
  "newFolder",
  "newFile",
  "recycle",
  "delete",
  "quit",
  "password",
  "account",
  "compress",
  "unpack",
];
const PACK_FORMATS: readonly unknown[] = ["zip", "sevenZ", "tarGz", "tarZst"];
const ON_CONFLICTS: readonly unknown[] = ["ask", "replace", "skip", "keepBoth"];

const isFlatCopy = (value: unknown): value is FlatCopyView =>
  isRecord(value) &&
  typeof value.keep === "boolean" &&
  typeof value.help === "string" &&
  Array.isArray(value.files) &&
  value.files.every((f) => isRecord(f) && typeof f.name === "string" && typeof f.folder === "string") &&
  isNullableString(value.more) &&
  isNullableString(value.twins) &&
  typeof value.undo === "string";

function isDialog(value: unknown): value is DialogView {
  return (
    isRecord(value) &&
    DIALOG_KINDS.includes(value.kind) &&
    typeof value.title === "string" &&
    typeof value.text === "string" &&
    (value.field === null || (isRecord(value.field) && typeof value.field.value === "string" && isSelect(value.field.select))) &&
    typeof value.secret === "boolean" &&
    (value.kind === "account"
      ? isRecord(value.account) &&
        typeof value.account.user === "string" &&
        typeof value.account.remember === "boolean" &&
        isAccountConflict(value.account.conflict)
      : value.account === null) &&
    isNullableString(value.busy) &&
    (value.onConflict === null || ON_CONFLICTS.includes(value.onConflict)) &&
    Array.isArray(value.formats) &&
    value.formats.every((f) => isRecord(f) && PACK_FORMATS.includes(f.format) && typeof f.label === "string") &&
    (value.format === null || PACK_FORMATS.includes(value.format)) &&
    isNullableString(value.refusal) &&
    typeof value.button === "string" &&
    typeof value.cancel === "string" &&
    typeof value.danger === "boolean" &&
    isNullableString(value.note) &&
    isStrings(value.names) &&
    (value.flat === null || isFlatCopy(value.flat)) &&
    typeof value.id === "number" &&
    typeof value.shown === "number"
  );
}

const isPair = (value: unknown, is: (v: unknown) => boolean) => Array.isArray(value) && value.length === 2 && value.every(is);

function isContent(value: unknown): value is Content {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "reading":
      return true;
    case "text":
      return isNullableString(value.note);
    case "image":
      return [value.width, value.height].every((v) => v === null || isCount(v));
    case "pdf":
      return Array.isArray(value.pages) && value.pages.every((page) => isPair(page, (v) => typeof v === "number"));
    case "info":
      return isNullableString(value.line);
    case "media":
      return typeof value.mime === "string" && typeof value.video === "boolean";
    case "failed":
      return typeof value.message === "string";
    default:
      return false;
  }
}

function isDiskUsage(value: unknown): value is DiskUsageView {
  return (
    isRecord(value) &&
    typeof value.path === "string" &&
    typeof value.running === "boolean" &&
    isCount(value.filesSoFar) &&
    isCount(value.total) &&
    isCount(value.files) &&
    isCount(value.folders) &&
    Array.isArray(value.rows) &&
    value.rows.every(isUsageRow) &&
    Array.isArray(value.cells) &&
    value.cells.every(isUsageCell) &&
    isCount(value.cursor) &&
    typeof value.keys === "boolean" &&
    typeof value.canGoUp === "boolean" &&
    isCount(value.unreadable) &&
    isCount(value.onlineOnly) &&
    typeof value.say === "string" &&
    typeof value.stopped === "boolean" &&
    typeof value.gone === "boolean"
  );
}

function isDuplicates(value: unknown): value is DuplicatesView {
  return (
    isRecord(value) &&
    typeof value.path === "string" &&
    isCount(value.min) &&
    typeof value.minText === "string" &&
    typeof value.running === "boolean" &&
    isCount(value.read) &&
    isCount(value.toRead) &&
    typeof value.readingText === "string" &&
    typeof value.cancelled === "boolean" &&
    Array.isArray(value.groups) &&
    value.groups.every(isDupGroup) &&
    typeof value.summary === "string" &&
    typeof value.skippedText === "string" &&
    typeof value.noneText === "string" &&
    typeof value.say === "string" &&
    typeof value.footer === "string" &&
    isCount(value.marked) &&
    isCount(value.markedBytes) &&
    isPair(value.cursor, isCount)
  );
}

function isDupGroup(value: unknown): value is DupGroupView {
  return (
    isRecord(value) &&
    typeof value.title === "string" &&
    typeof value.name === "string" &&
    isCount(value.size) &&
    isCount(value.wasted) &&
    Array.isArray(value.copies) &&
    value.copies.every(isDupCopy)
  );
}

function isDupCopy(value: unknown): value is DupCopyView {
  return (
    isRecord(value) &&
    typeof value.folder === "string" &&
    typeof value.path === "string" &&
    typeof value.date === "string" &&
    isInteger(value.modifiedMs) &&
    typeof value.marked === "boolean" &&
    typeof value.protected === "boolean" &&
    isCount(value.links)
  );
}

function isUsageRow(value: unknown): value is UsageRowView {
  return (
    isRecord(value) &&
    typeof value.name === "string" &&
    isCount(value.size) &&
    typeof value.share === "number" &&
    isCount(value.files) &&
    typeof value.dir === "boolean"
  );
}

function isUsageCell(value: unknown): value is UsageCellView {
  return (
    isRecord(value) &&
    (value.row === null || isCount(value.row)) &&
    isCount(value.rest) &&
    [value.x, value.y, value.w, value.h].every((n) => typeof n === "number")
  );
}

function isPreview(value: unknown): value is PreviewView {
  return (
    isRecord(value) &&
    isCount(value.token) &&
    typeof value.name === "string" &&
    typeof value.folder === "string" &&
    isContent(value.content) &&
    Array.isArray(value.facts) &&
    value.facts.every((fact) => isPair(fact, (v) => typeof v === "string")) &&
    typeof value.icon === "string"
  );
}

function isViewer(value: unknown): value is ViewerView {
  return (
    isRecord(value) &&
    isPreview(value.preview) &&
    isNullableString(value.position) &&
    typeof value.canPrevious === "boolean" &&
    typeof value.canNext === "boolean" &&
    typeof value.openLabel === "string"
  );
}

function isPane(value: unknown): value is PaneView {
  return (
    isRecord(value) &&
    Array.isArray(value.tabs) &&
    value.tabs.length > 0 &&
    value.tabs.every(isTabTitle) &&
    isCount(value.activeTab) &&
    value.activeTab < value.tabs.length &&
    isTabView(value.tab)
  );
}

function isDrive(value: unknown): value is DriveView {
  return (
    isRecord(value) &&
    typeof value.root === "string" &&
    typeof value.name === "string" &&
    isNullableString(value.free) &&
    (value.kind === "disk" || value.kind === "usb" || value.kind === "net" || value.kind === "wsl") &&
    typeof value.used === "number" &&
    typeof value.current === "boolean"
  );
}

const BARE_UPDATES: readonly unknown[] = ["idle", "checking", "upToDate", "failed"];
const VERSIONED_UPDATES: readonly unknown[] = ["downloading", "ready", "installing"];

function isUpdate(value: unknown): value is UpdateView {
  if (!isRecord(value)) return false;
  if (BARE_UPDATES.includes(value.state)) return true;
  return VERSIONED_UPDATES.includes(value.state) && typeof value.version === "string";
}

function isNotes(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.version === "string" &&
    Array.isArray(value.features) &&
    value.features.every(
      (f) => isRecord(f) && typeof f.id === "string" && isCount(f.seconds) && typeof f.title === "string" && typeof f.text === "string",
    )
  );
}

/** « Quoi de neuf »: the page open, or `null`, and the latest notes, or `null`. */
function isWhatsNew(value: unknown): boolean {
  if (!isRecord(value) || !(value.latest === null || isNotes(value.latest))) return false;
  const open = value.open;
  return (
    open === null ||
    (isRecord(open) && (open.from === null || typeof open.from === "string") && Array.isArray(open.notes) && open.notes.every(isNotes))
  );
}

/**
 * Whether `value` has the shape of a {@link Snapshot}.
 * @param value - The payload of a `hold://snapshot` event or of `get_snapshot`.
 * @returns `true` when the views can render it.
 */
export function isSnapshot(value: unknown): value is Snapshot {
  return (
    isRecord(value) &&
    Array.isArray(value.panes) &&
    value.panes.length > 0 &&
    value.panes.every(isPane) &&
    typeof value.split === "boolean" &&
    value.panes.length === (value.split ? 2 : 1) &&
    isCount(value.activePane) &&
    value.activePane < value.panes.length &&
    Array.isArray(value.drives) &&
    value.drives.every(isDrive) &&
    typeof value.showHidden === "boolean" &&
    Array.isArray(value.keymap) &&
    value.keymap.every(isBinding) &&
    isUpdate(value.update) &&
    isWhatsNew(value.whatsNew) &&
    typeof value.prompt === "string" &&
    (value.letters === "quickFilter" || value.letters === "commandLine" || value.letters === "quickJump") &&
    typeof value.functionBar === "boolean" &&
    Array.isArray(value.functionKeys) &&
    value.functionKeys.every(isFunctionKey) &&
    isShortcuts(value.shortcuts) &&
    Array.isArray(value.favorites) &&
    value.favorites.every(isFavorite) &&
    isConnections(value.connections) &&
    Array.isArray(value.offeredKinds) &&
    value.offeredKinds.every((k) => typeof k === "string" && REMOTE_KINDS.includes(k)) &&
    typeof value.connectionsSettings === "boolean" &&
    (value.keptOld === undefined || (Array.isArray(value.keptOld) && value.keptOld.every(isKeptOldGroup))) &&
    (value.unsent === undefined || (Array.isArray(value.unsent) && value.unsent.every(isUnsent))) &&
    isOps(value.ops) &&
    (value.agents === null || isAgents(value.agents)) &&
    (value.dialog === null || isDialog(value.dialog)) &&
    (value.preview === null || isPreview(value.preview)) &&
    (value.diskUsage === null || isDiskUsage(value.diskUsage)) &&
    (value.duplicates === null || isDuplicates(value.duplicates)) &&
    (value.viewer === null || isViewer(value.viewer)) &&
    (value.search === null || isSearch(value.search)) &&
    typeof value.indexTip === "string" &&
    (value.advanced === null || isAdvancedWindow(value.advanced)) &&
    (value.multiRename === null || isMultiRename(value.multiRename)) &&
    (value.palette === null || isPaletteView(value.palette)) &&
    (value.link === null || isLinkView(value.link)) &&
    (value.compare === null || isCompareView(value.compare)) &&
    (value.compareFiles === null || isCompareFilesView(value.compareFiles)) &&
    isSettings(value.settings) &&
    isTheme(value.theme) &&
    Array.isArray(value.fileColors) &&
    value.fileColors.every((c) => typeof c === "string") &&
    (value.copied === null || isCopied(value.copied)) &&
    isSidebar(value.sidebar)
  );
}

const SECTION_IDS = ["favorites", "folders", "drives", "recents", "connections"];
const FOLDER_IDS = ["desktop", "documents", "downloads", "pictures", "music", "videos"];

/** The sidebar: its settings (the known sections only), Windows' folders, the recents, the row lit. */
function isSidebar(value: unknown): boolean {
  if (!isRecord(value) || !isRecord(value.settings)) return false;
  const s = value.settings;
  return (
    typeof s.visible === "boolean" &&
    (s.side === "left" || s.side === "right") &&
    typeof s.width === "number" &&
    Array.isArray(s.sections) &&
    s.sections.every((x) => isRecord(x) && SECTION_IDS.includes(x.id as string) && typeof x.shown === "boolean" && typeof x.folded === "boolean") &&
    isRecord(s.folders) &&
    FOLDER_IDS.every((id) => typeof (s.folders as Record<string, unknown>)[id] === "boolean") &&
    (s.driveSpace === "gauge" || s.driveSpace === "number" || s.driveSpace === "none") &&
    [5, 10, 15].includes(s.recents as number) &&
    Array.isArray(value.folders) &&
    value.folders.every((f) => isRecord(f) && FOLDER_IDS.includes(f.id as string) && typeof f.name === "string" && typeof f.path === "string") &&
    Array.isArray(value.recents) &&
    value.recents.every((r) => isRecord(r) && typeof r.name === "string" && typeof r.path === "string") &&
    Array.isArray(value.connectionsFolded) &&
    value.connectionsFolded.every((f) => typeof f === "string") &&
    (value.lit === null || typeof value.lit === "string")
  );
}

/** A text the clipboard took. */
function isCopied(value: unknown): boolean {
  if (!isRecord(value) || !isCount(value.seq) || !isCount(value.tab) || !isRecord(value.what)) return false;
  const { kind, row } = value.what;
  return kind === "marked" || kind === "folder" || (kind === "row" && isCount(row));
}

/** What both windows wear (lot 6). */
function isTheme(value: unknown): boolean {
  return (
    isRecord(value) &&
    (value.theme === "auto" || value.theme === "light" || value.theme === "dark") &&
    isRecord(value.accent) &&
    typeof value.accent.kind === "string" &&
    [100, 125, 150, 175, 200].includes(value.uiScale as number)
  );
}

/** The settings: the file's state, the notes, the last change and the values (lot 6). */
function isSettings(value: unknown): boolean {
  return (
    isRecord(value) &&
    isRecord(value.file) &&
    typeof value.file.state === "string" &&
    (value.notSaved === null ||
      (isRecord(value.notSaved) &&
        typeof value.notSaved.kind === "string" &&
        (value.notSaved.code === null || typeof value.notSaved.code === "number") &&
        typeof value.notSaved.message === "string" &&
        typeof value.notSaved.path === "string")) &&
    Array.isArray(value.notes) &&
    value.notes.every((n) => isRecord(n) && typeof n.topic === "string" && typeof n.kind === "string" && typeof n.text === "string") &&
    (value.last === null ||
      (isRecord(value.last) && isRecord(value.last.change) && typeof value.last.seq === "number" && typeof value.last.undone === "boolean")) &&
    typeof value.agentsForRun === "boolean" &&
    isRecord(value.values) &&
    typeof value.values.showHidden === "boolean" &&
    typeof value.values.functionBar === "boolean" &&
    typeof value.values.shortcutBar === "boolean" &&
    typeof value.values.agents === "boolean" &&
    typeof value.values.commandHistory === "number" &&
    typeof value.values.theme === "string" &&
    isRecord(value.values.panes) &&
    isRecord(value.values.commandLine) &&
    isRecord(value.defaults) &&
    isRecord(value.defaults.commandLine) &&
    typeof value.open === "boolean" &&
    (value.berth === null || typeof value.berth === "string") &&
    (value.terminals === null || (isRecord(value.terminals) && Array.isArray(value.terminals.distros))) &&
    isRecord(value.notDefault) &&
    ["general", "display", "panes", "commandLine", "copies", "search", "archives", "viewer", "keys", "sidebar"].every(
      (k) => typeof (value.notDefault as Record<string, unknown>)[k] === "number",
    ) &&
    Array.isArray(value.favorites) &&
    value.favorites.every(isFavoriteRow) &&
    Array.isArray(value.drives) &&
    value.drives.every((d) => isRecord(d) && typeof d.letter === "string" && typeof d.indexed === "boolean") &&
    (value.keys === null ||
      (isRecord(value.keys) &&
        typeof value.keys.scheme === "string" &&
        typeof value.keys.changes === "number" &&
        Array.isArray(value.keys.rows) &&
        value.keys.rows.every((r) => isRecord(r) && typeof r.label === "string" && Array.isArray(r.cells)) &&
        Array.isArray(value.keys.categories))) &&
    (value.go === null || isSettingsGo(value.go))
  );
}

/** Where the Settings window is asked to go: a sequence number and a new connection, the list, or one connection. */
function isSettingsGo(value: unknown): boolean {
  if (!isRecord(value) || typeof value.seq !== "number" || !isRecord(value.to)) return false;
  const to = value.to;
  return to.kind === "new" || to.kind === "list" || (to.kind === "connection" && typeof to.id === "string");
}

/** A row of Paramètres › Favoris: its address, name and, for a group, its rows. */
function isFavoriteRow(value: unknown): boolean {
  return (
    isRecord(value) &&
    Array.isArray(value.at) &&
    value.at.every((i) => typeof i === "number") &&
    typeof value.name === "string" &&
    (value.items === null || (Array.isArray(value.items) && value.items.every(isFavoriteRow)))
  );
}

/** A `[start, end)` pair of numbers: a coral part of a name, in UTF-16 units. */
const isSpan = (value: unknown) => Array.isArray(value) && value.length === 2 && value.every((n) => typeof n === "number");

/** A row of « Rechercher partout »: its name, coral parts and folder drawn as they come. */
function isSearchRow(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.name === "string" &&
    Array.isArray(value.highlight) &&
    value.highlight.every(isSpan) &&
    typeof value.folder === "string" &&
    typeof value.isDir === "boolean" &&
    typeof value.icon === "string"
  );
}

/** A `[key, text]` pair of the list's footer. */
const isFooterKey = (value: unknown) => Array.isArray(value) && value.length === 2 && value.every((t) => typeof t === "string");

/** « Rechercher partout »: the fields the views cannot do without (the rest is typed in `snapshot.ts`). */
function isSearch(value: unknown): value is SearchView {
  return (
    isRecord(value) &&
    typeof value.open === "boolean" &&
    typeof value.text === "string" &&
    Array.isArray(value.rows) &&
    value.rows.every(isSearchRow) &&
    typeof value.first === "number" &&
    typeof value.total === "number" &&
    (value.chosen === null || typeof value.chosen === "number") &&
    Array.isArray(value.history) &&
    typeof value.indexLine === "string" &&
    (value.footer === null || (Array.isArray(value.footer) && value.footer.every(isFooterKey))) &&
    isNullableString(value.contentToo) &&
    isRecord(value.scope) &&
    typeof value.scope.everywhere === "boolean" &&
    typeof value.scope.label === "string" &&
    isNullableString(value.scope.path)
  );
}

const ROW_KINDS: readonly string[] = ["up", "root", "dir", "file", "group"];

function isRow(value: unknown): value is Row {
  return (
    Array.isArray(value) &&
    value.length === 9 &&
    value.slice(0, 4).every((cell) => typeof cell === "string") &&
    typeof value[4] === "string" &&
    ROW_KINDS.includes(value[4]) &&
    isNullableString(value[5]) &&
    isCount(value[6]) &&
    isNullableString(value[7]) &&
    (value[8] === null || isCount(value[8]))
  );
}

const TAG_COLORS: readonly unknown[] = ["red", "orange", "yellow", "green", "blue", "purple"];

/**
 * Whether `value` is a {@link TagColor}.
 * @param value - What Rust sent.
 * @returns Whether it is one of the six colours.
 */
const isTagColor = (value: unknown): value is TagColor => TAG_COLORS.includes(value);

/**
 * Whether `value` has the shape of a {@link RowsPage}.
 * @param value - The answer of the `rows` command.
 * @returns `true` when the list can draw it.
 */
export function isRowsPage(value: unknown): value is RowsPage {
  return (
    isRecord(value) &&
    isCount(value.generation) &&
    isCount(value.start) &&
    Array.isArray(value.rows) &&
    value.rows.every(isRow) &&
    (value.folders === undefined ||
      (Array.isArray(value.folders) && value.folders.length === value.rows.length && value.folders.every(isFooterKey))) &&
    (value.tags === undefined ||
      (Array.isArray(value.tags) && value.tags.length === value.rows.length && value.tags.every((t) => Array.isArray(t) && t.every(isTagColor)))) &&
    (value.git === undefined || (Array.isArray(value.git) && value.git.length === value.rows.length && value.git.every(isFileStateOrClean)))
  );
}

/** An SMB account window's conflict, or `null`. */
function isAccountConflict(value: unknown): boolean {
  if (value === null) return true;
  if (!isRecord(value)) return false;
  if (value.kind === "hold") return typeof value.user === "string";
  return value.kind === "other" && (value.drive === null || typeof value.drive === "string");
}
