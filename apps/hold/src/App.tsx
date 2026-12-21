import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { intents } from "./lib/ipc";
import { installKeyboard, matchKey, pressOf, type CommandLineKeys } from "./lib/keyboard";
import { send } from "./lib/send";
import type { Action, Letters, TabView } from "./lib/snapshot";
import { useSnapshot } from "./lib/useSnapshot";
import { useRootTheme } from "./lib/theme";
import { CommandLine } from "./views/CommandLine";
import { FunctionBar } from "./views/FunctionBar";
import { MaskDialog } from "./views/MaskDialog";
import { Pane } from "./views/Pane";
import { TitleBar } from "./views/TitleBar";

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

/**
 * Root view of Hold's window: the title bar; the bench with its one or two panes, side by side
 * in equal parts (the drives are a popup of a pane, Alt F1 and Alt F2, and so are the favourites,
 * Ctrl D), and the command line under
 * them; the function key bar; the mask dialog over them (Num+, Num-). The theme follows Windows'
 * (the Theme setting arrives with Paramètres, lot 6). Keys go through the snapshot's key table to
 * Rust; the WebView's own keys never act. The command line's text stays here until Entrée
 * (`run_command`), Tab (`complete`) or a command of its history.
 * @returns The window's content.
 */
export function App() {
  useRootTheme(undefined);
  const snapshot = useSnapshot();
  // the active list's page and the grid's line, for PgUp, PgDn, ↑ and ↓
  const layout = useRef({ pageRows: 1, columns: 1 });
  // every key or click sent: the list scrolls to the cursor after one (useFollowCursor)
  const steer = useRef(0);
  const keymap = useRef(snapshot?.keymap ?? []);
  const paneCount = useRef(1);
  const activePane = useRef(0);
  const letters = useRef<Letters>("commandLine");
  // the active pane's tab, for the mask dialog and the command line's insertions
  const activeView = useRef<TabView | null>(null);
  // (at the commit, before the browser hands over a key: a key pressed as the first snapshot
  // shows is read with its table)
  useLayoutEffect(() => {
    keymap.current = snapshot?.keymap ?? [];
    paneCount.current = snapshot?.panes.length ?? 1;
    activePane.current = snapshot?.activePane ?? 0;
    letters.current = snapshot?.letters ?? "commandLine";
    activeView.current = snapshot ? (snapshot.panes[snapshot.activePane]?.tab ?? null) : null;
  }, [snapshot]);
  // the pane whose drives popup is open (Alt F1, Alt F2, the drive's chip)
  const [drivesOn, setDrivesOn] = useState<number | null>(null);
  // the pane whose favourites menu is open (Ctrl D, the star)
  const [favoritesOn, setFavoritesOn] = useState<number | null>(null);
  const showDrives = useCallback((pane: number | null) => {
    setDrivesOn(pane);
    if (pane !== null) setFavoritesOn(null);
  }, []);
  const showFavorites = useCallback((pane: number | null) => {
    setFavoritesOn(pane);
    if (pane !== null) setDrivesOn(null);
  }, []);
  // the key that opens the favourites closes them (Ctrl D by default)
  const closesFavorites = useCallback((event: KeyboardEvent) => matchKey(keymap.current, pressOf(event)) === "favorites", []);
  // the mask dialog: « Marquer » (true) or « Démarquer » (false), on the active tab then
  const [maskOn, setMaskOn] = useState<{ mark: boolean; tab: number } | null>(null);

  // ---- the command line ----
  const [line, setLine] = useState("");
  const lineText = useRef("");
  const field = useRef<HTMLInputElement>(null);
  // where the caret goes once the text set is drawn
  const caret = useRef<number | null>(null);
  // « COMMANDES », open with its commands
  const [history, setHistory] = useState<string[] | null>(null);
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
    letters: "commandLine",
    type: () => {},
    quickJump: () => {},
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
      // the quick jump arrives with task 6
      quickJump: () => {},
      submit,
      leave,
    };
  });

  const act = useCallback(
    (action: Action) => {
      if (action === "drivesLeft" || action === "drivesRight") {
        // with one pane, both open on it
        showDrives(action === "drivesRight" && paneCount.current > 1 ? 1 : 0);
        return;
      }
      if (action === "favorites") {
        showFavorites(activePane.current);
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
              if (commands.length > 0) setHistory(commands);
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
      }
      steer.current++;
      send("act", intents.act(action, layout.current.pageRows, layout.current.columns));
    },
    [complete, insert, leave, setText, showDrives, showFavorites],
  );
  const onLayout = useCallback((pageRows: number, columns: number) => {
    layout.current = { pageRows, columns };
  }, []);
  const released = useCallback(() => send("end_mark_run", intents.endMarkRun()), []);
  useEffect(() => installKeyboard(window, () => ({ keymap: keymap.current, run: act, released, line: lineKeys.current })), [act, released]);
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
  return (
    <div className="hold-window">
      <TitleBar
        path={active?.tab.path ?? ""}
        update={snapshot?.update ?? { state: "idle" }}
        split={snapshot?.split ?? false}
        onSplit={() => act("twoPanes")}
      />
      <div className="hold-body">
        <main className="hold-bench">
          {snapshot?.panes.map((pane, i) => (
            <Pane
              key={i}
              pane={pane}
              name={i === 0 ? "Volet gauche" : "Volet droit"}
              active={i === snapshot.activePane}
              split={snapshot.split}
              drives={snapshot.drives}
              index={i}
              drivesOpen={drivesOn === i}
              onDrives={(open) => showDrives(open ? i : null)}
              favorites={snapshot.favorites}
              favoritesOpen={favoritesOn === i}
              onFavorites={(open) => showFavorites(open ? i : null)}
              closesFavorites={closesFavorites}
              act={act}
              onLayout={onLayout}
              steer={steer}
            />
          ))}
        </main>
        {snapshot && (
          <CommandLine
            prompt={snapshot.prompt}
            value={line}
            onChange={onLine}
            fieldRef={field}
            history={history}
            onPick={pick}
            onHistoryClose={closeHistory}
          />
        )}
      </div>
      {snapshot?.functionBar && <FunctionBar keys={snapshot.functionKeys} act={act} />}
      {maskOn && <MaskDialog key={`${maskOn.mark}`} tab={maskOn.tab} mark={maskOn.mark} onClose={closeMask} />}
    </div>
  );
}
