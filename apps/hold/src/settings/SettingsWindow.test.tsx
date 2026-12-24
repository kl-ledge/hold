// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { SettingChange, SettingsView, ThemeView } from "../lib/snapshot";

const calls: string[] = [];
const applied: SettingChange[] = [];
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    minimize: () => (calls.push("minimize"), Promise.resolve()),
    close: () => (calls.push("close"), Promise.resolve()),
  }),
}));
vi.mock("../lib/ipc", () => ({
  settingsApply: (change: SettingChange) => (applied.push(change), Promise.resolve()),
  settingsUndo: () => (calls.push("undo"), Promise.resolve()),
  filesFocus: () => (calls.push("filesFocus"), Promise.resolve()),
}));

const { SettingsWindow } = await import("./SettingsWindow");

const settings = fixture.settings as unknown as SettingsView;
const theme = fixture.theme as unknown as ThemeView;

/**
 * The fixture's settings with some values changed.
 * @param values - The values that differ.
 * @param more - Other fields that differ.
 * @returns The settings.
 */
function withValues(values: Partial<SettingsView["values"]>, more: Partial<SettingsView> = {}): SettingsView {
  return { ...settings, ...more, values: { ...settings.values, ...values } };
}

/** PowerShell 7 chosen, and gone from this PC since (the fixture has no pwsh). */
const pwshGone = withValues({ commandLine: { visible: true, terminal: { host: "wt", shell: "pwsh", distro: null } } });

beforeEach(() => {
  calls.length = 0;
  applied.length = 0;
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("the window opens on Général, with the sections at left and the bottom line at rest", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Général");
  const nav = screen.getByRole("navigation", { name: "Rubriques des paramètres" });
  expect([...nav.querySelectorAll("[data-section]")].map((b) => b.textContent)).toEqual([
    "Général",
    "Affichage",
    "Volets et onglets",
    "Ligne de commande",
  ]);
  expect(screen.getByRole("status").textContent).toBe("Les changements sont enregistrés aussitôt.");
});

test("a choice is sent at once", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("radio", { name: "Sombre" }));
  fireEvent.click(screen.getByRole("radio", { name: "Deux volets" }));
  expect(applied).toEqual([
    { key: "theme", value: "dark" },
    { key: "startupPanes", value: "two" },
  ]);
});

test("the chosen option is not sent again", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("radio", { name: "Comme la dernière fois" }));
  expect(applied).toEqual([]);
});

