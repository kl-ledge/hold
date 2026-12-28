// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { SettingChange, SettingsView, SidebarPrefs, ThemeView } from "../lib/snapshot";
import { resetList, type FactContext } from "./facts";
import { changeText } from "./footer";
import { sidebarMoveTo } from "./sidebar";

const applied: SettingChange[] = [];
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: () => Promise.resolve(), close: () => Promise.resolve() }) }));
vi.mock("../lib/ipc", () => ({
  tagNames: () => Promise.resolve(["Rouge", "Orange", "Jaune", "Vert", "Bleu", "Violet"]),
  tagOrphans: () => Promise.resolve(0),
  tagRename: () => Promise.resolve(),
  tagForgetOrphans: () => Promise.resolve(0),
  settingsApply: (change: SettingChange) => (applied.push(change), Promise.resolve()),
  uiScaleStep: () => Promise.resolve(),
  settingsUndo: () => Promise.resolve(),
  filesFocus: () => Promise.resolve(),
  settingsOpenFile: () => Promise.resolve(),
  settingsShowBackup: () => Promise.resolve(),
  settingsShowFile: () => Promise.resolve(),
  settingsSaveNow: () => Promise.resolve(true),
}));

const { SettingsWindow } = await import("./SettingsWindow");

const settings = { ...(fixture.settings as unknown as SettingsView), notSaved: null };
const theme = fixture.theme as unknown as ThemeView;
const ctx: FactContext = { berth: false, followsBerth: false, terminals: null };

/** The settings with the sidebar changed. */
function withSidebar(more: Partial<SidebarPrefs>): SettingsView {
  return { ...settings, values: { ...settings.values, sidebar: { ...settings.values.sidebar, ...more } } };
}

/** Opens Paramètres on Barre latérale. */
function open(view: SettingsView = settings) {
  render(<SettingsWindow settings={view} theme={theme} />);
  fireEvent.click(within(screen.getByRole("navigation")).getByText("Barre latérale"));
}

beforeEach(() => {
  applied.length = 0;
});
afterEach(cleanup);

test("Barre latérale comes after Volets et onglets, with its lead, its switch and its side", () => {
  open();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Barre latérale");
  expect(screen.getByText("Vos favoris, vos dossiers et vos lecteurs à côté des volets, toujours sous les yeux.")).toBeTruthy();
  fireEvent.click(screen.getByRole("switch", { name: "Afficher la barre latérale" }));
  fireEvent.click(screen.getByRole("radio", { name: "À droite" }));
  expect(applied).toEqual([
    { key: "sidebarVisible", value: false },
    { key: "sidebarSide", value: "right" },
  ]);
});

test("the sections in the bar's order; only the settings of the sections checked show", () => {
  open();
  const list = screen.getByRole("group", { name: "Sections" });
  expect(
    within(list)
      .getAllByRole("checkbox")
      .map((b) => [b.getAttribute("aria-label"), b.getAttribute("aria-checked")]),
  ).toEqual([
    ["Favoris", "true"],
    ["Dossiers", "true"],
    ["Lecteurs", "true"],
    ["Récents", "false"],
    // (SMB is offered: the Connexions section is listed, unchecked, last)
    ["Connexions", "false"],
  ]);
  expect(screen.getByRole("checkbox", { name: "Téléchargements" })).toBeTruthy();
  expect(screen.getByRole("radiogroup", { name: "Espace libre des lecteurs" })).toBeTruthy();
  expect(screen.queryByRole("radiogroup", { name: "Dossiers récents" })).toBeNull();
  fireEvent.click(within(list).getByRole("checkbox", { name: "Récents" }));
  expect(applied).toEqual([{ key: "sidebarSectionShown", value: { id: "recents", on: true } }]);
  cleanup();
  applied.length = 0;
  // Récents checked, Dossiers and Lecteurs not: their rows go, Dossiers récents comes
  open(
    withSidebar({
      sections: [
        { id: "recents", shown: true, folded: false },
        { id: "favorites", shown: true, folded: false },
        { id: "folders", shown: false, folded: false },
        { id: "drives", shown: false, folded: false },
        // (a section this Hold does not know, a newer Hold's: not listed)
        { id: "nuage", shown: true } as unknown as SidebarPrefs["sections"][number],
      ],
    }),
  );
  expect(
    within(screen.getByRole("group", { name: "Sections" }))
      .getAllByRole("checkbox")
      .map((b) => b.getAttribute("aria-label")),
  ).toEqual(["Récents", "Favoris", "Dossiers", "Lecteurs"]);
  expect(screen.queryByRole("checkbox", { name: "Téléchargements" })).toBeNull();
  expect(screen.queryByRole("radiogroup", { name: "Espace libre des lecteurs" })).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: "15" }));
  expect(applied).toEqual([{ key: "sidebarRecents", value: 15 }]);
});

