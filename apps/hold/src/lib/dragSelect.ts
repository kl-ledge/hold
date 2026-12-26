import { intents } from "./ipc";
import { send } from "./send";
import type { Steer } from "./followCursor";
import type { TabId } from "./snapshot";

/** How far the pointer goes before a press becomes a drag: a click stays a click (decision 144, the drag and drop of PR 15 shares it). */
export const DRAG_THRESHOLD = 4;
/** How near the list's top or bottom edge the pointer scrolls it. */
export const DRAG_EDGE = 24;
/** The most a frame scrolls, past the edge. */
const DRAG_SPEED = 40;

/** One intent of a drag: the cursor to a row, the rows from the cursor's to one marked (`mark_range`), a row's mark turned over (`mark_row`). */
export type DragStep = { to: "cursor" | "range" | "toggle"; row: number };

/**
 * The intents that take a drag's marks from `anchor`…`from` to `anchor`…`to`: the rows left behind
 * lose the mark the drag gave them, the rows reached are marked, and the cursor ends on `to`. A row
 * already marked before the drag (Ctrl) keeps its mark; without Ctrl none was, the marks were cleared.
 * @param anchor - The row the drag left from.
 * @param from - The row it was on, or `null` before its first row.
 * @param to - The row it is on now.
 * @param before - Whether a row was marked before the drag.
 * @returns The steps, in order.
 */
export function dragSteps(anchor: number, from: number | null, to: number, before: (row: number) => boolean): DragStep[] {
  if (from === to) return [];
  const steps: DragStep[] = [];
  const lo = Math.min(anchor, to);
  const hi = Math.max(anchor, to);
  let start = anchor;
  if (from !== null) {
    for (let r = Math.min(anchor, from); r <= Math.max(anchor, from); r++) {
      if ((r < lo || r > hi) && !before(r)) steps.push({ to: "toggle", row: r });
    }
    const sameSide = Math.sign(from - anchor) === Math.sign(to - anchor) || from === anchor;
    if (to === anchor || (sameSide && Math.abs(to - anchor) <= Math.abs(from - anchor))) {
      // (nothing new is reached: the drag came back)
      steps.push({ to: "cursor", row: to });
      return steps;
    }
    if (sameSide) start = from;
  }
  steps.push({ to: "cursor", row: start }, { to: "range", row: to });
  return steps;
}

/**
 * Whether a press may start a drag that marks (decision 144): on the rows or the list's
 * background, not in the rename field nor on the scroll bar.
 * @param e - The press.
 * @param list - The list or the grid.
 * @returns `true` when it may.
 */
export function onRows(e: { target: EventTarget; clientX: number }, list: HTMLElement): boolean {
  if (e.target instanceof Element && e.target.closest("input, textarea")) return false;
  // (jsdom draws nothing: no width, no bar)
  return list.clientWidth === 0 || e.clientX - list.getBoundingClientRect().left < list.clientWidth;
}

/** What a view gives a drag: where its rows are, and how they were. */
export interface DragView {
  /** The scrolling list. */
  list: HTMLElement;
  tab: TabId;
  /** The generation of the list as it was pressed: a step sent after its order changed is dropped by Rust. */
  generation: number;
  /** The row under a point of the window, the nearest one off the rows; `null` with no row. */
  rowAt: (x: number, y: number) => number | null;
  /** Whether a row is marked, as drawn; `undefined` for a row not received yet. */
  marked: (row: number) => boolean | undefined;
  steer: Steer;
}

/**
 * A left press in a list or a grid that may become a drag (decision 144). Past
 * `DRAG_THRESHOLD` px, the rows from the one pressed (or the nearest one, from the background) to
 * the one under the pointer are marked: without Ctrl the marks are replaced (« Tout démarquer »
 * first, which keeps the selection for « Restaurer la sélection précédente », Num /), with Ctrl they are added to. The list scrolls when the
 * pointer comes within `DRAG_EDGE` px of its top or bottom, or goes past it. A press on a
 * marked row starts no selection: that drag will move the files (PR 15).
 * @param event - The `mousedown`, button 0.
 * @param view - The list or the grid.
 * @returns Nothing: the drag follows the window's pointer until the button goes up.
 */
export function pressToDrag(event: { clientX: number; clientY: number; ctrlKey: boolean; shiftKey: boolean }, view: DragView): void {
  if (event.shiftKey) return;
  const anchor = view.rowAt(event.clientX, event.clientY);
  if (anchor === null || view.marked(anchor)) return;
  const win = view.list.ownerDocument.defaultView ?? window;
  const add = event.ctrlKey;
  // (with Ctrl, what each row reached was before the drag; one not known then keeps its mark too)
  const was = new Map<number, boolean | undefined>();
  const before = (row: number) => add && was.get(row) !== false;
  let at: number | null = null;
  let dragging = false;
  let x = event.clientX;
  let y = event.clientY;
  let frame = 0;

  const go = (name: string, call: Promise<unknown>) => {
    view.steer.current++;
    send(name, call);
  };
  const follow = () => {
    const row = view.rowAt(x, y);
    if (row === null || row === at) return;
    // (a row reached keeps what it was before the drag marked it)
    for (let r = Math.min(anchor, row); r <= Math.max(anchor, row); r++) if (!was.has(r)) was.set(r, r === anchor ? false : view.marked(r));
    const generation = view.generation;
    for (const step of dragSteps(anchor, at, row, before)) {
      if (step.to === "cursor") go("cursor_to", intents.cursorTo(view.tab, generation, step.row));
      else if (step.to === "range") go("mark_range", intents.markRange(view.tab, generation, step.row));
      else go("mark_row", intents.markRow(view.tab, generation, step.row));
    }
    at = row;
  };
  const scroll = () => {
    frame = 0;
    if (!dragging) return;
    const box = view.list.getBoundingClientRect();
    const top = y - box.top;
    const bottom = box.bottom - y;
    const by =
      top < DRAG_EDGE
        ? -Math.min(DRAG_SPEED, Math.ceil((DRAG_EDGE - top) / 2))
        : bottom < DRAG_EDGE
          ? Math.min(DRAG_SPEED, Math.ceil((DRAG_EDGE - bottom) / 2))
          : 0;
    if (by === 0) return;
    view.list.scrollTop += by;
    follow();
    frame = win.requestAnimationFrame(scroll);
  };
  const move = (e: MouseEvent) => {
    // (the button let go where the window did not hear it: the press is over)
    if ((e.buttons & 1) === 0) {
      up();
      return;
    }
    x = e.clientX;
    y = e.clientY;
    if (!dragging) {
      if (Math.hypot(x - event.clientX, y - event.clientY) < DRAG_THRESHOLD) return;
      dragging = true;
      if (!add) go("act", intents.act("unmarkAll", 1, 1));
    }
    e.preventDefault();
    follow();
    if (frame === 0) frame = win.requestAnimationFrame(scroll);
  };
  const up = () => {
    dragging = false;
    if (frame !== 0) win.cancelAnimationFrame(frame);
    win.removeEventListener("mousemove", move, true);
    win.removeEventListener("mouseup", left, true);
    win.removeEventListener("blur", up);
  };
  // (only the left button ends it; the window left, with Alt Tab, ends it too: no scrolling behind)
  const left = (e: MouseEvent) => {
    if (e.button === 0) up();
  };
  win.addEventListener("mousemove", move, true);
  win.addEventListener("mouseup", left, true);
  win.addEventListener("blur", up);
}
