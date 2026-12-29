import { expect, test } from "vitest";
import { blocksOf, canDrop, dropIndex, folderName, isWithin, parentOf, rebased, shownPath } from "./folders";

const at = (id: string, group: string | null) => ({ id, group });

test("a path's last name, its parent, and the path as it is shown", () => {
  expect([folderName("Travail/Prod"), folderName("Travail")]).toEqual(["Prod", "Travail"]);
  expect([parentOf("Travail/Prod/Web"), parentOf("Travail/Prod"), parentOf("Travail")]).toEqual(["Travail/Prod", "Travail", null]);
  expect(shownPath("Travail/Prod/Web")).toBe("Travail / Prod / Web");
});

test("a folder of folders has no block, an empty one has", () => {
  const list = [at("1", null), at("2", "Travail/Prod"), at("3", "Perso")];
  const blocks = blocksOf(list, ["Travail", "Travail/Prod", "Travail/Vide", "Perso"]);
  expect(blocks.map((b) => [b.path, b.rows.map((r) => r.id)])).toEqual([
    [null, ["1"]],
    ["Travail/Prod", ["2"]],
    ["Travail/Vide", []],
    ["Perso", ["3"]],
  ]);
});

test("a folder with its own connections and a subfolder: its block comes first", () => {
  const blocks = blocksOf([at("1", "Travail/Prod"), at("2", "Travail")], ["Travail", "Travail/Prod"]);
  expect(blocks.map((b) => [b.path, b.rows.map((r) => r.id)])).toEqual([
    ["Travail", ["2"]],
    ["Travail/Prod", ["1"]],
  ]);
});

test("the root has a block only with rows", () => {
  expect(blocksOf([at("1", "Perso")], ["Perso"]).map((b) => b.path)).toEqual(["Perso"]);
});

test("a name that only starts alike is not inside", () => {
  expect(isWithin("Travaux", "Travail")).toBe(false);
  expect(isWithin("Travail2/x", "Travail")).toBe(false);
  expect(isWithin("Travail/x", "Travail")).toBe(true);
  expect(isWithin("Travail", "Travail")).toBe(true);
});

test("the rank of a connection dropped before another counts its whole folder; without one, the end", () => {
  const list = [at("a", "Prod"), at("x", null), at("b", "Prod"), at("c", "Prod")];
  expect(dropIndex(list, "Prod", "c")).toBe(2);
  expect(dropIndex(list, "Prod", "a")).toBe(0);
  expect(dropIndex(list, "Prod", null)).toBe(3);
  expect(dropIndex(list, null, null)).toBe(1);
  expect(dropIndex(list, "Vide", null)).toBe(0);
  // (one that is not there any more: the end)
  expect(dropIndex(list, "Prod", "x")).toBe(3);
});

test("a folder goes neither in itself, nor in one it holds, nor where it is", () => {
  expect(canDrop("Travail/Prod", "Travail/Prod")).toBe(false);
  expect(canDrop("Travail/Prod", "Travail/Prod/Web")).toBe(false);
  expect(canDrop("Travail/Prod", "Travail")).toBe(false);
  expect(canDrop("Travail", null)).toBe(false);
  expect(canDrop("Travail/Prod", null)).toBe(true);
  expect(canDrop("Travail/Prod", "Travail/Production")).toBe(true);
});

test("a path follows the folder it is in", () => {
  expect(rebased("Travail/Prod/Web", "Travail/Prod", "Live")).toBe("Live/Web");
  expect(rebased("Travail/Prod", "Travail/Prod", "Live")).toBe("Live");
  expect(rebased("Travail/Production", "Travail/Prod", "Live")).toBe("Travail/Production");
  expect(rebased("Travail/Prod", "Travail", null)).toBe("Prod");
});
