import { useRowHeight } from "../lib/textSize";
import { useEffect, useRef } from "react";
import { useFollowCursor, useKeptPlace, type Steer } from "../lib/followCursor";
import { iconUrl, isTypeKey } from "../lib/icons";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import { clickRow } from "../lib/clickRow";
import { rightClick } from "../lib/contextMenu";
import { middle } from "../lib/middle";
import type { RowCache } from "../lib/rowCache";
import { ROW_HIDDEN, ROW_MARKED, type TabView } from "../lib/snapshot";
import { useSettled } from "../lib/useSettled";
import { useViewport } from "../lib/useViewport";
import { RenameField } from "./RenameField";
import { RowIcon } from "./RowIcon";

/** A row's height in Détails, fixed: the list knows which rows to ask for without having them. */
/** The row height at the normal text size (Taille du texte changes it: `useRowHeight`). */
export const ROW_HEIGHT = 28;
/** The list's padding around its rows. */
const PAD = 4;
/** The characters of the « Dossier » column, 168 px of Geist Mono 12 px, cut by the middle. */
export const FOLDER_CHARS = 24;

/**
 * The list in Détails, virtualised: a box as tall as all its rows, with only the rows in view
 * and a page on either side in the DOM. A row not received yet is drawn empty at its place,
 * so that nothing moves when it comes. The row being renamed (Maj F6) holds the rename field
 * over its Nom and Ext. columns. In a search's results tab, the « Dossier » column follows the
 * name: the folder under the one searched, cut by the middle, the whole one in its tooltip.
 * @param props - `tab` (the active tab's view), `cache` (its rows), `onLayout` (how many
 * rows a page holds, for PgUp and PgDn, and one column), `steer` (the keys and clicks sent, see `useFollowCursor`).
 * @returns The list.
 */
export function FileList({
  tab,
  cache,
  onLayout,
  steer,
}: {
  tab: TabView;
  cache: RowCache;
  onLayout: (pageRows: number, columns: number) => void;
  steer: Steer;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [view, scrolled] = useViewport(ref);
  const rowHeight = useRowHeight();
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
  useKeptPlace(ref, view.measured, steer, tab.id, { list: `details:${tab.path}:${tab.generation}`, cursor: tab.cursor }, put);

  // only the rows in view ask for a picture: a type's at once, a file's own once the list
  // stands still (see useSettled)
  const pictureOf = (key: string | null, i: number) =>
    key !== null && i >= first && i <= last && (isTypeKey(key) || settled(i)) ? iconUrl(key, scale) : undefined;
  const rows = [];
  for (let i = from; i <= to; i++) {
    const drawn = cache.get(i);
    const cursor = i === tab.cursor;
    const hidden = drawn !== undefined && (drawn.row[6] & ROW_HIDDEN) !== 0;
    const marked = drawn !== undefined && (drawn.row[6] & ROW_MARKED) !== 0;
    const generation = drawn?.generation ?? tab.generation;
    const renaming = tab.rename !== null && tab.rename.row === i ? tab.rename : null;
    rows.push(
      <div
        key={i}
        role="option"
        aria-selected={marked}
        aria-current={cursor ? "true" : undefined}
        className={`hold-row${cursor ? " is-cursor" : ""}${hidden ? " is-hidden" : ""}${marked ? " is-marked" : ""}${renaming ? " is-renaming" : ""}`}
        style={{ top: `${i * rowHeight}px` }}
        onMouseDown={(e) => {
          if (e.button !== 0) return;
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
        {drawn && (
          <>
            <span className={`hold-row-name${renaming ? " is-renaming" : ""}`}>
              <RowIcon kind={drawn.row[4]} size={16} dim={hidden} generation={generation} scale={scale} src={pictureOf(drawn.row[5], i)} />
              {renaming ? <RenameField tab={tab.id} rename={renaming} /> : <span className="hold-ellipsis">{drawn.row[0]}</span>}
            </span>
            {tab.results && !renaming && (
              <span className="hold-row-folder" title={drawn.folder?.[1]}>
                {middle(drawn.folder?.[0] ?? "", FOLDER_CHARS)}
              </span>
            )}
            {!renaming && <span className="hold-row-ext">{drawn.row[1]}</span>}
            <span className="hold-row-size">{drawn.row[2]}</span>
            <span className="hold-row-date">{drawn.row[3]}</span>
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
      className="hold-list"
      onContextMenu={(e) => rightClick(e, tab.id, tab.generation, "background")}
    >
      <div className="hold-list-body" style={{ height: `${tab.rowCount * rowHeight}px` }}>
        {rows}
      </div>
      {tab.empty && <div className="hold-empty">Ce dossier est vide.</div>}
    </div>
  );
}
