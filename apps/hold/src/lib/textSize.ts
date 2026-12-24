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

/**
 * The characters of a search's « Dossier » column, cut by the middle: 24 at 12 and 14 px; at 11 px Geist Mono's advance
 * rounds to 7 px, so 22 fit its 155 px.
 * @returns How many characters the column shows.
 */
export function useFolderChars(): number {
  return useContext(TextSizeContext) === "small" ? 22 : 24;
}