test("Alt ↑ and Alt ↓ move a section one place; nothing past the ends", () => {
  open();
  const row = (name: string) =>
    within(screen.getByRole("group", { name: "Sections" }))
      .getByText(name)
      .closest(".hold-set-item")!;
  fireEvent.keyDown(row("Favoris"), { key: "ArrowDown", altKey: true });
  fireEvent.keyDown(row("Favoris"), { key: "ArrowUp", altKey: true });
  fireEvent.keyDown(row("Récents"), { key: "ArrowUp", altKey: true });
  fireEvent.keyDown(row("Connexions"), { key: "ArrowDown", altKey: true });
  fireEvent.keyDown(row("Lecteurs"), { key: "ArrowUp" });
  expect(applied).toEqual([
    { key: "sidebarMove", value: { id: "favorites", to: "down" } },
    { key: "sidebarMove", value: { id: "recents", to: "up" } },
  ]);
});

test("a row dropped several places away goes there in one move; a drop that changes nothing sends none", () => {
  const order = ["favorites", "folders", "drives", "recents"] as const;
  expect(sidebarMoveTo(order, "recents", "favorites", false)).toEqual({ before: "favorites" });
  expect(sidebarMoveTo(order, "favorites", "drives", true)).toEqual({ after: "drives" });
  expect(sidebarMoveTo(order, "folders", "favorites", true)).toBeNull();
  expect(sidebarMoveTo(order, "folders", "drives", false)).toBeNull();
  expect(sidebarMoveTo(order, "folders", "folders", false)).toBeNull();
});

test("a drag of several places is one change, as the mockup (Annuler then puts the whole order back)", () => {
  open();
  const row = (name: string) =>
    within(screen.getByRole("group", { name: "Sections" }))
      .getByText(name)
      .closest(".hold-set-item")!;
  const dataTransfer = { effectAllowed: "", setData: () => undefined };
  fireEvent.dragStart(row("Lecteurs"), { dataTransfer });
  // (jsdom's rows have no height: a pointer at 0 is over the upper half, before the row)
  fireEvent.dragOver(row("Favoris"), { dataTransfer, clientY: 0 });
  fireEvent.drop(row("Favoris"), { dataTransfer, clientY: 0 });
  expect(applied).toEqual([{ key: "sidebarMove", value: { id: "drives", to: { before: "favorites" } } }]);
});

test("« Chercher un réglage » finds the sidebar's settings", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.change(screen.getByRole("searchbox", { name: "Chercher un réglage" }), { target: { value: "espace libre" } });
  const nav = screen.getByRole("navigation");
  expect(within(nav).getByText("Barre latérale").closest("button")!.hasAttribute("data-unfound")).toBe(false);
  expect(within(nav).getByText("Copies").closest("button")!.hasAttribute("data-unfound")).toBe(true);
});

test("the bottom line says each change as the mockup does", () => {
  const say = (change: SettingChange, undone = false) => changeText({ change, undone } as Parameters<typeof changeText>[0], ctx);
  expect(say({ key: "sidebarVisible", value: true })).toBe("Barre latérale : affichée.");
  expect(say({ key: "sidebarSide", value: "right" })).toBe("Côté : à droite.");
  expect(say({ key: "sidebarSectionShown", value: { id: "recents", on: true } })).toBe("Section Récents : affichée.");
  expect(say({ key: "sidebarFolder", value: { id: "pictures", on: true } })).toBe("Dossier Images : affiché.");
  expect(say({ key: "sidebarMove", value: { id: "favorites", to: "down" } })).toBe("Section déplacée : Favoris.");
  expect(say({ key: "sidebarDriveSpace", value: "number" })).toBe("Espace libre des lecteurs : chiffres.");
  expect(say({ key: "sidebarRecents", value: 10 })).toBe("Dossiers récents : 10.");
  expect(say({ key: "sidebarFolder", value: { id: "pictures", on: false } }, true)).toBe("Annulé : Dossier Images revient à masqué.");
  expect(say({ key: "sidebarMove", value: { id: "favorites", to: "down" } }, true)).toBe("Annulé : les sections reviennent dans leur ordre.");
});

test("« Rétablir cette rubrique » lists the sections as one line and each folder by itself", () => {
  const values = withSidebar({
    width: 300,
    sections: [
      { id: "drives", shown: true, folded: false },
      { id: "favorites", shown: true, folded: true },
      { id: "folders", shown: false, folded: false },
      { id: "recents", shown: false, folded: false },
    ],
    folders: { ...settings.values.sidebar.folders, pictures: true },
  }).values;
  expect(resetList("sidebar", values, settings.defaults, ctx)).toEqual([
    { key: "sidebarWidth", label: "Largeur", before: "300\u00a0px", after: "220\u00a0px" },
    { key: "sidebarSectionShown", label: "Sections", before: "Lecteurs, Favoris (repliée)", after: "Favoris, Dossiers, Lecteurs" },
    { key: "sidebarFolder", label: "Dossier Images", before: "Oui", after: "Non" },
  ]);
});
