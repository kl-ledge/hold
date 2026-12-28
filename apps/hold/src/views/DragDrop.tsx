import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { dropController, findTarget, splitLabel, type DragShow, type DropMenuOpen } from "../lib/dragDrop";
import type { DropEffect } from "../lib/ipc";

/**
 * A step of a drag over the files window, from Hold's own drop target (`drop_in.rs`, decision 211):
 * Tauri's drop events in the same shape (positions in the webview's physical pixels), plus whether a
 * drag that brings no file brings a text or a picture (`content`).
 */
export type HoldDrop =
  | { type: "enter"; paths: string[]; position: { x: number; y: number }; content: boolean }
  | { type: "over"; position: { x: number; y: number } }
  | { type: "drop"; paths: string[]; position: { x: number; y: number }; content: boolean }
  | { type: "leave" };

/** Hold's event for a drag over the files window. */
export const HOLD_DROP = "hold-drop";

/** Where the picture sits from the pointer: below it and to its right, clear of the system's pointer. */
const OFFSET = 12;

/** The picture's icon for each effect: a plus, an arrow, a slanted arrow. */
const ICONS: Record<DropEffect, string> = {
  copy: "M12 5v14M5 12h14",
  move: "M5 12h14M13 6l6 6-6 6",
  link: "M7 17L17 7M9 7h8v8",
};

/** The menu's choices, in their order (decision 23). */
const CHOICES: readonly [DropEffect, string][] = [
  ["copy", "Copier ici"],
  ["move", "Déplacer ici"],
  ["link", "Créer des raccourcis ici"],
];

/**
 * Drag and drop on Hold (lot 8, PR 15): the page's listener of Hold's drop events (`HOLD_DROP`), the
 * only switch (decisions 146, 211). While a drag hovers the window, from Hold itself or from another program,
 * the picture follows the pointer: the pile with its count and what the drop will do (« Copier
 * dans Projets », the verb in bold), or why it is refused; the folder, tab or sidebar row aimed at
 * takes the coral edge. A drop with the right button opens « Copier ici », « Déplacer ici », « Créer
 * des raccourcis ici », « Annuler », the left button's choice in bold. Échap, during the drag or in
 * the menu, does nothing.
 * @returns The picture, the edge and the menu, while there is one.
 */
export function DragDrop() {
  const [show, setShow] = useState<DragShow | null>(null);
  const [menu, setMenu] = useState<DropMenuOpen | null>(null);
  useEffect(() => {
    const control = dropController({ find: (x, y) => findTarget(document, x, y), show: setShow, menu: setMenu });
    let gone = false;
    let off: (() => void) | null = null;
    getCurrentWebview()
      .listen<HoldDrop>(HOLD_DROP, ({ payload }) => {
        if (payload.type === "leave") {
          control.leave();
          return;
        }
        // (the positions are the webview's physical pixels; the page's are scaled by the zoom too)
        const scale = window.devicePixelRatio || 1;
        const x = payload.position.x / scale;
        const y = payload.position.y / scale;
        if (payload.type === "enter") control.enter(payload.paths, x, y, payload.content);
        else if (payload.type === "over") control.over(x, y);
        else void control.drop(x, y);
      })
      .then((unlisten) => {
        if (gone) unlisten();
        else off = unlisten;
      })
      .catch((error: unknown) => console.error("drag and drop listener failed", error));
    return () => {
      gone = true;
      off?.();
    };
  }, []);
  return (
    <>
      {show && <DragPicture show={show} />}
      {menu && <DropMenu menu={menu} onClose={() => setMenu(null)} />}
    </>
  );
}

/**
 * The picture while a drag hovers Hold, and the coral edge of what it aims at.
 * @param props - `show`: where, how many, what Rust says, the edge.
 * @returns The picture, or the edge alone when the drop is refused without words.
 */
