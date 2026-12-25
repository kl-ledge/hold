// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { KeyDone, KeysView, KeyTry, SettingsNote, SettingsView, ThemeView } from "../lib/snapshot";
import keysFixture from "./keys.fixture.json";

const calls: unknown[][] = [];
let answer: KeyTry = { kind: "free", keys: "Ctrl+U", shown: "Ctrl U" };
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: () => Promise.resolve(), close: () => Promise.resolve() }) }));
let documents: () => Promise<string> = () => Promise.resolve("C:\\Users\\Ana\\Documents");
vi.mock("@tauri-apps/api/path", () => ({ documentDir: () => documents() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: () => Promise.resolve("D:\\Sauvegardes\\hold-raccourcis.json"),
  save: (options: unknown) => (calls.push(["save", options]), Promise.resolve("D:\\Sauvegardes\\hold-raccourcis.json")),
}));
vi.mock("../lib/ipc", () => {
  const record =
    (name: string) =>
    (...args: unknown[]) => (calls.push([name, ...args]), Promise.resolve());
  return {
    settingsApply: record("settingsApply"),
    settingsUndo: record("settingsUndo"),
    uiScaleStep: record("uiScaleStep"),
    filesFocus: record("filesFocus"),
    settingsOpenFile: record("settingsOpenFile"),
    settingsShowBackup: record("settingsShowBackup"),
    favoriteEdit: record("favoriteEdit"),
    keymapTry: (...args: unknown[]) => (calls.push(["keymapTry", ...args]), Promise.resolve(answer)),
    keymapSet: record("keymapSet"),
    keymapReset: record("keymapReset"),
    keymapScheme: record("keymapScheme"),
    keymapExport: record("keymapExport"),
    keymapPreview: record("keymapPreview"),
    keymapImport: record("keymapImport"),
    keymapDropUnread: record("keymapDropUnread"),
  };
});

const { SettingsWindow } = await import("./SettingsWindow");
const { capsOf, exportPath, keyMatches, keymapNotes, keysDoneText, pressedKeys, refusedText, shownKeys, QUIT_GETS_ALT_F4 } = await import("./keys");

const keys = keysFixture.keys as unknown as KeysView;
const notes = keysFixture.notes as unknown as SettingsNote[];
/** The fixture's settings, saved (the fixture pins a disk full in `notSaved`). */
const base = { ...(fixture.settings as unknown as SettingsView), notSaved: null };
const theme = fixture.theme as unknown as ThemeView;
const settings: SettingsView = { ...base, keys, notes, notDefault: { ...base.notDefault, keys: keys.changes } };

beforeEach(() => {
  calls.length = 0;
  answer = { kind: "free", keys: "Ctrl+U", shown: "Ctrl U" };
});
afterEach(cleanup);

/**
 * The window on Raccourcis clavier.
 * @param view - The settings.
 * @returns The render.
 */
function openKeys(view: SettingsView = settings) {
  const r = render(<SettingsWindow settings={view} theme={theme} />);
  fireEvent.click(screen.getByText("Raccourcis clavier", { selector: ".hold-set-nav-name" }));
  return r;
}

/**
 * A line of the table, by its action's label.
 * @param label - The label.
 * @returns The line.
 */
function line(label: string): HTMLElement {
  const name = screen.getAllByText(label, { selector: ".hold-keys-label-text" })[0];
  const row = name?.closest<HTMLElement>(".hold-keys-row");
  if (!row) throw new Error(`no line ${label}`);
  return row;
}

test("a combination pressed reads as the table writes it, and shows as Hold does", () => {
  const key = (k: string, code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) =>
    pressedKeys({ key: k, code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods });
  expect(key("C", "KeyC", { ctrlKey: true, shiftKey: true })).toBe("Ctrl+Shift+C");
  expect(key("ArrowDown", "ArrowDown", { altKey: true })).toBe("Alt+ArrowDown");
  // AZERTY: the digit by its code, not « & »
  expect(key("&", "Digit1", { ctrlKey: true })).toBe("Ctrl+Digit1");
  expect(key("e", "KeyE", { metaKey: true })).toBe("Meta+E");
  expect(key(" ", "Space")).toBe("Space");
  expect(key("Control", "ControlLeft", { ctrlKey: true })).toBeNull();
  expect(shownKeys("Ctrl+Shift+C")).toBe("Ctrl Maj C");
  expect(shownKeys("Alt+ArrowDown")).toBe("Alt ↓");
  expect(shownKeys("Meta+E")).toBe("Win E");
  expect(capsOf("Backspace", "Retour arrière")).toEqual(["Retour arrière"]);
  expect(capsOf("Alt+Digit1", "Alt 1…9")).toEqual(["Alt", "1…9"]);
  expect(capsOf("Ctrl+Alt+A", "Ctrl Alt lettre")).toEqual(["Ctrl", "Alt", "lettre"]);
  // « Par touche »: F5 finds Maj F5 and Alt F5, Ctrl F5 does not find F5
  expect(keyMatches("Shift+F5", "F5")).toBe(true);
  expect(keyMatches("F5", "Ctrl+F5")).toBe(false);
});

