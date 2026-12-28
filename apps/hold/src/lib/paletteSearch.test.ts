import { expect, test } from "vitest";
import { paletteRows, type PaletteRow } from "./paletteSearch";
import type { Action, PaletteLine, PaletteView } from "./snapshot";

const line = (action: Action, label: string, category: string, off = ""): PaletteLine => ({ action, label, category, keys: "", off });
const view: PaletteView = {
  lines: [
    line("otherPane", "Passer à l’autre volet", "Navigation"),
    line("drivesRight", "Choisir le lecteur, volet droit", "Navigation"),
    line("tabClose", "Fermer l’onglet", "Onglets", "Un seul onglet"),
    line("findDuplicates", "Chercher les doublons", "Fichiers", "Ouvrez d’abord l’utilisation du disque"),
    line("duplicate", "Dupliquer sur place", "Fichiers"),
    line("refresh", "Volet : actualiser l’Œuvre", "Affichage"),
    line("sortName", "Révolte", "Affichage"),
  ],
  recent: [4, 2, 0],
  programs: [],
};
const labels = (rows: PaletteRow[]) => rows.map((r) => (r.kind === "head" ? `# ${r.text}` : r.line.label));

test("nothing typed: the last used that can run, then the others by category, the greyed ones left out", () => {
  const rows = paletteRows(view, "  ");
  expect(labels(rows)).toEqual([
    "# Dernières utilisées",
    "Dupliquer sur place",
    "Passer à l’autre volet",
    "# Navigation",
    "Passer à l’autre volet",
    "Choisir le lecteur, volet droit",
    "# Fichiers",
    "Dupliquer sur place",
    "# Affichage",
    "Volet : actualiser l’Œuvre",
    "Révolte",
  ]);
  expect(rows[1]).toMatchObject({ category: "Fichiers" });
  expect(rows[4]).toMatchObject({ category: "" });
  expect(labels(paletteRows({ ...view, recent: [], programs: [] }, ""))[0]).toBe("# Navigation");
});

test("the names that start with the text first, then the starts of words, then inside; no heading", () => {
  expect(labels(paletteRows(view, "vol"))).toEqual([
    "Volet : actualiser l’Œuvre",
    "Passer à l’autre volet",
    "Choisir le lecteur, volet droit",
    "Révolte",
  ]);
});

test("every word, in any order, without case nor accents, ligatures and typographic apostrophes as typed", () => {
  expect(labels(paletteRows(view, "DROIT volet"))).toEqual(["Choisir le lecteur, volet droit"]);
  expect(labels(paletteRows(view, "revolte"))).toEqual(["Révolte"]);
  expect(labels(paletteRows(view, "l'oeuvre"))).toEqual(["Volet : actualiser l’Œuvre"]);
  expect(paletteRows(view, "volet imprimer")).toEqual([]);
});

test("what can do nothing here comes last, whatever its rank", () => {
  expect(labels(paletteRows(view, "l"))).toHaveLength(7);
  expect(labels(paletteRows(view, "l")).slice(-2)).toEqual(["Fermer l’onglet", "Chercher les doublons"]);
});

test("the characters found are the label's own, past an accent or a ligature", () => {
  const [row] = paletteRows(view, "oeu");
  expect(row?.kind === "line" && [...row.hits].map((i) => [...row.line.label][i]).join("")).toBe("Œu");
});
