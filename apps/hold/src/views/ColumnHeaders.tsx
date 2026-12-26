import { useEffect, useRef, useState } from "react";
import { ATTRIBUTES_TIP, asideTip, clampWidth, DEFAULT_COLUMNS, edgeOf, type Cell } from "../lib/columns";
import { columnWidth, intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { Column, ColumnId, TabView } from "../lib/snapshot";
import { ColumnMenu } from "./ColumnMenu";

/**
 * The column headers of Détails, in the order of `display.columns` (in a search's results tab, Dossier after Nom). A
 * click sorts by that column, a second click the other way; the sorted column is in full ink with ↑ or ↓ after its
 * name. Attr. does not sort; its tooltip says its letters. The edge between two headers is pulled to change a width:
 * the pane follows at once and the width is kept on release (`column_width`), without a word on the bottom line and
 * without Annuler (spec, « Affichage (PR 7 et 8) »). Échap during the gesture, or the pointer lost before its release,
 * puts the width back and keeps nothing. Columns stepped aside for lack of room (`fitCells`) end the headers with
 * « ⋯ n », its tooltip saying which. A right click opens the columns' menu (`ColumnMenu`, lot 8).
 * @param props - `tab`, the active tab's view; `cells`, the columns drawn; `aside`, those stepped aside; `columns`,
 * `display.columns` for the menu; `onPull`, a width being pulled (`null`: none).
 * @returns The headers.
 */
export function ColumnHeaders({
  tab,
  cells,
  aside = [],
  columns = DEFAULT_COLUMNS,
  onPull,
}: {
  tab: TabView;
  cells: readonly Cell[];
  aside?: readonly Cell[];
  columns?: readonly Column[];
  onPull: (pulled: { id: ColumnId; width: number } | null) => void;
}) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const pull = useRef<{ id: ColumnId; from: number; x: number; sign: 1 | -1; width: number } | null>(null);
  const stop = useRef<(() => void) | null>(null);
  /** The gesture is over: nothing pulled, Échap no longer heard. */
  const end = () => {
    pull.current = null;
    stop.current?.();
    stop.current = null;
  };
  // (a pane gone mid-gesture stops listening for Échap)
  useEffect(() => () => stop.current?.(), []);
  /** A gesture given up: the column goes back to its width, nothing is kept. */
  const cancel = () => {
    if (!pull.current) return;
    end();
    onPull(null);
  };
  return (
    <div
      className="hold-columns"
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        setMenu({ x: e.clientX, y: e.clientY });
      }}
    >
      {cells.map((c, i) => {
        const sorted = c.sort !== null && tab.sort.key === c.sort;
        const edge = edgeOf(cells, i);
        const sort = c.sort;
        return (
          <button
            key={c.id}
            type="button"
            className={`hold-column${sorted ? " is-sorted" : ""}`}
            style={{ textAlign: c.align }}
            title={c.id === "attributes" ? ATTRIBUTES_TIP : undefined}
            onClick={sort ? () => send("sort_by", intents.sortBy(tab.id, sort)) : undefined}
          >
            {sorted ? `${c.name} ${tab.sort.dir === "asc" ? "↑" : "↓"}` : c.name}
            {edge && (
              <span
                aria-hidden="true"
                className="hold-column-edge"
                onClick={(e) => e.stopPropagation()}
                onPointerDown={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  e.currentTarget.setPointerCapture?.(e.pointerId);
                  pull.current = { id: edge.id, from: edge.width, x: e.clientX, sign: edge.sign, width: edge.width };
                  // Échap during the gesture puts the width back, as a pointer lost does
                  const onEscape = (k: KeyboardEvent) => {
                    if (k.key !== "Escape" || !pull.current) return;
                    k.preventDefault();
                    k.stopPropagation();
                    cancel();
                  };
                  window.addEventListener("keydown", onEscape, true);
                  stop.current = () => window.removeEventListener("keydown", onEscape, true);
                }}
                onPointerMove={(e) => {
                  const p = pull.current;
                  // (no button held: the release was not seen, nothing follows the pointer)
                  if (!p || e.buttons === 0) return;
                  p.width = clampWidth(p.from + p.sign * (e.clientX - p.x));
                  onPull({ id: p.id, width: p.width });
                }}
                onPointerUp={() => {
                  const p = pull.current;
                  // (a gesture already given up: nothing to keep)
                  if (!p) return;
                  end();
                  // (the width pulled stays drawn until the settings bring it back; a click sends nothing)
                  if (p.width !== p.from) {
                    send(
                      "column_width",
                      columnWidth(p.id, p.width).catch((error: unknown) => {
                        onPull(null);
                        throw error;
                      }),
                    );
                  } else onPull(null);
                }}
                // the pointer lost before its release (Alt Tab, a window in front, a gesture of Windows): the user did
                // not let go, so the width they did not choose is not kept (pilot-lead, 2026-12-24)
                onLostPointerCapture={cancel}
                onPointerCancel={cancel}
              />
            )}
          </button>
        );
      })}
      {aside.length > 0 && (
        <span className="hold-column hold-column-more" title={asideTip(aside, tab.sort.key)}>
          ⋯ {aside.length}
        </span>
      )}
      {menu && <ColumnMenu columns={columns} at={menu} onClose={() => setMenu(null)} />}
    </div>
  );
}
