import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { Steer } from "../lib/followCursor";
import { RowCache, listKeyOf } from "../lib/rowCache";
import type { Action, DriveView, PaneView, TabView } from "../lib/snapshot";
import { AlertLine } from "./AlertLine";
import { ColumnHeaders } from "./ColumnHeaders";
import { DrivesMenu } from "./DrivesMenu";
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
 * the summary. In two panes the active one has the coral edge and the other one's cursor is a
 * plain `--at-card` line; a single pane has the neutral edge. A click anywhere in the other
 * pane makes it the active one. The drives popup hangs under the path line's drive chip.
 * @param props - `pane`, `name` (« Volet gauche », « Volet droit »), `active`, `split` (two
 * panes shown), `drives`, `drivesOpen` (the drives popup is open on this pane), `onDrives`
 * (opens or closes it), `act` (runs an action on the active pane), `onLayout` (how many rows a
 * page of the list holds, and tiles a line of the grid), `steer` (the keys and clicks sent).
 * @returns The pane.
 */
export function Pane({
  pane,
  name = "Volet gauche",
  active,
  split = false,
  drives = [],
  drivesOpen = false,
  onDrives = () => {},
  act,
  onLayout,
  steer,
}: {
  pane: PaneView;
  name?: string;
  active: boolean;
  split?: boolean;
  drives?: DriveView[];
  drivesOpen?: boolean;
  onDrives?: (open: boolean) => void;
  act: (action: Action) => void;
  onLayout: (pageRows: number, columns: number) => void;
  steer: Steer;
}) {
  const tab = pane.tab;
  const cache = useRowCache(tab);
  const section = useRef<HTMLElement>(null);
  const chip = useRef<HTMLButtonElement>(null);
  const [left, setLeft] = useState(6);
  useLayoutEffect(() => {
    if (!drivesOpen || !chip.current || !section.current) return;
    setLeft(Math.round(chip.current.getBoundingClientRect().left - section.current.getBoundingClientRect().left));
  }, [drivesOpen]);
  const close = useCallback(() => onDrives(false), [onDrives]);
  return (
    <section
      ref={section}
      aria-label={name}
      className={`hold-pane${split ? (active ? " is-active" : " is-inactive") : ""}`}
      onMouseDown={() => {
        if (!active) send("tab_select", intents.tabSelect(tab.id));
      }}
    >
      <TabBar pane={pane} act={act} />
      <PathLine tab={tab} act={act} drivesOpen={drivesOpen} onDrives={() => onDrives(!drivesOpen)} chipRef={chip} />
      {drivesOpen && <DrivesMenu drives={drives} current={tab.drive} tab={tab.id} pane={name} left={left} onClose={close} />}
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
