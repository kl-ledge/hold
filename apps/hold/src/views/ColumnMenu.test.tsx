// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { Column, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { ColumnHeaders } = await import("./ColumnHeaders");
const { cellsOf } = await import("../lib/columns");

const tab = fixture.panes[0]!.tab as TabView;
const shown: Column[] = [
  { id: "name", width: null },
  { id: "size", width: null },
  { id: "modified", width: null },
];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("a right click on the headers lists every column but Nom, ticked when shown; Git is there, unticked (decision 255)", async () => {
  const { container } = render(<ColumnHeaders tab={tab} cells={cellsOf(shown, "folder")} columns={shown} onPull={() => {}} />);
  fireEvent.contextMenu(container.firstElementChild!, { clientX: 40, clientY: 30 });
  const menu = screen.getByRole("menu", { name: "Colonnes" });
  const items = [...menu.querySelectorAll('[role="menuitemcheckbox"]')];
  expect(items.map((i) => [i.textContent, i.getAttribute("aria-checked")])).toEqual([
    ["Ext.", "false"],
    ["Taille", "true"],
    ["Modifié", "true"],
    ["Attributs", "false"],
    ["Git", "false"],
  ]);
  expect(document.activeElement).toBe(items[0]);
  // ticking Git adds it last, as Paramètres does, and closes the menu
  await act(async () => fireEvent.click(items[4]!));
  expect(invoke).toHaveBeenCalledWith("settings_apply", { change: { key: "columns", value: [...shown, { id: "git", width: null }] } });
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Échap or a click elsewhere closes the menu with nothing sent; ↓ moves between its items", () => {
  const { container } = render(<ColumnHeaders tab={tab} cells={cellsOf(shown, "folder")} columns={shown} onPull={() => {}} />);
  fireEvent.contextMenu(container.firstElementChild!, { clientX: 40, clientY: 30 });
  const items = [...screen.getByRole("menu").querySelectorAll<HTMLElement>('[role="menuitemcheckbox"]')];
  fireEvent.keyDown(items[0]!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(items[1]);
  fireEvent.keyDown(items[1]!, { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.contextMenu(container.firstElementChild!, { clientX: 40, clientY: 30 });
  fireEvent.mouseDown(document.body);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith("settings_apply", expect.anything());
});