test("the bottom line says each change of keys in the spec's words", () => {
  const say = (done: KeyDone) => keysDoneText(done, false);
  expect(say({ kind: "set", action: "copyPath", label: "Copier", keys: "Ctrl Maj C", now: ["Ctrl Maj C"] })).toBe("Copier : Ctrl Maj C.");
  expect(say({ kind: "set", action: "copyPath", label: "Copier", keys: null, now: [] })).toBe("Copier : non attribué.");
  expect(
    say({
      kind: "taken",
      action: "favorites",
      label: "Favoris",
      keys: "Alt ↓",
      from: [{ action: "history", label: "Historique des dossiers", left: [] }],
    }),
  ).toBe("Alt ↓ va à Favoris ; Historique des dossiers n’a plus de touche.");
  expect(say({ kind: "swapped", action: "favorites", label: "Favoris", other: "history", otherLabel: "Historique des dossiers" })).toBe(
    "Favoris et Historique des dossiers ont échangé leurs touches.",
  );
  expect(say({ kind: "reset", action: "copyPath", label: "Copier", from: [] })).toBe("Copier : touches par défaut.");
  expect(say({ kind: "resetAll", changes: 2 })).toBe("Raccourcis rétablis : 2 changements effacés.");
  expect(say({ kind: "scheme", scheme: "explorer", kept: 0, displaced: 0 })).toBe("Schéma : Explorateur.");
  expect(say({ kind: "imported", changes: 5, new: 2 })).toBe("Importé : 5 changements, dont 2 nouveaux.");
  expect(say({ kind: "exported", path: "D:\\Sauvegardes\\hold-raccourcis.json", scheme: "hold", changes: 2 })).toBe(
    "Exporté dans D:\\Sauvegardes\\hold-raccourcis.json : schéma Hold et 2 changements.",
  );
  expect(say({ kind: "exported", path: "D:\\x.json", scheme: "hold", changes: 0 })).toBe("Exporté dans D:\\x.json : schéma Hold, sans changement.");
  expect(say({ kind: "dropped", count: 2 })).toBe("Entrées retirées de settings.json : 2.");
  expect(say({ kind: "exportFailed", path: "D:\\x.json", reason: "Accès refusé" })).toBe("Impossible d’enregistrer dans D:\\x.json : Accès refusé.");
});

test("a note of keymap shows once, Alt F4 given to Quitter has its own sentence, a key taken by an entry understood none", () => {
  const twice: SettingsNote[] = [
    ...notes,
    { topic: "keymap", kind: "unknownAction", text: "unknown action: nope" },
    { topic: "keymap", kind: "unknownAction", text: "unknown action: nope" },
    { topic: "keymap", kind: "displaced", text: "Ctrl+Q now does something else, not QuickView" },
  ];
  const { others, quit } = keymapNotes(twice);
  expect(others.filter((t) => t === "unknown action: nope")).toHaveLength(1);
  expect(others.some((t) => / now does something else, /.test(t))).toBe(false);
  expect(quit).toBe(true);
  openKeys({ ...settings, notes: twice });
  const banner = screen.getByText(/entrées de keymap/).closest<HTMLElement>(".hold-set-banner");
  expect(banner?.textContent).toContain(
    `${others.length} entrées de keymap dans settings.json n’ont pas été comprises ; elles restent dans le fichier.`,
  );
  expect(banner?.textContent).not.toContain("now does something else");
  expect(banner?.textContent).toContain(QUIT_GETS_ALT_F4);
  fireEvent.click(screen.getByRole("button", { name: "Retirer ces entrées" }));
  expect(calls.at(-1)).toEqual(["keymapDropUnread"]);
});

