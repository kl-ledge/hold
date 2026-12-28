import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { barPlace } from "../lib/dragDrop";
import { shortcutEdit, shortcutForm, shortcutNames, shortcutRun } from "../lib/ipc";
import { send } from "../lib/send";
import type { Action, ShortcutsView, ShortcutView } from "../lib/snapshot";
import { useWidth } from "../lib/useWidth";
import { BarMark } from "./DragDrop";
import { MoreIcon, PlusIcon, ShortcutIcon } from "./ShortcutIcon";

/** Between two buttons, and the bar's two sides (`.sc-bar`). */
const GAP = 2;
const SIDES = 16;
/** How far a press moves before it drags. */
const DRAG = 5;
/** The menu's box, to keep it in the window. */
const MENU_WIDTH = 236;

/** Where a menu is: the shortcut it is on, the bar itself (`null`), or what is under « » ». */
type MenuOn = { x: number; y: number; on: ShortcutView | null | "more" };

/**
 * How many entries fit, « » » shown when some do not.
 * @param widths - Each entry's width with its margins.
 * @param room - The room for them and « » ».
 * @param more - The width of « » ».
 * @returns The count.
 */
export function fitting(widths: readonly number[], room: number, more: number): number {
  const all = widths.reduce((sum, w) => sum + w + GAP, 0);
  if (all <= room) return widths.length;
  let left = room - more - GAP;
  const over = widths.findIndex((w) => (left -= w + GAP) < 0);
  return over < 0 ? widths.length : over;
}

/** What the tooltip says: the name, then what it does or why it cannot. */
const tip = (item: ShortcutView) => `${item.name}\n${item.off || item.does}`;

/**
 * The toolbar of the shortcuts, under the title bar: functions of Hold and programs, in the person's order; « » » holds
 * what does not fit, « + » adds one. A click never takes the keyboard from the list. A right click opens the menu; a
 * button dragged is moved.
 * @param props - `view`, the snapshot's `shortcuts`; `act` runs a function.
 * @returns The bar.
 */
