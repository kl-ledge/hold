/**
 * The rows the list has received, by pages of {@link PAGE}, for the generation the snapshot
 * gives (ADR 0005). The list asks for the rows it shows; the cache asks Rust for their pages
 * and the next one ahead, never twice, and drops an answer that is not of the current
 * generation (Rust's `stale` refusal, or a late reply).
 */

import type { FileState, Refusal, Row, RowsPage, TabId, TagColor, View } from "./snapshot";

/** Rows per page asked of Rust. */
export const PAGE = 128;

/**
 * The list a tab shows, for {@link RowCache.setList}: its folder and its view, since a row's
 * icon key depends on the view (16 px icons in Détails, 72 px icons and thumbnails in Icônes).
 * @param tab - The tab's id, folder and view.
 * @returns `1:D:\x:details`.
 */
export function listKeyOf(tab: { id: TabId; path: string; view: View }): string {
  return `${tab.id}:${tab.path}:${tab.view}`;
}

/** Asks Rust for rows `start` to `start + count` of `tab` at `generation` (`intents.rows`). */
export type FetchRows = (tab: TabId, generation: number, start: number, count: number) => Promise<RowsPage | Refusal>;

/** A row to draw and the generation it belongs to: a click on it sends that generation. */
export interface DrawnRow {
  /** The row. */
  row: Row;
  /** The generation it was received at. */
  generation: number;
  /** In a results tab: its « Dossier » column, `[shown, whole]`. */
  folder?: [shown: string, whole: string];
  /** Its colour tags (lot 8), in the menu's order; absent when it has none. */
  tags?: TagColor[];
  /** Its Git state (lot 8): `null` for a clean row; absent while the state is not known. */
  git?: FileState | null;
}

/** A page received: its rows, and their « Dossier » column in a results tab, their tags and Git states (lot 8). */
interface Page {
  rows: Row[];
  folders: RowsPage["folders"];
  tags: RowsPage["tags"];
  git: RowsPage["git"];
}

/** The pages of one generation, by page number. */
type Pages = Map<number, Page>;

/** How many lists (tab and folder) keep their last pages, for a tab shown again. */
const KEPT_LISTS = 16;

/** The rows of the active tab's list, by page. */
export class RowCache {
  private key = "";
  private tab: TabId = 0;
  private generation = -1;
  private rowCount = 0;
  private pages: Pages = new Map();
  private asked = new Set<number>();
  /** The same list's pages of the generation before, drawn until this one's arrive. */
  private previous: { generation: number; pages: Pages } | null = null;
  /** The last pages of the other lists, by key: a tab shown again draws them at once. */
  private kept = new Map<string, { generation: number; pages: Pages }>();

  /**
   * @param fetch - Asks Rust for a page.
   * @param changed - Called when a page arrives, for the list to draw it.
   */
  constructor(
    private readonly fetch: FetchRows,
    private readonly changed: () => void,
  ) {}

  /**
   * The list the snapshot shows now. A new generation empties the cache; the pages of the
   * generation before stand in until their pages arrive again (marked with their own
   * generation, so that Rust drops a click on one if the order changed). Another list keeps its last pages
   * aside: a tab shown again draws them at once (as they are if nothing changed there, standing
   * in otherwise). Another folder in the same tab starts empty.
   * @param key - The tab, its folder and its view ({@link listKeyOf}): a change of any is another list.
   * @param tab - The tab, for `rows`.
   * @param generation - The rows' generation.
   * @param rowCount - How many rows the list has.
   */
  setList(key: string, tab: TabId, generation: number, rowCount: number): void {
    this.rowCount = rowCount;
    if (key === this.key && generation === this.generation) return;
    const last = this.pages.size > 0 ? { generation: this.generation, pages: this.pages } : this.previous;
    if (key === this.key) {
      this.previous = last;
    } else {
      if (last && this.key) {
        this.kept.delete(this.key);
        this.kept.set(this.key, last);
        if (this.kept.size > KEPT_LISTS) this.kept.delete(this.kept.keys().next().value as string);
      }
      this.previous = this.kept.get(key) ?? null;
      this.kept.delete(key);
    }
    this.key = key;
    this.tab = tab;
    this.generation = generation;
    this.pages = new Map();
    this.asked = new Set();
    if (this.previous?.generation === generation) {
      // the list as it was left: its pages are current
      this.pages = this.previous.pages;
      this.asked = new Set(this.pages.keys());
      this.previous = null;
    }
  }

  /**
   * The row to draw at `index`, if received (or standing in).
   * @param index - The row.
   * @returns The row and its generation, or `undefined`: draw it empty.
   */
  get(index: number): DrawnRow | undefined {
    const n = Math.floor(index / PAGE);
    const at = index - n * PAGE;
    const page = this.pages.get(n);
    if (page) return drawn(page, at, this.generation);
    const old = this.previous?.pages.get(n);
    return old && this.previous ? drawn(old, at, this.previous.generation) : undefined;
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
        this.pages.set(n, { rows: page.rows, folders: page.folders, tags: page.tags, git: page.git });
        this.changed();
      },
      (error: unknown) => {
        console.error("rows failed", error);
        if (key === this.key && generation === this.generation) this.asked.delete(n);
      },
    );
  }
}

/**
 * Row `at` of a page, with its « Dossier » cell when the page has the column, its tags when it has some, its Git
 * state when the page knows it.
 * @param page - The page.
 * @param at - The row's index in the page.
 * @param generation - The page's generation.
 * @returns The row to draw, or `undefined`.
 */
function drawn(page: Page, at: number, generation: number): DrawnRow | undefined {
  const row = page.rows[at];
  if (!row) return undefined;
  const out: DrawnRow = { row, generation };
  const folder = page.folders?.[at];
  if (folder) out.folder = folder;
  const tags = page.tags?.[at];
  if (tags && tags.length > 0) out.tags = tags;
  if (page.git) out.git = page.git[at] ?? null;
  return out;
}
