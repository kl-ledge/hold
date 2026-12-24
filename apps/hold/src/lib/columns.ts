import type { Column, ColumnId, SortKey } from "./snapshot";

/** A cell of the Details view's grid: a column of `display.columns`, or a search's « Dossier ». */
export interface Cell {
  id: ColumnId | "folder";
  /** The header's text. */
  name: string;
  align: "left" | "right";
  /** The sort a click on its header asks for; `null`: none (Attr.). */
  sort: SortKey | null;
  /** Its track in the grid: Nom takes what is left. */
  track: string;
  /** Pixels, for a column that has a width (all but Nom). */
  width: number | null;
}

/** The columns when the settings are not known yet: those before lot 6. */
export const DEFAULT_COLUMNS: readonly Column[] = [
  { id: "name", width: null },
  { id: "ext", width: null },
  { id: "size", width: null },
  { id: "modified", width: null },
];

/** A width pulled in the pane stays within these, as Hold keeps it (`display.columns`). */
export const WIDTH_MIN = 24;
export const WIDTH_MAX = 2000;

/** The Attr. header's tooltip (spec, « Affichage (PR 7 et 8) »). */
export const ATTRIBUTES_TIP = "Attributs\u00a0: L lecture seule, C caché, S système, A archive";

const HEADERS: Record<ColumnId | "folder", { name: string; align: "left" | "right"; sort: SortKey | null }> = {
  name: { name: "Nom", align: "left", sort: "name" },
  folder: { name: "Dossier", align: "left", sort: "folder" },
  ext: { name: "Ext.", align: "left", sort: "ext" },
  size: { name: "Taille", align: "right", sort: "size" },
  modified: { name: "Modifié", align: "left", sort: "modified" },
  attributes: { name: "Attr.", align: "left", sort: null },
};

/** Each column's own width in Détails, and in a search's results (the mockups' columns). */
const OWN: Record<Exclude<ColumnId, "name"> | "folder", [details: number, results: number]> = {
  folder: [168, 168],
  ext: [64, 32],
  size: [84, 64],
  modified: [128, 116],
  attributes: [44, 44],
};

/**
 * The cells of the Details view, in their order; a search's results put « Dossier » after Nom.
 * @param columns - `display.columns`, a width being pulled already in it.
 * @param results - The tab is a search's results.
 * @returns The cells.
 */
export function cellsOf(columns: readonly Column[], results: boolean): Cell[] {
  const cells: Cell[] = [];
  for (const c of columns) {
    if (c.id === "name") {
      cells.push({ id: "name", ...HEADERS.name, track: "minmax(0, 1fr)", width: null });
      if (results) cells.push(cellOf("folder", null, results));
    } else {
      cells.push(cellOf(c.id, c.width, results));
    }
  }
  return cells;
}

function cellOf(id: Exclude<ColumnId, "name"> | "folder", width: number | null, results: boolean): Cell {
  const px = width ?? OWN[id][results ? 1 : 0];
  return { id, ...HEADERS[id], track: `${px}px`, width: px };
}

/**
 * The grid's tracks, for the headers and every row.
 * @param cells - The cells.
 * @returns `grid-template-columns`.
 */
export function tracksOf(cells: readonly Cell[]): string {
  return cells.map((c) => c.track).join(" ");
}

/**
 * Which column the edge after a header resizes, and which way, so that the edge follows the pointer: Nom takes what is
 * left, so the columns before it are pinned left (an edge resizes the column at its left) and those after it are pinned
 * right (an edge resizes the column at its right). « Dossier » keeps its width; `null` when the edge resizes nothing.
 * @param cells - The cells.
 * @param i - The header before the edge.
 * @returns The column and the sign of a pull to the right, or `null`.
 */
export function edgeOf(cells: readonly Cell[], i: number): { id: ColumnId; width: number; sign: 1 | -1 } | null {
  const before = i < cells.findIndex((c) => c.id === "name");
  const cell = cells[before ? i : i + 1];
  if (!cells[i + 1] || !cell || cell.id === "name" || cell.id === "folder" || cell.width === null) return null;
  return { id: cell.id, width: cell.width, sign: before ? 1 : -1 };
}

/**
 * A width within what Hold keeps.
 * @param px - The width pulled.
 * @returns It, rounded and within 24 to 2000.
 */
export function clampWidth(px: number): number {
  return Math.min(WIDTH_MAX, Math.max(WIDTH_MIN, Math.round(px)));
}

/**
 * The columns with one width changed.
 * @param columns - `display.columns`.
 * @param pulled - The width being pulled, or `null`.
 * @returns The columns.
 */
export function withPulled(columns: readonly Column[], pulled: { id: ColumnId; width: number } | null): readonly Column[] {
  if (!pulled) return columns;
  return columns.map((c) => (c.id === pulled.id ? { ...c, width: pulled.width } : c));
}
