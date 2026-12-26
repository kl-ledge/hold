import { useState, type KeyboardEvent } from "react";
import type { Column, ColumnId } from "../lib/snapshot";
import { COLUMN_NAMES } from "./facts";
import { GripDots } from "./favorites";
import type { SectionContext } from "./sections";

/** Every column of the Details view, in the order the list puts those not shown (mockup `affichage.png`). */
export const COLUMN_IDS: readonly ColumnId[] = ["name", "ext", "size", "modified", "attributes", "git"];

/**
 * The grey text after a column's name (mockup `affichage.png`). Attributs' « ou Créé, au choix » is left out: Créé is
 * an open point of the spec (R), not a choice Hold offers.
 */
const COLUMN_NOTES: Record<ColumnId, string> = {
  name: "toujours affiché",
  ext: "l’extension à part, comme Total Commander",
  size: "",
  modified: "date et heure",
  attributes: "L, C, S, A",
  git: "",
};

/** One line of the list: a column, shown or not. */
export interface ColumnLine {
  id: ColumnId;
  shown: boolean;
}

/**
 * The list's lines: the columns shown, in their order, then the others in the view's order.
 * @param columns - `display.columns`.
 * @returns The lines.
 */
export function columnLines(columns: readonly Column[]): ColumnLine[] {
  const shown = columns.map((c) => ({ id: c.id, shown: true }));
  const rest = COLUMN_IDS.filter((id) => !columns.some((c) => c.id === id)).map((id) => ({ id, shown: false }));
  return [...shown, ...rest];
}

/**
 * The columns once one is shown (at the end) or hidden; Nom stays.
 * @param columns - `display.columns`.
 * @param id - The column.
 * @param show - Shown or hidden.
 * @returns The new list.
 */
export function flipColumn(columns: readonly Column[], id: ColumnId, show: boolean): Column[] {
  if (id === "name") return [...columns];
  return show ? [...columns.filter((c) => c.id !== id), { id, width: null }] : columns.filter((c) => c.id !== id);
}

/**
 * The columns once one moved before or after another, widths kept; `null` when nothing would change.
 * @param columns - `display.columns`.
 * @param id - The column moved.
 * @param target - The column it falls next to.
 * @param after - It falls after `target`, else before.
 * @returns The new list, or `null`.
 */
export function moveColumn(columns: readonly Column[], id: ColumnId, target: ColumnId, after: boolean): Column[] | null {
  const moved = columns.find((c) => c.id === id);
  if (!moved || id === target || !columns.some((c) => c.id === target)) return null;
  const rest = columns.filter((c) => c.id !== id);
  const at = rest.findIndex((c) => c.id === target) + (after ? 1 : 0);
  const next = [...rest.slice(0, at), moved, ...rest.slice(at)];
  return next.every((c, i) => c.id === columns[i]?.id) ? null : next;
}

/**
 * Affichage › Colonnes: a box per column, ticked when shown, in the order of the panes; a shown column is dragged by
 * its row, or moved with Alt ↑ and Alt ↓ (as Favoris). Nom is always shown. A width is pulled in the pane, not here.
 * @param props - `ctx`.
 * @returns The list.
 */
export function Columns({ ctx }: { ctx: SectionContext }) {
  const columns = ctx.settings.values.display.columns;
  const [drag, setDrag] = useState<{ id: ColumnId; over: ColumnId | null; after: boolean } | null>(null);
  const send = (next: Column[] | null, detail: Parameters<SectionContext["note"]>[0]["column"]) => {
    if (!next || ctx.locked) return;
    ctx.note({ column: detail ?? null });
    ctx.apply({ key: "columns", value: next });
  };
  const onKeyDown = (e: KeyboardEvent, line: ColumnLine) => {
    if (!e.altKey || !line.shown || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    const i = columns.findIndex((c) => c.id === line.id);
    const target = columns[e.key === "ArrowUp" ? i - 1 : i + 1];
    if (target) send(moveColumn(columns, line.id, target.id, e.key === "ArrowDown"), { kind: "order" });
  };
  return (
    <div className="hold-set-list hold-set-columns" role="group" aria-label="Colonnes">
      {columnLines(columns).map((line) => {
        const fixed = line.id === "name";
        const name = COLUMN_NAMES[line.id];
        return (
          <div
            key={line.id}
            className="hold-set-item"
            data-off={!line.shown || undefined}
            data-drop={drag?.over === line.id ? (drag.after ? "after" : "before") : undefined}
            draggable={!ctx.locked && line.shown}
            onKeyDown={(e) => onKeyDown(e, line)}
            onDragStart={(e) => {
              e.dataTransfer.effectAllowed = "move";
              setDrag({ id: line.id, over: null, after: false });
            }}
            onDragOver={(e) => {
              if (!drag || !line.shown) return;
              e.preventDefault();
              const box = e.currentTarget.getBoundingClientRect();
              const after = e.clientY > box.top + box.height / 2;
              if (drag.over !== line.id || drag.after !== after) setDrag({ ...drag, over: line.id, after });
            }}
            onDragEnd={() => setDrag(null)}
            onDrop={(e) => {
              e.preventDefault();
              if (drag?.over) send(moveColumn(columns, drag.id, drag.over, drag.after), { kind: "order" });
              setDrag(null);
            }}
          >
            <GripDots />
            <button
              type="button"
              role="checkbox"
              aria-checked={line.shown}
              aria-label={name}
              disabled={ctx.locked || fixed}
              className="hold-set-check hold-set-item-box"
              onClick={() => send(flipColumn(columns, line.id, !line.shown), { kind: line.shown ? "hidden" : "shown", id: line.id })}
            >
              <span aria-hidden="true" className="hold-set-check-box">
                {line.shown && (
                  <svg width="11" height="11" viewBox="0 0 24 24">
                    <path d="M5 12.5l4.5 4.5L19 7.5" />
                  </svg>
                )}
              </span>
            </button>
            <span className="hold-set-item-a" style={{ flexBasis: 120 }}>
              {name}
            </span>
            <span className="hold-set-item-b">{COLUMN_NOTES[line.id]}</span>
            {fixed && <span className="hold-set-tag">fixe</span>}
          </div>
        );
      })}
    </div>
  );
}
