import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import { useCopyFlash } from "./lib/copyFlash";
import { readableColor, useWornTheme } from "./lib/fileColors";
import { diskUsageOpen, intents, opsWindow, paletteClose, shortcutRun, tagsShow } from "./lib/ipc";
import { installKeyboard, matchKey, pressOf, type CommandLineKeys, type JumpKey, type ViewKeys } from "./lib/keyboard";
import type { Steer } from "./lib/followCursor";
import { menuKey } from "./lib/contextMenu";
import { installMouseNav } from "./lib/mouseNav";
import { send } from "./lib/send";
import type { Action, Letters, TabId, TabView } from "./lib/snapshot";
import { useSnapshot } from "./lib/useSnapshot";
import { useRootAccent } from "./lib/accent";
import { useRootTheme } from "./lib/theme";
import { CommandLine } from "./views/CommandLine";
import { AdvancedSearch } from "./views/AdvancedSearch";
import { AgentApproval } from "./views/AgentApproval";
import { AgentSync } from "./views/AgentSync";
import { shownName } from "./views/agentLogos";
import { AgentsPanel } from "./views/AgentsPanel";
import { AccountDialog } from "./views/AccountDialog";
import { RemoteQuestionDialog } from "./views/RemoteQuestionDialog";
import { SendBackDialog } from "./views/SendBackDialog";
import { ReplaceConfirmDialog } from "./views/ReplaceConfirmDialog";
import { UnsentAbandonDialog } from "./settings/unsent";
import { ConflictDialog } from "./views/ConflictDialog";
import { CopiesWindow } from "./views/CopiesWindow";
import { DragDrop } from "./views/DragDrop";
import { FunctionBar } from "./views/FunctionBar";
import { Summary } from "./views/Summary";
import { useMedia } from "./lib/useNarrow";
import { MaskDialog } from "./views/MaskDialog";
import { CompareDialog } from "./views/CompareDialog";
import { CompareFilesDialog } from "./views/CompareFilesDialog";
import { LinkDialog } from "./views/LinkDialog";
import { MultiRenameDialog } from "./views/MultiRenameDialog";
import { OpDialog, RoomDialog, StreamsDialog } from "./views/OpDialog";
import { Pane } from "./views/Pane";
import { CommandPalette } from "./views/CommandPalette";
import { DiskUsagePane } from "./views/DiskUsagePane";
import type { OpenItem } from "./views/UsageMenu";
import { PreviewPane, type PreviewPaneHandle } from "./views/PreviewPane";
import type { JumpMode } from "./views/QuickJump";
import type { SearchFieldHandle } from "./views/SearchField";
import { ShortcutBar } from "./views/ShortcutBar";
import { ShortcutWindows } from "./views/ShortcutWindows";
import { Sidebar } from "./views/Sidebar";
import { TitleBar } from "./views/TitleBar";
import { Viewer, type ViewerHandle } from "./views/Viewer";
import { WhatsNew } from "./views/WhatsNew";
import { version } from "../package.json";

/**
 * A name or a path as the command line writes it: between quotes when it has a space.
 * @param text - `Mes notes.md`, `D:\Projets\berth`.
 * @returns The text, quoted if it needs it.
 */
const quoted = (text: string) => (text.includes(" ") ? `"${text}"` : text);

/**
 * `name` in the folder `dir`, as Rust's `path::join` writes it.
 * @param dir - `D:\Projets` or a root, `D:\`.
 * @param name - An entry of it.
 * @returns `D:\Projets\name`.
 */
const joined = (dir: string, name: string) => `${dir.replace(/\\+$/, "")}\\${name}`;

/** The badge while it shows: its pane, the tab and folder it works in (another one closes it), the text typed, the quick jump or the quick filter. */
interface Jump {
  pane: number;
  tab: TabId;
  path: string;
  text: string;
  mode: JumpMode;
}

/** The window's height under which the panes' status lines fold into the command line (spec 0.8.1). */
const LOW = "(height < 480px)";
/** The window's width under which the sidebar leaves the panes their room, and opens over them (spec, « Fenêtre étroite »). */
const NARROW_BAR = "(width < 800px)";
/** The actions of the command line: none while it is hidden. */
const LINE_ACTIONS: readonly unknown[] = [
  "commandLine",
  "insertName",
  "insertPath",
  "insertPanePath",
  "commandHistory",
  "complete",
  "clearLine",
] satisfies Action[];

/**
 * Where the letters typed in a pane go. Sent to the command line while it is hidden, they go to the quick filter, as
 * by default (owner's decision A, 2026-12-24); they go to the line again as it comes back.
 * @param letters - The setting.
 * @param lineShown - Whether the command line is shown.
 * @returns The letters' place.
 */
export function lettersFor(letters: Letters, lineShown: boolean): Letters {
  return letters === "commandLine" && !lineShown ? "quickFilter" : letters;
}

