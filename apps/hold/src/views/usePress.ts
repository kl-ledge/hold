import { useCallback, useLayoutEffect, useRef } from "react";

/**
 * When the press behind a click began: the pointer's or the key's own time, which neither a page that was busy nor a
 * press held changes.
 * @returns The time of `click`'s press, on `performance.now()`'s clock; the click's own without a press (a screen reader's).
 */
export function usePress(): (click: React.MouseEvent) => number {
  const began = useRef<number | null>(null);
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
  return useCallback((click) => began.current ?? click.nativeEvent.timeStamp, []);
}
