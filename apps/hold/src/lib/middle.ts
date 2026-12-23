/**
 * `text` cut by the middle to `max` characters, the start a little shorter than the end, as the
 * lot 5 mockup cuts a path (`mid()` of `docs/mockups/lot-5/Recherche.dc.html`): the drive stays
 * at the start, the last folder at the end. Characters are counted by code point, so that a cut
 * never splits one.
 * @param text - `C:\Users\jdupont\Documents\Factures\Énergie`.
 * @param max - The most characters kept, `…` included.
 * @returns The text, or `C:\Users\jd…ures\Énergie`.
 */
export function middle(text: string, max: number): string {
  const chars = [...text];
  if (chars.length <= max) return text;
  const head = Math.ceil((max - 1) * 0.45);
  return `${chars.slice(0, head).join("")}…${chars.slice(chars.length - (max - 1 - head)).join("")}`;
}
