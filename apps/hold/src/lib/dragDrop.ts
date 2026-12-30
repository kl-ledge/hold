import {
  contentHint,
  dragKeys,
  dragOut,
  dragPaths,
  dropContent,
  dropFiles,
  dropHint,
  rowFolder,
  shortcutForm,
  type DragKeys,
  type DropEffect,
  type DropHint,
  type DropKeys,
} from "./ipc";
import { send } from "./send";
import type { TabId } from "./snapshot";

/**
 * Where a drop would go: tab `tab`, or `into` (a folder of its list or of the sidebar), and what
 * takes the coral edge (decision 21).
 */
export interface DropTarget {
  tab: TabId;
  /** The folder under the pointer; `null` for the tab's own folder. */
  into: string | null;
  /** What is drawn with the coral edge: the row, the tab, the sidebar's row, or the pane's list. */
  edge: Element;
  /** The toolbar of the shortcuts instead of a folder: where the program would go. */
  bar?: BarTarget;
}

/** Where a program let go on the toolbar goes. */
export interface BarTarget {
  /** The list drawn (`shortcuts.rev`). */
  rev: number;
  /** The shortcut it goes before; `null` at the end. */
  before: number | null;
}

/** What the page draws while a drag hovers Hold. */
export interface DragShow {
  /** Where the pointer is, in the page's pixels. */
  x: number;
  y: number;
  /** How many entries are dragged. */
  count: number;
  /** What the picture says; `null` until Rust has said it, or off every target. */
  hint: DropHint | null;
  /** The target's edge; `null` off every target or when the drop is refused. */
  edge: Element | null;
  /** On the toolbar: the shortcut the program would go before, `null` at the end. */
  before?: number | null;
}

/** The menu of a drop with the right button (decision 23). */
export interface DropMenuOpen {
  x: number;
  y: number;
  count: number;
  /** The place, as the picture names it: « Association ». */
  place: string;
  /** What the left button would have done, in bold. */
  effect: DropEffect;
  /** Does it, or nothing with `null` (« Annuler »). */
  choose: (effect: DropEffect | null) => void;
}

/** What the controller needs: the page's hit test, Rust's commands, and what to draw. */
export interface DropDeps {
  /** The target under a point of the page (`elementFromPoint`), or `null`. */
  find: (x: number, y: number) => Promise<DropTarget | null>;
  keys?: () => Promise<DragKeys>;
  hint?: typeof dropHint;
  drop?: typeof dropFiles;
  contentHint?: typeof contentHint;
  dropContent?: typeof dropContent;
  shortcutForm?: typeof shortcutForm;
  /** Draws the picture and the edge, or nothing with `null`. */
  show: (show: DragShow | null) => void;
  /** Opens the right button's menu. */
  menu: (menu: DropMenuOpen) => void;
}

/** The keys a menu's choice stands for: Alt makes shortcuts, Ctrl copies, Shift moves (decision 148). */
export const KEYS_OF: Record<DropEffect, DropKeys> = {
  copy: { ctrl: true, shift: false, alt: false },
  move: { ctrl: false, shift: true, alt: false },
  link: { ctrl: false, shift: false, alt: true },
};

/**
 * The verb of a picture's words and the rest, for the verb in bold: « Copier » and « dans Projets ».
 * @param label - Rust's words: « Copier dans Projets ».
 * @returns The verb and the rest; all in the verb when there is no « dans ».
 */
export function splitLabel(label: string): [verb: string, rest: string] {
  const at = label.indexOf(" dans ");
  return at < 0 ? [label, ""] : [label.slice(0, at), label.slice(at + 1)];
}

/**
 * The place a picture's words name: « Projets » in « Copier dans Projets ».
 * @param label - Rust's words.
 * @returns The place, or the whole words without « dans ».
 */
export function placeOf(label: string): string {
  const at = label.indexOf(" dans ");
  return at < 0 ? label : label.slice(at + " dans ".length);
}

const sameKeys = (a: DropKeys, b: DropKeys) => a.ctrl === b.ctrl && a.shift === b.shift && a.alt === b.alt;
const sameTarget = (a: DropTarget | null, b: DropTarget | null) =>
  a === b || (a !== null && b !== null && a.tab === b.tab && a.into === b.into && a.bar === undefined && b.bar === undefined);

/** What Windows launches: the same names as `shortcuts::is_launchable` in Rust. */
const LAUNCHED = /\.(exe|com|bat|cmd|lnk)$/i;

/**
 * What the picture says over the toolbar: one program at a time, nothing for a text or a picture.
 * @param items - What is dragged.
 * @returns The picture's words.
 */
export function barHint(items: readonly string[]): DropHint {
  const refused = (text: string | null): DropHint => ({ kind: "refused", refusal: "nothing", text });
  if (items.length === 0) return refused(null);
  if (!items.every((item) => LAUNCHED.test(item))) return refused("Seuls les programmes vont dans la barre");
  return items.length > 1 ? refused("Un seul programme à la fois") : { kind: "will", effect: "link", label: "Ajouter aux raccourcis" };
}

