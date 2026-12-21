import { useEffect, useState } from "react";

/** How long the list must stay still before the rows in view ask for their own pictures. */
export const SETTLE_MS = 100;

/**
 * The rows in view once the list has stayed still for {@link SETTLE_MS}: a file's own
 * picture (a program's icon, a thumbnail) is asked only for them, so that a scroll through
 * 100 000 rows asks for none of the rows it passes.
 * @param listKey - The tab and its folder.
 * @param first - The first row in view.
 * @param last - The last row in view.
 * @returns Whether row `i` was in view when the list last stood still.
 */
export function useSettled(listKey: string, first: number, last: number): (i: number) => boolean {
  const [settled, setSettled] = useState<{ listKey: string; first: number; last: number } | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => setSettled({ listKey, first, last }), SETTLE_MS);
    return () => clearTimeout(timer);
  }, [listKey, first, last]);
  return (i) => settled !== null && settled.listKey === listKey && i >= settled.first && i <= settled.last;
}
