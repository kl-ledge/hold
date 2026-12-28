import { useEffect, useRef } from "react";
import type { UsageItem } from "../lib/snapshot";

/** The pane beside the measure, where its items open. */
export type UsageSide = "left" | "right";

/** Opens an item of the measure in the pane beside it, or in a new tab there. */
export type OpenItem = (item: UsageItem, newTab: boolean) => void;

/** Where a right click asked for the menu, and on what. */
export interface UsageMenuAt {
  item: UsageItem;
  name: string;
  x: number;
  y: number;
}

/**
 * « Ouvrir dans le volet gauche », the pane being the one beside the measure.
 * @param side - Its side.
 * @returns The words.
 */
export const openLabel = (side: UsageSide) => `Ouvrir dans le volet ${side === "left" ? "gauche" : "droit"}`;

/** An arrow to the pane beside the measure. */
const Go = () => (
  <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
    <path d="M20 5v14M15 12H4M9 7l-5 5 5 5" />
  </svg>
);

/**
 * The button at the end of a row's name, on the row hovered or under the cursor: the row keeps its own click.
 * @param props - `side`, the pane it opens in; `onOpen`.
 * @returns The button.
 */
export function GoButton({ side, onOpen }: { side: UsageSide; onOpen: () => void }) {
  return (
    <button
      type="button"
      tabIndex={-1}
      className={`l8-go${side === "right" ? " is-right" : ""}`}
      aria-label={openLabel(side)}
      title={openLabel(side)}
      onClick={(e) => {
        e.stopPropagation();
        onOpen();
      }}
    >
      <Go />
    </button>
  );
}

/** The menu's box, to keep it in the window. */
const WIDTH = 236;
const HEIGHT = 68;

/**
 * The right click's menu on a row, a copy or a cell of the measure (lot 8): open it in the pane beside, or in a new tab
 * there. Échap, a click elsewhere or a choice closes it; ↑ and ↓ move between its items.
 * @param props - `at`, the item and the click; `side`, the pane; `onOpen`; `onClose`.
 * @returns The menu.
 */
export function UsageMenu({ at, side, onOpen, onClose }: { at: UsageMenuAt; side: UsageSide; onOpen: OpenItem; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const onKeyDown = (event: React.KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const on = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") onClose();
    else if (event.key === "ArrowDown") items[(on + 1) % items.length]?.focus();
    else if (event.key === "ArrowUp") items[(on + items.length - 1) % items.length]?.focus();
    else if (event.key !== "Enter" && event.key !== " " && event.key !== "Tab") return;
    // (the keys stay in the menu: none reaches the measure behind it)
    event.stopPropagation();
    if (event.key !== "Enter" && event.key !== " ") event.preventDefault();
  };
  const choose = (newTab: boolean) => {
    onOpen(at.item, newTab);
    onClose();
  };
  const left = Math.max(4, Math.min(at.x, window.innerWidth - WIDTH - 4));
  const top = Math.max(4, Math.min(at.y, window.innerHeight - HEIGHT - 4));
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={at.name}
      className={`hold-menu l8-go-menu${side === "right" ? " is-right" : ""}`}
      style={{ left: `${left}px`, top: `${top}px` }}
      onKeyDown={onKeyDown}
    >
      <button type="button" role="menuitem" className="hold-menu-item" onClick={() => choose(false)}>
        <Go />
        {openLabel(side)}
      </button>
      <button type="button" role="menuitem" className="hold-menu-item" onClick={() => choose(true)}>
        <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" className="is-tab">
          <path d="M3 19V7a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9zM12 11v5M9.5 13.5h5" />
        </svg>
        Ouvrir dans un nouvel onglet
      </button>
    </div>
  );
}
