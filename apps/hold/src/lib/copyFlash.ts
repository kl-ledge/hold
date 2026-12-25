import { useEffect, useRef, useState } from "react";
import type { Copied, Snapshot } from "./snapshot";

/** How long what was copied stays lit, in ms: the fade of `.hold-copied` (600 ms) and a little more. */
export const FLASH_MS = 700;

/** The place a copy was taken from, as it was then: another folder or other marks are no longer it. */
function placeOf(snapshot: Snapshot, copied: Copied): string | null {
  const tab = snapshot.panes.find((p) => p.tab.id === copied.tab)?.tab;
  return tab ? `${tab.id}:${tab.marked}:${tab.path}` : null;
}

/**
 * What lights up now: the paths or names the clipboard just took, for {@link FLASH_MS}. A copy made before the
 * window's first snapshot does not, nor does one whose tab went elsewhere since.
 * @param snapshot - The snapshot, or `null` before the first.
 * @returns The copy to light up, or `null`.
 */
export function useCopyFlash(snapshot: Snapshot | null): Copied | null {
  const copied = snapshot?.copied ?? null;
  const place = snapshot && copied && placeOf(snapshot, copied);
  const seq = copied?.seq ?? 0;
  const seen = useRef<number | null>(null);
  const [lit, setLit] = useState<{ copied: Copied; place: string } | null>(null);
  const loaded = snapshot !== null;
  useEffect(() => {
    if (!loaded) return;
    const fresh = seen.current !== null && seen.current !== seq;
    seen.current = seq;
    if (fresh && copied && place !== null) setLit({ copied, place });
    // (a copy is told by its number alone)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loaded, seq]);
  useEffect(() => {
    if (!lit) return;
    const timer = window.setTimeout(() => setLit(null), FLASH_MS);
    return () => window.clearTimeout(timer);
  }, [lit]);
  return lit && lit.place === place ? lit.copied : null;
}

/**
 * Whether a row lights up.
 * @param flash - What was copied from the row's tab, or `null`.
 * @param row - The row.
 * @param marked - It is marked.
 * @returns `true` when it was copied.
 */
export function lights(flash: Copied | null, row: number, marked: boolean): boolean {
  return flash !== null && (flash.what.kind === "row" ? flash.what.row === row : flash.what.kind === "marked" && marked);
}
