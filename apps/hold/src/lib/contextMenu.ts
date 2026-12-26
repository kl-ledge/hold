import { contextMenu } from "./ipc";
import { send } from "./send";
import type { MenuAt, TabId } from "./snapshot";

/**
 * A right-click in the list: Windows' menu for the row (alone, or the marks if it is marked),
 * or for the folder under the rows. The browser's own menu never opens.
 * @param event - The `contextmenu`, for its place.
 * @param tab - The tab.
 * @param generation - The generation the row or the list was drawn at.
 * @param at - The row, or under the rows.
 */
export function rightClick(
  event: { clientX: number; clientY: number; preventDefault: () => void; stopPropagation: () => void },
  tab: TabId,
  generation: number,
  at: Exclude<MenuAt, "selection">,
): void {
  event.preventDefault();
  event.stopPropagation();
  send("context_menu", contextMenu(tab, generation, at, event.clientX, event.clientY));
}

/**
 * Maj F10 or the menu key: Windows' menu for the selection, under the cursor's row (its left,
 * a little in), or at the list's top left when the row is not drawn.
 * @param tab - The tab.
 * @param generation - The generation the list is drawn at.
 * @param cursorRow - The cursor's row in the page, if drawn.
 * @param list - The list, if drawn.
 * @param at - The selection's whole menu, or (lot 8, decision 256) the rows of « Étiquette » or « Regrouper par » alone.
 */
export function menuKey(
  tab: TabId,
  generation: number,
  cursorRow: Element | null,
  list: Element | null,
  at: "selection" | "tag" | "groupBy" = "selection",
): void {
  const box = (cursorRow ?? list)?.getBoundingClientRect();
  const [x, y] = box ? [box.left + 24, cursorRow ? box.bottom : box.top + 8] : [0, 0];
  send("context_menu", contextMenu(tab, generation, at, x, y));
}
