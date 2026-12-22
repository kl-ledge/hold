/** Windows' default time between the presses of a double click, in milliseconds. */
const DOUBLE_CLICK_MS = 500;
/** How far apart they may be, in pixels. */
const NEAR = 5;

/** The longest a press stopped is waited for: its release may never come (let go outside the window). */
const HELD_MS = 5000;

/**
 * Called on the click that closes something over the panes: the second press of a double click
 * would land on what was behind, and move the cursor or open a row. It is stopped before any
 * element sees it, its release included; a press elsewhere, or
 * later, goes through.
 * @param event - The click, for its place.
 */
export function swallowSecondPress(event: { clientX: number; clientY: number; detail: number }): void {
  // (Entrée or Espace on a button: no press follows)
  if (event.detail === 0) return;
  const types = ["mousedown", "mouseup", "click", "dblclick"] as const;
  let stopped = false;
  let timer = 0;
  const over = () => {
    clearTimeout(timer);
    for (const type of types) window.removeEventListener(type, onMouse, true);
  };
  const waitFor = (ms: number) => {
    clearTimeout(timer);
    timer = window.setTimeout(over, ms);
  };
  const onMouse = (e: MouseEvent) => {
    if (e.type === "mousedown") {
      const near = Math.abs(e.clientX - event.clientX) <= NEAR && Math.abs(e.clientY - event.clientY) <= NEAR;
      // (elsewhere, or a third press: the double click is over)
      if (stopped || !near) return over();
      stopped = true;
      waitFor(HELD_MS);
    } else if (!stopped) return;
    e.preventDefault();
    e.stopPropagation();
    // (the click and the double click come with the release, at once)
    if (e.type === "mouseup") waitFor(0);
  };
  // (the click that called this is past the window already)
  for (const type of types) window.addEventListener(type, onMouse, true);
  waitFor(DOUBLE_CLICK_MS);
}
