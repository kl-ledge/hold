import { useCallback, useLayoutEffect, useRef, type RefObject } from "react";
import { usePress } from "./usePress";

/** How long after a button moved a press may still be meant for what was there. */
const DELAY = 500;
/** The places a button leaves that are kept: more than it can leave in the delay a person sees. */
const KEPT = 20;

/** Where a button was, `null` when it was not there, and until when. */
interface Left {
  at: DOMRect | null;
  until: number;
}

/** Clicks in a row, as Windows counts them (`detail` 1, 2, 3): all on `on`, or `mixed`; `done`, one of them counted. */
interface Run {
  on: Element | null;
  mixed: boolean;
  done: boolean;
}

const holds = (r: DOMRect, x: number, y: number) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
const meet = (a: DOMRect, b: DOMRect) => a.left <= b.right && b.left <= a.right && a.top <= b.bottom && b.top <= a.bottom;

/**
 * Keeps the buttons of a list that moves by itself (`data-steady`) from a press meant for what was there: a click counts
 * when the button has been under the pointer for 500 ms. Clicks in a row count once, and only if all were on that button:
 * someone in a hurry is heard as soon as the 500 ms are over, but never on a line that comes under their clicks. One that
 * shifts by less than itself still counts, so that it can be pressed while its line changes. From the keyboard, a button that has
 * the focus always counts; one pressed through its line has been there for 500 ms.
 * @param box - The list, whose buttons are measured each time it is drawn.
 * @param covered - A window is over it: once it goes, every button is new.
 * @returns `steady`, whether `click` counts, and `moved`, to call when a line was drawn alone with another height.
 */
export function useSteady(box: RefObject<HTMLElement | null>, covered: boolean): { steady: (click: React.MouseEvent) => boolean; moved: () => void } {
  const places = useRef(new WeakMap<Element, { now: DOMRect; left: Left[] }>());
  const run = useRef<Run>({ on: null, mixed: true, done: false });
  const pressed = usePress();
  useLayoutEffect(() => {
    // (every click of the page: the one before may have been on a window over the list)
    const clicked = (event: MouseEvent) => {
      const on = event.target instanceof Element ? (event.target.closest("button") ?? event.target) : null;
      if (event.detail === 1) run.current = { on, mixed: false, done: false };
      else if (event.detail > 1 && run.current.on !== on) run.current.mixed = true;
    };
    window.addEventListener("click", clicked, true);
    return () => window.removeEventListener("click", clicked, true);
  }, []);
  const measure = useCallback(
    (byPerson: boolean) => {
      const drawn: Left[] = [];
      for (const button of box.current?.querySelectorAll("[data-steady]") ?? []) {
        const now = button.getBoundingClientRect();
        const was = places.current.get(button);
        // (one the person never saw stays new)
        if (byPerson && !was) continue;
        const left = was?.left ?? [];
        if (!byPerson && (!was || was.now.left !== now.left || was.now.top !== now.top)) {
          const gone = { at: was?.now ?? null, until: performance.now() };
          left.push(gone);
          drawn.push(gone);
        }
        places.current.set(button, { now, left: left.slice(-KEPT) });
      }
      // (nothing is on screen before the next frame)
      if (drawn.length > 0) requestAnimationFrame((at) => drawn.forEach((gone) => (gone.until = Math.max(gone.until, at))));
    },
    [box],
  );
  useLayoutEffect(() => {
    if (covered) places.current = new WeakMap();
    else measure(false);
  });
  useLayoutEffect(() => {
    const list = box.current;
    // (the person's own scroll moves the list under the pointer: they see it)
    const scrolled = () => measure(true);
    list?.addEventListener("scroll", scrolled);
    return () => list?.removeEventListener("scroll", scrolled);
  }, [box, measure]);
  const steady = useCallback(
    (click: React.MouseEvent) => {
      const button = click.currentTarget;
      const pointer = click.detail > 0;
      if (pointer && (run.current.mixed || run.current.done)) return false;
      if (!pointer && button === document.activeElement) return true;
      const place = places.current.get(button);
      const at = pressed(click);
      const late = place?.left.filter(({ until }) => at - until < DELAY) ?? [];
      const counts = late.every(({ at: was }) => was !== null && (pointer ? holds(was, click.clientX, click.clientY) : meet(was, place!.now)));
      if (pointer) run.current.done = counts;
      return counts;
    },
    [pressed],
  );
  return { steady, moved: useCallback(() => measure(false), [measure]) };
}
