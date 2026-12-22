// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { HistoryPlace, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { HistoryMenu } = await import("./HistoryMenu");

/** Ahead: `D:\`; open: berth; behind: Projets, then `C:\Users\moi`. */
const places: HistoryPlace[] = [
  { name: "D:", path: "D:\\", step: 1 },
  { name: "berth", path: "D:\\Projets\\berth", step: 0 },
  { name: "Projets", path: "D:\\Projets", step: -1 },
  { name: "moi", path: "C:\\Users\\moi", step: -2 },
];
const tab: TabView = { ...(fixture.panes[0]!.tab as TabView), history: places };

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const menu = (closes?: (event: KeyboardEvent) => boolean) => {
  const onClose = vi.fn();
  render(<HistoryMenu tab={tab} name="Volet gauche" closes={closes} onClose={onClose} />);
  return { el: screen.getByRole("menu", { name: "Historique, Volet gauche" }), onClose };
};
const key = (key: string, init: KeyboardEventInit = {}) =>
  act(() => {
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
  });

test("« HISTORIQUE », the folders newest first, the open one checked and focused", () => {
  const { el } = menu();
  expect(el.querySelector(".hold-menu-title")?.textContent).toBe("HISTORIQUE");
  const items = screen.getAllByRole("menuitem");
  expect(items.map((i) => i.querySelector(".hold-history-name")?.textContent)).toEqual(["D:", "berth", "Projets", "moi"]);
  expect(items.map((i) => i.querySelector(".hold-history-path")?.textContent)).toEqual([
    "D:\\",
    "D:\\Projets\\berth",
    "D:\\Projets",
    "C:\\Users\\moi",
  ]);
  expect(items.map((i) => i.title)).toEqual(["D:\\", "D:\\Projets\\berth", "D:\\Projets", "C:\\Users\\moi"]);
  expect(screen.getAllByRole("img", { name: "Dossier ouvert" })).toHaveLength(1);
  expect(items[1]!.querySelector('[aria-label="Dossier ouvert"]')).not.toBeNull();
  expect(document.activeElement).toBe(items[1]);
});

test("↑ ↓ move, Entrée goes there as Alt ← or Alt → would", () => {
  const { onClose } = menu();
  key("ArrowDown");
  key("ArrowDown");
  expect(document.activeElement?.textContent).toContain("moi");
  key("ArrowDown");
  expect(document.activeElement?.textContent).toContain("D:");
  key("ArrowUp");
  expect(document.activeElement?.textContent).toContain("moi");
  key("Enter");
  expect(invoke).toHaveBeenCalledWith("history_go", { tab: tab.id, step: -2 });
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(onClose).toHaveBeenCalled();
});

test("a click goes there; the open folder only closes; Échap and a click elsewhere close", () => {
  const { onClose } = menu();
  act(() => screen.getAllByRole("menuitem")[0]!.click());
  expect(invoke).toHaveBeenCalledWith("history_go", { tab: tab.id, step: 1 });
  cleanup();
  invoke.mockClear();
  const second = menu();
  key("Enter");
  expect(invoke).not.toHaveBeenCalled();
  expect(second.onClose).toHaveBeenCalledTimes(1);
  key("Escape");
  expect(second.onClose).toHaveBeenCalledTimes(2);
  fireEvent.mouseDown(document.body);
  expect(second.onClose).toHaveBeenCalledTimes(3);
  expect(onClose).toHaveBeenCalled();
});

test("the key that opens it closes it", () => {
  const altDown = (event: KeyboardEvent) => event.altKey && event.key === "ArrowDown";
  const { onClose } = menu(altDown);
  key("ArrowDown", { altKey: true });
  expect(onClose).toHaveBeenCalledTimes(1);
  expect(invoke).not.toHaveBeenCalled();
});
