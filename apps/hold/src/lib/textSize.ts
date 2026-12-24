import { createContext, useContext } from "react";
import type { TextSize } from "./snapshot";

/** The list's row height for each text size (spec lot 6, « Compléments pour la PR 5 »: 12/24, 13/28, 15/32 px). */
export const ROW_HEIGHTS: Record<TextSize, number> = { small: 24, normal: 28, large: 32 };

/** The text size the files window wears (`Snapshot.theme.textSize`); the title bar keeps the normal one. */
export const TextSizeContext = createContext<TextSize>("normal");

/**
 * The list's row height for the text size of the moment.
 * @returns 24, 28 or 32 px.
 */
export function useRowHeight(): number {
  return ROW_HEIGHTS[useContext(TextSizeContext)];
}
