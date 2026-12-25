import { useCallback, useLayoutEffect, useRef } from "react";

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
  // when the press under way began, the pointer's or a key's; `null` without one (a screen reader's click)
  const began = useRef<number | null>(null);
  useLayoutEffect(() => {
    drawn.current = performance.now();
    // (nothing is on screen before the next frame)
    const frame = requestAnimationFrame(() => (drawn.current = performance.now()));
    return () => cancelAnimationFrame(frame);
  }, [question]);
  useLayoutEffect(() => {
    const press = (event: Event) => {
      if (!(event instanceof KeyboardEvent && event.repeat)) began.current = event.timeStamp;
    };
    // (the click comes in the same task as the release: the press is forgotten after it)
    const release = () => {
      const was = began.current;
      setTimeout(() => began.current === was && (began.current = null));
    };
    const [presses, releases] = [
      ["pointerdown", "keydown"],
      ["pointerup", "pointercancel", "keyup"],
    ] as const;
    for (const type of presses) window.addEventListener(type, press, true);
    for (const type of releases) window.addEventListener(type, release, true);
    return () => {
      for (const type of presses) window.removeEventListener(type, press, true);
      for (const type of releases) window.removeEventListener(type, release, true);
    };
  }, []);
  return useCallback((click) => click.detail <= 1 && (began.current ?? click.nativeEvent.timeStamp) - drawn.current >= DELAY, []);
}