export function ShortcutBar({ view, act }: { view: ShortcutsView; act: (action: Action) => void }) {
  const bar = useRef<HTMLDivElement>(null);
  const width = useWidth(bar);
  const [fits, setFits] = useState(view.items.length);
  const [menu, setMenu] = useState<MenuOn | null>(null);
  const [target, setTarget] = useState<{ bar: Element; before: number | null } | null>(null);
  const dragged = useRef(false);
  const letGo = useRef(() => {});
  useEffect(() => () => letGo.current(), []);
  const close = useCallback(() => setMenu(null), []);
  const { items, names, rev } = view;
  useLayoutEffect(() => {
    const el = bar.current;
    if (!el || width === null) return setFits(items.length);
    const box = (one: Element) => {
      const style = getComputedStyle(one);
      return one.getBoundingClientRect().width + (parseFloat(style.marginLeft) || 0) + (parseFloat(style.marginRight) || 0);
    };
    const outer = (selector: string) => [...el.querySelectorAll(selector)].map(box);
    const [add = 0] = outer(".sc-add");
    const [more = 0] = outer(".sc-more");
    setFits(fitting(outer("[data-item]"), width - SIDES - add - GAP, more));
  }, [items, names, width]);
  // (an old list's menu names places that moved)
  useEffect(() => setMenu(null), [rev]);

  // (a line between two groups is of no use before « » »)
  let shown = fits;
  while (shown < items.length && shown > 0 && items[shown - 1]?.kind === "separator") shown -= 1;
  const under = items.slice(shown).filter((item) => item.kind !== "separator");

  const run = (item: ShortcutView) => {
    // (a program gone: its click asks what to do with it)
    if (item.kind === "program" && (item.off === "" || item.missing)) send("shortcut_run", shortcutRun(rev, item.at));
    if (item.action !== null && item.off === "") act(item.action === "focusPreview" ? "otherPane" : item.action);
  };
  const add = () => send("shortcut_form", shortcutForm(rev));

  const onPress = (event: React.PointerEvent<HTMLElement>, item: ShortcutView) => {
    dragged.current = false;
    if (event.button !== 0) return;
    const button = event.currentTarget;
    const from = event.clientX;
    let before: number | null | undefined;
    const end = (drop: boolean) => {
      letGo.current = () => {};
      button.onpointermove = button.onpointerup = button.onpointercancel = null;
      window.removeEventListener("keydown", onKey, true);
      setTarget(null);
      if (drop && before !== undefined && before !== item.at) send("shortcut_edit", shortcutEdit(rev, { kind: "move", at: item.at, before }));
    };
    // (Échap lets go of the button where it was)
    const onKey = (key: KeyboardEvent) => {
      if (key.key !== "Escape" || before === undefined) return;
      key.preventDefault();
      key.stopPropagation();
      end(false);
    };
    letGo.current();
    letGo.current = () => end(false);
    window.addEventListener("keydown", onKey, true);
    button.onpointermove = (move) => {
      // (let go off the button, which did not hear it)
      if (move.buttons === 0) return end(false);
      if (!dragged.current && Math.abs(move.clientX - from) < DRAG) return;
      if (!dragged.current) button.setPointerCapture?.(event.pointerId);
      dragged.current = true;
      const on = bar.current;
      if (!on) return;
      before = barPlace(on, move.clientX);
      setTarget({ bar: on, before });
    };
    button.onpointerup = () => end(true);
    button.onpointercancel = () => end(false);
  };

  return (
    <>
      <div
        ref={bar}
        role="toolbar"
        aria-label="Raccourcis"
        className="sc-bar"
        data-rev={rev}
        // (a press keeps the keyboard where it is: in the pane)
        onMouseDown={(event) => event.preventDefault()}
        onContextMenu={(event) => {
          event.preventDefault();
          const place = (event.target as Element).closest<HTMLElement>("[data-item]")?.dataset.item;
          setMenu({ x: event.clientX, y: event.clientY, on: items.find((item) => String(item.at) === place) ?? null });
        }}
      >
        {items.map((item, i) => {
          const hidden = i >= shown ? "true" : undefined;
          if (item.kind === "separator") return <span key={item.at} className="sc-sep" data-item={item.at} data-under={hidden} />;
          const off = item.off !== "";
          return (
            <button
              key={item.at}
              type="button"
              tabIndex={-1}
              className={`sc-btn${off ? " is-off" : ""}`}
              data-item={item.at}
              data-under={hidden}
              aria-hidden={hidden}
              aria-label={item.name}
              aria-disabled={off && !item.missing ? "true" : undefined}
              aria-expanded={typeof menu?.on === "object" && menu.on?.at === item.at ? true : undefined}
              title={tip(item)}
              onPointerDown={(event) => onPress(event, item)}
              onClick={() => {
                if (!dragged.current) run(item);
              }}
            >
              <ShortcutIcon item={item} />
              {names && <span>{item.name}</span>}
              {item.missing && <span className="sc-warn" />}
            </button>
          );
        })}
        <button
          type="button"
          tabIndex={-1}
          className="sc-btn is-quiet sc-more"
          data-under={under.length === 0 ? "true" : undefined}
          aria-hidden={under.length === 0 ? "true" : undefined}
          aria-label="Les autres raccourcis"
          aria-haspopup="menu"
          aria-expanded={menu?.on === "more"}
          title="Les autres raccourcis"
          onClick={(event) => {
            const box = event.currentTarget.getBoundingClientRect();
            setMenu({ x: box.left, y: box.bottom + 4, on: "more" });
          }}
        >
          <MoreIcon />
        </button>
        <button
          type="button"
          tabIndex={-1}
          className="sc-btn is-quiet sc-add"
          aria-label="Ajouter un raccourci"
          title="Ajouter un raccourci"
          onClick={add}
        >
          <PlusIcon />
          {items.length === 0 && <span>Ajouter un raccourci</span>}
        </button>
      </div>
      {target && <BarMark bar={target.bar} before={target.before} />}
      {menu && <BarMenu menu={menu} view={view} under={under} onRun={run} onAdd={add} onClose={close} />}
    </>
  );
}

