import { tintOf } from "./IconGrid";
import { useEffect, useLayoutEffect, useRef, type MouseEvent as ReactMouseEvent, type ReactNode, type CSSProperties } from "react";
import { cellsOf, DEFAULT_COLUMNS, type Cell } from "../lib/columns";
import { useFollowCursor, useKeptPlace, type Steer } from "../lib/followCursor";
import { iconUrl, isTypeKey } from "../lib/icons";
import { groupToggle, intents } from "../lib/ipc";
import { GIT_WORDS } from "../lib/gitTags";
import { send } from "../lib/send";
import { clickRow } from "../lib/clickRow";
import { carryOut } from "../lib/dragDrop";
import { clickWaits, onRows, pressToDrag } from "../lib/dragSelect";
import { rightClick } from "../lib/contextMenu";
import { middle } from "../lib/middle";
import type { RowCache } from "../lib/rowCache";
import {
  ROW_FOLDED,
  ROW_HIDDEN,
  ROW_MARKED,
  type FileState,
  type RenameView,
  type Row,
  type Copied,
  type TabId,
  type TagColor,
  type TabView,
} from "../lib/snapshot";
import { lights } from "../lib/copyFlash";
import { useSettled } from "../lib/useSettled";
import { useViewport } from "../lib/useViewport";
import { CopiedLight } from "./CopiedLight";
import { RenameField } from "./RenameField";
import { RowIcon } from "./RowIcon";

/** A row's height in Détails, fixed: the list knows which rows to ask for without having them. */
export const ROW_HEIGHT = 28;
/** The list's padding around its rows. */
const PAD = 4;
/** A character of a search's « Dossier » column (Geist Mono 12 px), rounded up: 24 fit its 168 px, 13 its 96 px. */
const FOLDER_CHAR = 7;

/**
 * The list in Détails, virtualised: a box as tall as all its rows, with only the rows in view
 * and a page on either side in the DOM. A row not received yet is drawn empty at its place,
 * so that nothing moves when it comes. The row being renamed (Maj F6) holds the rename field
 * over its Nom and Ext. columns. In a search's results tab, the « Dossier » column follows the
 * name: the folder under the one searched, cut by the middle, the whole one in its tooltip. The cells follow
 * `display.columns` (`cells`); Attr. writes the row's letters, nothing when it has none.
 * @param props - `tab` (the active tab's view), `cells` (the columns, in their order), `cache` (its rows), `onLayout` (how many
 * rows a page holds, for PgUp and PgDn, and one column), `steer` (the keys and clicks sent, see `useFollowCursor`).
 * @returns The list.
 */
