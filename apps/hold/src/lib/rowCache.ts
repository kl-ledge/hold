/**
 * The rows the list has received, by pages of {@link PAGE}, for the generation the snapshot
 * gives (ADR 0005). The list asks for the rows it shows; the cache asks Rust for their pages
 * and the next one ahead, never twice, and drops an answer that is not of the current
 * generation (Rust's `stale` refusal, or a late reply).
 */

import type { Refusal, Row, RowsPage, TabId } from "./snapshot";

/** Rows per page asked of Rust. */
export const PAGE = 128;

/** Asks Rust for rows `start` to `start + count` of `tab` at `generation` (`intents.rows`). */
export type FetchRows = (tab: TabId, generation: number, start: number, count: number) => Promise<RowsPage | Refusal>;

/** A row to draw and the generation it belongs to: a click on it sends that generation. */
export interface DrawnRow {
  /** The row. */
  row: Row;
  /** The generation it was received at. */
  generation: number;
}

/** The pages of one generation, by page number. */
type Pages = Map<number, Row[]>;

/** The rows of the active tab's list, by page. */
export class RowCache {
  private key = "";
  private tab: TabId = 0;
  private generation = -1;
  private rowCount = 0;
  private pages: Pages = new Map();
  private asked = new Set<number>();
  /** The same folder's pages of the generation before, drawn until this one's arrive. */
  private previous: { generation: number; pages: Pages } | null = null;

  /**
   * @param fetch - Asks Rust for a page.
   * @param changed - Called when a page arrives, for the list to draw it.
   */
  constructor(
    private readonly fetch: FetchRows,
    private readonly changed: () => void,
  ) {}

  /**
   * The list the snapshot shows now. A new generation empties the cache; the same folder's
   * last rows stand in until their pages arrive again (marked with their own generation, so
   * that a click on one is dropped by Rust). Another folder or tab leaves nothing to stand in.
   * @param key - The tab and its folder: a change of either is another list.
   * @param tab - The tab, for `rows`.
   * @param generation - The rows' generation.
   * @param rowCount - How many rows the list has.
   */
  setList(key: string, tab: TabId, generation: number, rowCount: number): void {
    this.rowCount = rowCount;
    if (key === this.key && generation === this.generation) return;
    if (key === this.key) {
      // keep what was drawn: the new generation's pages replace it as they come
      const merged: Pages = new Map(this.previous?.pages);
      for (const [n, rows] of this.pages) merged.set(n, rows);
      this.previous = { generation: this.generation, pages: merged };
    } else {
      this.previous = null;
    }
    this.key = key;
    this.tab = tab;
    this.generation = generation;
    this.pages = new Map();
    this.asked = new Set();
  }

  /**
   * The row to draw at `index`, if received (or standing in).
   * @param index - The row.
   * @returns The row and its generation, or `undefined`: draw it empty.
   */
  get(index: number): DrawnRow | undefined {
    const n = Math.floor(index / PAGE);
    const at = index - n * PAGE;
    const rows = this.pages.get(n);
    if (rows) {
      const row = rows[at];
      return row ? { row, generation: this.generation } : undefined;
    }
    const old = this.previous?.pages.get(n)?.[at];
    return old && this.previous ? { row: old, generation: this.previous.generation } : undefined;
  }

  /**
   * Asks for the pages of rows `first` to `last` not asked yet, then the next page ahead and
   * the one before.
   * @param first - The first row shown.
   * @param last - The last row shown.
   */
  ensure(first: number, last: number): void {
    if (this.rowCount === 0) return;
    const top = Math.max(0, Math.floor(first / PAGE));
    const bottom = Math.floor(Math.min(last, this.rowCount - 1) / PAGE);
    for (let n = top; n <= bottom; n++) this.ask(n);
    this.ask(bottom + 1);
    this.ask(top - 1);
  }

  /**
   * Asks Rust for page `n`, once per generation.
   * @param n - The page number.
   */
  private ask(n: number): void {
    const start = n * PAGE;
    if (n < 0 || start >= this.rowCount || this.asked.has(n)) return;
    this.asked.add(n);
    const generation = this.generation;
    const key = this.key;
    const count = Math.min(PAGE, this.rowCount - start);
    this.fetch(this.tab, generation, start, count).then(
      (page) => {
        if (typeof page === "string" || key !== this.key || page.generation !== this.generation) return;
        this.pages.set(n, page.rows);
        this.changed();
      },
      (error: unknown) => {
        console.error("rows failed", error);
        if (key === this.key && generation === this.generation) this.asked.delete(n);
      },
    );
  }
}
