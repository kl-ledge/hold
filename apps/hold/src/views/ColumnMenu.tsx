import { useEffect, useRef } from "react";
import { settingsApply } from "../lib/ipc";
import { send } from "../lib/send";
import type { Column, ColumnId } from "../lib/snapshot";
import { COLUMN_IDS, flipColumn } from "../settings/columns";
import { COLUMN_NAMES } from "../settings/facts";

const TICK = "M5 12.5l4.5 4.5L19 7.5";

/**
 * The column headers' menu, opened by a right click on them (lot 8, decision 255): every column but Nom, ticked when
 * shown, as Paramètres › Affichage › Colonnes; a column ticked comes last, as there. « Git » is how its column is shown
 * (spec, « La colonne Git »). Échap, a click elsewhere or a choice closes it; ↑ and ↓ move between its items.
 * @param props - `columns` (`display.columns`), `at` (where the click was, in the window), `onClose`.
 * @returns The menu.
 */
export function ColumnMenu({
  columns,
  at,
  onClose,
}: {
  columns: readonly Column[];
  at: { x: number; y: number };
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>('[role="menuitemcheckbox"]')?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const onKeyDown = (event: React.KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitemcheckbox"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") onClose();
    else if (event.key === "ArrowDown") items[(at + 1) % items.length]?.focus();
    else if (event.key === "ArrowUp") items[(at + items.length - 1) % items.length]?.focus();
    else if (event.key !== "Enter" && event.key !== " " && event.key !== "Tab") return;
    // (the keys stay in the menu: none reaches the list behind it)
    event.stopPropagation();
    if (event.key !== "Enter" && event.key !== " ") event.preventDefault();
  };
  const flip = (id: ColumnId, shown: boolean) => {
    send("settings_apply", settingsApply({ key: "columns", value: flipColumn(columns, id, !shown) }));
    onClose();
  };
  return (
    <div
      ref={ref}
      role="menu"
      aria-label="Colonnes"
      className="hold-menu hold-column-menu"
      style={{ left: `${at.x}px`, top: `${at.y}px` }}
      onKeyDown={onKeyDown}
    >
      {COLUMN_IDS.filter((id) => id !== "name").map((id) => {
        const shown = columns.some((c) => c.id === id);
        return (
          <button
            key={id}
            type="button"
            role="menuitemcheckbox"
            aria-checked={shown}
            className="hold-menu-item"
            onClick={() => flip(id, shown)}
          >
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" className="hold-side-tick">
              <path d={TICK} />
            </svg>
            {COLUMN_NAMES[id]}
          </button>
        );
      })}
    </div>
  );
}
