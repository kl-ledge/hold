import { useEffect, useLayoutEffect, useRef, type MouseEvent as ReactMouseEvent } from "react";
import { useFollowCursor, useKeptPlace, type Steer } from "../lib/followCursor";
import { iconUrl, isTypeKey } from "../lib/icons";
import { intents } from "../lib/ipc";
import type { RowCache } from "../lib/rowCache";
import { send } from "../lib/send";
import { clickRow } from "../lib/clickRow";
import { carryOut } from "../lib/dragDrop";
import { clickWaits, onRows, pressToDrag } from "../lib/dragSelect";
import { rightClick } from "../lib/contextMenu";
import { ROW_HIDDEN, ROW_MARKED, type Row, type Copied, type TabView } from "../lib/snapshot";
import { lights } from "../lib/copyFlash";
import { useSettled } from "../lib/useSettled";
import { useViewport } from "../lib/useViewport";
import { CopiedLight } from "./CopiedLight";
import { RenameField } from "./RenameField";
import { RowIcon } from "./RowIcon";

/** A tile of the Icons view: 112 × 132 px, 8 px apart, 12 px from the edges (the mockup's grid). */
export const TILE = { width: 112, height: 132, gap: 8, pad: 12 };
/** The box a tile's picture fits in: a 72 px icon (the mockup's folder), or a thumbnail fitted in it whole (crates/hold-core/src/icons.rs). */
const ART = { width: 96, height: 80 };

/**
 * A tile's label: the whole name, extension included.
 * @param row - The row.
 * @returns `IMG_4102.jpg`.
 */
const label = (row: Row) => (row[1] ? `${row[0]}.${row[1]}` : row[0]);

/**
 * The style of a name a colour rule takes: its colour, on the name only (spec); none when no rule does.
 * @param row - The row.
 * @param colors - The rules' colours as drawn.
 * @returns The style, or `undefined`.
 */
export function tintOf(row: Row, colors: readonly string[]): { color: string } | undefined {
  const color = row[8] === null ? undefined : colors[row[8]];
  return color ? { color } : undefined;
}

/**
 * The Icons view, virtualised like the list: a grid of fixed tiles, only the rows of tiles in
 * view and a page on either side in the DOM. A tile shows the shell's thumbnail or icon,
 * and the mockup's folder or page until it comes.
 * @param props - `tab` (the active tab's view), `cache` (its rows), `onLayout` (how many
 * entries a page holds, for PgUp and PgDn, and tiles a line, for ↑ and ↓), `steer` (the keys and clicks sent, see `useFollowCursor`).
 * @returns The grid.
 */