test("Retirer ces entrées shows only with entries not understood: Alt F4 given to Quitter alone has none", () => {
  openKeys({ ...settings, notes: [{ topic: "keymap", kind: "quitGetsAltF4", text: "Alt+F4 added to Quit: {}" }] });
  expect(screen.getByText(QUIT_GETS_ALT_F4)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Ouvrir settings.json" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Retirer ces entrées" })).toBeNull();
});

test("the section shows the real lines: categories, counts, changes, keys as caps, greyed actions", () => {
  openKeys();
  const badge = document.querySelector<HTMLElement>(".hold-set-nav-badge");
  expect(badge?.textContent).toBe("4 modifiés");
  // under 840 px the word goes: « 4 », its tip says the rest (spec 0.8.1)
  expect(badge?.title).toBe("4 modifiés");
  expect(badge?.querySelector(".hold-set-nav-badge-word")?.textContent).toBe(" modifiés");
  expect(screen.getByText("133 actions")).toBeTruthy();
  expect(screen.getByText("+ 4 changements")).toBeTruthy();
  expect(screen.getAllByRole("button", { pressed: false }).some((b) => b.textContent === "Recherche 16")).toBe(true);
  expect(document.querySelectorAll(".hold-keys-row")).toHaveLength(133);
  const favorites = line("Dossiers favoris");
  expect([...favorites.querySelectorAll("kbd")].map((k) => k.textContent)).toEqual(["Ctrl", "Maj", "D"]);
  expect(favorites.querySelector(".hold-keys-dot")).toBeTruthy();
  expect(favorites.querySelector<HTMLButtonElement>(".hold-keys-reset")?.disabled).toBe(false);
  const help = line("Aide");
  expect(help.textContent).toContain("Pas encore dans Hold");
  expect(help.querySelector<HTMLButtonElement>(".hold-keys-cell")?.disabled).toBe(true);
  expect(document.querySelector(".hold-set-foot-text")?.textContent).toBe("4 actions modifiées par rapport au schéma Hold.");
  fireEvent.click(screen.getByRole("button", { name: /^Fenêtre et outils/ }));
  expect(document.querySelectorAll(".hold-keys-row")).toHaveLength(9);
  expect(document.querySelector(".hold-set-foot-text")?.textContent).toBe(
    "6 actions de cette catégorie ne sont pas encore dans Hold : leurs touches sont montrées, pas modifiables.",
  );
});

