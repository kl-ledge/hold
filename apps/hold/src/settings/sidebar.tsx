import { useState, type KeyboardEvent } from "react";
import type { SectionId, SidebarSection } from "../lib/snapshot";
import { knownSections, SIDEBAR_SECTIONS } from "./facts";
import { GripDots } from "./favorites";
import type { SectionContext } from "./sections";

/**
 * The moves one place at a time that bring a section next to another (`sidebarMove` takes one place): up or down, as
 * many as the places between them; none when nothing would change.
 * @param order - The known sections, in their order.
 * @param id - The section moved.
 * @param target - The section it falls next to.
 * @param after - It falls after `target`, else before.
 * @returns The moves, in order.
 */
export function sidebarMoves(order: readonly SectionId[], id: SectionId, target: SectionId, after: boolean): ("up" | "down")[] {
  const from = order.indexOf(id);
  if (from < 0 || id === target || !order.includes(target)) return [];
  const rest = order.filter((x) => x !== id);
  const to = rest.indexOf(target) + (after ? 1 : 0);
  return Array.from({ length: Math.abs(to - from) }, () => (to < from ? "up" : "down"));
}

/**
 * Barre latérale › Sections (mockup `barre-laterale`, « Les réglages »): a box per section, in the order of the bar; a
 * row is dragged, or moved with Alt ↑ and Alt ↓, as Affichage › Colonnes.
 * @param props - `ctx`.
 * @returns The list.
 */
export function SidebarSections({ ctx }: { ctx: SectionContext }) {
  const sections: SidebarSection[] = knownSections(ctx.settings.values.sidebar.sections);
  const order = sections.map((s) => s.id);
  const [drag, setDrag] = useState<{ id: SectionId; over: SectionId | null; after: boolean } | null>(null);
  const move = (id: SectionId, to: ("up" | "down")[]) => {
    if (ctx.locked) return;
    for (const t of to) ctx.apply({ key: "sidebarMove", value: { id, to: t } });
  };
  const onKeyDown = (e: KeyboardEvent, id: SectionId) => {
    if (!e.altKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    const at = order.indexOf(id);
    if (e.key === "ArrowUp" ? at > 0 : at < order.length - 1) move(id, [e.key === "ArrowUp" ? "up" : "down"]);
  };
  return (
    <div className="hold-set-list hold-set-columns" role="group" aria-label="Sections" style={{ flex: 1 }}>
      {sections.map((s) => {
        const { name, note } = SIDEBAR_SECTIONS[s.id];
        return (
          <div
            key={s.id}
            className="hold-set-item"
            tabIndex={0}
            data-off={!s.shown || undefined}
            data-drop={drag?.over === s.id ? (drag.after ? "after" : "before") : undefined}
            draggable={!ctx.locked}
            onKeyDown={(e) => onKeyDown(e, s.id)}
            onDragStart={(e) => {
              e.dataTransfer.effectAllowed = "move";
              setDrag({ id: s.id, over: null, after: false });
            }}
            onDragOver={(e) => {
              if (!drag) return;
              e.preventDefault();
              const box = e.currentTarget.getBoundingClientRect();
              const after = e.clientY > box.top + box.height / 2;
              if (drag.over !== s.id || drag.after !== after) setDrag({ ...drag, over: s.id, after });
            }}
            onDragEnd={() => setDrag(null)}
            onDrop={(e) => {
              e.preventDefault();
              if (drag?.over) move(drag.id, sidebarMoves(order, drag.id, drag.over, drag.after));
              setDrag(null);
            }}
          >
            <GripDots />
            <button
              type="button"
              role="checkbox"
              aria-checked={s.shown}
              aria-label={name}
              disabled={ctx.locked}
              className="hold-set-check hold-set-item-box"
              onClick={() => ctx.apply({ key: "sidebarSectionShown", value: { id: s.id, on: !s.shown } })}
            >
              <span aria-hidden="true" className="hold-set-check-box">
                {s.shown && (
                  <svg width="11" height="11" viewBox="0 0 24 24">
                    <path d="M5 12.5l4.5 4.5L19 7.5" />
                  </svg>
                )}
              </span>
            </button>
            <span className="hold-set-item-a" style={{ flexBasis: 110 }}>
              {name}
            </span>
            <span className="hold-set-item-b">{note}</span>
          </div>
        );
      })}
    </div>
  );
}
