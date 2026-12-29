import { EmptyList } from "./EmptyList";
import { useEffect, useLayoutEffect, useMemo, useRef, type MouseEvent as ReactMouseEvent } from "react";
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
import { iconLayout, placeOf, rowAtPoint, rowsBetween, TILE } from "../lib/iconLayout";
import { lights } from "../lib/copyFlash";
import { useSettled } from "../lib/useSettled";
import { useViewport } from "../lib/useViewport";
import { CopiedLight } from "./CopiedLight";
import { RenameField } from "./RenameField";
import { RowIcon } from "./RowIcon";
import { GroupHead } from "./GroupHead";
import { TagDots } from "./TagDots";

export { TILE };
/** The box a tile's picture fits in: a 72 px icon (the mockup's folder), or a thumbnail fitted in it whole (crates/hold-core/src/icons.rs). */
const ART = { width: 96, height: 80 };

/**
 * A tile's label: the whole name, extension included.
 * @param row - The row.
 * @returns `IMG_4102.jpg`.
 */
const NO_HEADS: readonly number[] = [];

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
  const pageLines = Math.max(1, Math.floor((view.height - TILE.pad) / pitchY));
  // (a grouped list: each group's band across the width, its tiles on lines of their own; decision 258)
  const heads = tab.groupRows ?? NO_HEADS;
  const layout = useMemo(() => iconLayout(tab.rowCount, heads, columns), [tab.rowCount, heads, columns]);
  const shown = rowsBetween(layout, view.top, view.top + view.height) ?? [0, -1];
  const around = rowsBetween(layout, view.top - view.height, view.top + 2 * view.height) ?? [0, -1];
  const [first, last] = shown;
  const [from, to] = around;
  const cursorAt = placeOf(layout, tab.cursor) ?? { top: TILE.pad, height: TILE.height };
  const listKey = `${tab.id}:${tab.path}`;
  const settled = useSettled(listKey, first, last);
  const scale = window.devicePixelRatio || 1;

  useEffect(() => onLayout(pageLines * columns, columns), [pageLines, columns, onLayout]);
  useEffect(() => cache.ensure(first, last), [cache, first, last, tab.generation, tab.rowCount]);
  const put = useFollowCursor(ref, listKey, cursorAt.top, cursorAt.height, view.height, steer, scrolled);
  // (a drag reads the grid as it is when the pointer moves, not as it was pressed)
  const now = useRef({ tab, layout });
  useLayoutEffect(() => {
    now.current = { tab, layout };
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
        const { tab: drawn, layout: laid } = now.current;
        if (drawn.rowCount === 0) return null;
        const box = grid.getBoundingClientRect();
        return rowAtPoint(laid, x - box.left + grid.scrollLeft, y - box.top + grid.scrollTop);
      },
      marked: (i) => {
        const drawn = cache.get(i);
        return drawn === undefined ? undefined : (drawn.row[6] & ROW_MARKED) !== 0;
      },
      steer,
      carry: (row) => {
        const start = carryOut(tab.id, generation, row);
        return () => send("drag_out", start());
      },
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
    const place = placeOf(layout, i);
    if (place === null) continue;
    if (place.band) {
      // (a header known by the view before its row comes: drawn once it has)
      if (drawn?.row[4] === "group") {
        tiles.push(
          <GroupHead
            key={i}
            tab={tab.id}
            row={i}
            cursor={cursor}
            drawn={drawn.row}
            generation={generation}
            steer={steer}
            style={{ top: `${place.top}px`, left: `${place.left}px`, right: `${place.left}px` }}
          />,
        );
      }
      continue;
    }
    tiles.push(
      <div
        key={i}
        role="option"
        aria-selected={marked}
        aria-current={cursor ? "true" : undefined}
        className={`hold-tile${cursor ? " is-cursor" : ""}${hidden ? " is-hidden" : ""}${marked ? " is-marked" : ""}`}
        style={{ left: `${place.left}px`, top: `${place.top}px` }}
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
              <span className="hold-tile-name">
                {drawn.tags && <TagDots tags={drawn.tags} />}
                <span className="hold-tile-label" style={marked ? undefined : tintOf(drawn.row, colors)}>
                  {label(drawn.row)}
                </span>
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
      <div className="hold-grid-body" style={{ height: `${layout.height}px` }}>
        {tiles}
      </div>
      <EmptyList tab={tab} />
    </div>
  );
}