test("narrow (0.8.1): the categories' list « Tout 133 » filters like the pills; « ou » before the other combination", () => {
  openKeys();
  const list = screen.getByRole("button", { name: "Catégorie" });
  expect(list.textContent).toBe("Tout133");
  fireEvent.click(list);
  const options = screen.getAllByRole("option");
  expect(options).toHaveLength(12);
  expect(options[11]?.textContent).toBe("Fenêtre et outils9");
  fireEvent.click(options[11]!);
  expect(document.querySelectorAll(".hold-keys-row")).toHaveLength(9);
  expect(screen.getByRole("button", { name: "Catégorie" }).textContent).toBe("Fenêtre et outils9");
  // the pill and the list say the same category
  expect(screen.getByRole("button", { name: /^Fenêtre et outils/, pressed: true })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Catégorie" }));
  fireEvent.click(screen.getAllByRole("option")[0]!);
  expect(document.querySelectorAll(".hold-keys-row")).toHaveLength(133);
  // « ou » only in the second cell; an empty one reads « ou — », where to click to add one (owner's decision A)
  const parent = line("Dossier parent");
  const cells = parent.querySelectorAll(".hold-keys-cell");
  expect(cells[0]?.querySelector(".hold-keys-or")).toBeNull();
  expect(cells[1]?.querySelector(".hold-keys-or")?.textContent).toBe("ou");
  const empty = line("Dossiers favoris").querySelectorAll("button.hold-keys-cell")[1]!;
  expect(empty.textContent).toBe("ou—");
  expect(empty.querySelector(".hold-keys-or")?.nextElementSibling?.className).toBe("hold-keys-none");
});

test("low (0.8.1): Raccourcis opens scrolled to its search, the other sections at their top", () => {
  const { container } = render(<SettingsWindow settings={settings} theme={theme} />);
  const scroll = container.querySelector<HTMLElement>(".hold-set-scroll")!;
  // jsdom lays nothing out: the box at 40 px, the search 300 px further down
  const rect = (top: number) => ({ top, left: 0, right: 0, bottom: 0, width: 0, height: 0, x: 0, y: top, toJSON: () => ({}) });
  vi.spyOn(scroll, "getBoundingClientRect").mockReturnValue(rect(40));
  const barRect = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(rect(340));
  fireEvent.click(screen.getByText("Raccourcis clavier", { selector: ".hold-set-nav-name" }));
  expect(scroll.scrollTop).toBe(300 - 8);
  fireEvent.click(screen.getByRole("button", { name: "Copies" }));
  expect(scroll.scrollTop).toBe(0);
  barRect.mockRestore();
});

test("low (0.8.1, review-qa C7): Raccourcis scrolls to its search when its lines come late, and when the window goes low", () => {
  // the window high at first, then under 560 px: the query's listeners are called as the webview would
  let low = false;
  const listeners: (() => void)[] = [];
  vi.stubGlobal("matchMedia", (media: string) => ({
    get matches() {
      return media === "(height < 560px)" ? low : false;
    },
    media,
    addEventListener: (_: string, read: () => void) => listeners.push(read),
    removeEventListener: () => {},
  }));
  const rect = (top: number) => ({ top, left: 0, right: 0, bottom: 0, width: 0, height: 0, x: 0, y: top, toJSON: () => ({}) });
  // the lines not there yet when Raccourcis opens: no search to go to
  const { container, rerender } = render(<SettingsWindow settings={{ ...settings, keys: null }} theme={theme} />);
  const scroll = container.querySelector<HTMLElement>(".hold-set-scroll")!;
  // (the box's own first: spied after the prototype's, it would be that same spy)
  vi.spyOn(scroll, "getBoundingClientRect").mockReturnValue(rect(40));
  const barRect = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(rect(340));
  try {
    fireEvent.click(screen.getByText("Raccourcis clavier", { selector: ".hold-set-nav-name" }));
    expect(scroll.scrollTop).toBe(0);
    // they arrive: the page goes to the search
    rerender(<SettingsWindow settings={settings} theme={theme} />);
    expect(scroll.scrollTop).toBe(300 - 8);
    // scrolled back up by hand, a new line of Rust (a change) does not move it again
    scroll.scrollTop = 0;
    rerender(<SettingsWindow settings={{ ...settings, notes: [] }} theme={theme} />);
    expect(scroll.scrollTop).toBe(0);
    // the window goes under 560 px with Raccourcis open: to the search again
    low = true;
    act(() => listeners.forEach((read) => read()));
    expect(scroll.scrollTop).toBe(300 - 8);
  } finally {
    barRect.mockRestore();
    vi.unstubAllGlobals();
  }
});

test("a key taken opens the conflict banner; nothing is saved before Prendre la touche", async () => {
  openKeys();
  fireEvent.click(line("Échanger les volets").querySelector(".hold-keys-cell") as HTMLElement);
  expect(line("Échanger les volets").textContent).toContain("Appuyez sur la combinaison…");
  expect(document.querySelector(".hold-set-foot-text")?.textContent).toContain("Échap annule la saisie");
  answer = keysFixture.tryTaken as unknown as KeyTry;
  await act(async () => {
    fireEvent.keyDown(window, { key: "ArrowDown", code: "ArrowDown", altKey: true });
  });
  expect(calls).toEqual([["keymapTry", "swapPanes", 0, "Alt+ArrowDown"]]);
  const alert = screen.getByRole("alert");
  expect(alert.textContent).toContain("Alt ↓ est déjà pris par « Historique des dossiers ».");
  expect(alert.textContent).toContain("Échanger");
  expect(line("Historique des dossiers").querySelector('[data-ring="warn"]')).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Prendre la touche" }));
  expect(calls[1]).toEqual(["keymapSet", "swapPanes", 0, "Alt+ArrowDown", "take"]);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a free key is taken at once; Retour arrière takes one away; Échap ends the entry without closing", async () => {
  openKeys();
  fireEvent.click(line("Échanger les volets").querySelector(".hold-keys-cell") as HTMLElement);
  await act(async () => {
    fireEvent.keyDown(window, { key: "u", code: "KeyU", ctrlKey: true });
  });
  expect(calls.at(-1)).toEqual(["keymapSet", "swapPanes", 0, "Ctrl+U", "take"]);
  fireEvent.click(line("Dossiers favoris").querySelector(".hold-keys-cell") as HTMLElement);
  fireEvent.keyDown(window, { key: "Backspace", code: "Backspace" });
  expect(calls.at(-1)).toEqual(["keymapSet", "favorites", 0, null, "take"]);
  fireEvent.click(line("Dossiers favoris").querySelector(".hold-keys-cell") as HTMLElement);
  fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
  expect(document.querySelector(".hold-keys-capture")).toBeNull();
  expect(calls.at(-1)?.[0]).toBe("keymapSet");
});

test("a refused key says Windows keeps it, with Réessayer", async () => {
  openKeys();
  answer = keysFixture.tryWin as unknown as KeyTry;
  fireEvent.click(line("Échanger les volets").querySelector(".hold-keys-cell") as HTMLElement);
  await act(async () => {
    fireEvent.keyDown(window, { key: "e", code: "KeyE", metaKey: true });
  });
  expect(screen.getByRole("alert").textContent).toContain("Windows garde Win E pour lui.");
  fireEvent.click(screen.getByRole("button", { name: "Réessayer" }));
  expect(line("Échanger les volets").textContent).toContain("Appuyez sur la combinaison…");
});

test("Tout rétablir asks nothing; a scheme with changes asks first; Exporter… writes where Windows' dialog says", async () => {
  openKeys();
  fireEvent.click(screen.getByRole("button", { name: "Tout rétablir" }));
  expect(calls.at(-1)).toEqual(["keymapReset", null]);
  fireEvent.click(screen.getByRole("radio", { name: "Explorateur" }));
  expect(screen.getByRole("dialog", { name: "Passer au schéma Explorateur ?" }).textContent).toContain("Vos 4 changements");
  fireEvent.click(screen.getByRole("button", { name: "Les garder" }));
  expect(calls.at(-1)).toEqual(["keymapScheme", "explorer", true]);
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Exporter…" }));
  });
  expect(calls.at(-2)).toEqual(["save", expect.objectContaining({ defaultPath: "C:\\Users\\Ana\\Documents\\hold-raccourcis.json" })]);
  expect(calls.at(-1)).toEqual(["keymapExport", "D:\\Sauvegardes\\hold-raccourcis.json"]);
});

