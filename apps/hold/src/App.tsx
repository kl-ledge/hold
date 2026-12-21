import { useCallback, useEffect, useRef } from "react";
import { intents } from "./lib/ipc";
import { installKeyboard } from "./lib/keyboard";
import { send } from "./lib/send";
import type { Action } from "./lib/snapshot";
import { useSnapshot } from "./lib/useSnapshot";
import { useRootTheme } from "./lib/theme";
import { Pane } from "./views/Pane";
import { Sidebar } from "./views/Sidebar";
import { TitleBar } from "./views/TitleBar";

/**
 * Root view of Hold's window: the title bar, the drives, and the bench with its pane. The
 * theme follows Windows' (the Theme setting arrives with Paramètres, lot 6). Keys go through
 * the snapshot's key table to Rust; the WebView's own keys never act.
 * @returns The window's content.
 */
export function App() {
  useRootTheme(undefined);
  const snapshot = useSnapshot();
  const pageRows = useRef(1);
  // every key or click sent: the list scrolls to the cursor after one (useFollowCursor)
  const steer = useRef(0);
  const keymap = useRef(snapshot?.keymap ?? []);
  useEffect(() => {
    keymap.current = snapshot?.keymap ?? [];
  }, [snapshot]);
  const act = useCallback((action: Action) => {
    steer.current++;
    send("act", intents.act(action, pageRows.current));
  }, []);
  const onPageRows = useCallback((rows: number) => {
    pageRows.current = rows;
  }, []);
  useEffect(() => installKeyboard(window, () => ({ keymap: keymap.current, run: act })), [act]);
  const active = snapshot?.panes[snapshot.activePane];
  return (
    <div className="hold-window">
      <TitleBar path={active?.tab.path ?? ""} />
      <div className="hold-body">
        <Sidebar drives={snapshot?.drives ?? []} />
        <main className="hold-bench">
          {snapshot?.panes.map((pane, i) => (
            <Pane key={i} pane={pane} active={i === snapshot.activePane} act={act} onPageRows={onPageRows} steer={steer} />
          ))}
        </main>
      </div>
    </div>
  );
}