/**
 * Root view of Hold's window: the title bar; the bench with its one or two panes, side by side
 * in equal parts (the drives are a popup of a pane, Alt F1 and Alt F2, and so are the favourites,
 * Ctrl D), and the command line under
 * them; the function key bar; the mask dialog over them (Num+, Num-). The theme is the snapshot's
 * (`Snapshot.theme`, set in Paramètres, lot 6). Keys go through the snapshot's key table to
 * Rust; the WebView's own keys never act. The command line's text stays here until Entrée
 * (`run_command`), Tab (`complete`) or a command of its history. The history popup (Alt ↓) hangs
 * under a pane's path line; the text of the quick jump and of the quick filter (one badge, two
 * modes, Ctrl S between them) stays here too, Rust moving the cursor (`quick_jump`) or filtering
 * the list (`quick_filter`), and a folder change, a click or a key not its own closes it (the
 * filter stays: Échap takes it away). The operations' windows are Rust's: the one open
 * (`dialog`: Copier, Supprimer…), the question asked (a conflict, the room, extra data lost), the copies window
 * and its indicator in the title bar (`ops`). The quick view (Ctrl Q) is drawn in the place of the
 * inactive pane, or at the right of the only one, and Tab gives it the keyboard; the viewer (F3)
 * is over everything but the operations' windows, and nothing reaches the panes while it is open.
 * The « Agents » panel (its indicator, Ctrl Maj J) is open or closed here alone; its questions are
 * among the operations' ones. « Quoi de neuf » (`whatsNew.open`, after an update) is over the panes and the title bar, and
 * under any window or question: it waits for one open at start to close, and stays drawn under those that come later.
 * Hold's key to quit acts from it.
 * @returns The window's content.
 */
