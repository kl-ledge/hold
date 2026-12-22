import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";

/** The space kept above or below the cursor's row when the view scrolls to it: the list's padding. */
const PAD = 4;

/** Where a list was when it left the screen (the quick view took its pane's place). */
interface Place {
  /** Its rows: the folder and the generation. */
  rows: string;
  /** Its scroll. */
  top: number;
  /** The top of the cursor's row. */
  cursorTop: number;
}

/**
 * Counts the keys and clicks that move the cursor (`act`, a click on a row): the view scrolls
 * to the cursor after one of them, not when a batch of the listing only changes its row number.
 */
export interface Steer {
  /** Incremented by each key or click sent to Rust. */
  current: number;
  /** The places of the lists that left the screen, by tab and view: each comes back to its own. */
  places?: Map<string, Place>;
}

/**
 * Keeps the cursor's row in view by the smallest scroll, as Total Commander does; another
 * list (tab or folder) starts at the top.
 * @param el - The scrolled box.
 * @param listKey - The tab and its folder.
 * @param cursorTop - The top of the cursor's row or tile, in the box's content.
 * @param cursorHeight - Its height.
 * @param lastKey - The list shown before, updated here.
 * @returns The new `scrollTop`, or `null` when it stays.
 */
export function followCursor(el: HTMLElement, listKey: string, cursorTop: number, cursorHeight: number, lastKey: { current: string }): number | null {
  let top = el.scrollTop;
  if (lastKey.current !== listKey) {
    lastKey.current = listKey;
    top = 0;
  }
  const height = el.clientHeight;
  if (height > 0) {
    if (cursorTop < top) top = Math.max(0, cursorTop - PAD);
    else if (cursorTop + cursorHeight > top + height) top = cursorTop + cursorHeight + PAD - height;
  }
  if (top === el.scrollTop) return null;
  el.scrollTop = top;
  return el.scrollTop;
}

/**
 * Scrolls the box `ref` points at to the cursor: always for another list, after a key or a
 * click (`steer` moved), and when a batch moves the cursor's row only as long as the wheel or
 * the scroll bar has not taken the view elsewhere since. A list that comes back on screen with
 * the same rows is where it was, the cursor in view or not,
 * unless it moved meanwhile.
 * @param ref - The scrolled box.
 * @param listKey - The tab and its folder.
 * @param cursorTop - The top of the cursor's row or tile.
 * @param cursorHeight - Its height.
 * @param viewHeight - The box's height, to follow again when it changes.
 * @param steer - The keys and clicks sent so far.
 * @param scrolled - Tells the viewport of a scroll made here.
 * @param place - `tab`, the tab and its view, and `rows`, its folder and generation.
 */
export function useFollowCursor(
  ref: RefObject<HTMLElement | null>,
  listKey: string,
  cursorTop: number,
  cursorHeight: number,
  viewHeight: number,
  steer: Steer,
  scrolled: (top: number) => void,
  place: { tab: string; rows: string },
): void {
  const lastKey = useRef("");
  const lastSteer = useRef(steer.current);
  const ours = useRef(0);
  // the wheel or the scroll bar took the view away from the cursor
  const away = useRef(false);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onScroll = () => {
      if (el.scrollTop !== ours.current) away.current = true;
    };
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, [ref]);
  const { tab, rows } = place;
  const places = steer.places;
  const cursorNow = useRef(cursorTop);
  useLayoutEffect(() => {
    cursorNow.current = cursorTop;
  }, [cursorTop]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    return () => void places?.set(tab, { rows, top: el.scrollTop, cursorTop: cursorNow.current });
  }, [ref, places, tab, rows]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const back = lastKey.current === "" ? places?.get(tab) : undefined;
    if (back?.rows === rows) {
      lastKey.current = listKey;
      el.scrollTop = back.top;
      ours.current = el.scrollTop;
      away.current = back.cursorTop === cursorTop && (cursorTop < el.scrollTop || cursorTop + cursorHeight > el.scrollTop + el.clientHeight);
      scrolled(el.scrollTop);
    } else if (lastKey.current !== listKey || lastSteer.current !== steer.current) away.current = false;
    lastSteer.current = steer.current;
    if (away.current) return;
    const top = followCursor(el, listKey, cursorTop, cursorHeight, lastKey);
    ours.current = el.scrollTop;
    if (top !== null) scrolled(top);
  }, [ref, listKey, cursorTop, cursorHeight, viewHeight, steer, scrolled, places, tab, rows]);
}
