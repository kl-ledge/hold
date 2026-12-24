import { useRef } from "react";
import { ATTRIBUTES_TIP, clampWidth, edgeOf, type Cell } from "../lib/columns";
import { columnWidth, intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { ColumnId, TabView } from "../lib/snapshot";

/**
 * The column headers of Détails, in the order of `display.columns` (in a search's results tab, Dossier after Nom). A
 * click sorts by that column, a second click the other way; the sorted column is in full ink with ↑ or ↓ after its
 * name. Attr. does not sort; its tooltip says its letters. The edge between two headers is pulled to change a width:
 * the pane follows at once and the width is kept on release (`column_width`), without a word on the bottom line and
 * without Annuler (spec, « Affichage (PR 7 et 8) »).
 * @param props - `tab`, the active tab's view; `cells`, the columns; `onPull`, a width being pulled (`null`: none).
 * @returns The headers.
 */
export function ColumnHeaders({
  tab,
  cells,
  onPull,
}: {
  tab: TabView;
  cells: readonly Cell[];
  onPull: (pulled: { id: ColumnId; width: number } | null) => void;
}) {
  const pull = useRef<{ id: ColumnId; from: number; x: number; sign: 1 | -1; width: number } | null>(null);
  return (
    <div className="hold-columns">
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
                }}
                onPointerMove={(e) => {
                  const p = pull.current;
                  if (!p) return;
                  p.width = clampWidth(p.from + p.sign * (e.clientX - p.x));
                  onPull({ id: p.id, width: p.width });
                }}
                onPointerUp={() => {
                  const p = pull.current;
                  pull.current = null;
                  // (the width pulled stays drawn until the settings bring it back; a click sends nothing)
                  if (p && p.width !== p.from) {
                    send(
                      "column_width",
                      columnWidth(p.id, p.width).catch((error: unknown) => {
                        onPull(null);
                        throw error;
                      }),
                    );
                  } else onPull(null);
                }}
              />
            )}
          </button>
        );
      })}
    </div>
  );
}
