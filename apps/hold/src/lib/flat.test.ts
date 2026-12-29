import { expect, test } from "vitest";
import { cellsOf, DEFAULT_COLUMNS, fitCells } from "./columns";
import { flatPlace } from "./flat";

test("where a file goes: the field alone, or its subfolder made again under it", () => {
  expect(flatPlace("E:\\Tri", "2025\\Énergie", false, true)).toBe("E:\\Tri\\");
  expect(flatPlace("E:\\Tri\\", "2025\\Énergie", true, true)).toBe("E:\\Tri\\2025\\Énergie\\");
  expect(flatPlace("E:\\Tri", "", true, true)).toBe("E:\\Tri\\");
  // one file: what is typed may be its new name
  expect(flatPlace("E:\\Tri\\neuf.pdf", "2025", false, false)).toBe("E:\\Tri\\neuf.pdf");
  expect(flatPlace("nas-test/tri", "2025\\Énergie", true, true)).toBe("nas-test/tri/2025/Énergie/");
  expect(flatPlace("  ", "2025", true, true)).toBe("");
});

test("a flat view: Chemin after Nom, sharing the room left, 96 px at least", () => {
  const cells = cellsOf(DEFAULT_COLUMNS, "flat");
  expect(cells.map((c) => c.name)).toEqual(["Nom", "Chemin", "Ext.", "Taille", "Modifié"]);
  expect(cells[1]!.sort).toBe("folder");
  const wide = fitCells(cells, 760);
  expect(wide.aside).toEqual([]);
  // 760 - 36 - (52 + 76 + 120) - 4 × 8 = 444, and 0.8 of 1.8 of it
  expect(wide.cells[1]!.width).toBe(197);
  const narrow = fitCells(cells, 300);
  expect(narrow.cells.map((c) => c.id)).toEqual(["name", "folder"]);
  expect(narrow.cells[1]!.width).toBeGreaterThanOrEqual(96);
});
