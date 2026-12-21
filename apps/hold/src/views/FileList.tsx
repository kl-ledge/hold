import { useEffect, useLayoutEffect, useRef } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { RowCache } from "../lib/rowCache";
import { ROW_HIDDEN, type TabView } from "../lib/snapshot";
import { useViewport } from "../lib/useViewport";
import { RowIcon } from "./RowIcon";

/** A row's height in Détails, fixed: the list knows which rows to ask for without having them. */
export const ROW_HEIGHT = 28;
/** The list's padding around its rows. */
const PAD = 4;

/**
 * Keeps the cursor's row in view by the smallest scroll, as Total Commander does; another
 * list (tab or folder) starts at the top.
 * @param el - The scrolled box.
 * @param listKey - The tab and its folder.
 * @param cursorTop - The top of the cursor's row or tile, in the box's content.
 * @param cursorHeight - Its height.
 * @param lastKey - The list shown before, updated here.
 * @returns The new `scrollTop`, or `null` when it stays.
 */
export function followCursor(el: HTMLElement, listKey: string, cursorTop: number, cursorHeight: number, lastKey: { current: string }): number | null {
  let top = el.scrollTop;
  if (lastKey.current !== listKey) {
    lastKey.current = listKey;
    top = 0;
  }
  const height = el.clientHeight;
  if (height > 0) {
    if (cursorTop < top) top = Math.max(0, cursorTop - PAD);
    else if (cursorTop + cursorHeight > top + height) top = cursorTop + cursorHeight + PAD - height;
  }
  if (top === el.scrollTop) return null;
  el.scrollTop = top;
  return el.scrollTop;
}

/**
 * The list in Détails, virtualised: a box as tall as all its rows, with only the rows in view
 * and a page on either side in the DOM. A row not received yet is drawn empty at its place,
 * so that nothing moves when it comes.
 * @param props - `tab` (the active tab's view), `cache` (its rows), `onPageRows` (how many
 * rows a page holds, for PgUp and PgDn).
 * @returns The list.
 */
export function FileList({ tab, cache, onPageRows }: { tab: TabView; cache: RowCache; onPageRows: (rows: number) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const lastKey = useRef("");
  const [view, scrolled] = useViewport(ref);
  const page = Math.max(1, Math.floor((view.height - 2 * PAD) / ROW_HEIGHT));
  const first = Math.max(0, Math.floor((view.top - PAD) / ROW_HEIGHT));
  const last = Math.min(tab.rowCount - 1, first + page);
  const from = Math.max(0, first - page);
  const to = Math.min(tab.rowCount - 1, last + page);
  const listKey = `${tab.id}:${tab.path}`;

  useEffect(() => onPageRows(page), [page, onPageRows]);
  useEffect(() => cache.ensure(first, last), [cache, first, last, tab.generation, tab.rowCount]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const top = followCursor(el, listKey, PAD + tab.cursor * ROW_HEIGHT, ROW_HEIGHT, lastKey);
    if (top !== null) scrolled(top);
  }, [listKey, tab.cursor, view.height, scrolled]);

  const rows = [];
  for (let i = from; i <= to; i++) {
    const drawn = cache.get(i);
    const cursor = i === tab.cursor;
    const hidden = drawn !== undefined && (drawn.row[6] & ROW_HIDDEN) !== 0;
    const generation = drawn?.generation ?? tab.generation;
    rows.push(
      <div
        key={i}
        role="option"
        aria-selected={cursor}
        className={`hold-row${cursor ? " is-cursor" : ""}${hidden ? " is-hidden" : ""}`}
        style={{ top: `${i * ROW_HEIGHT}px` }}
        onMouseDown={(e) => {
          if (e.button === 0) send("cursor_to", intents.cursorTo(tab.id, generation, i));
        }}
        onDoubleClick={() => send("open_row", intents.openRow(tab.id, generation, i))}
      >
        {drawn && (
          <>
            <span className="hold-row-name">
              <RowIcon kind={drawn.row[4]} size={16} dim={hidden} />
              <span className="hold-ellipsis">{drawn.row[0]}</span>
            </span>
            <span className="hold-row-ext">{drawn.row[1]}</span>
            <span className="hold-row-size">{drawn.row[2]}</span>
            <span className="hold-row-date">{drawn.row[3]}</span>
          </>
        )}
      </div>,
    );
  }

  return (
    <div ref={ref} role="listbox" aria-label="Fichiers" className="hold-list">
      <div className="hold-list-body" style={{ height: `${tab.rowCount * ROW_HEIGHT}px` }}>
        {rows}
      </div>
      {tab.empty && <div className="hold-empty">Ce dossier est vide.</div>}
    </div>
  );
}