export function FileList({
  tab,
  cells = cellsOf(DEFAULT_COLUMNS, tab.results !== null),
  extAside = false,
  colors = [],
  cache,
  flash = null,
  onLayout,
  steer,
}: {
  tab: TabView;
  cells?: readonly Cell[];
  /** Ext. stepped aside for lack of room: the name carries its extension again, as with Ext. unchecked. */
  extAside?: boolean;
  /** Each colour rule's colour as drawn, at the index a row's 9th cell gives. */
  colors?: readonly string[];
  cache: RowCache;
  /** What was just copied as text from this tab: its rows light up. */
  flash?: Copied | null;
  onLayout: (pageRows: number, columns: number) => void;
  steer: Steer;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [view, scrolled] = useViewport(ref);
  const rowHeight = ROW_HEIGHT;
  const page = Math.max(1, Math.floor((view.height - 2 * PAD) / rowHeight));
  const first = Math.max(0, Math.floor((view.top - PAD) / rowHeight));
  const last = Math.min(tab.rowCount - 1, first + page);
  const from = Math.max(0, first - page);
  const to = Math.min(tab.rowCount - 1, last + page);
  const listKey = `${tab.id}:${tab.path}`;
  const settled = useSettled(listKey, first, last);
  const scale = window.devicePixelRatio || 1;

  useEffect(() => onLayout(page, 1), [page, onLayout]);
  useEffect(() => cache.ensure(first, last), [cache, first, last, tab.generation, tab.rowCount]);
  const put = useFollowCursor(ref, listKey, PAD + tab.cursor * rowHeight, rowHeight, view.height, steer, scrolled);
  // (a drag reads the list as it is when the pointer moves, not as it was pressed)
  const now = useRef(tab);
  useLayoutEffect(() => {
    now.current = tab;
  });
  const press = (e: ReactMouseEvent<HTMLDivElement>) => {
    const list = ref.current;
    // (the right button only carries marks out, PR 15)
    if ((e.button !== 0 && e.button !== 2) || !list || !onRows(e, list)) return;
    // (the list as it was pressed: a drag past the threshold carries what was pressed, not a list redrawn since)
    const generation = now.current.generation;
    pressToDrag(e, {
      list,
      tab: tab.id,
      generation,
      rowAt: (_x, y) => {
        const count = now.current.rowCount;
        if (count === 0) return null;
        const at = Math.floor((y - list.getBoundingClientRect().top + list.scrollTop - PAD) / rowHeight);
        return Math.min(count - 1, Math.max(0, at));
      },
      marked: (i) => {
        const drawn = cache.get(i);
        return drawn === undefined ? undefined : (drawn.row[6] & ROW_MARKED) !== 0;
      },
      steer,
      carry: (row) => send("drag_out", carryOut(tab.id, generation, row)),
    });
  };
  useKeptPlace(ref, view.measured, steer, tab.id, { list: `details:${tab.path}:${tab.generation}`, cursor: tab.cursor }, put);

  // only the rows in view ask for a picture: a type's at once, a file's own once the list
  // stands still (see useSettled)
  const pictureOf = (key: string | null, i: number) =>
    key !== null && i >= first && i <= last && (isTypeKey(key) || settled(i)) ? iconUrl(key, scale) : undefined;
  const nameAt = cells.findIndex((c) => c.id === "name");
  const span = renameSpan(cells);
  const folderChars = Math.floor((cells.find((c) => c.id === "folder")?.width ?? 0) / FOLDER_CHAR);
  const rows = [];
  for (let i = from; i <= to; i++) {
    const drawn = cache.get(i);
    const cursor = i === tab.cursor;
    const hidden = drawn !== undefined && (drawn.row[6] & ROW_HIDDEN) !== 0;
    const marked = drawn !== undefined && (drawn.row[6] & ROW_MARKED) !== 0;
    const generation = drawn?.generation ?? tab.generation;
    const renaming = tab.rename !== null && tab.rename.row === i ? tab.rename : null;
    if (drawn?.row[4] === "group") {
      rows.push(<GroupHead key={i} tab={tab.id} row={i} cursor={cursor} drawn={drawn.row} generation={generation} steer={steer} />);
      continue;
    }
    rows.push(
      <div
        key={i}
        role="option"
        aria-selected={marked}
        aria-current={cursor ? "true" : undefined}
        className={`hold-row${cursor ? " is-cursor" : ""}${hidden ? " is-hidden" : ""}${marked ? " is-marked" : ""}${renaming ? " is-renaming" : ""}`}
        style={{ top: `${i * rowHeight}px` }}
        data-row={i}
        data-generation={generation}
        data-kind={drawn?.row[4]}
        onMouseDown={(e) => {
          if (e.button !== 0 || clickWaits(e, marked)) return;
          steer.current++;
          clickRow(e, tab.id, generation, i);
        }}
        onDoubleClick={() => {
          steer.current++;
          send("open_row", intents.openRow(tab.id, generation, i));
        }}
        onContextMenu={(e) => {
          steer.current++;
          rightClick(e, tab.id, generation, { row: i });
        }}
      >
        {flash && lights(flash, i, marked) && <CopiedLight key={flash.seq} />}
        {drawn &&
          cells.map((c, at) =>
            cellOf(c, at, {
              tab: tab.id,
              row: drawn.row,
              folder: drawn.folder,
              tags: drawn.tags,
              git: drawn.git,
              renaming,
              nameAt,
              span,
              extAside,
              folderChars,
              hidden,
              tint: marked ? undefined : tintOf(drawn.row, colors),
              generation,
              scale,
              src: pictureOf(drawn.row[5], i),
            }),
          )}
      </div>,
    );
  }

  return (
    <div
      ref={ref}
      role="listbox"
      aria-label="Fichiers"
      aria-multiselectable="true"
      className="hold-list"
      onMouseDown={press}
      onContextMenu={(e) => rightClick(e, tab.id, tab.generation, "background")}
    >
      <div className="hold-list-body" style={{ height: `${tab.rowCount * rowHeight}px` }}>
        {rows}
      </div>
      {tab.empty && <div className="hold-empty">Ce dossier est vide.</div>}
    </div>
  );
}

/** What a row's cells are drawn with. */
interface Drawn {
  tab: TabId;
  row: Row;
  /** A search's result's folder, cut and whole. */
  folder: readonly [string, string] | undefined;
  /** Its colour tags (lot 8): a dot each before the name. */
  tags: readonly TagColor[] | undefined;
  /** Its Git state (lot 8): `null` clean, `undefined` not known. */
  git: FileState | null | undefined;
  /** The rename under way on this row, or `null`. */
  renaming: RenameView | null;
  /** Nom's place, and how many cells the rename field spreads over from it. */
  nameAt: number;
  span: number;
  /** The name carries its extension (Ext. stepped aside). */
  extAside: boolean;
  /** The characters « Dossier » keeps, cut by the middle: its width's. */
  folderChars: number;
  /** The row is hidden (its picture is dimmed). */
  hidden: boolean;
  /** A colour rule's colour on the name; none on a marked row, which keeps the accent. */
  tint: { color: string } | undefined;
  generation: number;
  scale: number;
  /** The row's picture, once asked for. */
  src: string | undefined;
}

/**
 * How many cells the rename field (Maj F6) covers: Nom, then « Dossier » and Ext. when they come right after it.
 * @param cells - The columns.
 * @returns The count.
 */
export function renameSpan(cells: readonly Cell[]): number {
  let span = 1;
  for (let i = cells.findIndex((c) => c.id === "name") + 1; cells[i]?.id === "folder" || cells[i]?.id === "ext"; i++) span++;
  return span;
}

/**
 * One cell of a row; the cells under the rename field are not drawn.
 * @param cell - The column.
 * @param at - Its place in the row.
 * @param d - The row and how it is drawn.
 * @returns The cell, or `null`.
 */
function cellOf(cell: Cell, at: number, d: Drawn): ReactNode {
  const { row, renaming } = d;
  switch (cell.id) {
    case "name":
      return (
        <span
          key="name"
          className={`hold-row-name${renaming ? " is-renaming" : ""}`}
          style={renaming ? { gridColumn: `${at + 1} / span ${d.span}` } : undefined}
        >
          <RowIcon kind={row[4]} size={16} dim={d.hidden} generation={d.generation} scale={d.scale} src={d.src} />
          {!renaming && d.tags && <TagDots tags={d.tags} />}
          {renaming ? (
            <RenameField tab={d.tab} rename={renaming} />
          ) : (
            <span className="hold-ellipsis" style={d.tint}>
              {d.extAside && row[1] ? `${row[0]}.${row[1]}` : row[0]}
            </span>
          )}
        </span>
      );
    case "folder":
      return renaming ? null : (
        <span key="folder" className="hold-row-folder" title={d.folder?.[1]}>
          {middle(d.folder?.[0] ?? "", d.folderChars)}
        </span>
      );
    case "ext":
      // (under the rename field only when it follows Nom; elsewhere it stays)
      return renaming && at < d.nameAt + d.span ? null : (
        <span key="ext" className="hold-row-ext">
          {row[1]}
        </span>
      );
    case "size":
      return (
        <span key="size" className="hold-row-size">
          {row[2]}
        </span>
      );
    case "modified":
      return (
        <span key="modified" className="hold-row-date">
          {row[3]}
        </span>
      );
    case "attributes":
      return (
        <span key="attributes" className="hold-row-attr">
          {row[7] ?? ""}
        </span>
      );
    case "git":
      return (
        <span key="git" className={`hold-row-git${d.git ? ` is-${d.git}` : ""}`}>
          {d.git ? GIT_WORDS[d.git] : ""}
        </span>
      );
  }
}

/**
 * The colour dots before a name (lot 8, « Les étiquettes de couleur »), one per tag, in the menu's order.
 * @param props - `tags`, the row's tags.
 * @returns The dots.
 */
export function TagDots({ tags }: { tags: readonly TagColor[] }) {
  return (
    <span className="hold-tag-dots" aria-hidden="true">
      {tags.map((c) => (
        <span key={c} className={`hold-tag-dot is-${c}`} />
      ))}
    </span>
  );
}

/**
 * A group's header (« Regrouper par », lot 8, decision 217): the chevron, the label in bold, the count. A click folds or
 * opens it (`group_toggle`); the keys do it from the cursor (← folds, → opens, Entrée toggles).
 * @param props - `tab`, `row` its index, `cursor` the cursor is on it, `drawn` the header's row, `generation`, `steer`.
 * @returns The header.
 */
export function GroupHead({
  tab,
  row,
  cursor,
  drawn,
  generation,
  steer,
  style,
}: {
  tab: TabId;
  row: number;
  cursor: boolean;
  drawn: Row;
  generation: number;
  steer: Steer;
  /** Where it goes: by default the list's row `row`; a band of the Icons view says its own place. */
  style?: CSSProperties;
}) {
  const folded = (drawn[6] & ROW_FOLDED) !== 0;
  return (
    <div
      role="option"
      aria-selected={false}
      aria-expanded={!folded}
      aria-current={cursor ? "true" : undefined}
      className={`hold-row hold-group-head${cursor ? " is-cursor" : ""}`}
      style={style ?? { top: `${row * ROW_HEIGHT}px` }}
      data-row={row}
      data-generation={generation}
      data-kind="group"
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        steer.current++;
        send("group_toggle", groupToggle(tab, row));
      }}
    >
      <svg aria-hidden="true" className="hold-group-chevron" width="10" height="10" viewBox="0 0 10 10">
        <path d="M2 3.5l3 3 3-3" />
      </svg>
      <b className="hold-ellipsis">{drawn[0]}</b>
      <span className="hold-group-count">{drawn[2]}</span>
    </div>
  );
}
