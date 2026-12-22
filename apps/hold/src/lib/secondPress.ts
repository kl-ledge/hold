/** Windows' default time between the presses of a double click, in milliseconds. */
const DOUBLE_CLICK_MS = 500;
/** How far apart they may be, in pixels. */
const NEAR = 5;

/**
 * Called on the click that closes something over the panes: the second press of a double click
 * would land on what was behind, and move the cursor or open a row. It is stopped before any
 * element sees it; a press elsewhere, or later, goes through.
 * @param event - The click, for its place.
 */
export function swallowSecondPress(event: { clientX: number; clientY: number; detail: number }): void {
  // (Entrée or Espace on a button: no press follows)
  if (event.detail === 0) return;
  const types = ["mousedown", "mouseup", "click", "dblclick"] as const;
  const swallow = (e: MouseEvent) => {
    if (Math.abs(e.clientX - event.clientX) > NEAR || Math.abs(e.clientY - event.clientY) > NEAR) return;
    e.preventDefault();
    e.stopPropagation();
  };
  // (the click that called this is past the window already)
  for (const type of types) window.addEventListener(type, swallow, true);
  setTimeout(() => {
    for (const type of types) window.removeEventListener(type, swallow, true);
  }, DOUBLE_CLICK_MS);
}
