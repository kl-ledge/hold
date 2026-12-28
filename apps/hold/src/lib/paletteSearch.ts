import type { PaletteLine, PaletteView, ShortcutView } from "./snapshot";

/** Letters that Unicode does not take apart. */
const LIGATURES: Readonly<Record<string, string>> = { œ: "oe", æ: "ae", "’": "'" };

/** A text without case nor accents, and where each of its characters comes from in the text (in code points). */
function plain(text: string): { out: string; at: number[] } {
  let out = "";
  const at: number[] = [];
  [...text].forEach((char, i) => {
    const low = char.toLowerCase();
    for (const c of (LIGATURES[low] ?? low).normalize("NFD").replace(/\p{M}/gu, "")) {
      out += c;
      at.push(...Array.from({ length: c.length }, () => i));
    }
  });
  return { out, at };
}

/** A line of the palette's list: a heading, or an action. */
export type PaletteRow =
  | { kind: "head"; text: string }
  | {
      kind: "line";
      /** The action, or the program of the toolbar as one. */
      line: Omit<PaletteLine, "action">;
      /** What it runs: an action, or a program of the toolbar. */
      runs: { action: PaletteLine["action"] } | { program: ShortcutView };
      /** Its category, where no heading says it; empty under one. */
      category: string;
      /** The characters found (code points of the label). */
      hits: ReadonlySet<number>;
    };

const NONE: ReadonlySet<number> = new Set();
/** The category of the toolbar's programs. */
const PROGRAM = "Programme";

/**
 * Looks for every word in a name: the palette's search, for another list of functions.
 * @param label - The name.
 * @param text - What is typed.
 * @returns Its rank, `null` when a word is missing.
 */
export function searchRank(label: string, text: string): number | null {
  return match(label, plain(text).out.split(/\s+/).filter(Boolean))?.rank ?? null;
}

/**
 * Looks for every word in a name.
 * @param label - The name.
 * @param words - The words typed, plain.
 * @returns `null` when one is missing; else its rank (0: the name starts with a word, 1: only starts of words, 2: inside
 * one) and the characters found.
 */
function match(label: string, words: readonly string[]): { rank: number; hits: Set<number> } | null {
  const { out, at } = plain(label);
  const starts = [...out.matchAll(/[\p{L}\p{N}]+/gu)].map((m) => m.index);
  const hits = new Set<number>();
  let rank = 0;
  for (const word of words) {
    const start = starts.find((i) => out.startsWith(word, i));
    const i = out.startsWith(word) ? 0 : (start ?? out.indexOf(word));
    if (i < 0) return null;
    rank = Math.max(rank, i === 0 ? 0 : start !== undefined ? 1 : 2);
    for (let k = i; k < i + word.length; k++) hits.add(at[k]!);
  }
  return { rank, hits };
}

/**
 * What the palette lists for a text: nothing typed, the last actions run, then those that can run here by category; a
 * text, the names with all its words, in any order, without case nor accents: those that start with it first, and the
 * actions that can do nothing here last.
 * @param view - The snapshot's palette.
 * @param text - The text typed.
 * @returns The headings and the actions.
 */
export function paletteRows(view: PaletteView, text: string): PaletteRow[] {
  const words = plain(text).out.split(/\s+/).filter(Boolean);
  if (words.length > 0) {
    // (the toolbar's programs, found when something is typed only; first at the same rank)
    const all = [
      ...view.programs.map((program) => ({
        line: { label: program.name, category: PROGRAM, keys: "", off: program.off },
        runs: { program },
      })),
      ...view.lines.map((line) => ({ line, runs: { action: line.action } })),
    ];
    return all
      .flatMap(({ line, runs }, at) => {
        const found = match(line.label, words);
        return found ? [{ line, runs, at, ...found }] : [];
      })
      .sort((a, b) => Number(a.line.off !== "") - Number(b.line.off !== "") || a.rank - b.rank || a.at - b.at)
      .map(({ line, runs, hits }) => ({ kind: "line", line, runs, category: line.category, hits }));
  }
  const rows: PaletteRow[] = [];
  const last = view.recent.flatMap((i) => view.lines[i] ?? []).filter((line) => line.off === "");
  if (last.length > 0) rows.push({ kind: "head", text: "Dernières utilisées" });
  for (const line of last) rows.push({ kind: "line", line, runs: { action: line.action }, category: line.category, hits: NONE });
  let category = "";
  for (const line of view.lines) {
    if (line.off !== "") continue;
    if (line.category !== category) rows.push({ kind: "head", text: (category = line.category) });
    rows.push({ kind: "line", line, runs: { action: line.action }, category: "", hits: NONE });
  }
  return rows;
}