test("Exporter… proposes hold-raccourcis.json in Documents, or the name alone when Documents does not resolve", async () => {
  try {
    documents = () => Promise.resolve("C:\\Users\\Ana\\OneDrive\\Documents\\");
    expect(await exportPath()).toBe("C:\\Users\\Ana\\OneDrive\\Documents\\hold-raccourcis.json");
    documents = () => Promise.reject(new Error("not allowed"));
    expect(await exportPath()).toBe("hold-raccourcis.json");
    documents = () => Promise.resolve("");
    expect(await exportPath()).toBe("hold-raccourcis.json");
  } finally {
    documents = () => Promise.resolve("C:\\Users\\Ana\\Documents");
  }
});

test("a key alone is refused with the pane's filter named first (spec l. 211)", () => {
  expect(refusedText("character", "Y", null)).toEqual({
    title: "Y seul écrit un caractère.",
    text: "Une touche seule va au filtre du volet, à la ligne de commande ou au saut rapide. Ajoutez Ctrl ou Alt.",
  });
});

test("the search finds an action by a word or by its key, and says when nothing does", () => {
  openKeys();
  const field = screen.getByRole("searchbox", { name: "Rechercher une action ou une touche" });
  fireEvent.change(field, { target: { value: "onglet" } });
  expect([...document.querySelectorAll(".hold-keys-label-text")].every((n) => /onglet/i.test(n.textContent ?? ""))).toBe(true);
  fireEvent.change(field, { target: { value: "ctrl alt y" } });
  expect(screen.getByText("Aucune action ne correspond à « ctrl alt y ».")).toBeTruthy();
  fireEvent.change(field, { target: { value: "" } });
  fireEvent.click(screen.getByRole("button", { name: "Par touche" }));
  fireEvent.keyDown(window, { key: "F5", code: "F5" });
  const found = [...document.querySelectorAll(".hold-keys-row")].map((r) => r.querySelector(".hold-keys-label-text")?.textContent);
  expect(found.length).toBeGreaterThan(1);
  expect((field as HTMLInputElement).value).toBe("F5");
});
