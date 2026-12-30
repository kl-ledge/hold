// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { FavoriteView, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { FavoritesMenu } = await import("./FavoritesMenu");

const fav = (name: string, path: string | null, extra: Partial<FavoriteView> = {}): FavoriteView => ({
  name,
  accel: 0,
  path,
  drive: path ? path.slice(0, 2) : null,
  tip: path ?? `${name} : ${extra.items?.length ?? 0} favoris`,
  panes: [],
  items: null,
  unfolded: false,
  ...extra,
});

/** Projets › (berth ✓, hold, Clients › (Acme)); Recette, both a folder and a group; Documents. */
const tree: FavoriteView[] = [
  fav("Projets", null, {
    items: [
      fav("berth", "D:\\Projets\\berth", { panes: [0] }),
      fav("hold", "D:\\Projets\\hold"),
      fav("Clients", null, { items: [fav("Acme", "E:\\Acme")] }),
    ],
  }),
  fav("Recette", "\\\\nas\\recette", { accel: 1, drive: null, items: [fav("lot 2", "X:\\recette\\lot-2")] }),
  fav("Documents", "C:\\Users\\moi\\Documents", { accel: 0 }),
];

const tab = fixture.panes[0]!.tab as TabView;
const notFav: TabView = { ...tab, favorite: false };

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const menu = (view: TabView = tab, favorites: FavoriteView[] = tree) => {
  const onClose = vi.fn();
  render(<FavoritesMenu favorites={favorites} tab={view} pane={0} name="Volet gauche" left={60} onClose={onClose} />);
  return { el: screen.getByRole("menu", { name: "Favoris, Volet gauche" }), onClose };
};
const key = (key: string, init: KeyboardEventInit = {}) =>
  act(() => {
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
  });
const focused = () => document.activeElement as HTMLElement;
const rowName = (el: Element) => el.querySelector(".hold-fav-name")?.textContent;

test("the menu: « FAVORIS », Retirer on a favourite with its tip, a line, then the rows", () => {
  const { el } = menu();
  expect(el.querySelector(".hold-menu-title")?.textContent).toBe("FAVORIS");
  const items = [...el.querySelectorAll(':scope > [role="menuitem"], :scope > .hold-fav-place > [role="menuitem"]')];
  expect(items).toHaveLength(4);
  const toggle = items[0] as HTMLElement;
  expect(toggle.textContent).toContain("Retirer des favoris");
  expect(toggle.title).toBe("Retirer D:\\Projets\\berth des favoris");
  expect(toggle.querySelector("u")?.textContent).toBe("R");
  expect(toggle.querySelector(".hold-fav-here")?.textContent).toBe("berth");
  expect(el.querySelector(".hold-menu-sep")).not.toBeNull();
  expect(items.slice(1).map(rowName)).toEqual(["Projets", "Recette", "Documents"]);
  expect(el.style.left).toBe("60px");
  expect(focused()).toBe(toggle);
});

test("on a folder that is not a favourite, « Ajouter le dossier courant » with its name and tip", () => {
  const { el } = menu(notFav);
  const toggle = el.querySelector('[role="menuitem"]') as HTMLElement;
  expect(toggle.textContent).toContain("Ajouter le dossier courant");
  expect(toggle.title).toBe("Ajouter D:\\Projets\\berth aux favoris");
  expect(toggle.querySelector("u")?.textContent).toBe("A");
  expect(toggle.querySelector(".hold-fav-here")?.textContent).toBe("berth");
  fireEvent.click(toggle);
  expect(invoke).toHaveBeenCalledWith("favorite_add", { tab: 2 });
});

test("a row: its icon, its underlined letter, its drive, a chevron for a submenu, its tip", () => {
  menu();
  const projets = screen.getByRole("menuitem", { name: /Projets/ });
  expect(projets.querySelector(".hold-fav-icon")?.classList.contains("is-group")).toBe(true);
  expect(projets.querySelector(".hold-fav-chevron")).not.toBeNull();
  expect(projets.getAttribute("aria-haspopup")).toBe("menu");
  expect(projets.getAttribute("aria-expanded")).toBe("false");
  expect(projets.title).toBe("Projets : 3 favoris");
  const recette = screen.getByRole("menuitem", { name: /Recette/ });
  expect(recette.querySelector("u")?.textContent).toBe("e");
  expect(recette.querySelector(".hold-fav-icon")?.classList.contains("is-group")).toBe(false);
  expect(recette.querySelector(".hold-fav-chevron")).not.toBeNull();
  expect(recette.title).toBe("\\\\nas\\recette");
  const docs = screen.getByRole("menuitem", { name: /Documents/ });
  expect(docs.querySelector(".hold-fav-drive")?.textContent).toBe("C:");
  expect(docs.querySelector(".hold-fav-chevron")).toBeNull();
  expect(docs.getAttribute("aria-haspopup")).toBeNull();
});

