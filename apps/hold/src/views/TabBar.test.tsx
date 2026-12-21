// @vitest-environment jsdom
import { cleanup, fireEvent, render as bare, screen } from "@testing-library/react";
import type { ReactElement } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { KeyBinding, PaneView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { KeymapContext } = await import("../lib/keys");
const defaultKeys = fixture.keymap as KeyBinding[];

/** Renders `ui` with a key table: the defaults unless `keys` is given. */
const render = (ui: ReactElement, keys: KeyBinding[] = defaultKeys) => bare(<KeymapContext.Provider value={keys}>{ui}</KeymapContext.Provider>);

const { TabBar } = await import("./TabBar");

// tab 1 « moi » is locked, tab 2 « berth » is the active one
const pane = fixture.panes[0] as PaneView;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const tab = (name: string) => screen.getByRole("tab", { name: new RegExp(name) });

test("a click selects a tab, « + » opens a new one", () => {
  const act = vi.fn();
  render(<TabBar pane={pane} act={act} />);
  fireEvent.click(tab("moi"));
  expect(invoke).toHaveBeenCalledWith("tab_select", { tab: 1 });
  fireEvent.click(screen.getByRole("button", { name: "Nouvel onglet (Ctrl T)" }));
  expect(act).toHaveBeenCalledWith("tabNew");
});

test("a locked tab has its padlock", () => {
  render(<TabBar pane={pane} act={() => {}} />);
  expect(tab("moi").querySelector('[aria-label="Verrouillé"]')).not.toBeNull();
  expect(tab("berth").querySelector('[aria-label="Verrouillé"]')).toBeNull();
});

test("a middle click closes a tab", () => {
  render(<TabBar pane={pane} act={() => {}} />);
  fireEvent(tab("berth"), new MouseEvent("auxclick", { bubbles: true, button: 1 }));
  expect(invoke).toHaveBeenCalledWith("tab_close", { tab: 2 });
});

test("the menu of an unlocked tab locks or closes it", () => {
  render(<TabBar pane={pane} act={() => {}} />);
  fireEvent.contextMenu(tab("berth"));
  const menu = screen.getByRole("menu", { name: "Onglet berth" });
  const items = [...menu.querySelectorAll('[role="menuitem"]')].map((i) => i.textContent);
  expect(items).toEqual(["Verrouiller l'onglet", "Fermer l'ongletCtrl W"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Verrouiller l'onglet" }));
  expect(invoke).toHaveBeenCalledWith("tab_lock", { tab: 2 });
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.contextMenu(tab("berth"));
  fireEvent.click(screen.getByRole("menuitem", { name: /Fermer l'onglet/ }));
  expect(invoke).toHaveBeenCalledWith("tab_close", { tab: 2 });
});

test("the menu of a locked tab unlocks it, and greys « Fermer l'onglet »", () => {
  render(<TabBar pane={pane} act={() => {}} />);
  fireEvent.contextMenu(tab("moi"));
  expect(screen.getByRole("menuitem", { name: "Déverrouiller l'onglet" })).toBeTruthy();
  const close = screen.getByRole("menuitem", { name: /Fermer l'onglet/ });
  expect(close.getAttribute("aria-disabled")).toBe("true");
  expect(close.getAttribute("title")).toBe("Un onglet verrouillé ne se ferme pas");
  fireEvent.click(close);
  expect(invoke).not.toHaveBeenCalledWith("tab_close", expect.anything());
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("the only tab left greys « Fermer l'onglet », with no tooltip", () => {
  const berth = pane.tabs.find((t) => t.title === "berth")!;
  render(<TabBar pane={{ ...pane, tabs: [{ ...berth, locked: false }] }} act={() => {}} />);
  fireEvent.contextMenu(tab("berth"));
  const close = screen.getByRole("menuitem", { name: /Fermer l'onglet/ });
  expect(close.getAttribute("aria-disabled")).toBe("true");
  expect(close.hasAttribute("title")).toBe(false);
  fireEvent.click(close);
  expect(invoke).not.toHaveBeenCalledWith("tab_close", expect.anything());
});

test("Escape or a click elsewhere closes the menu", () => {
  render(<TabBar pane={pane} act={() => {}} />);
  fireEvent.contextMenu(tab("berth"));
  fireEvent.keyDown(screen.getByRole("menuitem", { name: "Verrouiller l'onglet" }), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.contextMenu(tab("berth"));
  fireEvent.mouseDown(document.body);
  expect(screen.queryByRole("menu")).toBeNull();
});

test("a tab's cross closes it, never on a locked tab", () => {
  render(<TabBar pane={pane} act={() => {}} />);
  expect(tab("moi").querySelector('[aria-label="Fermer l\'onglet"]')).toBeNull();
  const cross = tab("berth").querySelector('[aria-label="Fermer l\'onglet"]') as HTMLElement;
  fireEvent.click(cross);
  expect(invoke).toHaveBeenCalledWith("tab_close", { tab: 2 });
  expect(invoke).not.toHaveBeenCalledWith("tab_select", expect.anything());
});

test("« + », the cross and the menu name the keys of the table, or none", () => {
  const keys = defaultKeys.filter((b) => b.action !== "tabClose" && b.action !== "tabNew");
  keys.push({ keys: "Ctrl+N", action: "tabNew" });
  render(<TabBar pane={pane} act={() => {}} />, keys);
  expect(screen.getByRole("button", { name: "Nouvel onglet (Ctrl N)" })).toBeTruthy();
  expect((tab("berth").querySelector('[aria-label="Fermer l\'onglet"]') as HTMLElement).title).toBe("Fermer l'onglet");
  fireEvent.contextMenu(tab("berth"));
  const items = [...screen.getByRole("menu").querySelectorAll('[role="menuitem"]')].map((i) => i.textContent);
  expect(items).toEqual(["Verrouiller l'onglet", "Fermer l'onglet"]);
});
