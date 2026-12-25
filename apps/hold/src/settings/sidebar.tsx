import { useState, type KeyboardEvent } from "react";
import type { SectionId, SectionMoveTo, SidebarSection } from "../lib/snapshot";
import { knownSections, SIDEBAR_SECTIONS } from "./facts";
import { GripDots } from "./favorites";
import type { SectionContext } from "./sections";

/**
 * Where a dropped section goes, as one `sidebarMove` (mockup: a drag is one change, which Annuler takes back whole):
 * before or after the section it fell on; none when the order would stay as it is.
 * @param order - The known sections, in their order.
 * @param id - The section moved.
 * @param target - The section it falls next to.
 * @param after - It falls after `target`, else before.
 * @returns The move, or `null`.
 */
export function sidebarMoveTo(order: readonly SectionId[], id: SectionId, target: SectionId, after: boolean): SectionMoveTo | null {
  const from = order.indexOf(id);
  if (from < 0 || id === target || !order.includes(target)) return null;
  const rest = order.filter((x) => x !== id);
  const to = rest.indexOf(target) + (after ? 1 : 0);
  if (to === from) return null;
  return after ? { after: target } : { before: target };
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
  const move = (id: SectionId, to: SectionMoveTo | null) => {
    if (ctx.locked || to === null) return;
    ctx.apply({ key: "sidebarMove", value: { id, to } });
  };
  const onKeyDown = (e: KeyboardEvent, id: SectionId) => {
    if (!e.altKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    const at = order.indexOf(id);
    if (e.key === "ArrowUp" ? at > 0 : at < order.length - 1) move(id, e.key === "ArrowUp" ? "up" : "down");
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
              if (drag?.over) move(drag.id, sidebarMoveTo(order, drag.id, drag.over, drag.after));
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
