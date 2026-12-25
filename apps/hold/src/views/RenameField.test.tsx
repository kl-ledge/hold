// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { RowCache } from "../lib/rowCache";
import type { RenameView, Row, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { RenameField } = await import("./RenameField");
const { FileList } = await import("./FileList");
const { IconGrid } = await import("./IconGrid");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const rename: RenameView = { row: 3, value: "rapport.pdf", select: [0, 7], refusal: null };

test("the field holds the whole name, the stem selected, and takes the keyboard", () => {
  render(<RenameField tab={4} rename={rename} />);
  const field = screen.getByRole("textbox", { name: "Nouveau nom" }) as HTMLInputElement;
  expect(field.value).toBe("rapport.pdf");
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, 7]);
});

test("Entrée renames, Tab renames and goes to the next row, Échap cancels", () => {
  render(<RenameField tab={4} rename={rename} />);
  const field = screen.getByRole("textbox");
  fireEvent.change(field, { target: { value: "bilan.pdf" } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenLastCalledWith("rename_commit", { tab: 4, text: "bilan.pdf", next: false });
  const tab = new KeyboardEvent("keydown", { key: "Tab", code: "Tab", bubbles: true, cancelable: true });
  field.dispatchEvent(tab);
  expect(tab.defaultPrevented).toBe(true);
  expect(invoke).toHaveBeenLastCalledWith("rename_commit", { tab: 4, text: "bilan.pdf", next: true });
  fireEvent.keyDown(field, { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("rename_cancel", { tab: 4 });
});

test("a click elsewhere cancels; a click in the field does not", () => {
  render(<RenameField tab={4} rename={rename} />);
  fireEvent.mouseDown(screen.getByRole("textbox"));
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.mouseDown(document.body);
  expect(invoke).toHaveBeenCalledWith("rename_cancel", { tab: 4 });
});

test("a refusal shows in a bubble under the field, which stays with its text", () => {
  const { rerender } = render(<RenameField tab={4} rename={rename} />);
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "CON" } });
  rerender(<RenameField tab={4} rename={{ ...rename, refusal: "« CON » est un nom réservé par Windows." }} />);
  const bubble = screen.getByRole("alert");
  expect(bubble.textContent).toBe("« CON » est un nom réservé par Windows.");
  expect(bubble.className).toContain("hold-rename-refusal");
  expect((screen.getByRole("textbox") as HTMLInputElement).value).toBe("CON");
});

/** A cache that answers every page at once. */
function instant() {
  const row = (n: number): Row => [`fichier-${n}`, "dat", "0 o", "21/12/2026 10:12", "file", null, 0, null, null];
  return new RowCache(
    async (_tab, generation, start, count) => ({ generation, start, rows: Array.from({ length: count }, (_, n) => row(start + n)) }),
    () => {},
  );
}

test("in Détails, the field covers Nom and Ext. of the cursor's row", async () => {
  const base = fixture.panes[0]!.tab as TabView;
  const tab: TabView = { ...base, rowCount: 10, cursor: 3, generation: 2, rename };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 9);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const row = container.querySelectorAll('[role="option"]')[3]!;
  const field = row.querySelector("input.hold-rename") as HTMLInputElement;
  expect(field.value).toBe("rapport.pdf");
  // the field takes the place of the name and the extension
  expect(row.querySelector(".hold-row-ext")).toBeNull();
  expect(row.querySelector(".hold-row-size")?.textContent).toBe("0 o");
  // a press in the field does not move the cursor
  fireEvent.mouseDown(field);
  expect(invoke).not.toHaveBeenCalledWith("cursor_to", expect.anything());
});

test("in Icônes, the field takes the tile's label", async () => {
  const base = fixture.panes[0]!.tab as TabView;
  const tab: TabView = { ...base, view: "icons", rowCount: 10, cursor: 3, generation: 2, rename };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 9);
  await act(async () => {});
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const tile = container.querySelectorAll('[role="option"]')[3]!;
  expect((tile.querySelector("input.hold-rename") as HTMLInputElement).value).toBe("rapport.pdf");
  expect(tile.querySelector(".hold-tile-label")).toBeNull();
});
