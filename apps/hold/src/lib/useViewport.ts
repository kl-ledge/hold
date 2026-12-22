import { useCallback, useLayoutEffect, useState, type RefObject } from "react";

/** The scrolled box's size and scroll, as the virtualised list and grid read them. */
export interface Viewport {
  /** `scrollTop`. */
  top: number;
  /** `clientHeight`. */
  height: number;
  /** `clientWidth`. */
  width: number;
  /** The size is the box's own, no longer the stand-in's. */
  measured: boolean;
}

/** A size to work with before the box is laid out (and in tests, where nothing is). */
const FALLBACK = { height: 600, width: 900 };

/**
 * Reads `scrollTop`, `clientHeight` and `clientWidth` of the box `ref` points at, and follows
 * them as it scrolls and resizes.
 * @param ref - The scrolled box.
 * @returns Its viewport, and a setter for a scroll the caller makes itself (so that the rows
 * drawn follow before the paint).
 */
export function useViewport(ref: RefObject<HTMLElement | null>): [Viewport, (top: number) => void] {
  const [view, setView] = useState<Viewport>({ top: 0, ...FALLBACK, measured: false });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () =>
      setView((v) => {
        const next = { top: el.scrollTop, height: el.clientHeight || FALLBACK.height, width: el.clientWidth || FALLBACK.width, measured: true };
        return next.top === v.top && next.height === v.height && next.width === v.width && v.measured ? v : next;
      });
    read();
    el.addEventListener("scroll", read, { passive: true });
    const observer = typeof ResizeObserver === "function" ? new ResizeObserver(read) : null;
    observer?.observe(el);
    return () => {
      el.removeEventListener("scroll", read);
      observer?.disconnect();
    };
  }, [ref]);
  const scrolled = useCallback((top: number) => setView((v) => (v.top === top ? v : { ...v, top })), []);
  return [view, scrolled];
}
