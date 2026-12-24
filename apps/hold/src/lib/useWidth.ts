import { useLayoutEffect, useState, type RefObject } from "react";

/**
 * The width of the box `ref` points at, in CSS px, followed as it is resized (the window, Ctrl F11, Taille de
 * l'interface): a pane's width depends on all of them, which no `@media` can say.
 * @param ref - The box.
 * @returns Its width, or `null` while it is not laid out (and where nothing is, as in tests).
 */
export function useWidth(ref: RefObject<HTMLElement | null>): number | null {
  const [width, setWidth] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver !== "function") return;
    const read = () => {
      const px = el.getBoundingClientRect().width;
      setWidth(px > 0 ? px : null);
    };
    read();
    const observer = new ResizeObserver(read);
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}
