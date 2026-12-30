// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { DriveView, FavoriteView, SettingChange, SidebarSection, SidebarView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { Sidebar, favoriteAt } = await import("./Sidebar");

const fav = (name: string, path: string | null, items: FavoriteView[] | null = null): FavoriteView => ({
  name,
  accel: 0,
  path,
  drive: path ? path.slice(0, 2) : null,
  tip: path ?? `${name} : ${items?.length ?? 0} favoris`,
  panes: [],
  items,
  unfolded: false,
});
/** The mockup's favourites: berth, Factures 2026, Photos › (Clé USB, Images), Médias du partage. */
const FAVORITES: FavoriteView[] = [
  fav("berth", "D:\\Projets\\berth"),
  fav("Factures 2026", "D:\\Factures\\2026"),
  fav("Photos", null, [fav("Clé USB", "E:\\Photos"), fav("Images", "C:\\Users\\camille\\Images")]),
  fav("Médias du partage", "Z:\\Médias"),
];
const drive = (root: string, name: string, free: string | null, kind: DriveView["kind"] = "disk"): DriveView => ({
  root,
  name,
  free,
  kind,
  used: 0.5,
  current: false,
});
const DRIVES: DriveView[] = [
  drive("C:\\", "Windows (C:)", "84,2 Go libres sur 476,0 Go"),
  drive("D:\\", "Données (D:)", "612,0 Go libres sur 1,8 To"),
  drive("\\\\wsl.localhost", "Ubuntu", null, "wsl"),
];
const section = (id: SidebarSection["id"], shown = true, folded = false): SidebarSection => ({ id, shown, folded });
/** The fixture's sidebar, filled as PR 3 gives it: Windows' folders checked, recents, the favourite berth lit. */
const filled = (more: Partial<SidebarView> = {}, settings: Partial<SidebarView["settings"]> = {}): SidebarView => ({
  ...(fixture.sidebar as SidebarView),
  settings: { ...(fixture.sidebar as SidebarView).settings, ...settings },
  folders: [
    { id: "desktop", name: "Bureau", path: "C:\\Users\\camille\\Bureau" },
    { id: "documents", name: "Documents", path: "C:\\Users\\camille\\Documents" },
    { id: "downloads", name: "Téléchargements", path: "C:\\Users\\camille\\Téléchargements" },
  ],
  recents: [
    { name: "berth", path: "D:\\Projets\\berth" },
    { name: "2026-12", path: "E:\\Sauvegarde\\2026-12" },
  ],
  lit: "favorite:0",
  ...more,
});

const props = { favorites: FAVORITES, drives: DRIVES, tab: 2, other: null, onHide: () => {}, onSettings: () => {} };
const sent = (command: string) => invoke.mock.calls.filter(([c]) => c === command).map(([, args]) => args);
/** `rows` with the group at `at` folded (`on`) or not, as Rust gives them back. */
const foldedAt = (rows: FavoriteView[], [first, ...inner]: number[], on: boolean): FavoriteView[] =>
  rows.map((r, i) => (i !== first ? r : inner.length ? { ...r, items: foldedAt(r.items!, inner, on) } : { ...r, unfolded: !on }));
/** The bar as Hold's window has it: a group or a connections' folder folded comes back in the snapshot. */
function Kept({ view, favorites: given, ...more }: Parameters<typeof Sidebar>[0]) {
  const [connectionsFolded, setFolded] = useState(view.connectionsFolded);
  const [favorites, setFavorites] = useState([...given]);
  invoke.mockImplementation((command: string, args: { change: SettingChange }) => {
    if (command === "settings_apply" && args.change.key === "sidebarConnectionsFolded") {
      const { path, on } = args.change.value;
      setFolded((now) => (on ? [...now, path] : now.filter((f) => f !== path)));
    }
    if (command === "settings_apply" && args.change.key === "sidebarFavoritesFolded") {
      const { at, on } = args.change.value;
      setFavorites((now) => foldedAt(now, at, on));
    }
    return Promise.resolve();
  });
  return <Sidebar view={{ ...view, connectionsFolded }} favorites={favorites} {...more} />;
}
const names = (el: HTMLElement) => [...el.querySelectorAll(".hold-side-row .hold-side-name")].map((n) => n.textContent);