test("↑ ↓ move, → opens a submenu of 220 px on its first row, ← and Échap go back up a level", () => {
  const { el, onClose } = menu();
  key("ArrowDown");
  expect(rowName(focused())).toBe("Projets");
  key("ArrowRight");
  const sub = screen.getByRole("menu", { name: "Projets" });
  expect(sub.classList.contains("hold-fav-sub")).toBe(true);
  expect(rowName(focused())).toBe("berth");
  expect(focused().querySelector('[aria-label="Dossier du volet"]')).not.toBeNull();
  expect(screen.getByRole("menuitem", { name: /hold/ }).querySelector('[aria-label="Dossier du volet"]')).toBeNull();
  key("ArrowDown");
  key("ArrowDown");
  expect(rowName(focused())).toBe("Clients");
  key("ArrowRight");
  expect(screen.getByRole("menu", { name: "Clients" })).toBeTruthy();
  expect(rowName(focused())).toBe("Acme");
  key("ArrowLeft");
  expect(screen.queryByRole("menu", { name: "Clients" })).toBeNull();
  expect(rowName(focused())).toBe("Clients");
  key("Escape");
  expect(screen.queryByRole("menu", { name: "Projets" })).toBeNull();
  expect(rowName(focused())).toBe("Projets");
  expect(onClose).not.toHaveBeenCalled();
  key("Escape");
  expect(onClose).toHaveBeenCalledOnce();
  expect(el).toBeTruthy();
});

test("Entrée opens a favourite in the pane's tab, and opens a group's submenu", () => {
  const { onClose } = menu();
  key("ArrowDown");
  key("Enter");
  expect(rowName(focused())).toBe("berth");
  key("ArrowDown");
  key("Enter");
  expect(invoke).toHaveBeenCalledWith("favorite_open", { tab: 2, path: "D:\\Projets\\hold" });
  expect(onClose).toHaveBeenCalledOnce();
});

test("an underlined letter picks its row; r removes, a adds; Ctrl D closes", () => {
  let m = menu();
  key("d");
  expect(invoke).toHaveBeenCalledWith("favorite_open", { tab: 2, path: "C:\\Users\\moi\\Documents" });
  cleanup();
  invoke.mockClear();
  m = menu();
  key("p");
  expect(rowName(focused())).toBe("berth");
  key("c");
  expect(rowName(focused())).toBe("Acme");
  cleanup();
  m = menu();
  key("a");
  expect(invoke).not.toHaveBeenCalled();
  key("r");
  expect(invoke).toHaveBeenCalledWith("favorite_remove", { tab: 2 });
  expect(m.onClose).toHaveBeenCalledOnce();
  cleanup();
  m = menu(notFav);
  key("a");
  expect(invoke).toHaveBeenCalledWith("favorite_add", { tab: 2 });
  cleanup();
  m = menu();
  key("d", { ctrlKey: true });
  expect(m.onClose).toHaveBeenCalledOnce();
});

test("a click on a group opens or closes its submenu; on a favourite opens it", () => {
  const { onClose } = menu();
  const projets = screen.getByRole("menuitem", { name: /Projets/ });
  fireEvent.click(projets);
  expect(screen.getByRole("menu", { name: "Projets" })).toBeTruthy();
  expect(projets.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(projets);
  expect(screen.queryByRole("menu", { name: "Projets" })).toBeNull();
  fireEvent.click(projets);
  fireEvent.click(screen.getByRole("menuitem", { name: /Clients/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: /Acme/ }));
  expect(invoke).toHaveBeenCalledWith("favorite_open", { tab: 2, path: "E:\\Acme" });
  expect(onClose).toHaveBeenCalledOnce();
});

test("a row both folder and group: a click opens the folder, the mouse over it or → its submenu", () => {
  const { onClose } = menu();
  const recette = screen.getByRole("menuitem", { name: /Recette/ });
  fireEvent.mouseEnter(recette);
  expect(screen.getByRole("menu", { name: "Recette" })).toBeTruthy();
  fireEvent.mouseEnter(screen.getByRole("menuitem", { name: /Documents/ }));
  expect(screen.queryByRole("menu", { name: "Recette" })).toBeNull();
  act(() => recette.focus());
  key("ArrowRight");
  expect(rowName(focused())).toBe("lot 2");
  fireEvent.click(recette);
  expect(invoke).toHaveBeenCalledWith("favorite_open", { tab: 2, path: "\\\\nas\\recette" });
  expect(onClose).toHaveBeenCalledOnce();
});

test("without favourites, the menu holds « Ajouter » alone, without a line", () => {
  const { el } = menu(notFav, []);
  expect(el.querySelectorAll('[role="menuitem"]')).toHaveLength(1);
  expect(el.querySelector(".hold-menu-sep")).toBeNull();
});

test("a click outside closes the menu, but not on the star it hangs from", () => {
  const onClose = vi.fn();
  const star = document.createElement("button");
  document.body.append(star);
  render(<FavoritesMenu favorites={tree} tab={tab} pane={0} name="Volet gauche" left={60} anchor={{ current: star }} onClose={onClose} />);
  fireEvent.mouseDown(star);
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.mouseDown(document.body);
  expect(onClose).toHaveBeenCalledOnce();
  star.remove();
});