test("under « Comme Berth », the swatches are greyed and the line says whose accent it is", () => {
  const { rerender } = render(<SettingsWindow settings={settings} theme={theme} />);
  expect((screen.getByRole("radio", { name: "Sauge" }) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText("Celui de Berth : la couleur de Windows")).toBeTruthy();
  expect(screen.getByText("Berth est installé : Hold prend son thème et son accent, et les suit quand ils changent.")).toBeTruthy();
  rerender(<SettingsWindow settings={settings} theme={{ ...theme, accent: { kind: "berthWindowsUnread" } }} />);
  expect(screen.getByText("Celui de Berth : la couleur de Windows, illisible ici ; corail en attendant")).toBeTruthy();
  rerender(<SettingsWindow settings={settings} theme={{ ...theme, accent: { kind: "berth", light: "#d6543d", dark: "#f27a63", windows: false } }} />);
  expect(screen.getByText("Celui de Berth")).toBeTruthy();
});

test("without Berth, « Comme Berth » is not offered and Comme Windows stands for it", () => {
  render(<SettingsWindow settings={withValues({ accent: "sage" }, { berth: null })} theme={theme} />);
  expect(screen.queryByRole("radio", { name: "Comme Berth" })).toBeNull();
  expect(screen.getByRole("radio", { name: "Comme Windows" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("radio", { name: "Sauge" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(screen.getByRole("radio", { name: "Rose" }));
  expect(applied).toEqual([{ key: "accent", value: "rose" }]);
});

test("Affichage: the text size and the hidden files", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Affichage" }));
  fireEvent.click(screen.getByRole("radio", { name: "Grande" }));
  fireEvent.click(screen.getByRole("switch", { name: "Fichiers cachés et système" }));
  expect(applied).toEqual([
    { key: "textSize", value: "large" },
    { key: "showHidden", value: true },
  ]);
});

test("Volets et onglets: a new tab's view, place and the function key bar", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Volets et onglets" }));
  expect(screen.getByRole("button", { name: "Tri d’un nouvel onglet" }).textContent).toBe("Nom, croissant");
  fireEvent.click(screen.getByRole("radio", { name: "Icônes" }));
  fireEvent.click(screen.getByRole("radio", { name: "À la fin" }));
  fireEvent.click(screen.getByRole("switch", { name: "Barre des touches de fonction" }));
  fireEvent.click(screen.getByRole("radio", { name: "Saute au nom" }));
  expect(applied).toEqual([
    { key: "newTabView", value: "icons" },
    { key: "newTabAt", value: "end" },
    { key: "functionBar", value: false },
    { key: "letters", value: "quickJump" },
  ]);
});

test("Ligne de commande: a shell no longer on this PC says « (introuvable) », Effacer is greyed at 0", () => {
  const { rerender } = render(<SettingsWindow settings={pwshGone} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Ligne de commande" }));
  expect(screen.getByRole("button", { name: "Hôte du terminal" }).textContent).toBe("Terminal Windows");
  expect(screen.getByRole("button", { name: "Shell" }).textContent).toBe("PowerShell 7 (introuvable)");
  expect((screen.getByRole("button", { name: "Effacer" }) as HTMLButtonElement).disabled).toBe(true);
  rerender(<SettingsWindow settings={withValues({ commandHistory: 12 })} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Effacer" }));
  fireEvent.click(screen.getByRole("switch", { name: "Ligne de commande" }));
  expect(applied).toEqual([
    { key: "commandHistory", value: [] },
    { key: "commandLine", value: false },
  ]);
});

test("« Chercher un réglage » greys the sections without a match; Entrée opens the first and focuses its row", () => {
  vi.useFakeTimers();
  render(<SettingsWindow settings={settings} theme={theme} />);
  const field = screen.getByRole("searchbox", { name: "Chercher un réglage" });
  fireEvent.change(field, { target: { value: "caches" } });
  const nav = screen.getByRole("navigation");
  expect([...nav.querySelectorAll("[data-unfound]")].map((b) => b.textContent)).toEqual(["Général", "Volets et onglets", "Ligne de commande"]);
  fireEvent.keyDown(field, { key: "Enter" });
  act(() => vi.runAllTimers());
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Affichage");
  expect(screen.queryByRole("radio", { name: "Grande" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("switch", { name: "Fichiers cachés et système" }));
});

test("Ctrl Tab and Ctrl Maj Tab change section, ↑ ↓ too in the list; Ctrl F goes to the search; Échap closes", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.keyDown(window, { key: "Tab", ctrlKey: true });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Affichage");
  fireEvent.keyDown(window, { key: "Tab", ctrlKey: true, shiftKey: true });
  fireEvent.keyDown(window, { key: "Tab", ctrlKey: true, shiftKey: true });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Ligne de commande");
  fireEvent.keyDown(screen.getByRole("button", { name: "Ligne de commande" }), { key: "ArrowDown" });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Général");
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Général" }));
  fireEvent.keyDown(window, { key: "f", ctrlKey: true });
  expect(document.activeElement).toBe(screen.getByRole("searchbox"));
  fireEvent.keyDown(window, { key: "Escape" });
  expect(calls).toEqual(["close"]);
});

test("the title bar: « Fichiers » brings the files window back, Réduire and Fermer", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Fichiers" }));
  fireEvent.click(screen.getByRole("button", { name: "Réduire" }));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(calls).toEqual(["filesFocus", "minimize", "close"]);
  expect(screen.queryByRole("button", { name: "Agrandir" })).toBeNull();
});

test("a change says itself with Annuler for 8 s; the change already there at opening does not", () => {
  vi.useFakeTimers();
  const before = { change: { key: "theme", value: "light" } as SettingChange, seq: 3, undoable: true };
  const { rerender } = render(<SettingsWindow settings={{ ...settings, last: before }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("Les changements sont enregistrés aussitôt.");
  rerender(<SettingsWindow settings={{ ...settings, last: { change: { key: "theme", value: "dark" }, seq: 4, undoable: true } }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("Thème : Sombre.");
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(calls).toEqual(["undo"]);
  act(() => vi.advanceTimersByTime(8000));
  expect(screen.getByRole("status").textContent).toBe("Les changements sont enregistrés aussitôt.");
  expect(screen.queryByRole("button", { name: "Annuler" })).toBeNull();
});

test("settings.json read again says so in the bottom line", () => {
  const { rerender } = render(<SettingsWindow settings={{ ...settings, file: { state: "reloaded", seq: 1 } }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("Les changements sont enregistrés aussitôt.");
  rerender(<SettingsWindow settings={{ ...settings, file: { state: "reloaded", seq: 2 } }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("settings.json a été modifié hors de Hold : réglages relus.");
});

test("while settings.json does not read, nothing can be changed", () => {
  render(<SettingsWindow settings={{ ...settings, file: { state: "broken", reason: "expected value at line 3" } }} theme={theme} />);
  expect((screen.getByRole("radio", { name: "Sombre" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("radio", { name: "Deux volets" }) as HTMLButtonElement).disabled).toBe(true);
});

test("Terminal's lists open as Hold's menus: a gone choice stays « (introuvable) », Échap closes only the list", () => {
  render(<SettingsWindow settings={pwshGone} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Ligne de commande" }));
  fireEvent.click(screen.getByRole("button", { name: "Shell" }));
  const options = screen.getAllByRole("option");
  expect(options.map((o) => o.textContent)).toEqual(["PowerShell 7 (introuvable)", "Windows PowerShell", "Invite de commandes", "Ubuntu (WSL)"]);
  expect(options[0]?.getAttribute("aria-selected")).toBe("true");
  fireEvent.keyDown(screen.getByRole("listbox"), { key: "Escape" });
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(calls).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Shell" }));
  fireEvent.click(screen.getByRole("option", { name: "Ubuntu (WSL)" }));
  fireEvent.keyDown(screen.getByRole("button", { name: "Hôte du terminal" }), { key: "ArrowDown" });
  fireEvent.keyDown(screen.getByRole("button", { name: "Hôte du terminal" }), { key: "ArrowDown" });
  fireEvent.keyDown(screen.getByRole("button", { name: "Hôte du terminal" }), { key: "Enter" });
  expect(applied).toEqual([
    { key: "terminal", value: { host: "wt", shell: "wsl", distro: "Ubuntu" } },
    { key: "terminal", value: { host: "console", shell: "pwsh", distro: null } },
  ]);
});

test("no terminal chosen: the lists show the default this PC has, and a pick sends both parts", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Ligne de commande" }));
  // the fixture has Windows Terminal and no PowerShell 7
  expect(screen.getByRole("button", { name: "Hôte du terminal" }).textContent).toBe("Terminal Windows");
  expect(screen.getByRole("button", { name: "Shell" }).textContent).toBe("Windows PowerShell");
  fireEvent.click(screen.getByRole("button", { name: "Shell" }));
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["Windows PowerShell", "Invite de commandes", "Ubuntu (WSL)"]);
  fireEvent.click(screen.getByRole("option", { name: "Invite de commandes" }));
  expect(applied).toEqual([{ key: "terminal", value: { host: "wt", shell: "cmd", distro: null } }]);
});