beforeEach(() => invoke.mockReset().mockResolvedValue(undefined));
afterEach(cleanup);

test("the sections shown, in the settings' order, under their titles; Récents unchecked is not there", () => {
  const { getByRole, queryByRole } = render(<Sidebar view={filled()} {...props} />);
  const bar = getByRole("complementary", { name: "Barre latérale" });
  expect([...bar.querySelectorAll("section")].map((s) => s.getAttribute("aria-label"))).toEqual(["Favoris", "Dossiers", "Lecteurs"]);
  expect(queryByRole("region", { name: "Récents" })).toBeNull();
  expect(names(within(bar).getByRole("region", { name: "Dossiers" }))).toEqual(["Bureau", "Documents", "Téléchargements"]);
  // a group folded until it is unfolded
  expect(names(within(bar).getByRole("region", { name: "Favoris" }))).toEqual(["berth", "Factures 2026", "Photos", "Médias du partage"]);
});

test("another order, Récents checked: drawn in that order, with the recent folders", () => {
  const sections = [section("recents"), section("drives"), section("favorites", false), section("folders")];
  const { container } = render(<Sidebar view={filled({}, { sections })} {...props} />);
  expect([...container.querySelectorAll("section")].map((s) => s.getAttribute("aria-label"))).toEqual(["Récents", "Lecteurs", "Dossiers"]);
  expect(names(container.querySelector("section")!)).toEqual(["berth", "2026-12"]);
});