/**
 * The shortcut a point of the toolbar is before: the first one shown whose middle is after it.
 * @param bar - The toolbar.
 * @param x - The point, in the page's pixels.
 * @returns Its place, `null` past the last one shown (at the end; before the first one under « » » when some are).
 */
export function barPlace(bar: Element, x: number): number | null {
  const items = [...bar.querySelectorAll<HTMLElement>("[data-item]")];
  const next = items.find((item) => {
    if (item.dataset.under === "true") return true;
    const box = item.getBoundingClientRect();
    return x < box.left + box.width / 2;
  });
  return next ? Number(next.dataset.item) : null;
}
const plain = ({ ctrl, shift, alt }: DragKeys): DropKeys => ({ ctrl, shift, alt });

/**
 * A drag hovering Hold, from Tauri's drop events (decision 146: the page's listener is the only
 * switch). Each place the pointer reaches asks Rust for the keys held (`drag_keys`, the drag's
 * loop holds the keyboard) and for the picture's words (`drop_hint`); one question at a time, the
 * last place wins. At the drop, the last keys read count, the button being up already: with the
 * right button, the menu opens; otherwise the entries go to the copy queue (`drop_files`). A refused
 * drop does nothing; Échap and a drag that leaves draw nothing again. A drag that brings no file but
 * a text or a picture (a browser's, decisions 184, 212, 213) is one item: « Coller dans Projets »
 * (`content_hint`), whatever the keys and the button, and its drop writes it as Ctrl V does
 * (`drop_content`).
 * @param deps - The hit test, the commands and the drawing.
 * @returns The four events of a drag.
 */
export function dropController(deps: DropDeps) {
  const keysOf = deps.keys ?? dragKeys;
  const hintOf = deps.hint ?? dropHint;
  const dropOf = deps.drop ?? dropFiles;
  const contentHintOf = deps.contentHint ?? contentHint;
  const contentOf = deps.dropContent ?? dropContent;
  let items: string[] = [];
  // (a text or a picture without files: one item, whatever the keys)
  let content = false;
  const any = () => items.length > 0 || content;
  let drag = 0;
  let at: { x: number; y: number } | null = null;
  let target: DropTarget | null = null;
  let keys: DragKeys | null = null;
  let hint: DropHint | null = null;
  let running: Promise<void> | null = null;

  // (the last point drawn: a failed question draws there again, without its words)
  let last: { x: number; y: number } | null = null;
  // (a drag that brings nothing Hold writes: refused without words, nothing drawn, decision 149)
  const draw = (x: number, y: number) => {
    last = { x, y };
    deps.show(
      !any()
        ? null
        : {
            x,
            y,
            count: content ? 1 : items.length,
            hint: target ? hint : null,
            edge: target && hint?.kind === "will" ? target.edge : null,
            ...(target?.bar && hint?.kind === "will" ? { before: target.bar.before } : {}),
          },
    );
  };
  const NO_KEYS: DragKeys = { ctrl: false, shift: false, alt: false, right: false };

  // (one question at a time: the places reached meanwhile give way to the last one)
  // (`hover`: the keys are read again; at the drop they are not, the button and maybe the keys being
  // up already: the last ones read while hovering count, decisions 158 and 166)
  const settle = async (mine: number, hover = true) => {
    while (at !== null && mine === drag) {
      const { x, y } = at;
      at = null;
      const [found, held] = await Promise.all([
        deps.find(x, y),
        content ? Promise.resolve(NO_KEYS) : hover || keys === null ? keysOf() : Promise.resolve(keys),
      ]);
      if (mine !== drag) return;
      if (found === null) {
        target = null;
        hint = null;
      } else if (!sameTarget(found, target) || keys === null || !sameKeys(held, keys) || hint === null) {
        const said = found.bar
          ? barHint(items)
          : content
            ? await contentHintOf(found.tab, found.into)
            : await hintOf(found.tab, found.into, items, plain(held));
        if (mine !== drag) return;
        hint = said;
      }
      if (found !== null) target = found;
      keys = held;
      draw(x, y);
    }
  };
  // (a question that failed: no target, no words, nothing dropped there; the next place asks again)
  const failed = (mine: number) => (error: unknown) => {
    console.error("drop_hint failed", error);
    if (mine !== drag) return;
    target = null;
    hint = null;
    if (last !== null) draw(last.x, last.y);
  };
  const reach = (x: number, y: number) => {
    if (!any()) return;
    at = { x, y };
    draw(x, y);
    if (running) return;
    const mine = drag;
    running = settle(mine)
      .catch(failed(mine))
      .finally(() => {
        if (mine !== drag) return;
        running = null;
        // (a place reached as the last question ended)
        if (at !== null) reach(at.x, at.y);
      });
  };
  const forget = () => {
    drag++;
    items = [];
    content = false;
    at = null;
    target = null;
    keys = null;
    hint = null;
    running = null;
  };

  return {
    /** A drag comes in, with what it carries: paths, or none and `withContent` for a text or a picture. */
    enter(paths: string[], x: number, y: number, withContent = false) {
      forget();
      items = paths;
      content = paths.length === 0 && withContent;
      reach(x, y);
    },
    /** The pointer moved. */
    over(x: number, y: number) {
      reach(x, y);
    },
    /** The drag left the window, or Échap ended it. */
    leave() {
      forget();
      deps.show(null);
    },
    /** The entries are let go: once the last place is settled, its target with the last keys. */
    async drop(x: number, y: number) {
      if (!any()) {
        forget();
        deps.show(null);
        return;
      }
      const mine = drag;
      at = { x, y };
      while (running !== null && mine === drag) await running;
      if (mine !== drag) return;
      if (at !== null) await settle(mine, false).catch(failed(mine));
      if (mine !== drag) return;
      const dropped = { target, keys, hint, items, content };
      forget();
      deps.show(null);
      if (dropped.target === null || dropped.keys === null || dropped.hint?.kind !== "will") return;
      const to = dropped.target;
      if (to.bar) {
        const [file] = dropped.items;
        if (file !== undefined) send("shortcut_form", (deps.shortcutForm ?? shortcutForm)(to.bar.rev, { before: to.bar.before, file }));
        return;
      }
      if (dropped.content) {
        send("drop_content", contentOf(to.tab, to.into));
        return;
      }
      if (dropped.keys.right) {
        deps.menu({
          x,
          y,
          count: dropped.items.length,
          place: placeOf(dropped.hint.label),
          effect: dropped.hint.effect,
          choose: (effect) => {
            if (effect !== null) send("drop_files", dropOf(to.tab, to.into, dropped.items, KEYS_OF[effect]));
          },
        });
        return;
      }
      send("drop_files", dropOf(to.tab, to.into, dropped.items, plain(dropped.keys)));
    },
  };
}

