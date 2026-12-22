import { intents } from "./ipc";
import { send } from "./send";
import type { TabId } from "./snapshot";

/**
 * A click on row `row` of the list drawn at `generation`: with Ctrl it marks or unmarks the row,
 * with Shift it marks the rows from the cursor's to it, and in both cases and alone the cursor goes
 * there. Rust drops it if the order of the rows changed since (a mark or a size does not change it).
 * @param event - The `mousedown`, for its modifiers.
 * @param tab - The tab.
 * @param generation - The generation the row was drawn at.
 * @param row - The row.
 */
export function clickRow(event: { ctrlKey: boolean; shiftKey: boolean }, tab: TabId, generation: number, row: number): void {
  if (event.ctrlKey) send("mark_row", intents.markRow(tab, generation, row));
  else if (event.shiftKey) send("mark_range", intents.markRange(tab, generation, row));
  else send("cursor_to", intents.cursorTo(tab, generation, row));
}