/** The menu of a right click on the bar, or of « » ». Échap, a click elsewhere or a choice closes it. */
function BarMenu({
  menu,
  view,
  under,
  onRun,
  onAdd,
  onClose,
}: {
  menu: MenuOn;
  view: ShortcutsView;
  under: readonly ShortcutView[];
  onRun: (item: ShortcutView) => void;
  onAdd: () => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(menu.y);
  useLayoutEffect(() => {
    const height = ref.current?.getBoundingClientRect().height ?? 0;
    setTop(Math.max(4, Math.min(menu.y, window.innerHeight - height - 4)));
  }, [menu]);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose, menu]);
  const onKeyDown = (event: React.KeyboardEvent) => {
    const all = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const on = all.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") onClose();
    else if (event.key === "ArrowDown") all[(on + 1) % all.length]?.focus();
    else if (event.key === "ArrowUp") all[(on + all.length - 1) % all.length]?.focus();
    else if (event.key !== "Enter" && event.key !== " " && event.key !== "Tab") return;
    // (the keys stay in the menu: none reaches the pane behind it)
    event.stopPropagation();
    if (event.key !== "Enter" && event.key !== " ") event.preventDefault();
  };
  const entry = (label: string, does: () => void, enabled = true) => (
    <button
      type="button"
      role="menuitem"
      className="hold-menu-item"
      aria-disabled={enabled ? undefined : "true"}
      onClick={() => {
        if (!enabled) return;
        onClose();
        does();
      }}
    >
      <span>{label}</span>
    </button>
  );
  const edit = (change: Parameters<typeof shortcutEdit>[1]) => send("shortcut_edit", shortcutEdit(view.rev, change));
  // (the shortcut as it is now: each snapshot brings new ones)
  const place = typeof menu.on === "object" && menu.on ? view.items.findIndex((item) => item.at === (menu.on as ShortcutView).at) : -1;
  const on = menu.on === "more" ? "more" : (view.items[place] ?? null);
  const next = view.items[place + 1]?.at ?? null;
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={on === "more" ? "Les autres raccourcis" : on?.name || "Raccourcis"}
      className="hold-menu sc-menu"
      style={{ left: `${Math.max(4, Math.min(menu.x, window.innerWidth - MENU_WIDTH - 4))}px`, top: `${top}px` }}
      onKeyDown={onKeyDown}
      onContextMenu={(event) => event.preventDefault()}
    >
      {on === "more" ? (
        under.map((item) => (
          <button
            key={item.at}
            type="button"
            role="menuitem"
            className={`hold-menu-item${item.off ? " is-off" : ""}`}
            aria-disabled={item.off && !item.missing ? "true" : undefined}
            title={tip(item)}
            onClick={() => {
              if (item.off && !item.missing) return;
              onClose();
              onRun(item);
            }}
          >
            <ShortcutIcon item={item} />
            <span>{item.name}</span>
            {item.missing && <span className="sc-warn" />}
          </button>
        ))
      ) : (
        <>
          {on && on.kind !== "separator" && (
            <>
              {entry("Lancer", () => onRun(on), on.off === "")}
              {on.kind === "program" && entry("Modifier…", () => send("shortcut_form", shortcutForm(view.rev, { at: on.at })))}
              {entry("Séparateur après", () => edit({ kind: "add", shortcut: { separator: true }, before: next }))}
            </>
          )}
          {on && (
            <>
              {entry(on.kind === "separator" ? "Retirer le séparateur" : "Retirer", () => edit({ kind: "remove", at: on.at }))}
              <div role="separator" className="hold-menu-sep" />
            </>
          )}
          {entry("Ajouter un raccourci…", onAdd)}
          {entry(view.names ? "Icônes seules" : "Icônes et noms", () => send("shortcut_names", shortcutNames(!view.names)))}
        </>
      )}
    </div>
  );
}
