/**
 * `text` cut by the middle to `max` characters, the start a little shorter than the end, as the
 * lot 5 mockup cuts a path (`mid()` of `docs/mockups/lot-5/Recherche.dc.html`): the drive stays
 * at the start, the last folder at the end. Characters are counted by code point, so that a cut
 * never splits one.
 * @param text - `C:\Users\jdupont\Documents\Factures\Énergie`.
 * @param max - The most characters kept, `…` included.
 * @param keep - The characters kept at the start instead (the duplicates keep only the root, decision 253),
 *   when that leaves at least {@link MIN_TAIL} at the end; otherwise the start is the search's.
 * @returns The text, or `C:\Users\jd…ures\Énergie`.
 */
export function middle(text: string, max: number, keep?: number): string {
  const chars = [...text];
  if (chars.length <= max) return text;
  const head = keep !== undefined && max - 1 - keep >= MIN_TAIL ? keep : Math.ceil((max - 1) * 0.45);
  return `${chars.slice(0, head).join("")}…${chars.slice(chars.length - (max - 1 - head)).join("")}`;
}

/** The fewest characters a given start must leave at the end, or the start is the search's. */
export const MIN_TAIL = 8;

/**
 * The root of a Windows path, in characters: `C:\` or `\\serveur\partage\`; 0 when there is none.
 * @param path - `C:\Users\Marie` or `\\nas\photos\2026`.
 * @returns 3, 13.
 */
export function pathRoot(path: string): number {
  const unc = /^\\\\[^\\]+\\[^\\]+\\?/.exec(path);
  if (unc) return [...unc[0]].length;
  return /^[A-Za-z]:\\/.test(path) ? 3 : 0;
}
