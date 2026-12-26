/** A no-break space, between a number and its unit (`24,0 Ko`), and between groups of digits (`41 200`). */
export const NBSP = "\u00a0";

const UNITS = ["Ko", "Mo", "Go", "To", "Po", "Eo"] as const;

/**
 * A size as the list's Size column writes it (`size_fr` in `hold-core/src/format.rs`): `260 o`,
 * `24,0 Ko`, `148,3 Ko`, `1,2 Mo`. Base 1024, one decimal from Ko on, a decimal comma, a no-break
 * space before the unit. For the sizes the snapshot sends as bytes: the measure's.
 * @param bytes - The size.
 * @returns The size, written.
 */
export function sizeFr(bytes: number): string {
  if (bytes < 1024) return `${bytes}${NBSP}o`;
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit + 1 < UNITS.length) {
    value /= 1024;
    unit += 1;
  }
  let tenths = Math.round(value * 10);
  // 1023,96 Ko is written 1,0 Mo, never 1024,0 Ko
  if (tenths >= 10_240 && unit + 1 < UNITS.length) {
    unit += 1;
    tenths = Math.round((value / 1024) * 10);
  }
  return `${Math.floor(tenths / 10)},${tenths % 10}${NBSP}${UNITS[unit]}`;
}

/**
 * A count as the summary writes it (`count_fr` in `hold-core/src/messages.rs`): digits grouped by
 * three with a no-break space (`41 200`).
 * @param n - The count.
 * @returns The count, written.
 */
export function countFr(n: number): string {
  return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, NBSP);
}

/**
 * `n` and its noun, singular for 0 and 1 as French writes it (`1 dossier`, `6 dossiers`).
 * @param n - The count.
 * @param singular - The noun for 0 and 1.
 * @param plural - The noun for more.
 * @returns The count and its noun.
 */
export function counted(n: number, singular: string, plural: string): string {
  return `${countFr(n)} ${n <= 1 ? singular : plural}`;
}
