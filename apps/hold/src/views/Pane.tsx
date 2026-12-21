import { useState } from "react";
import { intents } from "../lib/ipc";
import type { Steer } from "../lib/followCursor";
import { RowCache, listKeyOf } from "../lib/rowCache";
import type { Action, PaneView, TabView } from "../lib/snapshot";
import { AlertLine } from "./AlertLine";
import { ColumnHeaders } from "./ColumnHeaders";
import { FileList } from "./FileList";
import { IconGrid } from "./IconGrid";
import { PathLine } from "./PathLine";
import { Summary } from "./Summary";
import { TabBar } from "./TabBar";

/**
 * The rows of the tab shown, kept across renders; a page that arrives draws the pane again.
 * @param tab - The active tab's view.
 * @returns The cache, set to the tab's list and generation.
 */
function useRowCache(tab: TabView): RowCache {
  const [, setPages] = useState(0);
  const [cache] = useState(() => new RowCache(intents.rows, () => setPages((n) => n + 1)));
  // (idempotent: the same list and generation change nothing)
  cache.setList(listKeyOf(tab), tab.id, tab.generation, tab.rowCount);
  return cache;
}

/**
 * A pane: its tab bar, its path line, the alert, the list (Détails) or the grid (Icônes), and
 * the summary. In two panes (lot 2) the active one has the coral edge; a single pane has the
 * neutral one.
 * @param props - `pane`, `active`, `split` (two panes shown), `act` (runs an action on the active pane), `onLayout`
 * (how many rows a page of the list holds, and tiles a line of the grid), `steer` (the keys and clicks sent).
 * @returns The pane.
 */
export function Pane({
  pane,
  active,
  split = false,
  act,
  onLayout,
  steer,
}: {
  pane: PaneView;
  active: boolean;
  split?: boolean;
  act: (action: Action) => void;
  onLayout: (pageRows: number, columns: number) => void;
  steer: Steer;
}) {
  const tab = pane.tab;
  const cache = useRowCache(tab);
  return (
    <section aria-label="Volet gauche" className={`hold-pane${split && active ? " is-active" : ""}`}>
      <TabBar pane={pane} active={active} act={act} />
      <PathLine tab={tab} act={act} />
      {tab.alert && <AlertLine alert={tab.alert} />}
      {tab.view === "details" ? (
        <>
          <ColumnHeaders tab={tab} />
          <FileList tab={tab} cache={cache} onLayout={onLayout} steer={steer} />
        </>
      ) : (
        <IconGrid tab={tab} cache={cache} onLayout={onLayout} steer={steer} />
      )}
      <Summary tab={tab} />
    </section>
  );
}
