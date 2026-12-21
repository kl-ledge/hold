import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { intents } from "./lib/ipc";
import { installKeyboard } from "./lib/keyboard";
import { send } from "./lib/send";
import type { Action } from "./lib/snapshot";
import { useSnapshot } from "./lib/useSnapshot";
import { useRootTheme } from "./lib/theme";
import { Pane } from "./views/Pane";
import { TitleBar } from "./views/TitleBar";

/**
 * Root view of Hold's window: the title bar, and the bench with its one or two panes, side by
 * side in equal parts (the drives are a popup of a pane, Alt F1 and Alt F2). The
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
  const paneCount = useRef(1);
  // (at the commit, before the browser hands over a key: a key pressed as the first snapshot
  // shows is read with its table)
  useLayoutEffect(() => {
    keymap.current = snapshot?.keymap ?? [];
    paneCount.current = snapshot?.panes.length ?? 1;
  }, [snapshot]);
  // the pane whose drives popup is open (Alt F1, Alt F2, the drive's chip)
  const [drivesOn, setDrivesOn] = useState<number | null>(null);
  const act = useCallback((action: Action) => {
    if (action === "drivesLeft" || action === "drivesRight") {
      // with one pane, both open on it
      setDrivesOn(action === "drivesRight" && paneCount.current > 1 ? 1 : 0);
      return;
    }
    steer.current++;
    send("act", intents.act(action, layout.current.pageRows, layout.current.columns));
  }, []);
  const onLayout = useCallback((pageRows: number, columns: number) => {
    layout.current = { pageRows, columns };
  }, []);
  useEffect(() => installKeyboard(window, () => ({ keymap: keymap.current, run: act })), [act]);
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
              drivesOpen={drivesOn === i}
              onDrives={(open) => setDrivesOn(open ? i : null)}
              act={act}
              onLayout={onLayout}
              steer={steer}
            />
          ))}
        </main>
      </div>
    </div>
  );
}