export function App() {
  const snapshot = useSnapshot();
  // the colour rules' colours, darkened in the light theme until they read on the pane (spec, « Couleurs »)
  const worn = useWornTheme();
  const fileColors = snapshot?.fileColors;
  const colors = useMemo(() => (fileColors ?? []).map((c) => readableColor(c, worn)), [fileColors, worn]);
  const flash = useCopyFlash(snapshot);
  useRootTheme(snapshot?.theme.theme);
  useRootAccent(snapshot?.theme.accent);
  // the active list's page and the grid's line, for PgUp, PgDn, ↑ and ↓
  const layout = useRef({ pageRows: 1, columns: 1 });
  // every key or click sent: the list scrolls to the cursor after one (useFollowCursor)
  const [steer] = useState<Steer>(() => ({ current: 0, places: new Map() }));
  const keymap = useRef(snapshot?.keymap ?? []);
  const paneCount = useRef(1);
  const activePane = useRef(0);
  const letters = useRef<Letters>("quickFilter");
  // the active pane's tab, for the mask dialog and the command line's insertions
  const activeView = useRef<TabView | null>(null);
  // the quick view and the viewer; an operation's window may be over the viewer
  const quickView = useRef<PreviewPaneHandle>(null);
  const viewer = useRef<ViewerHandle>(null);
  const viewing = useRef(false);
  // the measure has the keyboard (Tab, decision 70): no character goes to the command line (decision 71)
  const usageKeys = useRef(false);
  const coveredNow = useRef(false);
  // each pane's tab shown, for the mouse's side buttons
  const paneTabs = useRef<TabId[]>([]);
  // « Rechercher partout » (Ctrl F)
  const searchField = useRef<SearchFieldHandle>(null);
  // Paramètres › Ligne de commande: hidden, the line is neither drawn nor reached by its keys
  const lineShown = snapshot?.settings.values.commandLine.visible ?? true;
  const lineOn = useRef(true);
  // what a remote session asks (« Se connecter à vps-prod », a host's key, Ctrl Maj F with copies): its window
  const asking = snapshot?.connections.sessions.find((session) => session.question !== null) ?? null;
  const windowOpen =
    snapshot !== null &&
    (snapshot.dialog !== null ||
      asking !== null ||
      snapshot.ops.question !== null ||
      snapshot.advanced !== null ||
      snapshot.multiRename !== null ||
      snapshot.link !== null ||
      snapshot.shortcuts.window !== null ||
      // (F3 in « Comparer les dossiers »: the viewer above it has the keyboard)
      (snapshot.compare !== null && snapshot.viewer === null) ||
      snapshot.compareFiles !== null);
  // « Quoi de neuf », open at start: it covers the panes too, under any of those windows
  const news = snapshot?.whatsNew.open ?? null;
  const covered = windowOpen || news !== null;
  // the mask dialog: « Marquer » (true) or « Démarquer » (false), on the active tab then
  const [maskOn, setMaskOn] = useState<{ mark: boolean; tab: number } | null>(null);
  // « Quoi de neuf » is drawn once nothing is in front of it, then until it closes: its clip and its place are kept
  const [newsDrawn, setNewsDrawn] = useState(false);
  if (newsDrawn ? news === null : news !== null && !windowOpen && maskOn === null) setNewsDrawn(!newsDrawn);
  // (at the commit, before the browser hands over a key: a key pressed as the first snapshot
  // shows is read with its table)
  useLayoutEffect(() => {
    keymap.current = snapshot?.keymap ?? [];
    paneCount.current = snapshot?.panes.length ?? 1;
    activePane.current = snapshot?.activePane ?? 0;
    letters.current = lettersFor(snapshot?.letters ?? "quickFilter", lineShown);
    lineOn.current = lineShown;
    activeView.current = snapshot ? (snapshot.panes[snapshot.activePane]?.tab ?? null) : null;
    paneTabs.current = snapshot?.panes.map((pane) => pane.tab.id) ?? [];
    viewing.current = !!snapshot?.viewer;
    usageKeys.current = snapshot?.diskUsage?.keys ?? false;
    coveredNow.current = covered || maskOn !== null || (snapshot?.palette ?? null) !== null;
  }, [snapshot, covered, maskOn, lineShown]);
  // (a window over everything, a question of the copies, keeps its keys: the field lets go)
  useLayoutEffect(() => {
    if (covered) searchField.current?.leave();
  }, [covered]);
  // (a closed tab's place is of no use)
  useLayoutEffect(() => {
    if (!snapshot || !steer.places?.size) return;
    const open = new Set(snapshot.panes.flatMap((pane) => pane.tabs.map((tab) => tab.id)));
    for (const tab of steer.places.keys()) if (!open.has(tab)) steer.places.delete(tab);
  }, [snapshot, steer]);
  // the pane whose drives popup is open (Alt F1, Alt F2, the drive's chip)
  const [drivesOn, setDrivesOn] = useState<number | null>(null);
  // the pane whose favourites menu is open (Ctrl D, the star)
  const [favoritesOn, setFavoritesOn] = useState<number | null>(null);
  // the pane whose history popup is open (Alt ↓)
  const [foldersOn, setFoldersOn] = useState<number | null>(null);
  const showDrives = useCallback((pane: number | null) => {
    setDrivesOn(pane);
    if (pane !== null) {
      setFavoritesOn(null);
      setFoldersOn(null);
    }
  }, []);
  const showFavorites = useCallback((pane: number | null) => {
    setFavoritesOn(pane);
    if (pane !== null) {
      setDrivesOn(null);
      setFoldersOn(null);
    }
  }, []);
  const showFolders = useCallback((pane: number | null) => {
    setFoldersOn(pane);
    if (pane !== null) {
      setDrivesOn(null);
      setFavoritesOn(null);
    }
  }, []);
  // the key that opens the history closes it (Alt ↓ by default)
  const closesFolders = useCallback((event: KeyboardEvent) => matchKey(keymap.current, pressOf(event)) === "history", []);
  // the key that opens the favourites closes them (Ctrl D by default)
  const closesFavorites = useCallback((event: KeyboardEvent) => matchKey(keymap.current, pressOf(event)) === "favorites", []);
  // the « Agents » panel, and whether a key opened it; none until an agent came
  const [agentsOn, setAgentsOn] = useState<{ byKey: boolean } | null>(null);
  const agents = snapshot?.agents ?? null;
  if (agentsOn && !agents) setAgentsOn(null);
  const canOpenAgents = useRef(false);
  const copiesOpen = useRef(false);
  useLayoutEffect(() => {
    canOpenAgents.current = agents !== null;
    copiesOpen.current = snapshot?.ops.window === "open";
  }, [agents, snapshot]);
  const openAgents = useCallback((byKey: boolean) => {
    if (!canOpenAgents.current) return;
    setDrivesOn(null);
    setFavoritesOn(null);
    setFoldersOn(null);
    setAgentsOn({ byKey });
    // (both windows are at the right: one at a time)
    if (copiesOpen.current) send("ops_window", opsWindow("minimized"));
  }, []);
  // (the keyboard goes back to the panes with what had it; the indicator lets it go)
  const closeAgents = useCallback(() => {
    setAgentsOn(null);
    const has = document.activeElement;
    if (has instanceof HTMLElement && has.closest(".hold-agents, .hold-agents-chip")) has.blur();
  }, []);
  const closesAgents = useCallback((event: KeyboardEvent) => matchKey(keymap.current, pressOf(event)) === "showAgents", []);

  // ---- the sidebar ----
  // under 800 px it is not drawn beside the panes (its setting unchanged): the button opens it over them
  const narrowBar = useMedia(NARROW_BAR);
  const [over, setOver] = useState(false);
  if (over && !narrowBar) setOver(false);
  const sidebarOn = snapshot?.sidebar.settings.visible ?? false;
  const barNow = useRef({ narrow: narrowBar, on: sidebarOn });
  useLayoutEffect(() => {
    barNow.current = { narrow: narrowBar, on: sidebarOn };
  }, [narrowBar, sidebarOn]);
  // the button and Ctrl Maj B: the setting, or in a narrow window the bar over the panes (shown first if it was not)
  const toggleSidebar = useCallback(() => {
    const { narrow, on } = barNow.current;
    if (narrow && on) {
      setOver((o) => !o);
      return;
    }
    send("act", intents.act("toggleSidebar", layout.current.pageRows, layout.current.columns));
    if (narrow) setOver(true);
  }, []);
  const hideSidebar = useCallback(() => {
    setOver(false);
    if (barNow.current.on) send("act", intents.act("toggleSidebar", layout.current.pageRows, layout.current.columns));
  }, []);
  const closeOver = useCallback(() => setOver(false), []);
  // the rows carry their colour tags from now on (lot 8, decision 216: the view asks)
  useEffect(() => send("tags_show", tagsShow()), []);
  // over the panes, it closes with Échap and a press out of it
  useEffect(() => {
    if (!over) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || (event.target instanceof Element && event.target.closest('[role="menu"]'))) return;
      event.preventDefault();
      event.stopPropagation();
      setOver(false);
    };
    const onDown = (event: MouseEvent) => {
      if (event.target instanceof Element && !event.target.closest(".hold-side, [data-side-toggle]")) setOver(false);
    };
    window.addEventListener("keydown", onKey, true);
    document.addEventListener("mousedown", onDown, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      document.removeEventListener("mousedown", onDown, true);
    };
  }, [over]);

  // ---- the quick jump ----
  // (the ref answers the keys pressed before the next render)
  const [jump, setJumpShown] = useState<Jump | null>(null);
  const jumpNow = useRef<Jump | null>(null);
  const setJump = useCallback((next: Jump | null) => {
    jumpNow.current = next;
    setJumpShown(next);
  }, []);
  // the filter sent that no snapshot shows yet: the next letter goes after it, not after an older one
  const filterSent = useRef<{ tab: number; path: string; text: string } | null>(null);
  const filterTo = useCallback((on: Jump, text: string) => {
    filterSent.current = { tab: on.tab, path: on.path, text };
    return intents.quickFilter(on.tab, text);
  }, []);
  // the text of the badge in its mode: the cursor to the first name that starts with it, or the list filtered
  const sendText = useCallback(
    (now: Jump, text: string) => {
      if (now.mode === "filter") {
        steer.current++;
        send("quick_filter", filterTo(now, text));
      } else if (text) send("quick_jump", intents.quickJump(now.tab, text, "first"));
    },
    [filterTo, steer],
  );
  // a letter: it opens on the active pane's tab with it (the quick jump), or adds it
  const typeJump = useCallback(
    (letter: string) => {
      const tab = activeView.current;
      const now = jumpNow.current ?? (tab ? { pane: activePane.current, tab: tab.id, path: tab.path, text: "", mode: "jump" as const } : null);
      if (!now) return;
      const text = now.text + letter;
      setJump({ ...now, text });
      sendText(now, text);
    },
    [sendText, setJump],
  );
  // Ctrl S from the list: the badge in the quick filter's mode, on the tab's filter if it has one
  const openFilter = useCallback(() => {
    const tab = activeView.current;
    if (!tab) return;
    const sent = filterSent.current;
    const text = sent?.tab === tab.id && sent.path === tab.path ? sent.text : (tab.filter ?? "");
    setJump({ pane: activePane.current, tab: tab.id, path: tab.path, text, mode: "filter" });
  }, [setJump]);
  const jumpKey = useCallback(
    (key: JumpKey) => {
      const now = jumpNow.current;
      if (!now) return;
      const filtering = now.mode === "filter";
      switch (key) {
        case "erase": {
          const text = Array.from(now.text).slice(0, -1).join("");
          setJump({ ...now, text });
          // (an empty filter shows every name again)
          if (text !== now.text) sendText(now, text);
          return;
        }
        case "next":
        case "previous":
          steer.current++;
          // filtered, the list holds only the names that answer: the next row
          if (filtering) send("act", intents.act(key === "next" ? "down" : "up", layout.current.pageRows, layout.current.columns));
          else if (now.text) send("quick_jump", intents.quickJump(now.tab, now.text, key));
          return;
        case "escape":
          setJump(null);
          if (filtering) send("quick_filter", filterTo(now, ""));
          return;
        case "close":
          setJump(null);
          return;
        case "open": {
          setJump(null);
          steer.current++;
          send("act", intents.act("open", layout.current.pageRows, layout.current.columns));
          // (the filter goes once the entry is opened: the intents keep their order)
          if (filtering) send("quick_filter", filterTo(now, ""));
          return;
        }
        case "mode": {
          const next = { ...now, mode: filtering ? ("jump" as const) : ("filter" as const) };
          setJump(next);
          steer.current++;
          if (filtering) {
            send("quick_filter", filterTo(now, ""));
            if (now.text) send("quick_jump", intents.quickJump(now.tab, now.text, "first"));
          } else if (now.text) send("quick_filter", filterTo(now, now.text));
          return;
        }
      }
    },
    [filterTo, sendText, setJump, steer],
  );
  // (Rust shows the filter sent, or the tab is elsewhere)
  useEffect(() => {
    const sent = filterSent.current;
    if (!sent) return;
    const tab = snapshot?.panes.map((pane) => pane.tab).find((t) => t.id === sent.tab);
    if (!tab || tab.path !== sent.path || (tab.filter ?? "") === sent.text) filterSent.current = null;
  }, [snapshot]);
  // another folder, tab or pane closes it
  useEffect(() => {
    const now = jumpNow.current;
    if (!now) return;
    const tab = snapshot?.panes[now.pane]?.tab;
    if (snapshot?.activePane !== now.pane || tab?.id !== now.tab || tab.path !== now.path) setJump(null);
  }, [snapshot, setJump]);
  // a click anywhere closes it
  const jumping = jump !== null;
  useEffect(() => {
    if (!jumping) return;
    const close = () => setJump(null);
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [jumping, setJump]);

  // ---- the command line ----
  const [line, setLine] = useState("");
  const lineText = useRef("");
  const field = useRef<HTMLInputElement>(null);
  // where the caret goes once the text set is drawn
  const caret = useRef<number | null>(null);
  // « COMMANDES », open with its commands
  const [history, setHistory] = useState<string[] | null>(null);
  // a hidden line closes « COMMANDES »: it does not come back open with the line (review-qa C1)
  const [historyLine, setHistoryLine] = useState(lineShown);
  if (historyLine !== lineShown) {
    setHistoryLine(lineShown);
    if (!lineShown) setHistory(null);
  }
  // Tab's lines, and the one shown
  const cycle = useRef<{ lines: string[]; at: number } | null>(null);
  const setText = useCallback((text: string, at: number | null = text.length) => {
    lineText.current = text;
    caret.current = at;
    setLine(text);
  }, []);
  useLayoutEffect(() => {
    const at = caret.current;
    if (at !== null && field.current && document.activeElement === field.current) field.current.setSelectionRange(at, at);
    caret.current = null;
  }, [line]);
  const takeKeyboard = useCallback(() => field.current?.focus(), []);
  const leave = useCallback(() => field.current?.blur(), []);
  // puts `text` at the caret when the line has the keyboard, else at its end; the line takes the keyboard
  const insert = useCallback(
    (text: string) => {
      const now = lineText.current;
      const f = field.current;
      const focused = f !== null && document.activeElement === f;
      const start = focused ? (f.selectionStart ?? now.length) : now.length;
      const end = focused ? (f.selectionEnd ?? now.length) : now.length;
      takeKeyboard();
      setText(now.slice(0, start) + text + now.slice(end), start + text.length);
    },
    [setText, takeKeyboard],
  );
  const complete = useCallback(() => {
    const text = lineText.current;
    const c = cycle.current;
    if (c && c.lines[c.at] === text) {
      const at = (c.at + 1) % c.lines.length;
      cycle.current = { lines: c.lines, at };
      setText(c.lines[at]!);
      return;
    }
    intents
      .complete(text)
      .then((lines) => {
        // (the line changed meanwhile: Tab is for the text it was pressed on)
        if (lineText.current !== text || lines.length === 0) return;
        cycle.current = { lines, at: 0 };
        setText(lines[0]!);
      })
      .catch((error: unknown) => console.error("complete failed", error));
  }, [setText]);
  const submit = useCallback(() => {
    send("run_command", intents.runCommand(lineText.current));
    cycle.current = null;
    setText("");
    leave();
  }, [leave, setText]);
  const lineKeys = useRef<CommandLineKeys>({
    field: null,
    letters: "quickFilter",
    type: () => {},
    quickJump: () => {},
    quickFilter: () => {},
    jumping: false,
    jump: () => {},
    submit: () => {},
    leave: () => {},
  });
  useLayoutEffect(() => {
    lineKeys.current = {
      field: field.current,
      letters: letters.current,
      type: (text) => {
        takeKeyboard();
        setText(lineText.current + text);
      },
      quickJump: typeJump,
      quickFilter: (letter) => {
        openFilter();
        typeJump(letter);
      },
      // (read when the key comes, not when the line was drawn)
      get jumping() {
        return jumpNow.current !== null;
      },
      jump: jumpKey,
      submit,
      leave,
    };
  });

  const act = useCallback(
    (action: Action) => {
      if (!lineOn.current && LINE_ACTIONS.includes(action)) return;
      if (action === "drivesLeft" || action === "drivesRight") {
        // with one pane, both open on it
        showDrives(action === "drivesRight" && paneCount.current > 1 ? 1 : 0);
        // (Rust closes the quick view that hides that pane)
        send("act", intents.act(action, layout.current.pageRows, layout.current.columns));
        return;
      }
      if (action === "otherPane" && quickView.current) {
        quickView.current.focus();
        return;
      }
      if (action === "searchEverywhere") {
        // (the field tells Rust as it takes the cursor)
        searchField.current?.focus();
        return;
      }
      if (action === "searchLeave") {
        // (the field tells Rust as it loses it)
        searchField.current?.leave();
        return;
      }
      if (action === "showAgents") {
        openAgents(true);
        return;
      }
      if (action === "toggleSidebar") {
        toggleSidebar();
        return;
      }
      if (action === "favorites") {
        showFavorites(activePane.current);
        return;
      }
      if (action === "history") {
        showFolders(activePane.current);
        return;
      }
      if (typeof action === "object" && "quickJump" in action) {
        typeJump(action.quickJump.toLowerCase());
        return;
      }
      if (action === "commandLine") {
        takeKeyboard();
        return;
      }
      if (action === "quickFilter") {
        openFilter();
        return;
      }
      const tab = activeView.current;
      switch (action) {
        case "markMask":
        case "unmarkMask":
          if (tab) setMaskOn({ mark: action === "markMask", tab: tab.id });
          return;
        case "insertName":
        case "insertPath":
          if (tab?.cursorName) insert(`${quoted(action === "insertName" ? tab.cursorName : joined(tab.path, tab.cursorName))} `);
          return;
        case "insertPanePath":
          if (tab) insert(`${quoted(tab.path)} `);
          return;
        case "commandHistory":
          intents
            .commandHistory()
            .then((commands) => {
              // (an answer that comes while the line is hidden opens nothing)
              if (commands.length > 0 && lineOn.current) setHistory(commands);
            })
            .catch((error: unknown) => console.error("command_history failed", error));
          return;
        case "complete":
          complete();
          return;
        case "clearLine":
          cycle.current = null;
          setText("");
          leave();
          return;
        case "focusPreview":
          quickView.current?.leave();
          return;
        case "scrollPageUp":
        case "scrollPageDown":
        case "scrollTop":
        case "scrollBottom":
        case "zoomIn":
        case "zoomOut":
        case "zoomReset":
        case "mediaPlay":
        case "mediaBack":
        case "mediaForward":
        case "mediaMute":
          (viewer.current ?? quickView.current)?.run(action);
          return;
        case "contextMenu":
        case "tag":
        case "groupBy":
          // (the menu opens under the cursor's row: the view knows where it is drawn; « Étiquette » and « Regrouper
          // par » open their rows alone, lot 8)
          if (tab) {
            const pane = document.querySelectorAll(".hold-pane")[activePane.current];
            const list = pane?.querySelector('[role="listbox"]') ?? null;
            const at = action === "contextMenu" ? "selection" : action;
            menuKey(tab.id, tab.generation, list?.querySelector('[role="option"][aria-current="true"]') ?? null, list, at);
          }
          return;
      }
      steer.current++;
      send("act", intents.act(action, layout.current.pageRows, layout.current.columns));
    },
    [complete, insert, leave, openAgents, openFilter, setText, showDrives, showFavorites, showFolders, steer, takeKeyboard, toggleSidebar, typeJump],
  );
  // an action chosen in the palette (Ctrl K) runs once it is gone: a menu, a field or a window it opens then has the keyboard
  const chosen = useRef<Action | null>(null);
  const paletteOn = (snapshot?.palette ?? null) !== null;
  useEffect(() => {
    const action = chosen.current;
    if (paletteOn || action === null) return;
    chosen.current = null;
    // (from the list, « Donner le clavier à l'aperçu rapide » is what Tab does there)
    act(action === "focusPreview" ? "otherPane" : action);
  }, [paletteOn, act]);
  const closePalette = useCallback((ran: Action | null) => {
    chosen.current = ran;
    send("palette_close", paletteClose(ran));
  }, []);
  const onLayout = useCallback((pageRows: number, columns: number) => {
    layout.current = { pageRows, columns };
  }, []);
  // an item of the measure in the pane beside it, which scrolls to its cursor
  const openUsage = useCallback<OpenItem>(
    (item, newTab) => {
      steer.current++;
      send("disk_usage_open", diskUsageOpen(item, newTab));
    },
    [steer],
  );
  const released = useCallback(() => {
    // (nothing for the panes from the viewer, whose + is typed with Shift)
    if (!viewing.current) send("end_mark_run", intents.endMarkRun());
  }, []);
  useEffect(() => {
    const views = (): ViewKeys => ({
      viewer: viewing.current,
      covered: coveredNow.current,
      quick: quickView.current?.hasKeyboard() ?? false,
      media: viewing.current ? (viewer.current?.hasMedia() ?? false) : (quickView.current?.hasMedia() ?? false),
      usage: usageKeys.current,
      openUsage: () => openUsage({ kind: "cursor" }, false),
      tab: (back) => viewer.current?.tab(back),
      scroll: (dx, dy) => quickView.current?.scroll(dx, dy),
      selectAll: () => quickView.current?.selectAll(),
    });
    return installKeyboard(window, () => ({
      keymap: keymap.current,
      run: act,
      released,
      line: lineKeys.current,
      views: views(),
      search: { field: searchField.current?.field() ?? null },
    }));
  }, [act, openUsage, released]);
  // Hold can be quit from « Quoi de neuf », which comes back at the next start (the page keeps every other key)
  const quits = newsDrawn && !windowOpen;
  useEffect(() => {
    if (!quits) return;
    const onKey = (event: KeyboardEvent) => {
      if (matchKey(keymap.current, pressOf(event)) !== "quit") return;
      event.preventDefault();
      if (!event.repeat) act("quit");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [quits, act]);
  // the mouse's side buttons: back and forward in the pane under the pointer (decision 143)
  useEffect(
    () =>
      installMouseNav(document, () => ({
        blocked: viewing.current || coveredNow.current,
        run: (pane, action) => {
          const tab = paneTabs.current[pane];
          if (tab === undefined) return;
          // (Rust takes the intents in order: the pane is active when the action comes)
          if (pane !== activePane.current) send("tab_select", intents.tabSelect(tab));
          act(action);
        },
      })),
    [act],
  );
  const closeMask = useCallback(() => setMaskOn(null), []);
  const closeHistory = useCallback(() => {
    setHistory(null);
    takeKeyboard();
  }, [takeKeyboard]);
  const pick = useCallback(
    (command: string) => {
      setHistory(null);
      cycle.current = null;
      takeKeyboard();
      setText(command);
    },
    [setText, takeKeyboard],
  );
  const onLine = useCallback((text: string) => {
    lineText.current = text;
    setLine(text);
  }, []);
  const active = snapshot?.panes[snapshot.activePane];
  // under 480 px of height the panes' status lines fold into the command line (spec 0.8.1, « La hauteur »)
  const low = useMedia(LOW);
  // the agent whose question is on screen
  const askedBy = snapshot?.ops.askedBy;
  const asker = askedBy === undefined ? null : { name: shownName(agents?.agents, askedBy), does: snapshot?.ops.askedFor ?? "" };
  // (one key: the same view when it changes side)
  const quick = snapshot?.preview ? <PreviewPane key="preview" ref={quickView} preview={snapshot.preview} paused={snapshot.viewer !== null} /> : null;
  // the measure (Ctrl Maj U) takes the same place; never with the quick view (decision 72)
  const side =
    quick ??
    (snapshot?.diskUsage ? (
      <DiskUsagePane
        key="usage"
        view={snapshot.diskUsage}
        dups={snapshot.duplicates ?? null}
        side={snapshot.activePane === 0 ? "left" : "right"}
        open={openUsage}
      />
    ) : null);
  // decision 127: a click in the measure gives it the keyboard, as in the quick view; a click in
  // the other pane gives the keyboard back to it (Rust's Tab, decision 70, either way)
  const clickKeys = (event: PointerEvent) => {
    const usage = snapshot?.diskUsage;
    if (!usage || !(event.target instanceof Element)) return;
    const inUsage = event.target.closest(".l8-usage") !== null;
    if (inUsage !== usage.keys && (inUsage || event.target.closest(".hold-pane") !== null)) act("otherPane");
  };
  const barShown = sidebarOn && (!narrowBar || over);
  const barRight = snapshot?.sidebar.settings.side === "right";
  return (
    <div className={lineShown ? "hold-window" : "hold-window no-cmdline"}>
      <TitleBar
        update={snapshot?.update ?? { state: "idle" }}
        split={snapshot?.split ?? false}
        onSplit={() => act("twoPanes")}
        onSettings={() => act("settings")}
        indicator={snapshot?.ops.indicator ?? null}
        agents={agents}
        agentsOpen={agentsOn !== null}
        onAgents={() => (agentsOn ? closeAgents() : openAgents(false))}
        search={snapshot?.search ?? null}
        indexTip={snapshot?.indexTip ?? ""}
        searchRef={searchField}
        sidebar={snapshot ? { shown: barShown, right: barRight, onToggle: () => act("toggleSidebar") } : null}
      />
      {snapshot?.shortcuts.shown && <ShortcutBar view={snapshot.shortcuts} act={act} />}
      {/* the sidebar, at the left or the right of the panes and their command line; under 800 px, over them */}
      <div className={`hold-main${barRight ? " is-right" : ""}${narrowBar ? " is-over" : ""}`}>
        {snapshot && barShown && (
          <Sidebar
            view={snapshot.sidebar}
            favorites={snapshot.favorites}
            drives={snapshot.drives}
            tab={active?.tab.id ?? null}
            other={snapshot.split ? (snapshot.panes[1 - snapshot.activePane]?.tab.id ?? null) : null}
            onDone={closeOver}
            onHide={hideSidebar}
            onSettings={() => act("settings")}
            connections={snapshot.connections}
            offeredKinds={snapshot.offeredKinds}
            // (« + »: Paramètres › Connexions on a new connection, as « Nouvelle connexion… » of the drives' window)
            onNewConnection={() => send("settings_go_connections", intents.settingsGoConnections({ kind: "new" }))}
          />
        )}
        <div className="hold-body">
          <main className="hold-bench" onPointerDownCapture={clickKeys}>
            {snapshot?.panes.map((pane, i) =>
              side && i !== snapshot.activePane ? (
                side
              ) : (
                <Pane
                  key={i}
                  pane={pane}
                  name={i === 0 ? "Volet gauche" : "Volet droit"}
                  active={i === snapshot.activePane}
                  split={snapshot.split || side !== null}
                  twoPanes={snapshot.split && side === null}
                  drives={snapshot.drives}
                  connections={snapshot.connections}
                  offeredKinds={snapshot.offeredKinds}
                  connectionsSettings={snapshot.connectionsSettings}
                  index={i}
                  drivesOpen={drivesOn === i}
                  onDrives={(open) => showDrives(open ? i : null)}
                  favorites={snapshot.favorites}
                  favoritesOpen={favoritesOn === i}
                  onFavorites={(open) => showFavorites(open ? i : null)}
                  closesFavorites={closesFavorites}
                  foldersOpen={foldersOn === i}
                  onFolders={(open) => showFolders(open ? i : null)}
                  closesFolders={closesFolders}
                  quietAlert={snapshot.viewer !== null && i === snapshot.activePane}
                  jump={jump?.pane === i ? { text: jump.text, mode: jump.mode } : null}
                  columns={snapshot.settings.values.display.columns}
                  colors={colors}
                  flash={flash?.tab === pane.tab.id ? flash : null}
                  act={act}
                  onLayout={onLayout}
                  steer={steer}
                />
              ),
            )}
            {snapshot?.panes.length === 1 && side}
          </main>
          {snapshot && lineShown && (
            <CommandLine
              prompt={snapshot.prompt}
              value={line}
              onChange={onLine}
              fieldRef={field}
              history={history}
              onPick={pick}
              onHistoryClose={closeHistory}
              status={low && active ? <Summary tab={active.tab} className="hold-cmdline-status" /> : undefined}
            />
          )}
        </div>
      </div>
      {snapshot?.functionBar && <FunctionBar keys={snapshot.functionKeys} act={act} />}
      {/* (before the windows: each of them is drawn over it) */}
      {news && newsDrawn && (
        <WhatsNew
          notes={news.notes}
          {...(news.from !== null && { from: news.from })}
          installed={version}
          // (never the mask dialog: it is this window's own, and the page keeps its keys, Num+ and Num-)
          behind={windowOpen}
          onClose={(keep) => send("whats_new_close", intents.whatsNewClose(keep))}
        />
      )}
      {snapshot?.multiRename && <MultiRenameDialog key={snapshot.multiRename.id} view={snapshot.multiRename} />}
      {snapshot?.shortcuts.window && (
        <ShortcutWindows key={`shortcut:${snapshot.shortcuts.window.id}`} view={snapshot.shortcuts.window} rev={snapshot.shortcuts.rev} />
      )}
      {snapshot?.link && <LinkDialog key={snapshot.link.id} view={snapshot.link} />}
      {snapshot?.compare && (
        <CompareDialog
          key={snapshot.compare.id}
          view={snapshot.compare}
          under={snapshot.viewer !== null || snapshot.compareFiles !== null}
          covered={snapshot.compareFiles !== null}
        />
      )}
      {snapshot?.compareFiles && <CompareFilesDialog key={snapshot.compareFiles.id} view={snapshot.compareFiles} />}
      {snapshot?.palette && !covered && (
        <CommandPalette
          view={snapshot.palette}
          keymap={snapshot.keymap}
          tab={active?.tab ?? null}
          // (the command line's folder: a server's by its address, never `<sftp c1>`)
          place={snapshot.prompt.replace(/>$/, "")}
          onRun={closePalette}
          // (Rust closes the palette and launches it)
          onProgram={(program) => send("shortcut_run", shortcutRun(snapshot.shortcuts.rev, program.at))}
          onClose={() => closePalette(null)}
        />
      )}
      {maskOn && <MaskDialog key={`${maskOn.mark}`} tab={maskOn.tab} mark={maskOn.mark} onClose={closeMask} />}
      {snapshot && <CopiesWindow ops={snapshot.ops} />}
      {snapshot && <DragDrop />}
      {agents && agentsOn && (
        <AgentsPanel view={agents} byKey={agentsOn.byKey} covered={covered || maskOn !== null} closes={closesAgents} onClose={closeAgents} />
      )}
      {snapshot?.viewer && <Viewer ref={viewer} viewer={snapshot.viewer} alert={active?.tab.alert ?? null} covered={covered} />}
      {/* (another window starts from its own field; the same one keeps it when it says something else) */}
      {snapshot?.dialog?.account && (
        <AccountDialog
          key={snapshot.dialog.id}
          dialog={{ ...snapshot.dialog, account: snapshot.dialog.account }}
          behind={snapshot.ops.question !== null}
        />
      )}
      {asking?.question && (
        <RemoteQuestionDialog key={`${asking.id}:${asking.question.attempt}:${asking.question.kind}`} id={asking.id} question={asking.question} />
      )}
      {snapshot?.advanced && <AdvancedSearch window={snapshot.advanced} />}
      {snapshot?.dialog && !snapshot.dialog.account && (
        <OpDialog key={snapshot.dialog.id} dialog={snapshot.dialog} keymap={snapshot.keymap} behind={snapshot.ops.question !== null} />
      )}
      {snapshot?.ops.question?.kind === "conflict" && (
        <ConflictDialog key={`${snapshot.ops.question.op}:${snapshot.ops.question.at}`} question={snapshot.ops.question} agent={asker} />
      )}
      {snapshot?.ops.question?.kind === "sendBack" && <SendBackDialog key={snapshot.ops.question.op} question={snapshot.ops.question} />}
      {snapshot?.ops.question?.kind === "replaceConfirm" && <ReplaceConfirmDialog key={snapshot.ops.question.op} question={snapshot.ops.question} />}
      {snapshot?.ops.question?.kind === "room" && <RoomDialog key={snapshot.ops.question.op} question={snapshot.ops.question} agent={asker} />}
      {snapshot?.ops.question?.kind === "streams" && <StreamsDialog key={snapshot.ops.question.op} question={snapshot.ops.question} />}
      {/* « Abandonner… » is asked from Paramètres, but the question is the one this window counts as covering it:
          it is shown here too, so its keys are never dead behind nothing; an answer in either window closes both */}
      {snapshot?.ops.question?.kind === "unsentAbandon" && <UnsentAbandonDialog key={snapshot.ops.question.id} question={snapshot.ops.question} />}
      {snapshot?.ops.question?.kind === "delete" && agents?.approval?.op === snapshot.ops.question.op && (
        <AgentApproval
          key={agents.approval.op}
          approval={agents.approval}
          items={snapshot.ops.question.items}
          face={agents.agents.find((a) => a.name === agents.approval?.agent)}
        />
      )}
      {snapshot?.ops.question?.kind === "agentSync" && agents?.approval?.op === snapshot.ops.question.op && (
        <AgentSync
          key={agents.approval.op}
          approval={agents.approval}
          question={snapshot.ops.question}
          face={agents.agents.find((a) => a.name === agents.approval?.agent)}
        />
      )}
    </div>
  );
}
