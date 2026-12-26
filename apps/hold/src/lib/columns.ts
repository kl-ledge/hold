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
  git: { name: "Git", align: "left", sort: null },
};

/** Each column's own width in Détails, and in a search's results (the mockups' columns). */
const OWN: Record<Exclude<ColumnId, "name"> | "folder", [details: number, results: number]> = {
  folder: [168, 168],
  ext: [64, 32],
  size: [84, 64],
  modified: [128, 116],
  attributes: [44, 44],
  // (« en conflit », the longest word, in the mockup's 13 px)
  git: [84, 84],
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
 * @param more - Columns stepped aside: a last track holds « ⋯ n » (empty in the rows).
 * @returns `grid-template-columns`.
 */
export function tracksOf(cells: readonly Cell[], more = false): string {
  return [...cells.map((c) => c.track), ...(more ? [`${MORE_TRACK}px`] : [])].join(" ");
}

/** Nom keeps at least this while a column can step aside (spec 0.8.1, « Les deux volets »). */
export const NAME_MIN = 120;
/** A search's Dossier gives up its width down to this: about 13 characters, « D:\\Pr…\\berth ». */
export const FOLDER_MIN = 96;
/** The track of « ⋯ n »; with its gap, the 30 px the spec counts. */
export const MORE_TRACK = 22;
/** The gap between two columns, and the headers' margins in the pane (`.hold-columns`: 12 px left, 24 px right). */
const GAP = 8;
const MARGINS = 36;
/** The order columns step aside in when Nom has no room: the least read first. */
const STEP_ASIDE: readonly ColumnId[] = ["attributes", "git", "ext", "modified", "size"];

/** The cells a pane has room for, and those stepped aside (in the order they went). */
export interface Fit {
  cells: Cell[];
  aside: Cell[];
}

/**
 * The cells a pane of this width has room for. While Nom would fall under 120 px, Attr., Ext., Modifié and Taille step
 * aside in that order; then, in a search's results, Dossier gives up its width down to 96 px; under that, Nom shrinks.
 * Only the drawing changes: `display.columns` and the widths pulled stay as they are, and a column comes back with its
 * own width as soon as there is room.
 * @param cells - The cells, as `cellsOf` gives them.
 * @param pane - The pane's width in CSS px; `null` while it is not known (everything is drawn).
 * @returns The cells drawn and those stepped aside.
 */
export function fitCells(cells: readonly Cell[], pane: number | null): Fit {
  if (pane === null) return { cells: [...cells], aside: [] };
  let shown = [...cells];
  const aside: Cell[] = [];
  const room = () =>
    pane - MARGINS - shown.reduce((n, c) => n + (c.width ?? 0), 0) - GAP * (shown.length - 1) - (aside.length ? MORE_TRACK + GAP : 0);
  for (const id of STEP_ASIDE) {
    if (room() >= NAME_MIN) break;
    const cell = shown.find((c) => c.id === id);
    if (!cell) continue;
    shown = shown.filter((c) => c !== cell);
    aside.push(cell);
  }
  const folder = shown.find((c) => c.id === "folder");
  const short = NAME_MIN - room();
  if (folder?.width != null && short > 0) {
    const px = Math.max(Math.min(FOLDER_MIN, folder.width), Math.floor(folder.width - short));
    shown = shown.map((c) => (c === folder ? { ...c, track: `${px}px`, width: px } : c));
  }
  return { cells: shown, aside };
}

/**
 * The tooltip of « ⋯ n »: which columns stepped aside and how to bring them back, and the sort when its column is one.
 * @param aside - The columns stepped aside.
 * @param sort - The tab's sort key.
 * @returns The tooltip.
 */
export function asideTip(aside: readonly Cell[], sort: SortKey): string {
  const sorted = aside.find((c) => c.sort === sort);
  const names = aside.map((c) => c.name).join(", ");
  return `Masqué faute de place\u00a0: ${names}. Élargir la fenêtre ou passer à un volet (Ctrl F11) les rend.${sorted ? ` Trié par ${sorted.name}.` : ""}`;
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
