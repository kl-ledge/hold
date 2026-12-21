// @vitest-environment jsdom
import { cleanup, fireEvent, render as bare, screen } from "@testing-library/react";
import type { ReactElement } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { KeyBinding, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { KeymapContext } = await import("../lib/keys");
const defaultKeys = fixture.keymap as KeyBinding[];

/** Renders `ui` with a key table: the defaults unless `keys` is given. */
const render = (ui: ReactElement, keys: KeyBinding[] = defaultKeys) => bare(<KeymapContext.Provider value={keys}>{ui}</KeymapContext.Provider>);

const { PathLine } = await import("./PathLine");

const tab = fixture.panes[0]!.tab as TabView;
const editing: TabView = { ...tab, editing: true };

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("the path's segments lead to their folders, the last in full ink", () => {
  const { container } = render(<PathLine tab={tab} act={() => {}} />);
  expect(container.querySelector(".hold-crumbs")?.textContent).toBe("D:\\Projets\\berth\\*.*");
  fireEvent.click(screen.getByRole("button", { name: "Projets" }));
  expect(invoke).toHaveBeenCalledWith("navigate", { tab: 2, path: "D:\\Projets" });
  expect(screen.getByRole("button", { name: "berth" }).className).toContain("is-last");
  expect(screen.getByRole("button", { name: "D:" }).title).toBe("Aller à D:\\ · Ctrl L pour taper un chemin");
});

test("the drive is the path's first segment, drawn as a chip, and is not repeated", () => {
  const { container } = render(<PathLine tab={tab} act={() => {}} />);
  expect(container.querySelector(".hold-chip")).toBeNull();
  expect(screen.getByRole("button", { name: "D:" }).className).toContain("is-root");
});

test("a click on the empty area right of the segments opens the Ctrl L field", () => {
  const act = vi.fn();
  const { container } = render(<PathLine tab={tab} act={act} />);
  const crumbs = container.querySelector(".hold-crumbs") as HTMLElement;
  // a segment goes to its folder, not to the field
  fireEvent.click(screen.getByRole("button", { name: "Projets" }));
  // nor does a separator between two segments
  fireEvent.click(crumbs.querySelector(".hold-crumb-sep") as HTMLElement);
  expect(act).not.toHaveBeenCalled();
  // the empty area, and the *.* that ends the path
  fireEvent.click(crumbs);
  expect(act).toHaveBeenLastCalledWith("editPath");
  act.mockClear();
  fireEvent.click(crumbs.querySelector(".hold-crumb-tail") as HTMLElement);
  expect(act).toHaveBeenCalledWith("editPath");
});

test("navigation buttons are greyed when they lead nowhere, and act", () => {
  const act = vi.fn();
  render(<PathLine tab={tab} act={act} />);
  expect((screen.getByRole("button", { name: "Précédent (Alt ←)" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Dossier parent (Retour arrière)" }));
  expect(act).toHaveBeenCalledWith("parent");
  fireEvent.click(screen.getByRole("button", { name: "Vue icônes (Ctrl F1)" }));
  expect(act).toHaveBeenCalledWith("viewIcons");
  expect(screen.getByRole("button", { name: "Vue détails (Ctrl F2)" }).getAttribute("aria-pressed")).toBe("true");
});

test("Ctrl L: the path line is a field with the path, all selected", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" }) as HTMLInputElement;
  expect(field.value).toBe("D:\\Projets\\berth");
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, field.value.length]);
  expect(screen.getByText("Entrée pour y aller · Échap pour annuler")).toBeTruthy();
});

test("Enter goes to the path typed", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  fireEvent.change(field, { target: { value: "%APPDATA%\\Hold" } });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("navigate", { tab: 2, path: "%APPDATA%\\Hold" });
});

test("Escape gives the path line back without going anywhere", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  fireEvent.change(field, { target: { value: "C:\\" } });
  fireEvent.keyDown(field, { key: "Escape" });
  expect(invoke).toHaveBeenCalledWith("cancel_edit", { tab: 2 });
  expect(invoke).not.toHaveBeenCalledWith("navigate", expect.anything());
  invoke.mockClear();
  fireEvent.click(screen.getByRole("button", { name: "Échap" }));
  expect(invoke).toHaveBeenCalledWith("cancel_edit", { tab: 2 });
});

test("leaving the field for another place in the window gives the path line back", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  fireEvent.blur(field);
  expect(invoke).toHaveBeenCalledWith("cancel_edit", { tab: 2 });
});

test("leaving the window keeps the field", () => {
  render(<PathLine tab={editing} act={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Chemin" });
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  fireEvent.blur(field);
  expect(invoke).not.toHaveBeenCalled();
});

test("the tooltips name the keys of the table, and no key when the action has none", () => {
  const keys = defaultKeys.filter((b) => b.action !== "viewIcons" && b.action !== "editPath");
  keys.push({ keys: "Ctrl+Shift+D", action: "viewDetails" });
  render(
    <PathLine tab={tab} act={() => {}} />,
    keys.filter((b) => b.keys !== "Ctrl+F2"),
  );
  expect(screen.getByRole("button", { name: "Vue icônes" }).title).toBe("Icônes");
  expect(screen.getByRole("button", { name: "Vue détails (Ctrl Maj D)" }).title).toBe("Détails (Ctrl Maj D)");
  expect(screen.getByRole("button", { name: "D:" }).title).toBe("Aller à D:\\");
});
