import { expect, test } from "vitest";
import { asideTip, cellsOf, fitCells, tracksOf, type Cell } from "./columns";
import type { Column } from "./snapshot";

/** The columns by default (PR 7): Nom, Ext., Taille, Modifié. */
const DEFAULTS: Column[] = [
  { id: "name", width: null },
  { id: "ext", width: null },
  { id: "size", width: null },
  { id: "modified", width: null },
];

/** A pane of a window in two panes, as the spec counts it: half the window less its 18 px of gaps. */
const paneOf = (window: number) => (window - 18) / 2;
const ids = (cells: readonly Cell[]) => cells.map((c) => c.id);

test("a folder in two panes: Ext., then Modifié, then Taille step aside at the spec's thresholds", () => {
  const fit = (window: number) => fitCells(cellsOf(DEFAULTS, "folder"), paneOf(window));
  expect(ids(fit(930).cells)).toEqual(["name", "ext", "size", "modified"]);
  expect(fit(930).aside).toEqual([]);
  expect(ids(fit(929).cells)).toEqual(["name", "size", "modified"]);
  expect(ids(fit(846).cells)).toEqual(["name", "size", "modified"]);
  expect(ids(fit(845).cells)).toEqual(["name", "size"]);
  expect(ids(fit(683).cells)).toEqual(["name", "size"]);
  expect(ids(fit(574).cells)).toEqual(["name", "size"]);
  expect(ids(fit(573).cells)).toEqual(["name"]);
  // (in the order they went, for the tooltip)
  expect(ids(fit(573).aside)).toEqual(["ext", "modified", "size"]);
});

test("Attr. steps aside first, then the others in their order", () => {
  const five: Column[] = [...DEFAULTS, { id: "attributes", width: null }];
  const { cells, aside } = fitCells(cellsOf(five, "folder"), 500);
  expect(ids(aside)).toEqual(["attributes"]);
  expect(ids(cells)).toEqual(["name", "ext", "size", "modified"]);
});

test("a search's results: the same order, then Dossier shrinks from 168 to 96 px, then Nom", () => {
  const fit = (window: number) => fitCells(cellsOf(DEFAULTS, "results"), paneOf(window));
  const folder = (window: number) => fit(window).cells.find((c) => c.id === "folder")?.width;
  expect(ids(fit(1154).cells)).toEqual(["name", "folder", "ext", "size", "modified"]);
  expect(ids(fit(1153).cells)).toEqual(["name", "folder", "size", "modified"]);
  expect(ids(fit(1134).cells)).toEqual(["name", "folder", "size", "modified"]);
  expect(ids(fit(1133).cells)).toEqual(["name", "folder", "size"]);
  expect(ids(fit(886).cells)).toEqual(["name", "folder", "size"]);
  expect(ids(fit(885).cells)).toEqual(["name", "folder"]);
  expect(folder(742)).toBe(168);
  expect(folder(741)).toBe(167);
  // at 683 px, Dossier keeps about 138 px and Nom its 120 (spec)
  expect(folder(683)).toBe(138);
  expect(fit(683).cells.find((c) => c.id === "folder")?.track).toBe("138px");
  expect(folder(598)).toBe(96);
  expect(folder(500)).toBe(96);
  expect(ids(fit(500).aside)).toEqual(["ext", "modified", "size"]);
});

test("a width pulled steps aside sooner and comes back as it was; the settings are not touched", () => {
  const wide: Column[] = [
    { id: "name", width: null },
    { id: "ext", width: null },
    { id: "size", width: null },
    { id: "modified", width: 200 },
  ];
  const cells = cellsOf(wide, "folder");
  const before = JSON.stringify(cells);
  // (500 px holds the defaults; Modifié at 200 px asks 72 more, and Ext. steps aside)
  expect(ids(fitCells(cellsOf(DEFAULTS, "folder"), 500).cells)).toEqual(["name", "ext", "size", "modified"]);
  expect(ids(fitCells(cells, 500).cells)).toEqual(["name", "size", "modified"]);
  expect(fitCells(cells, 500).cells.find((c) => c.id === "modified")?.width).toBe(200);
  expect(ids(fitCells(cells, 600).cells)).toEqual(["name", "ext", "size", "modified"]);
  expect(JSON.stringify(cells)).toBe(before);
});

test("a width not known yet draws every column", () => {
  const cells = cellsOf(DEFAULTS, "results");
  expect(fitCells(cells, null)).toEqual({ cells, aside: [] });
});

test("« ⋯ n » has its own track, and its tooltip says what stepped aside, and the sort when its column is one", () => {
  const { cells, aside } = fitCells(cellsOf(DEFAULTS, "folder"), paneOf(683));
  expect(tracksOf(cells, aside.length > 0)).toBe("minmax(0, 1fr) 84px 22px");
  expect(tracksOf(cells)).toBe("minmax(0, 1fr) 84px");
  expect(asideTip(aside, "name")).toBe("Masqué faute de place\u00a0: Ext., Modifié. Élargir la fenêtre ou passer à un volet (Ctrl F11) les rend.");
  expect(asideTip(aside, "modified")).toBe(
    "Masqué faute de place\u00a0: Ext., Modifié. Élargir la fenêtre ou passer à un volet (Ctrl F11) les rend. Trié par Modifié.",
  );
});