export function IconGrid({
  tab,
  colors = [],
  cache,
  flash = null,
  onLayout,
  steer,
}: {
  tab: TabView;
  colors?: readonly string[];
  cache: RowCache;
  /** What was just copied as text from this tab: its rows light up. */
  flash?: Copied | null;
  onLayout: (pageRows: number, columns: number) => void;
  steer: Steer;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [view, scrolled] = useViewport(ref);
  const pitchX = TILE.width + TILE.gap;
  const pitchY = TILE.height + TILE.gap;
  const columns = Math.max(1, Math.floor((view.width - 2 * TILE.pad + TILE.gap) / pitchX));
  const lines = Math.ceil(tab.rowCount / columns);
  const pageLines = Math.max(1, Math.floor((view.height - TILE.pad) / pitchY));
  const firstLine = Math.max(0, Math.floor((view.top - TILE.pad) / pitchY));
  const first = firstLine * columns;
  const last = Math.min(tab.rowCount - 1, (firstLine + pageLines + 1) * columns - 1);
  const from = Math.max(0, (firstLine - pageLines) * columns);
  const to = Math.min(tab.rowCount - 1, (firstLine + 2 * pageLines + 2) * columns - 1);
  const listKey = `${tab.id}:${tab.path}`;
  const settled = useSettled(listKey, first, last);
  const scale = window.devicePixelRatio || 1;

  useEffect(() => onLayout(pageLines * columns, columns), [pageLines, columns, onLayout]);
  useEffect(() => cache.ensure(first, last), [cache, first, last, tab.generation, tab.rowCount]);
  const put = useFollowCursor(ref, listKey, TILE.pad + Math.floor(tab.cursor / columns) * pitchY, TILE.height, view.height, steer, scrolled);
  // (a drag reads the grid as it is when the pointer moves, not as it was pressed)
  const now = useRef({ tab, columns });
  useLayoutEffect(() => {
    now.current = { tab, columns };
  });
  const press = (e: ReactMouseEvent<HTMLDivElement>) => {
    const grid = ref.current;
    // (the right button only carries marks out, PR 15)
    if ((e.button !== 0 && e.button !== 2) || !grid || !onRows(e, grid)) return;
    // (the grid as it was pressed: a drag past the threshold carries what was pressed, not a grid redrawn since)
    const generation = now.current.tab.generation;
    pressToDrag(e, {
      list: grid,
      tab: tab.id,
      generation,
      // (in the order of the tiles: the line under the pointer, the column nearest it)
      rowAt: (x, y) => {
        const { tab: drawn, columns: across } = now.current;
        if (drawn.rowCount === 0) return null;
        const box = grid.getBoundingClientRect();
        const line = Math.max(0, Math.floor((y - box.top + grid.scrollTop - TILE.pad) / pitchY));
        const column = Math.min(across - 1, Math.max(0, Math.floor((x - box.left + grid.scrollLeft - TILE.pad) / pitchX)));
        return Math.min(drawn.rowCount - 1, line * across + column);
      },
      marked: (i) => {
        const drawn = cache.get(i);
        return drawn === undefined ? undefined : (drawn.row[6] & ROW_MARKED) !== 0;
      },
      steer,
      carry: (row) => send("drag_out", carryOut(tab.id, generation, row)),
    });
  };
  useKeptPlace(ref, view.measured, steer, tab.id, { list: `icons:${tab.path}:${tab.generation}`, cursor: tab.cursor }, put);

  // only the tiles in view ask for a picture: a type's at once, a file's own once the grid
  // stands still (see useSettled)
  const pictureOf = (key: string | null, i: number) =>
    key !== null && i >= first && i <= last && (isTypeKey(key) || settled(i)) ? iconUrl(key, scale) : undefined;
  const tiles = [];
  for (let i = from; i <= to; i++) {
    const drawn = cache.get(i);
    const cursor = i === tab.cursor;
    const hidden = drawn !== undefined && (drawn.row[6] & ROW_HIDDEN) !== 0;
    const marked = drawn !== undefined && (drawn.row[6] & ROW_MARKED) !== 0;
    const generation = drawn?.generation ?? tab.generation;
    const renaming = tab.rename !== null && tab.rename.row === i ? tab.rename : null;
    tiles.push(
      <div
        key={i}
        role="option"
        aria-selected={marked}
        aria-current={cursor ? "true" : undefined}
        className={`hold-tile${cursor ? " is-cursor" : ""}${hidden ? " is-hidden" : ""}${marked ? " is-marked" : ""}`}
        style={{ left: `${TILE.pad + (i % columns) * pitchX}px`, top: `${TILE.pad + Math.floor(i / columns) * pitchY}px` }}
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
        {drawn && (
          <>
            <span className="hold-tile-art">
              <RowIcon
                kind={drawn.row[4]}
                size={drawn.row[4] === "file" ? 56 : 72}
                box={ART}
                dim={hidden}
                generation={generation}
                scale={scale}
                src={pictureOf(drawn.row[5], i)}
              />
            </span>
            {renaming ? (
              <RenameField tab={tab.id} rename={renaming} />
            ) : (
              <span className="hold-tile-label" style={marked ? undefined : tintOf(drawn.row, colors)}>
                {label(drawn.row)}
              </span>
            )}
          </>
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
      className="hold-grid"
      onMouseDown={press}
      onContextMenu={(e) => rightClick(e, tab.id, tab.generation, "background")}
    >
      <div className="hold-grid-body" style={{ height: `${lines > 0 ? 2 * TILE.pad + lines * pitchY - TILE.gap : 0}px` }}>
        {tiles}
      </div>
      {tab.empty && <div className="hold-empty">Ce dossier est vide.</div>}
    </div>
  );
}
