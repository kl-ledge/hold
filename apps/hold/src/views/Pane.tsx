import { FlatNote } from "./FlatNote";
import { ConnectingCard } from "./ConnectingCard";
import { useCallback, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { cellsOf, listedIn, DEFAULT_COLUMNS, fitCells, tracksOf, withPulled } from "../lib/columns";
import { useWidth } from "../lib/useWidth";
import { isLost, remotePlace } from "../lib/remote";

/** No colour rule. */
const NO_COLORS: readonly string[] = [];
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { Steer } from "../lib/followCursor";
import { RowCache, listKeyOf } from "../lib/rowCache";
import type {
  Action,
  Column,
  ColumnId,
  ConnectingView,
  ConnectionsView,
  Copied,
  DriveView,
  FavoriteView,
  PaneView,
  RemoteKind,
  TabView,
} from "../lib/snapshot";
import { AlertLine } from "./AlertLine";
import { ColumnHeaders } from "./ColumnHeaders";
import { DrivesMenu, NO_CONNECTIONS } from "./DrivesMenu";
import { FavoritesMenu } from "./FavoritesMenu";
import { FileList } from "./FileList";
import { HistoryMenu } from "./HistoryMenu";
import { IconGrid } from "./IconGrid";
import { PathLine } from "./PathLine";
import { QuickJump, type JumpMode } from "./QuickJump";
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
 * pane makes it the active one. The drives popup hangs under the path line's drive chip, the
 * favourites menu under its star, the history popup under the path line; the quick jump's badge
 * sits at the bottom left, above the summary.
 * @param props - `pane`, `index` (its place, for the favourites' checks), `name` (« Volet
 * gauche », « Volet droit »), `active`, `split` (two panes shown), `twoPanes` (without the quick view), `drives`, `drivesOpen` (the
 * drives popup is open on this pane), `onDrives` (opens or closes it), `favorites` (the tree),
 * `favoritesOpen` (the favourites menu is open on this pane), `onFavorites` (opens or closes
 * it), `closesFavorites` (the key that closes the menu), `foldersOpen` (the history popup is open
 * on this pane), `onFolders` (opens or closes it), `closesFolders` (the key that closes it),
 * `quietAlert` (the viewer, open over the active pane, says its alert),
 * `jump` (the badge's text and mode, while it shows on this pane), `columns` (`display.columns`), `act` (runs an action on the active
 * pane), `onLayout` (how many rows a
 * page of the list holds, and tiles a line of the grid), `steer` (the keys and clicks sent).
 * @returns The pane.
 */
export function Pane({
  pane,
  index = 0,
  name = "Volet gauche",
  active,
  split = false,
  twoPanes = false,
  drives = [],
  connections = NO_CONNECTIONS,
  offeredKinds = [],
  connectionsSettings = false,
  drivesOpen = false,
  onDrives = () => {},
  favorites = [],
  favoritesOpen = false,
  onFavorites = () => {},
  closesFavorites,
  foldersOpen = false,
  onFolders = () => {},
  closesFolders,
  quietAlert = false,
  jump = null,
  columns = DEFAULT_COLUMNS,
  colors = NO_COLORS,
  flash = null,
  act,
  onLayout,
  steer,
}: {
  pane: PaneView;
  index?: number;
  name?: string;
  active: boolean;
  split?: boolean;
  twoPanes?: boolean;
  drives?: DriveView[];
  /** The saved connections and their sessions (sources distantes): CONNEXIONS in the drives' window. */
  connections?: ConnectionsView;
  /** The remote kinds offered: a connection of another kind has no line. */
  offeredKinds?: readonly RemoteKind[];
  /** Paramètres › Connexions exists: the drives' window has « Nouvelle connexion… », « Gérer les connexions… » and F4. */
  connectionsSettings?: boolean;
  drivesOpen?: boolean;
  onDrives?: (open: boolean) => void;
  favorites?: readonly FavoriteView[];
  favoritesOpen?: boolean;
  onFavorites?: (open: boolean) => void;
  closesFavorites?: (event: KeyboardEvent) => boolean;
  foldersOpen?: boolean;
  onFolders?: (open: boolean) => void;
  closesFolders?: (event: KeyboardEvent) => boolean;
  quietAlert?: boolean;
  jump?: { text: string; mode: JumpMode } | null;
  columns?: readonly Column[];
  /** Each colour rule's colour as drawn (`fileColors`, darkened in the light theme), at the index a row's 9th cell gives. */
  colors?: readonly string[];
  /** What was just copied as text from this pane's tab: it lights up. */
  flash?: Copied | null;
  act: (action: Action) => void;
  onLayout: (pageRows: number, columns: number) => void;
  steer: Steer;
}) {
  const tab = pane.tab;
  // the pane's connection lost: a coral dot on its chip (sources distantes)
  const here = remotePlace(tab.path);
  const lostHere = here !== null && isLost(connections, here.id);
  // its session: the lost line and « Reconnecter », « répond lentement » after the count
  const session = here === null ? undefined : connections.sessions.find((s) => s.id === here.id);
  // « Annuler » on « Connexion à vps-prod… »: the session joined gives up; an SMB server's probe is left by going
  // back, which makes its listing moot (dev-back, PR 3)
  const cancelOf = (c: ConnectingView) => {
    const id = c.connection;
    return id === null ? () => act("back") : () => send("remote_cancel", intents.remoteCancel(id));
  };
  const cache = useRowCache(tab);
  const section = useRef<HTMLElement>(null);
  const chip = useRef<HTMLButtonElement>(null);
  const star = useRef<HTMLButtonElement>(null);
  const [left, setLeft] = useState(6);
  const [starLeft, setStarLeft] = useState(6);
  useLayoutEffect(() => {
    if (!drivesOpen || !chip.current || !section.current) return;
    setLeft(Math.round(chip.current.getBoundingClientRect().left - section.current.getBoundingClientRect().left));
  }, [drivesOpen]);
  useLayoutEffect(() => {
    if (!favoritesOpen || !star.current || !section.current) return;
    setStarLeft(Math.round(star.current.getBoundingClientRect().left - section.current.getBoundingClientRect().left));
  }, [favoritesOpen]);
  const close = useCallback(() => onDrives(false), [onDrives]);
  const closeFavorites = useCallback(() => onFavorites(false), [onFavorites]);
  const closeFolders = useCallback(() => onFolders(false), [onFolders]);
  // a width being pulled in the headers, drawn until the settings bring the columns back (then theirs counts)
  const [pulled, setPulled] = useState<{ id: ColumnId; width: number; on: readonly Column[] } | null>(null);
  // the columns the pane has room for: the others step aside behind « ⋯ n » (spec 0.8.1), the settings untouched
  const width = useWidth(section);
  const { cells, aside } = fitCells(cellsOf(withPulled(columns, pulled?.on === columns ? pulled : null), listedIn(tab)), width);
  const onPull = useCallback((p: { id: ColumnId; width: number } | null) => setPulled(p && { ...p, on: columns }), [columns]);
  return (
    <section
      ref={section}
      aria-label={name}
      data-pane={index}
      data-tab={tab.id}
      className={`hold-pane${split ? (active ? " is-active" : " is-inactive") : ""}${tab.results ? " is-results" : ""}${lostHere ? " is-offline" : ""}`}
      style={{ "--hold-tracks": tracksOf(cells, aside.length > 0) } as CSSProperties}
      onMouseDown={() => {
        if (!active) send("tab_select", intents.tabSelect(tab.id));
      }}
    >
      <TabBar pane={pane} twoPanes={twoPanes} act={act} />
      {tab.results?.running && (
        // (a segment that comes and goes: the total is not known)
        <div role="progressbar" aria-label="Recherche en cours" className="hold-results-bar">
          <span />
        </div>
      )}
      <PathLine
        tab={tab}
        act={act}
        drivesOpen={drivesOpen}
        onDrives={() => onDrives(!drivesOpen)}
        chipRef={chip}
        favoritesOpen={favoritesOpen}
        onFavorites={() => onFavorites(!favoritesOpen)}
        starRef={star}
        flash={flash}
        lost={lostHere}
      />
      {drivesOpen && (
        <DrivesMenu
          drives={drives}
          current={tab.drive}
          tab={tab.id}
          path={tab.path}
          connections={connections}
          offered={offeredKinds}
          manage={connectionsSettings}
          pane={name}
          left={left}
          onClose={close}
        />
      )}
      {favoritesOpen && (
        <FavoritesMenu
          favorites={favorites}
          tab={tab}
          pane={index}
          name={name}
          left={starLeft}
          anchor={star}
          closes={closesFavorites}
          onClose={closeFavorites}
        />
      )}
      {foldersOpen && <HistoryMenu tab={tab} name={name} closes={closesFolders} onClose={closeFolders} />}
      {tab.alert && (
        // (another alert is another line, announced)
        <AlertLine
          key={`${tab.alert.before}${tab.alert.subject}${tab.alert.after}`}
          alert={tab.alert}
          quiet={quietAlert}
          button={tab.retry === null ? null : { label: tab.retry, run: () => send("alert_retry", intents.alertRetry(tab.id)) }}
        />
      )}
      {lostHere && session?.line && (
        <AlertLine
          key={session.line}
          alert={{ before: session.line, subject: "", after: "" }}
          quiet={quietAlert}
          button={
            session.button === null ? null : { label: session.button, run: () => send("remote_reconnect", intents.remoteReconnect(session.id)) }
          }
        />
      )}
      {tab.results?.excludedLine && <div className="hold-results-note">{tab.results.excludedLine}</div>}
      {tab.flat && <FlatNote key={`${tab.id}:${tab.flat.root}`} flat={tab.flat} />}
      {tab.view === "details" && <ColumnHeaders tab={tab} cells={cells} aside={aside} columns={columns} onPull={onPull} />}
      {tab.connecting ? (
        // (in the list's place, under its headers; keyed by the tab: another tab joining a server waits its own 300 ms)
        <ConnectingCard key={tab.id} connecting={tab.connecting} onCancel={cancelOf(tab.connecting)} />
      ) : tab.view === "details" ? (
        <FileList
          tab={tab}
          cells={cells}
          extAside={aside.some((c) => c.id === "ext")}
          colors={colors}
          cache={cache}
          flash={flash}
          onLayout={onLayout}
          steer={steer}
        />
      ) : (
        <IconGrid tab={tab} colors={colors} cache={cache} flash={flash} onLayout={onLayout} steer={steer} />
      )}
      {jump !== null && <QuickJump text={jump.text} mode={jump.mode} />}
      <Summary tab={tab} note={tab.listing === "reading" ? (session?.note ?? null) : null} />
    </section>
  );
}
