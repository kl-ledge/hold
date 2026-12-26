// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { Column, LastChange, SettingChange, SettingsView, ThemeView } from "../lib/snapshot";

const applied: SettingChange[] = [];
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: () => Promise.resolve(), close: () => Promise.resolve() }) }));
vi.mock("../lib/ipc", () => ({
  tagNames: () => Promise.resolve(["Rouge", "Orange", "Jaune", "Vert", "Bleu", "Violet"]),
  tagOrphans: () => Promise.resolve(0),
  tagRename: () => Promise.resolve(),
  tagForgetOrphans: () => Promise.resolve(0),
  settingsApply: (change: SettingChange) => (applied.push(change), Promise.resolve()),
  settingsUndo: () => Promise.resolve(),
  filesFocus: () => Promise.resolve(),
}));

const { SettingsWindow } = await import("./SettingsWindow");
const { columnLines, flipColumn, moveColumn } = await import("./columns");
const { changeText, NO_DETAIL } = await import("./footer");
const { resetList } = await import("./facts");

/** The fixture's settings, saved (the fixture pins a disk full in `notSaved`). */
const settings = { ...(fixture.settings as unknown as SettingsView), notSaved: null };
const theme = fixture.theme as unknown as ThemeView;
const four: Column[] = [
  { id: "name", width: null },
  { id: "ext", width: 70 },
  { id: "size", width: null },
  { id: "modified", width: null },
];
const withColumns = (columns: Column[], last: LastChange | null = null): SettingsView => ({
  ...settings,
  last,
  values: { ...settings.values, display: { ...settings.values.display, columns } },
});
const ctx = { berth: true, followsBerth: true, terminals: null };

beforeEach(() => {
  applied.length = 0;
});
afterEach(cleanup);

/**
 * The Settings window on Affichage.
 * @param view - The settings.
 * @returns What `render` gives.
 */
function open(view: SettingsView) {
  const r = render(<SettingsWindow settings={view} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: /^Affichage/ }));
  return r;
}

test("the list: the columns shown in their order, then the others; Nom fixed (mockup affichage.png)", () => {
  open(withColumns([four[0]!, four[3]!, four[1]!]));
  const list = screen.getByRole("group", { name: "Colonnes" });
  const boxes = within(list).getAllByRole("checkbox");
  expect(boxes.map((b) => b.getAttribute("aria-label"))).toEqual(["Nom", "Modifié", "Ext.", "Taille", "Attributs", "Git"]);
  expect(boxes.map((b) => b.getAttribute("aria-checked"))).toEqual(["true", "true", "true", "false", "false", "false"]);
  expect((boxes[0] as HTMLButtonElement).disabled).toBe(true);
  expect(list.textContent).toContain("toujours affiché");
  expect(list.textContent).toContain("fixe");
  expect(list.textContent).toContain("l’extension à part, comme Total Commander");
  expect(list.textContent).toContain("date et heure");
  // Créé is an open point of the spec (R): not offered, not written
  expect(list.textContent).not.toContain("Créé");
  expect(document.body.textContent).toContain("Cochées\u00a0: affichées. Glisser pour l’ordre.");
});

test("a box shows or hides its column at once, and the bottom line says which", () => {
  const { rerender } = open(withColumns(four));
  const list = screen.getByRole("group", { name: "Colonnes" });
  fireEvent.click(within(list).getByRole("checkbox", { name: "Attributs" }));
  expect(applied.pop()).toEqual({ key: "columns", value: [...four, { id: "attributes", width: null }] });
  const shown = [...four, { id: "attributes" as const, width: null }];
  rerender(
    <SettingsWindow
      settings={withColumns(shown, { change: { key: "columns", value: shown }, seq: 1, undoable: true, undone: false })}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toBe("Colonne Attributs affichée.");
  fireEvent.click(within(list).getByRole("checkbox", { name: "Ext." }));
  // (the widths of the others are kept)
  const noExt = shown.filter((c) => c.id !== "ext");
  expect(applied.pop()).toEqual({ key: "columns", value: noExt });
  rerender(
    <SettingsWindow
      settings={withColumns(noExt, { change: { key: "columns", value: noExt }, seq: 2, undoable: true, undone: false })}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toBe("Colonne Ext. masquée.");
});

test("Alt ↓ moves a column shown, widths kept; the bottom line says the order changed", () => {
  const { rerender } = open(withColumns(four));
  const list = screen.getByRole("group", { name: "Colonnes" });
  fireEvent.keyDown(within(list).getByRole("checkbox", { name: "Ext." }), { key: "ArrowDown", altKey: true });
  const moved = [four[0]!, four[2]!, four[1]!, four[3]!];
  expect(applied.pop()).toEqual({ key: "columns", value: moved });
  rerender(
    <SettingsWindow
      settings={withColumns(moved, { change: { key: "columns", value: moved }, seq: 1, undoable: true, undone: false })}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toBe("Colonnes : ordre changé.");
  // the last column shown goes no further; one not shown does not move
  fireEvent.keyDown(within(list).getByRole("checkbox", { name: "Modifié" }), { key: "ArrowDown", altKey: true });
  fireEvent.keyDown(within(list).getByRole("checkbox", { name: "Attributs" }), { key: "ArrowUp", altKey: true });
  expect(applied).toEqual([]);
});

test("the rules of the list", () => {
  expect(columnLines([four[2]!, four[0]!]).map((l) => `${l.id}:${l.shown}`)).toEqual([
    "size:true",
    "name:true",
    "ext:false",
    "modified:false",
    "attributes:false",
    "git:false",
  ]);
  expect(flipColumn(four, "name", false)).toEqual(four);
  expect(flipColumn(four, "size", false).map((c) => c.id)).toEqual(["name", "ext", "modified"]);
  expect(moveColumn(four, "modified", "name", false)?.map((c) => c.id)).toEqual(["modified", "name", "ext", "size"]);
  // a drop where it already is, or next to a column not shown, sends nothing
  expect(moveColumn(four, "ext", "name", true)).toBeNull();
  expect(moveColumn(four, "ext", "attributes", true)).toBeNull();
});

test("Annuler, and « Rétablir cette rubrique » listing the columns", () => {
  const undone = changeText({ change: { key: "columns", value: four }, seq: 1, undoable: false, undone: true }, ctx, NO_DETAIL);
  expect(undone).toBe("Annulé : les colonnes reviennent comme avant.");
  const values = { ...settings.values, display: { ...settings.values.display, columns: [four[0]!, four[3]!] } };
  const defaults = { ...settings.values, display: { ...settings.values.display, columns: four } };
  expect(resetList("display", values, defaults, ctx).find((l) => l.key === "columns")).toEqual({
    key: "columns",
    label: "Colonnes",
    before: "Nom, Modifié",
    after: "Nom, Ext., Taille, Modifié",
  });
});