test("a title folds its section: the setting is sent, and a folded section draws no row", () => {
  const sections = [section("favorites", true, true), section("folders"), section("drives")];
  const { getByRole } = render(<Sidebar view={filled({}, { sections })} {...props} />);
  const favorites = getByRole("region", { name: "Favoris" });
  expect(names(favorites)).toEqual([]);
  const title = within(favorites).getByRole("button", { name: "Favoris" });
  expect(title.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(title);
  fireEvent.click(within(getByRole("region", { name: "Dossiers" })).getByRole("button", { name: "Dossiers" }));
  expect(sent("settings_apply")).toEqual([
    { change: { key: "sidebarSectionFolded", value: { id: "favorites", on: false } } },
    { change: { key: "sidebarSectionFolded", value: { id: "folders", on: true } } },
  ]);
});

test("a click opens in the active pane, Ctrl click and the middle button in a new tab; the overlay is told", () => {
  const onDone = vi.fn();
  const { getByRole } = render(<Sidebar view={filled()} {...props} onDone={onDone} />);
  const documents = getByRole("button", { name: "Documents" });
  fireEvent.click(documents);
  fireEvent.click(documents, { ctrlKey: true });
  fireEvent(documents, new MouseEvent("auxclick", { bubbles: true, button: 1 }));
  expect(sent("navigate")).toEqual([{ tab: 2, path: "C:\\Users\\camille\\Documents" }]);
  expect(sent("tab_open")).toEqual([
    { tab: 2, path: "C:\\Users\\camille\\Documents" },
    { tab: 2, path: "C:\\Users\\camille\\Documents" },
  ]);
  expect(onDone).toHaveBeenCalledTimes(3);
});

test("a press in the bar keeps the keyboard where it was; the rows are out of Tab's way", () => {
  const { getByRole } = render(<Sidebar view={filled()} {...props} />);
  const row = getByRole("button", { name: "berth" });
  expect(fireEvent.mouseDown(row)).toBe(false);
  expect(row.tabIndex).toBe(-1);
  expect(getByRole("button", { name: "Favoris" }).tabIndex).toBe(-1);
});

test("one row lit: the snapshot's key; a drive's, a folder's, a recent's", () => {
  const sections = [section("favorites"), section("folders"), section("drives"), section("recents")];
  for (const [lit, name] of [
    ["favorite:0", "berth"],
    ["folder:documents", "Documents"],
    ["drive:D:\\", "Données (D:)"],
    ["recent:1", "2026-12"],
  ] as const) {
    const { container, unmount } = render(<Sidebar view={filled({ lit }, { sections })} {...props} />);
    const current = [...container.querySelectorAll(".is-current")];
    expect(current.map((c) => c.querySelector(".hold-side-name")?.textContent)).toEqual([name]);
    unmount();
  }
  const { container } = render(<Sidebar view={filled({ lit: null })} {...props} />);
  expect(container.querySelectorAll(".is-current")).toHaveLength(0);
});

test("a favourite lit in a folded group lights the group's title; unfolded, the favourite", () => {
  const { container, getByRole } = render(<Kept view={filled({ lit: "favorite:2/1" })} {...props} />);
  const lit = () => [...container.querySelectorAll(".is-current")].map((c) => c.textContent);
  expect(lit()).toEqual(["Photos"]);
  const group = getByRole("button", { name: "Photos" });
  expect(group.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(group);
  expect(group.getAttribute("aria-expanded")).toBe("true");
  expect(names(getByRole("region", { name: "Favoris" }))).toEqual(["berth", "Factures 2026", "Photos", "Clé USB", "Images", "Médias du partage"]);
  expect(lit()).toEqual(["Images"]);
  // (the group only unfolds, which Rust keeps: nothing opens)
  expect(invoke.mock.calls).toEqual([["settings_apply", { change: { key: "sidebarFavoritesFolded", value: { at: [2], on: false } } }]]);
});

test("the favourites' groups show as they were left, a group in a group too; a click sends its address", () => {
  const clients = { ...fav("Clients", null, [fav("Acme", "E:\\Acme")]), unfolded: true };
  const work = { ...fav("Travail", null, [fav("hold", "D:\\hold"), clients]), unfolded: true };
  const { getByRole } = render(<Kept view={filled({ lit: null })} {...props} favorites={[...FAVORITES, work]} />);
  const part = getByRole("region", { name: "Favoris" });
  const above = ["berth", "Factures 2026", "Photos", "Médias du partage"];
  expect(names(part)).toEqual([...above, "Travail", "hold", "Clients", "Acme"]);
  fireEvent.click(getByRole("button", { name: "Clients" }));
  expect(names(part)).toEqual([...above, "Travail", "hold", "Clients"]);
  expect(sent("settings_apply")).toEqual([{ change: { key: "sidebarFavoritesFolded", value: { at: [4, 1], on: true } } }]);
});

test("the drives: the room and the gauge, the room alone, nothing; a drive without its room has none", () => {
  for (const [driveSpace, rooms, gauges] of [
    ["gauge", ["84,2 Go", "612,0 Go"], 2],
    ["number", ["84,2 Go", "612,0 Go"], 0],
    ["none", [], 0],
  ] as const) {
    const { getByRole, unmount } = render(<Sidebar view={filled({}, { driveSpace })} {...props} />);
    const drives = getByRole("region", { name: "Lecteurs" });
    expect(names(drives)).toEqual(["Windows (C:)", "Données (D:)", "Ubuntu"]);
    // (named with their room, as their tip says it, whatever the bar shows)
    expect([...drives.querySelectorAll(".hold-side-row")].map((b) => b.getAttribute("aria-label"))).toEqual([
      "Windows (C:), 84,2 Go libres",
      "Données (D:), 612,0 Go libres",
      "Ubuntu",
    ]);
    expect([...drives.querySelectorAll(".hold-side-free")].map((f) => f.textContent)).toEqual(rooms);
    expect(drives.querySelectorAll(".hold-gauge")).toHaveLength(gauges);
    unmount();
  }
});

test("the empty states: no favourite, no folder checked, no section", () => {
  const none = { desktop: false, documents: false, downloads: false, pictures: false, music: false, videos: false };
  const { getByText, unmount } = render(<Sidebar view={filled({ folders: [] }, { folders: none })} {...props} favorites={[]} />);
  expect(getByText("Aucun favori. « + » ajoute le dossier du volet actif.")).toBeTruthy();
  expect(getByText("Aucun dossier choisi.")).toBeTruthy();
  unmount();
  const hidden = [section("favorites", false), section("folders", false), section("drives", false), section("recents", false)];
  const { getByText: text } = render(<Sidebar view={filled({}, { sections: hidden })} {...props} />);
  expect(text("Aucune section choisie. Un clic droit ici en ajoute.")).toBeTruthy();
});

test("Rust's empty arrays: Dossiers draws no row and no text, Récents says it has none", () => {
  const sections = [section("favorites"), section("folders"), section("drives"), section("recents")];
  const { getByRole } = render(<Sidebar view={{ ...filled({}, { sections }), folders: [], recents: [], lit: null }} {...props} />);
  const folders = getByRole("region", { name: "Dossiers" });
  expect(names(folders)).toEqual([]);
  expect(folders.querySelector(".hold-side-empty")).toBeNull();
  // (decision 3 of the plan, accepted by coord: a title with nothing under it would read as a fault)
  const recents = getByRole("region", { name: "Récents" });
  expect(names(recents)).toEqual([]);
  expect(recents.querySelector(".hold-side-empty")?.textContent).toBe("Aucun dossier récent.");
});

test("« + » adds the active pane's folder to the favourites", () => {
  const { getByRole } = render(<Sidebar view={filled()} {...props} />);
  fireEvent.click(getByRole("button", { name: "Ajouter le dossier du volet actif" }));
  expect(sent("favorite_add")).toEqual([{ tab: 2 }]);
});

test("a row's menu: Ouvrir, a new tab, the other pane with two; Retirer a favourite, Ajouter another folder", () => {
  const { getByRole, queryByRole, rerender } = render(<Sidebar view={filled()} {...props} />);
  fireEvent.contextMenu(getByRole("button", { name: "berth" }), { clientX: 40, clientY: 60 });
  let menu = getByRole("menu");
  expect(
    within(menu)
      .getAllByRole("menuitem")
      .map((i) => i.textContent),
  ).toEqual(["Ouvrir", "Ouvrir dans un nouvel onglet", "Retirer des favoris"]);
  expect(document.activeElement?.textContent).toBe("Ouvrir");
  fireEvent.click(within(menu).getByRole("menuitem", { name: "Retirer des favoris" }));
  expect(sent("favorite_edit")).toEqual([{ edit: { op: "remove", at: [0] } }]);
  expect(queryByRole("menu")).toBeNull();
  rerender(<Sidebar view={filled()} {...props} other={9} />);
  fireEvent.contextMenu(getByRole("button", { name: "Bureau" }));
  menu = getByRole("menu");
  expect(
    within(menu)
      .getAllByRole("menuitem")
      .map((i) => i.textContent),
  ).toEqual(["Ouvrir", "Ouvrir dans un nouvel onglet", "Ouvrir dans l’autre volet", "Ajouter aux favoris"]);
  fireEvent.click(within(menu).getByRole("menuitem", { name: "Ouvrir dans l’autre volet" }));
  expect(sent("navigate")).toEqual([{ tab: 9, path: "C:\\Users\\camille\\Bureau" }]);
  fireEvent.contextMenu(getByRole("button", { name: "Bureau" }));
  fireEvent.click(getByRole("menuitem", { name: "Ajouter aux favoris" }));
  expect(sent("favorite_edit")).toContainEqual({ edit: { op: "add", path: "C:\\Users\\camille\\Bureau", after: null } });
});

test("a section's menu (« ⋯ »): Monter, Descendre, the sections to check, the side, Masquer, Tous les réglages", () => {
  const onHide = vi.fn();
  const onSettings = vi.fn();
  const { getByRole, queryByRole } = render(<Sidebar view={filled()} {...props} onHide={onHide} onSettings={onSettings} />);
  const dots = getByRole("button", { name: "Régler la section Favoris" });
  fireEvent.click(dots);
  expect(dots.getAttribute("aria-expanded")).toBe("true");
  const menu = getByRole("menu");
  expect([...menu.querySelectorAll('[role^="menuitem"]')].map((i) => i.textContent)).toEqual([
    "Monter",
    "Descendre",
    "Favoris",
    "Dossiers",
    "Lecteurs",
    "Récents",
    "Connexions",
    "Placer à droite",
    "Masquer la barre latérale",
    "Tous les réglages…",
  ]);
  expect(within(menu).getByRole("menuitem", { name: "Monter" }).getAttribute("aria-disabled")).toBe("true");
  expect(
    within(menu)
      .getAllByRole("menuitemcheckbox")
      .map((i) => i.getAttribute("aria-checked")),
  ).toEqual(["true", "true", "true", "false", "false"]);
  // (the first item that acts has the keyboard)
  expect(document.activeElement?.textContent).toBe("Descendre");
  fireEvent.click(within(menu).getByRole("menuitem", { name: "Monter" }));
  expect(getByRole("menu")).toBeTruthy();
  fireEvent.click(within(menu).getByRole("menuitem", { name: "Descendre" }));
  for (const name of ["Récents", "Placer à droite", "Masquer la barre latérale", "Tous les réglages…"]) {
    fireEvent.click(getByRole("button", { name: "Régler la section Favoris" }));
    fireEvent.click(within(getByRole("menu")).getByRole(name === "Récents" ? "menuitemcheckbox" : "menuitem", { name }));
    expect(queryByRole("menu")).toBeNull();
  }
  expect(sent("settings_apply")).toEqual([
    { change: { key: "sidebarMove", value: { id: "favorites", to: "down" } } },
    { change: { key: "sidebarSectionShown", value: { id: "recents", on: true } } },
    { change: { key: "sidebarSide", value: "right" } },
  ]);
  expect(onHide).toHaveBeenCalledTimes(1);
  expect(onSettings).toHaveBeenCalledTimes(1);
});

test("a right click in the bar, off a row: the bar's menu without Monter; ↑ ↓ move in it, Échap closes it", () => {
  const { getByRole, queryByRole, container } = render(<Sidebar view={filled({}, { side: "right" })} {...props} />);
  fireEvent.contextMenu(container.querySelector(".hold-side-scroll")!);
  const menu = getByRole("menu");
  expect(within(menu).queryByRole("menuitem", { name: "Monter" })).toBeNull();
  expect(within(menu).getByRole("menuitem", { name: "Placer à gauche" })).toBeTruthy();
  expect(document.activeElement?.textContent).toBe("Favoris");
  fireEvent.keyDown(document.activeElement!, { key: "ArrowUp" });
  expect(document.activeElement?.textContent).toBe("Tous les réglages…");
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement?.textContent).toBe("Favoris");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(queryByRole("menu")).toBeNull();
  // a press out of it closes it too
  fireEvent.contextMenu(container.querySelector(".hold-side-scroll")!);
  act(() => {
    document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  });
  expect(queryByRole("menu")).toBeNull();
});

test("the edge: named, at the width; ← → by 10 px (mirrored at the right), Origine and a double click put back 220", () => {
  const { getByRole, rerender } = render(<Sidebar view={filled({}, { width: 240 })} {...props} />);
  const edge = getByRole("separator", { name: "Largeur de la barre latérale" });
  expect(edge.getAttribute("aria-valuenow")).toBe("240");
  expect([edge.getAttribute("aria-valuemin"), edge.getAttribute("aria-valuemax")]).toEqual(["160", "360"]);
  fireEvent.keyDown(edge, { key: "ArrowRight" });
  fireEvent.keyDown(edge, { key: "ArrowLeft" });
  fireEvent.keyDown(edge, { key: "Home" });
  fireEvent.doubleClick(edge);
  // (at the right, from between the bounds: ← widens, → narrows)
  rerender(<Sidebar view={filled({}, { width: 240, side: "right" })} {...props} />);
  fireEvent.keyDown(edge, { key: "ArrowLeft" });
  fireEvent.keyDown(edge, { key: "ArrowRight" });
  expect(sent("settings_apply").map((a) => (a as { change: { value: number } }).change.value)).toEqual([250, 230, 220, 220, 250, 230]);
});

test("the edge dragged at the right: pulled to the left, the bar widens", () => {
  const { getByRole, container } = render(<Sidebar view={filled({}, { side: "right" })} {...props} />);
  const edge = getByRole("separator");
  const bar = container.querySelector<HTMLElement>(".hold-side")!;
  fireEvent.pointerDown(edge, { button: 0, clientX: 1000, pointerId: 1 });
  act(() => {
    edge.onpointermove?.(new MouseEvent("pointermove", { clientX: 960 }) as PointerEvent);
  });
  expect(bar.style.getPropertyValue("--hold-side")).toBe("260px");
  act(() => {
    edge.onpointerup?.(new MouseEvent("pointerup") as PointerEvent);
  });
  expect(sent("settings_apply")).toEqual([{ change: { key: "sidebarWidth", value: 260 } }]);
});

test("the edge dragged: the width follows, and Rust has it once let go only", () => {
  const { getByRole, container } = render(<Sidebar view={filled()} {...props} />);
  const edge = getByRole("separator");
  const bar = container.querySelector<HTMLElement>(".hold-side")!;
  fireEvent.pointerDown(edge, { button: 0, clientX: 220, pointerId: 1 });
  act(() => {
    edge.onpointermove?.(new MouseEvent("pointermove", { clientX: 600 }) as PointerEvent);
  });
  expect(bar.style.getPropertyValue("--hold-side")).toBe("360px");
  act(() => {
    edge.onpointermove?.(new MouseEvent("pointermove", { clientX: 250 }) as PointerEvent);
  });
  expect(bar.style.getPropertyValue("--hold-side")).toBe("250px");
  expect(sent("settings_apply")).toEqual([]);
  act(() => {
    edge.onpointerup?.(new MouseEvent("pointerup") as PointerEvent);
  });
  expect(sent("settings_apply")).toEqual([{ change: { key: "sidebarWidth", value: 250 } }]);
});

test("favoriteAt finds a favourite in a group, by Windows' comparison", () => {
  expect(favoriteAt(FAVORITES, "c:\\users\\camille\\images\\")).toEqual([2, 1]);
  expect(favoriteAt(FAVORITES, "D:\\Ailleurs")).toBeNull();
});

test("Connexions: kind icon, name and kind; a click opens the connection in the active pane; its row lit; « + » when given", () => {
  const connections = {
    list: [
      {
        id: "c1",
        name: "vps-prod",
        kind: "sftp" as const,
        group: null,
        address: "deploy@vps-prod.exemple.fr",
        letter: null,
        inDrives: false,
        ftps: false,
        via: null,
      },
      {
        id: "c2",
        name: "photos",
        kind: "smb" as const,
        group: null,
        address: "\\\\nas\\photos",
        letter: null,
        inDrives: false,
        ftps: false,
        via: null,
      },
    ],
    groups: [],
    sessions: [],
    trial: null,
    bastions: [],
    bastionsFolded: false,
    bastionTrial: null,
  };
  const onNew = vi.fn();
  const { container } = render(
    <Sidebar
      {...props}
      view={filled({ lit: "connection:c1" }, { sections: [section("connections")] })}
      connections={connections}
      offeredKinds={["sftp"]}
      onNewConnection={onNew}
    />,
  );
  const part = within(container.querySelector<HTMLElement>('section[aria-label="Connexions"]')!);
  // (a kind not offered is not listed, as in the drives' window)
  const rows = part.getAllByRole("button").filter((b) => b.classList.contains("hold-side-row"));
  expect(rows.map((r) => r.textContent)).toEqual(["vps-prodSFTP"]);
  expect(rows[0]!.classList.contains("is-current")).toBe(true);
  fireEvent.click(rows[0]!);
  expect(sent("connection_open")).toEqual([{ tab: 2, id: "c1" }]);
  fireEvent.click(part.getByRole("button", { name: "Nouvelle connexion" }));
  expect(onNew).toHaveBeenCalled();
});

test("a connection opens in a new tab by Ctrl click or the middle button; its right click gives where it opens", () => {
  const connections = {
    list: [
      {
        id: "c1",
        name: "vps-prod",
        kind: "sftp" as const,
        group: null,
        address: "deploy@vps-prod.exemple.fr",
        letter: null,
        inDrives: false,
        ftps: false,
        via: null,
      },
    ],
    groups: [],
    sessions: [],
    trial: null,
    bastions: [],
    bastionsFolded: false,
    bastionTrial: null,
  };
  const { container, getByRole } = render(
    <Sidebar {...props} other={5} view={filled({}, { sections: [section("connections")] })} connections={connections} offeredKinds={["sftp"]} />,
  );
  const row = container.querySelector<HTMLElement>('section[aria-label="Connexions"] .hold-side-row')!;
  fireEvent.click(row, { ctrlKey: true });
  fireEvent(row, new MouseEvent("auxclick", { bubbles: true, button: 1 }));
  expect(sent("connection_open_tab")).toEqual([
    { tab: 2, id: "c1" },
    { tab: 2, id: "c1" },
  ]);
  expect(sent("connection_open")).toEqual([]);
  fireEvent.contextMenu(row);
  const menu = getByRole("menu", { name: "Connexion" });
  expect(
    within(menu)
      .getAllByRole("menuitem")
      .map((i) => i.textContent),
  ).toEqual(["Ouvrir", "Ouvrir dans un nouvel onglet", "Ouvrir dans l’autre volet"]);
  fireEvent.click(within(menu).getByRole("menuitem", { name: "Ouvrir dans l’autre volet" }));
  expect(sent("connection_open")).toEqual([{ tab: 5, id: "c1" }]);
});

test("Connexions has no « + » until Paramètres has its section", () => {
  const { container } = render(<Sidebar {...props} view={filled({}, { sections: [section("connections")] })} />);
  expect(container.querySelector('[aria-label="Nouvelle connexion"]')).toBeNull();
});

test("Connexions without a connection says how to make one", () => {
  const { container } = render(<Sidebar {...props} view={filled({}, { sections: [section("connections")] })} />);
  expect(container.querySelector('section[aria-label="Connexions"] .hold-side-empty')?.textContent).toBe("Aucune connexion. « + » en crée une.");
});

test("Connexions: those without a group first, then each group under a row that folds it; folded, it is lit for its connection", () => {
  const made = (id: string, name: string, group: string | null, kind: "sftp" | "s3" = "sftp") => ({
    id,
    name,
    kind,
    group,
    address: `${name}.exemple.fr`,
    letter: null,
    inDrives: false,
    ftps: false,
    via: null,
  });
  const connections = {
    list: [
      made("c1", "vps-prod", null),
      made("c2", "depot", "Travail"),
      made("c3", "sauvegarde", "Travail"),
      made("c4", "nas", "Perso"),
      made("c5", "photos", "Images", "s3"),
    ],
    // (an empty group, and one whose only connection is of a kind not offered, draw nothing)
    groups: ["Travail", "Perso", "Images", "Vide"],
    sessions: [],
    trial: null,
    bastions: [],
    bastionsFolded: false,
    bastionTrial: null,
  };
  const { container, getByRole } = render(
    <Kept
      {...props}
      view={filled({ lit: "connection:c3" }, { sections: [section("connections")] })}
      connections={connections}
      offeredKinds={["sftp"]}
    />,
  );
  const part = container.querySelector<HTMLElement>('section[aria-label="Connexions"]')!;
  expect(names(part)).toEqual(["vps-prod", "Travail", "depot", "sauvegarde", "Perso", "nas"]);
  const indents = [...part.querySelectorAll<HTMLElement>(".hold-side-row")].map((r) => r.style.paddingLeft);
  expect(indents).toEqual(["8px", "8px", "26px", "26px", "8px", "26px"]);
  const group = getByRole("button", { name: "Travail" });
  expect(group.getAttribute("aria-expanded")).toBe("true");
  expect(group.classList.contains("is-current")).toBe(false);
  fireEvent.click(group);
  // (the other group stays unfolded)
  expect(names(part)).toEqual(["vps-prod", "Travail", "Perso", "nas"]);
  expect(group.getAttribute("aria-expanded")).toBe("false");
  expect(group.classList.contains("is-current")).toBe(true);
  // (folding opens nothing)
  expect(sent("connection_open")).toEqual([]);
  fireEvent.click(group);
  expect(names(part)).toEqual(["vps-prod", "Travail", "depot", "sauvegarde", "Perso", "nas"]);
});

test("Connexions: folders nest, a folder's own connections before its subfolders; folded, it hides all inside and stays lit", () => {
  const made = (id: string, name: string, group: string) => ({
    id,
    name,
    kind: "sftp" as const,
    group,
    address: `${name}.exemple.fr`,
    letter: null,
    inDrives: false,
    ftps: false,
    via: null,
  });
  const connections = {
    list: [made("c1", "depot", "Travail"), made("c2", "api", "Travail/Prod"), made("c3", "nas", "Perso/Maison")],
    groups: ["Travail", "Travail/Prod", "Travail/Vide", "Perso", "Perso/Maison"],
    sessions: [],
    trial: null,
    bastions: [],
    bastionsFolded: false,
    bastionTrial: null,
  };
  const { container, getByRole } = render(
    <Kept
      {...props}
      view={filled({ lit: "connection:c2" }, { sections: [section("connections")] })}
      connections={connections}
      offeredKinds={["sftp"]}
    />,
  );
  const part = container.querySelector<HTMLElement>('section[aria-label="Connexions"]')!;
  const all = ["Travail", "depot", "Prod", "api", "Perso", "Maison", "nas"];
  expect(names(part)).toEqual(all);
  const indents = [...part.querySelectorAll<HTMLElement>(".hold-side-row")].map((r) => r.style.paddingLeft);
  expect(indents).toEqual(["8px", "26px", "26px", "44px", "8px", "26px", "44px"]);
  expect(getByRole("button", { name: "Prod" }).title).toBe("Travail / Prod");
  const work = getByRole("button", { name: "Travail" });
  fireEvent.click(work);
  expect(names(part)).toEqual(["Travail", "Perso", "Maison", "nas"]);
  expect(work.classList.contains("is-current")).toBe(true);
  expect(getByRole("button", { name: "Perso" }).classList.contains("is-current")).toBe(false);
  fireEvent.click(work);
  // (a subfolder folded alone keeps its own fold, and is the one lit)
  fireEvent.click(getByRole("button", { name: "Prod" }));
  expect(names(part)).toEqual(["Travail", "depot", "Prod", "Perso", "Maison", "nas"]);
  expect(getByRole("button", { name: "Prod" }).classList.contains("is-current")).toBe(true);
  expect(work.classList.contains("is-current")).toBe(false);
  // and keeps it through its parent's
  fireEvent.click(work);
  fireEvent.click(work);
  expect(names(part)).toEqual(["Travail", "depot", "Prod", "Perso", "Maison", "nas"]);
  // each click is kept by Rust, under the folder's path
  expect(sent("settings_apply").slice(0, 3)).toEqual([
    { change: { key: "sidebarConnectionsFolded", value: { path: "Travail", on: true } } },
    { change: { key: "sidebarConnectionsFolded", value: { path: "Travail", on: false } } },
    { change: { key: "sidebarConnectionsFolded", value: { path: "Travail/Prod", on: true } } },
  ]);
  cleanup();
  // the bar shown again, or the next launch: as they were left
  const again = render(
    <Sidebar
      {...props}
      view={filled({ connectionsFolded: ["Travail/Prod", "Perso"] }, { sections: [section("connections")] })}
      connections={connections}
      offeredKinds={["sftp"]}
    />,
  );
  expect(names(again.container.querySelector<HTMLElement>('section[aria-label="Connexions"]')!)).toEqual(["Travail", "depot", "Prod", "Perso"]);
});
