import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import type { TabId } from "./snapshot";

/** The space kept above or below the cursor's row when the view scrolls to it: the list's padding. */
const PAD = 4;

/** Where a list was when it left the screen: the quick view took its pane's place. */
export interface Place {
  /** Its view, folder and generation: the same rows, drawn the same way. */
  list: string;
  /** The cursor's row. */
  cursor: number;
  /** Its scroll. */
  top: number;
}

/**
 * Counts the keys and clicks that move the cursor (`act`, a click on a row): the view scrolls
 * to the cursor after one of them, not when a batch of the listing only changes its row number.
 */
export interface Steer {
  /** Incremented by each key or click sent to Rust. */
  current: number;
  /** The places of the lists that left the screen, by tab (see `useKeptPlace`). */
  places?: Map<TabId, Place>;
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
 * the scroll bar has not taken the view elsewhere since.
 * @param ref - The scrolled box.
 * @param listKey - The tab and its folder.
 * @param cursorTop - The top of the cursor's row or tile.
 * @param cursorHeight - Its height.
 * @param viewHeight - The box's height, to follow again when it changes.
 * @param steer - The keys and clicks sent so far.
 * @param scrolled - Tells the viewport of a scroll made here.
 * @returns Puts the box at a scroll of its own, as the wheel would: with the cursor out of
 * view, the list then stays there until a key or a click.
 */
export function useFollowCursor(
  ref: RefObject<HTMLElement | null>,
  listKey: string,
  cursorTop: number,
  cursorHeight: number,
  viewHeight: number,
  steer: Steer,
  scrolled: (top: number) => void,
): (top: number) => void {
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
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (lastKey.current !== listKey || lastSteer.current !== steer.current) away.current = false;
    lastSteer.current = steer.current;
    if (away.current) return;
    const top = followCursor(el, listKey, cursorTop, cursorHeight, lastKey);
    ours.current = el.scrollTop;
    if (top !== null) scrolled(top);
  }, [ref, listKey, cursorTop, cursorHeight, viewHeight, steer, scrolled]);
  return (top) => {
    const el = ref.current;
    if (!el) return;
    el.scrollTop = top;
    ours.current = el.scrollTop;
    away.current = cursorTop < el.scrollTop || cursorTop + cursorHeight > el.scrollTop + el.clientHeight;
    scrolled(el.scrollTop);
  };
}

/**
 * Brings a list drawn again back where it was when it left the screen, if neither its rows nor
 * its cursor have changed since; else the list is on its cursor, as any other. Done once, when
 * the box's real size is known: before, the Icons view does not know its columns.
 * @param ref - The scrolled box.
 * @param measured - The box's size is the real one.
 * @param steer - The kept places.
 * @param tab - The tab.
 * @param place - The list and its cursor now.
 * @param put - Puts the box at a scroll (`useFollowCursor`, called before this).
 */
export function useKeptPlace(
  ref: RefObject<HTMLElement | null>,
  measured: boolean,
  steer: Steer,
  tab: TabId,
  place: Omit<Place, "top">,
  put: (top: number) => void,
): void {
  const [kept] = useState(() => steer.places?.get(tab));
  const now = useRef({ tab, place, put });
  useLayoutEffect(() => {
    now.current = { tab, place, put };
  });
  useLayoutEffect(() => {
    if (!measured || !kept) return;
    const { place, put } = now.current;
    if (kept.list === place.list && kept.cursor === place.cursor) put(kept.top);
  }, [measured, kept]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    return () => {
      const { tab, place } = now.current;
      steer.places?.set(tab, { ...place, top: el.scrollTop });
    };
  }, [ref, steer]);
}