export function DragPicture({ show }: { show: DragShow }) {
  const { hint, edge } = show;
  const box = edge?.getBoundingClientRect();
  // (refused without words: the system's pointer says it alone)
  const silent = hint?.kind === "refused" && hint.text === null;
  return (
    <>
      {box && <div className="l8-drop" style={{ left: box.left, top: box.top, width: box.width, height: box.height }} />}
      {edge && show.before !== undefined && <BarMark bar={edge} before={show.before} />}
      {!silent && (
        <div className="l8-drag" aria-hidden="true" style={{ left: show.x + OFFSET, top: show.y + OFFSET }}>
          <div className="l8-drag-pile">
            <Card />
            <Card />
            <Card />
            <b>{show.count}</b>
          </div>
          {hint?.kind === "will" && <Says effect={hint.effect} label={hint.label} />}
          {hint?.kind === "refused" && hint.text !== null && <div className="l8-drag-say is-refused">{hint.text}</div>}
        </div>
      )}
    </>
  );
}

/**
 * Where a shortcut let go now would go: a coral line before the one it takes the place of, or after the last one shown.
 * @param props - `bar`, the toolbar; `before`, the shortcut's place, `null` at the end.
 * @returns The line.
 */
export function BarMark({ bar, before }: { bar: Element; before: number | null }) {
  const items = [...bar.querySelectorAll<HTMLElement>("[data-item]")];
  const shown = items.filter((item) => item.dataset.under !== "true");
  const next = shown.find((item) => Number(item.dataset.item) === before);
  const box = (next ?? shown.at(-1) ?? bar.querySelector("button"))?.getBoundingClientRect();
  if (!box) return null;
  const left = next || shown.length === 0 ? box.left - 2 : box.right;
  return <div className="sc-mark" style={{ left, top: box.top, height: box.height }} />;
}

/** One card of the pile: a file. */
function Card() {
  return (
    <span>
      <svg width="18" height="18" viewBox="0 0 24 24">
        <path d="M6 3h8l4 4v14H6z" />
        <path d="M14 3v4h4" />
      </svg>
    </span>
  );
}

/** What the drop will do, its verb in bold. */
function Says({ effect, label }: { effect: DropEffect; label: string }) {
  const [verb, rest] = splitLabel(label);
  return (
    <div className="l8-drag-say">
      <svg width="14" height="14" viewBox="0 0 24 24">
        <path d={ICONS[effect]} />
      </svg>
      <b>{verb}</b>
      {rest && <span>{rest}</span>}
    </div>
  );
}

/**
 * The menu of a drop with the right button (decision 23), where it was let go: its title says how
 * many go where; the left button's choice is in bold. A choice, « Annuler », Escape or a click
 * elsewhere closes it; ↑ and ↓ move between its items.
 * @param props - `menu` (the drop), `onClose`.
 * @returns The menu.
 */
export function DropMenu({ menu, onClose }: { menu: DropMenuOpen; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const count = `${menu.count} élément${menu.count > 1 ? "s" : ""}`;
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>(".is-default")?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const pick = (effect: DropEffect | null) => {
    menu.choose(effect);
    onClose();
  };
  const onKeyDown = (event: ReactKeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") pick(null);
    else if (event.key === "ArrowDown") items[(at + 1) % items.length]?.focus();
    else if (event.key === "ArrowUp") items[(at + items.length - 1) % items.length]?.focus();
    else if (event.key !== "Enter" && event.key !== " " && event.key !== "Tab") return;
    if (event.key !== "Enter" && event.key !== " ") event.preventDefault();
  };
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={`Déposer ${count}`}
      className="hold-menu l8-drop-menu"
      style={{ left: menu.x, top: menu.y }}
      onKeyDown={onKeyDown}
    >
      <div className="hold-menu-title">
        {count} → {menu.place}
      </div>
      {CHOICES.map(([effect, label]) => (
        <button
          key={effect}
          type="button"
          role="menuitem"
          className={`hold-menu-item${effect === menu.effect ? " is-default" : ""}`}
          onClick={() => pick(effect)}
        >
          {label}
        </button>
      ))}
      <div className="hold-menu-sep" />
      <button type="button" role="menuitem" className="hold-menu-item" onClick={() => pick(null)}>
        Annuler
      </button>
    </div>
  );
}
