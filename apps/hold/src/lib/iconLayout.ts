/** A tile of the Icons view: 112 × 132 px, 8 px apart, 12 px from the edges (the mockup's grid). */
export const TILE = { width: 112, height: 132, gap: 8, pad: 12 };
/** A group's band in the Icons view (lot 8, decision 258): the whole width, 28 px high, 8 px below what is above it. */
export const BAND = { height: 28 };

const pitchX = TILE.width + TILE.gap;
const pitchY = TILE.height + TILE.gap;

/** Rows laid out together: a group's band (one row), or tiles in lines of `columns`. */
type Run = { start: number; end: number; top: number; band: boolean };

/** Where every row of the Icons view goes: the bands of the groups, each group's tiles on lines of their own. */
export type IconLayout = { columns: number; runs: Run[]; height: number };

/**
 * Lays out the Icons view (lot 8, decision 258 (b)): tiles in lines of `columns`; a group's
 * header is a band across the whole width, and the tiles after it start a new line.
 * @param rowCount - How many rows the tab draws.
 * @param heads - The rows that are group headers, in order (`TabView.groupRows`).
 * @param columns - Tiles a line holds.
 * @returns The layout.
 */
export function iconLayout(rowCount: number, heads: readonly number[], columns: number): IconLayout {
  const across = Math.max(1, columns);
  const runs: Run[] = [];
  let y = TILE.pad;
  let row = 0;
  const tiles = (end: number) => {
    if (end <= row) return;
    runs.push({ start: row, end, top: y, band: false });
    y += Math.ceil((end - row) / across) * pitchY;
  };
  for (const head of heads) {
    if (head < row || head >= rowCount) continue;
    tiles(head);
    runs.push({ start: head, end: head + 1, top: y, band: true });
    y += BAND.height + TILE.gap;
    row = head + 1;
  }
  tiles(rowCount);
  return { columns: across, runs, height: rowCount > 0 ? y - TILE.gap + TILE.pad : 0 };
}

/**
 * The run that holds `row`, or the last one whose top is at or above `y`.
 * @param runs - The layout's runs.
 * @param pick - Whether a run is at or before what is looked for.
 * @returns Its index, 0 when none is before.
 */
function runIndex(runs: readonly Run[], pick: (run: Run) => boolean): number {
  let lo = 0;
  let hi = runs.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (pick(runs[mid]!)) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/**
 * Where row `row` is drawn.
 * @param layout - The layout.
 * @param row - The row.
 * @returns Its top and left, its height, and whether it is a band; `null` when it is not laid out.
 */
export function placeOf(layout: IconLayout, row: number): { top: number; left: number; height: number; band: boolean } | null {
  const { runs, columns } = layout;
  if (runs.length === 0 || row < 0 || row >= runs[runs.length - 1]!.end) return null;
  const run = runs[runIndex(runs, (r) => r.start <= row)]!;
  if (run.band) return { top: run.top, left: TILE.pad, height: BAND.height, band: true };
  const i = row - run.start;
  return {
    top: run.top + Math.floor(i / columns) * pitchY,
    left: TILE.pad + (i % columns) * pitchX,
    height: TILE.height,
    band: false,
  };
}

/**
 * The row at a point of the grid, in its own coordinates (scroll included): a band, or the
 * tile of the line under the point nearest it.
 * @param layout - The layout.
 * @param x - From the grid's left edge.
 * @param y - From the grid's top edge.
 * @returns The row, `null` with no rows.
 */
export function rowAtPoint(layout: IconLayout, x: number, y: number): number | null {
  const { runs, columns } = layout;
  if (runs.length === 0) return null;
  const run = runs[runIndex(runs, (r) => r.top <= y)]!;
  if (run.band) return run.start;
  const lines = Math.ceil((run.end - run.start) / columns);
  const line = Math.min(lines - 1, Math.max(0, Math.floor((y - run.top) / pitchY)));
  const column = Math.min(columns - 1, Math.max(0, Math.floor((x - TILE.pad) / pitchX)));
  return Math.min(run.end - 1, run.start + line * columns + column);
}

/**
 * The rows between two heights of the grid, whole lines.
 * @param layout - The layout.
 * @param top - The upper height.
 * @param bottom - The lower one.
 * @returns The first and last rows, `null` with no rows.
 */
export function rowsBetween(layout: IconLayout, top: number, bottom: number): [number, number] | null {
  const first = rowAtPoint(layout, 0, top);
  const last = rowAtPoint(layout, Number.MAX_SAFE_INTEGER, bottom);
  if (first === null || last === null) return null;
  return [first, Math.max(first, last)];
}