/**
 * Takes the marks of a list out, from row `row` pressed (decision 144): Rust gives their paths
 * at the press, then the system's drag starts, the button still held (`drag_out`). Asked only
 * once the pointer had moved, a folder read again in between gave none (Rust answers for the
 * list as drawn, decision 156), and the drag silently did nothing. It ends when they are dropped,
 * on Hold or elsewhere, or with Échap; what Hold does with them comes through its drop events.
 * @param tab - The tab of the list.
 * @param generation - The list's generation, as pressed.
 * @param row - The marked row pressed.
 * @param deps - Rust's commands, for the tests.
 * @returns What starts the drag; it returns once the drag is over.
 */
export function carryOut(tab: TabId, generation: number, row: number, deps = { paths: dragPaths, out: dragOut }): () => Promise<void> {
  const asked = deps.paths(tab, generation, row);
  // (a press that never drags has nothing to say of its refusal; a drag has: it awaits `asked`)
  asked.catch(() => {});
  return async () => {
    const paths = await asked;
    if (paths.length === 0) return;
    await deps.out(paths);
  };
}

/**
 * The target under a point of the page: a tab of a tab bar, a drive or a favourite of the sidebar
 * (on the active tab), the toolbar of the shortcuts, a folder's row of a list (Rust says which folder: `row_folder`), or else the
 * list of a pane (its tab's own folder).
 * @param doc - The page.
 * @param x - The point, in the page's pixels.
 * @param y - The point, in the page's pixels.
 * @param folderOf - Rust's `row_folder`, for the tests.
 * @returns The target, or `null` off every one.
 */
export async function findTarget(doc: Document, x: number, y: number, folderOf = rowFolder): Promise<DropTarget | null> {
  const hit = doc.elementFromPoint(x, y);
  if (hit === null) return null;
  const bar = hit.closest<HTMLElement>(".sc-bar");
  if (bar) return { tab: 0, into: null, edge: bar, bar: { rev: Number(bar.dataset.rev), before: barPlace(bar, x) } };
  const tabButton = hit.closest<HTMLElement>(".hold-tab[data-tab]");
  if (tabButton) return { tab: Number(tabButton.dataset.tab), into: null, edge: tabButton };
  const side = hit.closest<HTMLElement>(".hold-side-row[data-open]");
  if (side) {
    const pane = doc.querySelector<HTMLElement>(".hold-pane.is-active[data-tab]") ?? doc.querySelector<HTMLElement>(".hold-pane[data-tab]");
    return pane ? { tab: Number(pane.dataset.tab), into: side.dataset.open ?? null, edge: side } : null;
  }
  const pane = hit.closest<HTMLElement>(".hold-pane[data-tab]");
  if (!pane) return null;
  const tab = Number(pane.dataset.tab);
  const list = pane.querySelector(".hold-list, .hold-grid") ?? pane;
  const row = hit.closest<HTMLElement>("[data-row]");
  if (row && row.dataset.kind !== "file") {
    const into = await folderOf(tab, Number(row.dataset.generation), Number(row.dataset.row));
    if (into !== null) return { tab, into, edge: row };
  }
  return { tab, into: null, edge: list };
}
