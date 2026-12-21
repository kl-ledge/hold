import { useEffect, useLayoutEffect, useRef } from "react";
import { intents } from "../lib/ipc";
import type { RowCache } from "../lib/rowCache";
import { send } from "../lib/send";
import { ROW_HIDDEN, type Row, type TabView } from "../lib/snapshot";
import { useViewport } from "../lib/useViewport";
import { followCursor } from "./FileList";
import { RowIcon } from "./RowIcon";

/** A tile of the Icons view: 112 × 132 px, 8 px apart, 12 px from the edges (the mockup's grid). */
export const TILE = { width: 112, height: 132, gap: 8, pad: 12 };

/**
 * A tile's label: the whole name, extension included.
 * @param row - The row.
 * @returns `IMG_4102.jpg`.
 */
const label = (row: Row) => (row[1] ? `${row[0]}.${row[1]}` : row[0]);

/**
 * The Icons view, virtualised like the list: a grid of fixed tiles, only the rows of tiles in
 * view and a page on either side in the DOM. Until task 11 brings the shell's icons and
 * thumbnails, each tile shows the mockup's folder or page.
 * @param props - `tab` (the active tab's view), `cache` (its rows), `onPageRows` (how many
 * entries a page holds, for PgUp and PgDn).
 * @returns The grid.
 */
export function IconGrid({ tab, cache, onPageRows }: { tab: TabView; cache: RowCache; onPageRows: (rows: number) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const lastKey = useRef("");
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

  useEffect(() => onPageRows(pageLines * columns), [pageLines, columns, onPageRows]);
  useEffect(() => cache.ensure(first, last), [cache, first, last, tab.generation, tab.rowCount]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const top = followCursor(el, listKey, TILE.pad + Math.floor(tab.cursor / columns) * pitchY, TILE.height, lastKey);
    if (top !== null) scrolled(top);
  }, [listKey, tab.cursor, columns, pitchY, view.height, scrolled]);

  const tiles = [];
  for (let i = from; i <= to; i++) {
    const drawn = cache.get(i);
    const cursor = i === tab.cursor;
    const hidden = drawn !== undefined && (drawn.row[6] & ROW_HIDDEN) !== 0;
    const generation = drawn?.generation ?? tab.generation;
    tiles.push(
      <div
        key={i}
        role="option"
        aria-selected={cursor}
        className={`hold-tile${cursor ? " is-cursor" : ""}${hidden ? " is-hidden" : ""}`}
        style={{ left: `${TILE.pad + (i % columns) * pitchX}px`, top: `${TILE.pad + Math.floor(i / columns) * pitchY}px` }}
        onMouseDown={(e) => {
          if (e.button === 0) send("cursor_to", intents.cursorTo(tab.id, generation, i));
        }}
        onDoubleClick={() => send("open_row", intents.openRow(tab.id, generation, i))}
      >
        {drawn && (
          <>
            <span className="hold-tile-art">
              <RowIcon kind={drawn.row[4]} size={drawn.row[4] === "file" ? 56 : 72} dim={hidden} />
            </span>
            <span className="hold-tile-label">{label(drawn.row)}</span>
          </>
        )}
      </div>,
    );
  }

  return (
    <div ref={ref} role="listbox" aria-label="Fichiers" className="hold-grid">
      <div className="hold-grid-body" style={{ height: `${lines > 0 ? 2 * TILE.pad + lines * pitchY - TILE.gap : 0}px` }}>
        {tiles}
      </div>
      {tab.empty && <div className="hold-empty">Ce dossier est vide.</div>}
    </div>
  );
}
