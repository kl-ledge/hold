import { useCallback, useLayoutEffect, useRef } from "react";

/** How long a button that loses something waits, once its window is drawn. */
const DELAY = 500;

/**
 * Keeps a button that deletes or replaces from a click meant for what was there before its window: a click counts once
 * the window has been drawn for 500 ms, and never as the second of a double click. The button looks the same meanwhile.
 * @param question - What the window asks: drawn with another, it waits again.
 * @returns Whether `click` counts, one from the keyboard too.
 */
export function useArmed(question: string): (click: React.MouseEvent) => boolean {
  const drawn = useRef(Infinity);
  useLayoutEffect(() => {
    drawn.current = performance.now();
    // (nothing is on screen before the next frame)
    const frame = requestAnimationFrame(() => (drawn.current = performance.now()));
    return () => cancelAnimationFrame(frame);
  }, [question]);
  return useCallback((click) => click.detail <= 1 && performance.now() - drawn.current >= DELAY, []);
}
