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
 * A left press in a list or a grid that may become a drag (decisions 144, 161). Past
 * `DRAG_THRESHOLD` px, the rows from the one pressed (or the nearest one, from the background) to
 * the one under the pointer are marked: without Ctrl they replace the marks (Rust unmarks the
 * others first, which keeps them for « Restaurer la sélection précédente », Num /), with Ctrl they
 * are added to them. Each step sends Rust only the row pressed and the row reached: Rust keeps the
 * marks from before the drag, every row's, and gives a row the drag left the mark it had (the
 * page does not know the rows it has not received). The list scrolls when the pointer comes within
 * `DRAG_EDGE` px of its top or bottom, or goes past it. A press on a marked row starts no
 * selection: that drag will move the files (PR 15).
 * @param event - The `mousedown`, button 0.
 * @param view - The list or the grid.
 * @returns Nothing: the drag follows the window's pointer until the button goes up, the window is
 * left or Échap is pressed.
 */
export function pressToDrag(event: { clientX: number; clientY: number; ctrlKey: boolean; shiftKey: boolean }, view: DragView): void {
  if (event.shiftKey) return;
  const anchor = view.rowAt(event.clientX, event.clientY);
  if (anchor === null || view.marked(anchor)) return;
  const win = view.list.ownerDocument.defaultView ?? window;
  const add = event.ctrlKey;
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
    // (`first`: Rust starts from the marks as they are, even if an earlier drag's end was lost)
    go("drag_mark", intents.dragMark(view.tab, view.generation, anchor, row, add, at === null));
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
    }
    e.preventDefault();
    follow();
    if (frame === 0) frame = win.requestAnimationFrame(scroll);
  };
  const up = () => {
    // (Rust forgets the marks it kept for the drag)
    if (at !== null) send("drag_mark_end", intents.dragMarkEnd());
    at = null;
    dragging = false;
    if (frame !== 0) win.cancelAnimationFrame(frame);
    win.removeEventListener("mousemove", move, true);
    win.removeEventListener("mouseup", left, true);
    win.removeEventListener("blur", up);
    win.removeEventListener("keydown", escape, true);
  };
  // (only the left button ends it; the window left, with Alt Tab, ends it too: no scrolling behind)
  const left = (e: MouseEvent) => {
    if (e.button === 0) up();
  };
  // (Échap ends it too; the key still does what it does)
  const escape = (e: KeyboardEvent) => {
    if (e.key === "Escape") up();
  };
  win.addEventListener("mousemove", move, true);
  win.addEventListener("mouseup", left, true);
  win.addEventListener("blur", up);
  win.addEventListener("keydown", escape, true);
}
