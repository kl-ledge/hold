import { useCallback, useEffect, useLayoutEffect, useRef } from "react";
import { intents } from "./lib/ipc";
import { installKeyboard } from "./lib/keyboard";
import { KeymapContext } from "./lib/keys";
import { send } from "./lib/send";
import type { Action } from "./lib/snapshot";
import { useSnapshot } from "./lib/useSnapshot";
import { useRootTheme } from "./lib/theme";
import { Pane } from "./views/Pane";
import { Sidebar } from "./views/Sidebar";
import { TitleBar } from "./views/TitleBar";

/** The key table before the first snapshot. */
const NO_KEYS: never[] = [];

/**
 * Root view of Hold's window: the title bar, the drives, and the bench with its pane. The
 * theme follows Windows' (the Theme setting arrives with Paramètres, lot 6). Keys go through
 * the snapshot's key table to Rust; the WebView's own keys never act.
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
  // (at the commit, before the browser hands over a key: a key pressed as the first snapshot
  // shows is read with its table)
  useLayoutEffect(() => {
    keymap.current = snapshot?.keymap ?? [];
  }, [snapshot]);
  const act = useCallback((action: Action) => {
    steer.current++;
    send("act", intents.act(action, layout.current.pageRows, layout.current.columns));
  }, []);
  const onLayout = useCallback((pageRows: number, columns: number) => {
    layout.current = { pageRows, columns };
  }, []);
  useEffect(() => installKeyboard(window, () => ({ keymap: keymap.current, run: act })), [act]);
  const active = snapshot?.panes[snapshot.activePane];
  return (
    <KeymapContext.Provider value={snapshot?.keymap ?? NO_KEYS}>
      <div className="hold-window">
        <TitleBar path={active?.tab.path ?? ""} />
        <div className="hold-body">
          <Sidebar drives={snapshot?.drives ?? []} />
          <main className="hold-bench">
            {snapshot?.panes.map((pane, i) => (
              <Pane
                key={i}
                pane={pane}
                active={i === snapshot.activePane}
                split={snapshot.panes.length > 1}
                act={act}
                onLayout={onLayout}
                steer={steer}
              />
            ))}
          </main>
        </div>
      </div>
    </KeymapContext.Provider>
  );
}
