import { useCallback, useLayoutEffect, useRef } from "react";
import { usePress } from "./usePress";

/** How long a button that loses something waits, once its window is drawn. */
const DELAY = 500;

/**
 * Keeps a button that deletes or replaces from a click meant for what was there before its window: a click counts when
 * its press began 500 ms or more after the window was drawn, and never as the second of a double click. The time is the
 * press's own, so that neither a page that was busy nor a press held makes an early one count. The button looks the
 * same meanwhile.
 * @param question - What the window asks: drawn with another, it waits again.
 * @returns Whether `click` counts, one from the keyboard too.
 */
export function useArmed(question: string): (click: React.MouseEvent) => boolean {
  const drawn = useRef(Infinity);
  const pressed = usePress();
  useLayoutEffect(() => {
    drawn.current = performance.now();
    // (nothing is on screen before the next frame)
    const frame = requestAnimationFrame(() => (drawn.current = performance.now()));
    return () => cancelAnimationFrame(frame);
  }, [question]);
  return useCallback((click) => click.detail <= 1 && pressed(click) - drawn.current >= DELAY, [pressed]);
}
