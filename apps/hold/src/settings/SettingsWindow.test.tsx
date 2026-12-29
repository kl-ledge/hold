// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { KeyBinding, SettingChange, SettingsView, ThemeView } from "../lib/snapshot";

const calls: string[] = [];
const applied: SettingChange[] = [];
const steps: string[] = [];
/** The tags on files not found, as Rust counts them. */
const lost = { count: 0 };
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    minimize: () => (calls.push("minimize"), Promise.resolve()),
    close: () => (calls.push("close"), Promise.resolve()),
  }),
}));
vi.mock("../lib/ipc", () => ({
  tagNames: () => Promise.resolve(["Rouge", "Orange", "Jaune", "Vert", "Bleu", "Violet"]),
  tagOrphans: () => Promise.resolve(lost.count),
  tagRename: () => Promise.resolve(),
  tagForgetOrphans: () => (calls.push("forgetOrphans"), (lost.count = 0), Promise.resolve(3)),
  settingsApply: (change: SettingChange) => (applied.push(change), Promise.resolve()),
  uiScaleStep: (step: string) => (steps.push(step), Promise.resolve()),
  settingsUndo: () => (calls.push("undo"), Promise.resolve()),
  filesFocus: () => (calls.push("filesFocus"), Promise.resolve()),
  settingsOpenFile: () => (calls.push("openFile"), Promise.resolve()),
  settingsShowBackup: () => (calls.push("showBackup"), Promise.resolve()),
  settingsShowFile: () => (calls.push("showFile"), Promise.resolve()),
  // Réessayer's attempt: answered when the test says so
  settingsSaveNow: () => (calls.push("saveNow"), new Promise<boolean>((resolve) => (saved.answer = resolve))),
  intents: {
    connectionForm: () => Promise.resolve(null),
    connectionTestClear: () => Promise.resolve(),
    settingsWent: (seq: number) => (calls.push(`went ${seq}`), Promise.resolve()),
  },
}));
/** The answer to the attempt Réessayer asked for. */
const saved: { answer: (worked: boolean) => void } = { answer: () => {} };

const { SettingsWindow } = await import("./SettingsWindow");

/** The fixture's settings, saved (the fixture pins a disk full in `notSaved`). */
const settings = { ...(fixture.settings as unknown as SettingsView), notSaved: null };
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
    "Barre latérale",
    "Volets et onglets",
    "Favoris",
    "Copies",
    "Recherche et index",
    "Archives",
    "Visionneuse",
    "Connexions",
    "Raccourcis clavier",
    "Ligne de commande",
    "À propos",
  ]);
  expect(screen.getByRole("status").textContent).toBe("Les changements sont enregistrés aussitôt.");
});

test("the sections stand by family, Général first without one; ↓ skips the titles", () => {
  render(<SettingsWindow settings={settings} theme={theme} offered={["smb", "sftp"]} keptOld={[]} unsent={[]} />);
  const nav = screen.getByRole("navigation", { name: "Rubriques des paramètres" });
  expect([...nav.querySelectorAll(".hold-set-nav-family")].map((f) => f.textContent)).toEqual(["Apparence", "Fichiers", "Réseau", "Clavier", "Hold"]);
  const network = within(nav).getByRole("group", { name: "Réseau" });
  expect([...network.querySelectorAll(".hold-set-nav-name")].map((n) => n.textContent)).toEqual([
    "Connexions",
    "Modifications non renvoyées",
    "Anciens fichiers gardés",
  ]);
  fireEvent.keyDown(nav.querySelector('[data-section="general"]')!, { key: "ArrowDown" });
  expect(document.activeElement?.getAttribute("data-section")).toBe("display");
});

test("with SFTP offered, « Modifications non renvoyées » and « Anciens fichiers gardés » follow Connexions, with their counters", () => {
  const kept = [
    {
      connection: "c1",
      name: "vps-prod",
      connectionGone: false,
      items: [
        { id: "1", name: ".a.hold-1-ancien", replaced: "sftp://vps-prod/a", at: "27/12/2026 à 10:31" },
        { id: "2", name: ".b.hold-2-ancien", replaced: "sftp://vps-prod/b", at: "27/12/2026 à 10:18" },
      ],
    },
  ];
  render(<SettingsWindow settings={settings} theme={theme} offered={["smb", "sftp"]} keptOld={kept} unsent={[]} />);
  const nav = screen.getByRole("navigation", { name: "Rubriques des paramètres" });
  const names = [...nav.querySelectorAll("[data-section]")].map((b) => b.querySelector(".hold-set-nav-name")?.textContent);
  expect(names.slice(9, 12)).toEqual(["Connexions", "Modifications non renvoyées", "Anciens fichiers gardés"]);
  // a counter only where something waits
  expect(nav.querySelector('[data-section="keptOld"] .hold-set-nav-badge')?.textContent).toBe("2");
  expect(nav.querySelector('[data-section="unsent"] .hold-set-nav-badge')).toBeNull();
  fireEvent.click(nav.querySelector('[data-section="keptOld"]')!);
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Anciens fichiers gardés");
  expect(screen.getByRole("status").textContent).toBe("↑ ↓ choisit · Entrée ouvre le dossier · Suppr supprime l’ancien choisi");
  fireEvent.click(nav.querySelector('[data-section="unsent"]')!);
  expect(screen.getByText("Aucune modification non renvoyée.")).toBeTruthy();
  // (empty: no bottom line, as the maquette)
  expect(screen.getByRole("status").textContent).toBe("");
});

test.each([
  ["general", []],
  ["display", ["columns", "colorRules"]],
  ["sidebar", ["sidebarSections"]],
  ["panes", []],
  ["favorites", ["favorites"]],
  ["copies", []],
  ["search", ["indexDrives", "indexExcluded"]],
  ["archives", []],
  ["viewer", ["editor"]],
  ["commandLine", []],
  ["about", []],
])("%s: each group is a card under its title, its lists and editor under their labels", (id, tall) => {
  const { container } = render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(container.querySelector(`[data-section="${id}"]`)!);
  const rows = [...container.querySelectorAll<HTMLElement>(".hold-set-row")];
  expect(rows.length).toBeGreaterThan(0);
  expect([...container.querySelectorAll<HTMLElement>(".hold-set-row[data-tall]")].map((r) => r.dataset.row)).toEqual(tall);
  // the rows, and the one across the block (the tags' names), in the card; the title above it
  for (const row of container.querySelectorAll(".hold-set-row, .hold-set-wide")) expect(row.parentElement?.className).toBe("hold-set-card");
  for (const title of container.querySelectorAll(".hold-set-block > h2")) expect(title.nextElementSibling?.className).toBe("hold-set-card");
  expect(container.querySelector("main")?.getAttribute("data-page")).toBe("form");
});

test("Connexions: Échap with the keyboard nowhere goes back to the list, then closes the window; Ctrl F goes to its filter", async () => {
  const { container } = render(<SettingsWindow settings={settings} theme={theme} offered={["smb"]} />);
  fireEvent.click(container.querySelector('[data-section="connections"]')!);
  // (no connection: the type's step)
  expect(screen.getByRole("radiogroup", { name: "Type de connexion" })).toBeTruthy();
  // one title, the section's own: neither the window's nor its lead
  expect(screen.getAllByRole("heading", { level: 1 }).map((h) => h.textContent)).toEqual(["Nouvelle connexion"]);
  expect(container.querySelector(".hold-set-head")).toBeNull();
  calls.length = 0;
  fireEvent.keyDown(window, { key: "f", ctrlKey: true });
  expect(document.activeElement).toBe(screen.getByRole("searchbox", { name: "Chercher un réglage" }));
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("radiogroup", { name: "Type de connexion" })).toBeNull();
  await act(async () => {});
  expect(calls).not.toContain("close");
  fireEvent.keyDown(window, { key: "f", ctrlKey: true });
  expect(document.activeElement).toBe(screen.getByRole("searchbox", { name: "Filtrer" }));
  await act(async () => void fireEvent.keyDown(window, { key: "Escape" }));
  expect(calls).toContain("close");
});

test("Raccourcis clavier, Connexions and the SFTP lists keep the whole width", () => {
  const { container } = render(<SettingsWindow settings={settings} theme={theme} offered={["smb", "sftp"]} keptOld={[]} unsent={[]} />);
  const page = (id: string) => {
    fireEvent.click(container.querySelector(`[data-section="${id}"]`)!);
    return container.querySelector("main")?.getAttribute("data-page");
  };
  expect(["keys", "unsent", "keptOld"].map(page)).toEqual(["wide", "wide", "wide"]);
  expect(page("connections")).toBe("connections");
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

test("Général has the switch of the agents' access", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  const toggle = screen.getByRole("switch", { name: "Accès des agents" });
  expect(toggle.getAttribute("aria-checked")).toBe("true");
  expect(screen.getByText("Claude Code et les autres, WSL compris")).toBeTruthy();
  fireEvent.click(toggle);
  expect(applied).toEqual([{ key: "agents", value: false }]);
});

test("while settings.json does not read, the agents' switch still works, for this run", () => {
  const broken = { ...settings, file: { state: "broken", reason: "x" } as const };
  const { rerender } = render(<SettingsWindow settings={broken} theme={theme} />);
  const toggle = screen.getByRole<HTMLButtonElement>("switch", { name: "Accès des agents" });
  expect(toggle.disabled).toBe(false);
  expect(toggle.closest('[aria-disabled="true"]')).toBeNull();
  expect(screen.getByText("settings.json ne se lit plus : ce choix vaut jusqu’à la fermeture de Hold.")).toBeTruthy();
  fireEvent.click(toggle);
  expect(applied).toEqual([{ key: "agents", value: false }]);
  rerender(<SettingsWindow settings={settings} theme={theme} />);
  expect(screen.queryByText(/jusqu’à la fermeture/)).toBeNull();
});

test("a choice for this run is said once settings.json is mended, as long as the file says otherwise", () => {
  for (const [on, then] of [
    [false, "Ce choix vaut jusqu’à la fermeture de Hold : ensuite, settings.json laisse entrer les agents."],
    [true, "Ce choix vaut jusqu’à la fermeture de Hold : ensuite, settings.json ne laisse pas entrer les agents."],
  ] as const) {
    const { unmount } = render(<SettingsWindow settings={withValues({ agents: on }, { agentsForRun: true })} theme={theme} />);
    expect(screen.getByText(then)).toBeTruthy();
    unmount();
  }
});

test("« Rétablir cette rubrique » says nothing of the agents: it leaves them", () => {
  const changed = withValues({ theme: "dark", agents: false }, { notDefault: { ...settings.notDefault, general: 1 } });
  render(<SettingsWindow settings={changed} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Rétablir cette rubrique" }));
  const dialog = screen.getByRole("dialog", { name: "Rétablir la rubrique Général ?" });
  expect(dialog.textContent).toContain("Thème");
  expect(dialog.textContent).not.toContain("Accès des agents");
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
  expect(screen.queryByRole("radio", { name: "Rose" })).toBeNull();
  expect(screen.getAllByRole("radio", { name: /Corail|Ambre|Sauge|Bleu|Lavande/ })).toHaveLength(5);
  fireEvent.click(screen.getByRole("radio", { name: "Lavande" }));
  expect(applied).toEqual([{ key: "accent", value: "lavender" }]);
});

test("Affichage: Taille de l’interface in five steps, and the hidden files", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Affichage" }));
  const steps = screen.getByRole("radiogroup", { name: "Taille de l’interface" });
  expect([...steps.querySelectorAll('[role="radio"]')].map((r) => r.textContent)).toEqual([
    "100\u00a0%",
    "125\u00a0%",
    "150\u00a0%",
    "175\u00a0%",
    "200\u00a0%",
  ]);
  expect(screen.getByRole("radio", { name: "100\u00a0%" }).getAttribute("aria-checked")).toBe("true");
  // the help as the mockup writes it (Parametres.dc.html), its keys and percent kept on one line
  expect(document.body.textContent).toContain("Ctrl\u00a0= et Ctrl\u00a0- la changent aussi, Ctrl\u00a00 revient à 100\u00a0%");
  fireEvent.click(screen.getByRole("radio", { name: "150\u00a0%" }));
  fireEvent.click(screen.getByRole("switch", { name: "Fichiers cachés et système" }));
  expect(applied).toEqual([
    { key: "uiScale", value: 150 },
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

test("Volets et onglets: Une lettre seule has three choices, « Filtre le volet » first and the default (decision 17)", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Volets et onglets" }));
  const group = screen.getByRole("radiogroup", { name: "Une lettre seule" });
  const radios = [...group.querySelectorAll('[role="radio"]')];
  expect(radios.map((r) => r.textContent)).toEqual(["Filtre le volet", "Va dans la ligne de commande", "Saute au nom"]);
  expect(radios[0]!.getAttribute("aria-checked")).toBe("true");
  expect(document.body.textContent).toContain(
    "La lettre ouvre le badge Filtre. Comme Total Commander, elle peut aller dans la ligne de commande ; Ctrl\u00a0Alt\u00a0lettre saute au nom.",
  );
  fireEvent.click(screen.getByRole("radio", { name: "Va dans la ligne de commande" }));
  expect(applied).toEqual([{ key: "letters", value: "commandLine" }]);
});

test("Une lettre seule: « Va dans la ligne de commande » with the line hidden says where letters go (owner's decision A)", () => {
  const note = "La ligne de commande est masquée : les lettres filtrent le volet.";
  const view = (letters: string, visible: boolean) => {
    const s = structuredClone(settings);
    (s.values as { letters: string }).letters = letters;
    s.values.commandLine.visible = visible;
    return s;
  };
  const { rerender } = render(<SettingsWindow settings={view("commandLine", false)} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Volets et onglets" }));
  expect(document.body.textContent).toContain(`saute au nom. ${note}`);
  rerender(<SettingsWindow settings={view("commandLine", true)} theme={theme} />);
  expect(document.body.textContent).not.toContain(note);
  rerender(<SettingsWindow settings={view("quickFilter", false)} theme={theme} />);
  expect(document.body.textContent).not.toContain(note);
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
  expect([...nav.querySelectorAll("[data-unfound]")].map((b) => b.textContent)).toEqual([
    "Général",
    "Barre latérale",
    "Volets et onglets",
    "Favoris",
    "Copies",
    "Recherche et index",
    "Archives",
    "Visionneuse",
    "Connexions",
    "Raccourcis clavier",
    "Ligne de commande",
    "À propos",
  ]);
  fireEvent.keyDown(field, { key: "Enter" });
  act(() => vi.runAllTimers());
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Affichage");
  expect(screen.queryByRole("radio", { name: "150\u00a0%" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("switch", { name: "Fichiers cachés et système" }));
});

test("Ctrl Tab and Ctrl Maj Tab change section, ↑ ↓ too in the list; Ctrl F goes to the search; Échap closes", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.keyDown(window, { key: "Tab", ctrlKey: true });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Affichage");
  fireEvent.keyDown(window, { key: "Tab", ctrlKey: true, shiftKey: true });
  fireEvent.keyDown(window, { key: "Tab", ctrlKey: true, shiftKey: true });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("À propos");
  fireEvent.keyDown(screen.getByRole("button", { name: "À propos" }), { key: "ArrowDown" });
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Général");
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Général" }));
  fireEvent.keyDown(window, { key: "f", ctrlKey: true });
  expect(document.activeElement).toBe(screen.getByRole("searchbox"));
  fireEvent.keyDown(window, { key: "Escape" });
  expect(calls).toEqual(["close"]);
});

test("a low window: the head and the form scroll together, the bottom line stays out; a section opens at its top", () => {
  const { container } = render(<SettingsWindow settings={settings} theme={theme} />);
  const scroll = container.querySelector<HTMLElement>(".hold-set-main > .hold-set-scroll")!;
  expect(scroll.querySelector(".hold-set-head h1")?.textContent).toBe("Général");
  expect(scroll.querySelector(".hold-set-form")).not.toBeNull();
  expect(scroll.querySelector(".hold-set-foot")).toBeNull();
  expect(container.querySelector(".hold-set-main > .hold-set-foot")).not.toBeNull();
  scroll.scrollTop = 120;
  fireEvent.click(screen.getByRole("button", { name: "Affichage" }));
  expect(scroll.scrollTop).toBe(0);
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
  const before = { change: { key: "theme", value: "light" } as SettingChange, seq: 3, undoable: true, undone: false };
  const { rerender } = render(<SettingsWindow settings={{ ...settings, last: before }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("Les changements sont enregistrés aussitôt.");
  rerender(
    <SettingsWindow
      settings={{ ...settings, last: { change: { key: "theme", value: "dark" }, seq: 4, undoable: true, undone: false } }}
      theme={theme}
    />,
  );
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

test("while settings.json does not read: the red banner with the reader's reason, greyed controls, the line in red", () => {
  const { container } = render(
    <SettingsWindow settings={{ ...settings, file: { state: "broken", reason: "expected `,` or `}` at line 14 column 3" } }} theme={theme} />,
  );
  const banner = screen.getByRole("alert");
  expect(banner.textContent).toContain(
    "settings.json a été modifié hors de Hold et ne se lit plus. Hold ne l’écrase pas : réparez-le, et les réglages reviennent.",
  );
  expect(banner.textContent).toContain("expected `,` or `}` at line 14 column 3");
  expect((screen.getByRole("radio", { name: "Sombre" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("radio", { name: "Deux volets" }) as HTMLButtonElement).disabled).toBe(true);
  expect(container.querySelectorAll('.hold-set-row[aria-disabled="true"]').length).toBeGreaterThan(3);
  expect(screen.getByRole("status").textContent).toBe("settings.json ne se lit plus : rien n’est enregistré tant qu’il n’est pas réparé.");
  expect(screen.queryByRole("button", { name: "Rétablir cette rubrique" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Ouvrir settings.json" }));
  expect(calls).toEqual(["openFile"]);
});

test("a file set aside at launch: the amber banner in Général names it and opens its folder", () => {
  render(
    <SettingsWindow
      settings={{ ...settings, file: { state: "setAside", backup: "C:\\Users\\jde\\AppData\\Roaming\\Hold\\settings.json.bad-20261224" } }}
      theme={theme}
    />,
  );
  expect(screen.getByText("settings.json ne se lisait pas au lancement : Hold l’a mis de côté et a repris les réglages par défaut.")).toBeTruthy();
  expect(screen.queryByText(/L’accès des agents est éteint/)).toBeNull();
  expect(screen.getByText("settings.json.bad-20261224")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Ouvrir le dossier" }));
  expect(calls).toEqual(["showBackup"]);
  fireEvent.click(screen.getByRole("button", { name: "Affichage" }));
  expect(screen.queryByText("Ouvrir le dossier")).toBeNull();
});

test("a file set aside at launch turned the agents off: its banner says so while they are", () => {
  const file = { state: "setAside" as const, backup: "C:\\Hold\\settings.json.bad-20261224" };
  render(<SettingsWindow settings={withValues({ agents: false }, { file })} theme={theme} />);
  expect(
    screen.getByText(
      "settings.json ne se lisait pas au lancement : Hold l’a mis de côté et a repris les réglages par défaut. L’accès des agents est éteint.",
    ),
  ).toBeTruthy();
});

test("Rétablir: greyed with nothing to put back; its dialog lists « avant → après » and sends the reset", () => {
  const { rerender } = render(<SettingsWindow settings={settings} theme={theme} />);
  expect((screen.getByRole("button", { name: "Rétablir cette rubrique" }) as HTMLButtonElement).disabled).toBe(true);
  const changed = withValues(
    { theme: "dark", startup: { ...settings.values.startup, panes: settings.defaults.startup.panes === "one" ? "two" : "one" } },
    { notDefault: { ...settings.notDefault, general: 2 } },
  );
  rerender(<SettingsWindow settings={changed} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Rétablir cette rubrique" }));
  const dialog = screen.getByRole("dialog", { name: "Rétablir la rubrique Général ?" });
  expect(dialog.textContent).toContain("2 réglages reviennent à leur valeur par défaut. Les autres rubriques ne changent pas.");
  expect(dialog.textContent).toContain("ThèmeSombre → Comme Berth");
  fireEvent.keyDown(dialog, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(calls).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Rétablir cette rubrique" }));
  fireEvent.click(screen.getByRole("button", { name: "Rétablir" }));
  expect(applied).toEqual([{ key: "reset", value: "general" }]);
  rerender(
    <SettingsWindow
      settings={{ ...changed, last: { change: { key: "reset", value: "general" }, seq: 1, undoable: true, undone: false } }}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toBe("Rubrique Général rétablie : 2 réglages.");
  expect(screen.getByRole("button", { name: "Annuler" })).toBeTruthy();
  rerender(
    <SettingsWindow
      settings={{ ...changed, last: { change: { key: "reset", value: "general" }, seq: 2, undoable: false, undone: true } }}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toBe("Annulé : la rubrique Général revient comme avant.");
  expect(screen.queryByRole("button", { name: "Annuler" })).toBeNull();
});

test("an undone change says what came back, without Annuler", () => {
  const { rerender } = render(<SettingsWindow settings={settings} theme={theme} />);
  rerender(
    <SettingsWindow
      settings={{ ...settings, last: { change: { key: "theme", value: "dark" }, seq: 1, undoable: false, undone: true } }}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toBe("Annulé : Thème revient à Sombre.");
  expect(screen.queryByRole("button", { name: "Annuler" })).toBeNull();
});

test("Chercher: found rows only, the count in the lead and the list, the cross clears; nothing found says so", () => {
  const { container } = render(<SettingsWindow settings={settings} theme={theme} />);
  const field = screen.getByRole("searchbox", { name: "Chercher un réglage" });
  fireEvent.change(field, { target: { value: "cachés" } });
  expect(container.querySelector(".hold-set-search")?.hasAttribute("data-typed")).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: /^Affichage/ }));
  expect(screen.getByText("1 réglage trouvé pour « cachés ».")).toBeTruthy();
  expect(container.querySelectorAll(".hold-set-row[data-found]")).toHaveLength(1);
  expect(container.querySelector('[data-section="display"] .hold-set-nav-badge')?.textContent).toBe("1");
  expect(screen.getByRole("button", { name: "Général" }).hasAttribute("data-unfound")).toBe(true);
  fireEvent.change(field, { target: { value: "zzz" } });
  expect(screen.getByText("Aucun réglage pour « zzz ».")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Effacer" }));
  expect((field as HTMLInputElement).value).toBe("");
  expect(container.querySelector(".hold-set-row[data-found]")).toBeNull();
});

test("Tri d'un nouvel onglet: the eight entries, the date as « Modifié »", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Volets et onglets" }));
  fireEvent.click(screen.getByRole("button", { name: "Tri d’un nouvel onglet" }));
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual([
    "Nom, croissant",
    "Nom, décroissant",
    "Ext., croissant",
    "Ext., décroissant",
    "Modifié, croissant",
    "Modifié, décroissant",
    "Taille, croissant",
    "Taille, décroissant",
  ]);
  fireEvent.click(screen.getByRole("option", { name: "Modifié, décroissant" }));
  expect(applied).toEqual([{ key: "newTabSort", value: { by: "modified", desc: true } }]);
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

test("Rétablir's dialog keeps the keyboard: Tab turns in it, Échap closes it, the focus comes back to the button", () => {
  render(<SettingsWindow settings={withValues({ theme: "dark" }, { notDefault: { ...settings.notDefault, general: 1 } })} theme={theme} />);
  const button = screen.getByRole("button", { name: "Rétablir cette rubrique" });
  fireEvent.click(button);
  const reset = screen.getByRole("button", { name: "Rétablir" });
  expect(document.activeElement).toBe(reset);
  fireEvent.keyDown(reset, { key: "Tab" });
  expect(document.activeElement?.textContent).toBe("Annuler");
  fireEvent.keyDown(document.activeElement as Element, { key: "Tab" });
  expect(document.activeElement).toBe(reset);
  // a focus gone behind the veil comes back
  screen.getByRole("radio", { name: "Clair" }).focus();
  expect(document.activeElement).toBe(reset);
  fireEvent.keyDown(reset, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(button);
  expect(calls).toEqual([]);
});

test("settings.json breaking closes Rétablir's dialog and an open list", () => {
  const changed = withValues({ theme: "dark" }, { notDefault: { ...settings.notDefault, general: 1 } });
  const { rerender } = render(<SettingsWindow settings={changed} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Rétablir cette rubrique" }));
  rerender(<SettingsWindow settings={{ ...changed, file: { state: "broken", reason: "x" } }} theme={theme} />);
  expect(screen.queryByRole("dialog")).toBeNull();
  rerender(<SettingsWindow settings={changed} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Volets et onglets" }));
  fireEvent.click(screen.getByRole("button", { name: "Tri d’un nouvel onglet" }));
  expect(screen.getByRole("listbox")).toBeTruthy();
  rerender(<SettingsWindow settings={{ ...changed, file: { state: "broken", reason: "x" } }} theme={theme} />);
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("↑ ↓ in « Chercher un réglage » do not change the section", () => {
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.keyDown(screen.getByRole("searchbox", { name: "Chercher un réglage" }), { key: "ArrowDown" });
  expect(screen.getByRole("button", { name: "Général" }).getAttribute("aria-current")).toBe("page");
});

test("without Berth, « Comme Windows » over the default berth sends nothing: Rétablir stays still", () => {
  render(<SettingsWindow settings={withValues({ theme: "berth" }, { berth: null })} theme={theme} />);
  fireEvent.click(screen.getByRole("radio", { name: "Comme Windows" }));
  expect(applied).toEqual([]);
});

test("WSL without a distribution shows the default one, the first listed", () => {
  render(
    <SettingsWindow settings={withValues({ commandLine: { visible: true, terminal: { host: "wt", shell: "wsl", distro: null } } })} theme={theme} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Ligne de commande" }));
  expect(screen.getByRole("button", { name: "Shell" }).textContent).toBe("Ubuntu (WSL)");
});

test("Ctrl =, Ctrl - and Ctrl 0 ask Rust for a step from the Settings window too, AZERTY included", () => {
  steps.length = 0;
  const keymap = fixture.keymap as unknown as KeyBinding[];
  const press = (key: string, code: string) => fireEvent.keyDown(window, { key, code, ctrlKey: true });
  render(<SettingsWindow settings={settings} theme={theme} keymap={keymap} />);
  // two quick presses, no new snapshot between them: two steps, which Rust takes from its own size (150 %)
  press("=", "Equal");
  press("=", "Equal");
  press("-", "Digit6");
  press("à", "Digit0");
  press("0", "Digit0");
  expect(steps).toEqual(["up", "up", "down", "reset", "reset"]);
  // the front no longer computes the size: nothing goes through settings_apply
  expect(applied).toEqual([]);
  // not the keypad (spec l. 398)
  press("0", "Numpad0");
  expect(steps).toHaveLength(5);
});

test("from Settings, a size key with Ctrl acts in a text field too; one without Ctrl types there instead", () => {
  steps.length = 0;
  const plus: KeyBinding = { keys: "+", action: "uiScaleUp", context: "list" } as unknown as KeyBinding;
  const keymap = [...(fixture.keymap as unknown as KeyBinding[]), plus];
  render(<SettingsWindow settings={settings} theme={theme} keymap={keymap} />);
  const search = screen.getByRole("searchbox", { name: "Chercher un réglage" });
  search.focus();
  fireEvent.keyDown(search, { key: "=", code: "Equal", ctrlKey: true });
  expect(steps).toEqual(["up"]);
  const typed = fireEvent.keyDown(search, { key: "+", code: "Equal", shiftKey: true });
  expect(steps).toEqual(["up"]);
  // (the character is not swallowed: the field writes it)
  expect(typed).toBe(true);
  fireEvent.keyDown(document.body, { key: "+", code: "Equal", shiftKey: true });
  expect(steps).toEqual(["up", "up"]);
});

/** The settings that cannot be saved: the fixture's disk full. */
const notSaved = { ...settings, notSaved: (fixture.settings as unknown as SettingsView).notSaved };
const NOT_SAVED_TITLE = "Les réglages ne peuvent pas être enregistrés : le disque est plein. Ils restent valables jusqu’à la fermeture de Hold.";

test("settings not saved: the amber banner in every section, its reason and Windows' message, the bottom line says so", () => {
  const { container } = render(<SettingsWindow settings={notSaved} theme={theme} />);
  expect(screen.getByText(NOT_SAVED_TITLE)).toBeTruthy();
  // (the text as it is, its no-break space included: getByText would make it a space)
  expect(container.querySelector(".hold-set-banner-detail")?.textContent).toBe(
    "C:\\Users\\jde\\AppData\\Roaming\\Hold\\settings.json · There is not enough space on the disk. (os error\u00a0112)",
  );
  expect(container.querySelector(".hold-set-banner")?.getAttribute("data-tone")).toBe("warn");
  expect(container.querySelector(".hold-set-foot-text")?.textContent).toBe("Les changements valent jusqu’à la fermeture de Hold.");
  for (const section of ["Affichage", "Raccourcis clavier", "Copies"]) {
    fireEvent.click(screen.getByRole("button", { name: section }));
    expect(screen.getByText(NOT_SAVED_TITLE)).toBeTruthy();
    expect(container.querySelector(".hold-set-foot-text")?.textContent).toBe("Les changements valent jusqu’à la fermeture de Hold.");
  }
});

test("settings not saved and a file set aside: this banner first, then the other", () => {
  const { container } = render(
    <SettingsWindow
      settings={{ ...notSaved, file: { state: "setAside", backup: "C:\\Users\\jde\\AppData\\Roaming\\Hold\\settings.json.bad-20261224" } }}
      theme={theme}
    />,
  );
  const titles = [...container.querySelectorAll(".hold-set-banner-title")].map((t) => t.textContent);
  expect(titles).toEqual([
    NOT_SAVED_TITLE,
    "settings.json ne se lisait pas au lancement : Hold l’a mis de côté et a repris les réglages par défaut.",
  ]);
  fireEvent.click(screen.getAllByRole("button", { name: "Ouvrir le dossier" })[0]!);
  fireEvent.click(screen.getAllByRole("button", { name: "Ouvrir le dossier" })[1]!);
  expect(calls).toEqual(["showFile", "showBackup"]);
});

test("a broken settings.json keeps the place: no banner for the settings not saved", () => {
  render(<SettingsWindow settings={{ ...notSaved, file: { state: "broken", reason: "expected value at line 1 column 1" } }} theme={theme} />);
  expect(screen.queryByText(NOT_SAVED_TITLE)).toBeNull();
  expect(screen.queryByRole("button", { name: "Réessayer" })).toBeNull();
});

test("Réessayer asks for a save at once, greyed until Rust answers; a failure leaves the banner", async () => {
  render(<SettingsWindow settings={notSaved} theme={theme} />);
  const retry = screen.getByRole("button", { name: "Réessayer" }) as HTMLButtonElement;
  expect(retry.disabled).toBe(false);
  fireEvent.click(retry);
  expect(calls).toEqual(["saveNow"]);
  expect(retry.disabled).toBe(true);
  await act(async () => saved.answer(false));
  expect(retry.disabled).toBe(false);
  expect(screen.getByText(NOT_SAVED_TITLE)).toBeTruthy();
});

test("a change while not saved says « Pas encore enregistré. » with the tick amber; its undoing too, without Annuler", () => {
  const { container, rerender } = render(<SettingsWindow settings={notSaved} theme={theme} />);
  rerender(
    <SettingsWindow
      settings={{ ...notSaved, last: { change: { key: "theme", value: "dark" }, seq: 1, undoable: true, undone: false } }}
      theme={theme}
    />,
  );
  expect(container.querySelector(".hold-set-foot-text")?.textContent).toBe("Thème : Sombre. Pas encore enregistré.");
  expect(container.querySelector(".hold-set-foot-ok")?.hasAttribute("data-warn")).toBe(true);
  expect(screen.getByRole("button", { name: "Annuler" })).toBeTruthy();
  rerender(
    <SettingsWindow
      settings={{ ...notSaved, last: { change: { key: "theme", value: "dark" }, seq: 2, undoable: false, undone: true } }}
      theme={theme}
    />,
  );
  expect(container.querySelector(".hold-set-foot-text")?.textContent).toBe("Annulé : Thème revient à Sombre. Pas encore enregistré.");
  expect(container.querySelector(".hold-set-foot-ok")?.hasAttribute("data-warn")).toBe(true);
  expect(screen.queryByRole("button", { name: "Annuler" })).toBeNull();
  // saved again: the banner goes, the tick is green
  rerender(
    <SettingsWindow
      settings={{ ...settings, last: { change: { key: "theme", value: "dark" }, seq: 3, undoable: true, undone: false } }}
      theme={theme}
    />,
  );
  expect(screen.queryByText(NOT_SAVED_TITLE)).toBeNull();
  expect(container.querySelector(".hold-set-foot-text")?.textContent).toBe("Thème : Sombre.");
  expect(container.querySelector(".hold-set-foot-ok")?.hasAttribute("data-warn")).toBe(false);
});

test("Affichage › Étiquettes: the six names under the block's title; the tags on files not found, and « Les retirer » (lot 8)", async () => {
  lost.count = 3;
  render(<SettingsWindow settings={settings} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: "Affichage" }));
  await act(async () => {});
  const list = screen.getByRole("list", { name: "Étiquettes" });
  expect(list.closest("section")!.querySelector("h2")!.textContent).toBe("Étiquettes");
  expect(list.closest("section")!.className).toBe("hold-set-block hold-set-tags");
  expect([...list.querySelectorAll("input")].map((i) => i.value)).toEqual(["Rouge", "Orange", "Jaune", "Vert", "Bleu", "Violet"]);
  // no label of its own: the list across the block
  expect(list.closest(".hold-set-row")).toBeNull();
  expect(screen.getByRole("status").textContent).toBe("3 étiquettes sur des fichiers introuvables");
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Les retirer" })));
  expect(calls).toContain("forgetOrphans");
  expect(screen.getByRole("status").textContent).toBe("Les étiquettes des fichiers introuvables sont retirées.");
  expect(screen.queryByRole("button", { name: "Les retirer" })).toBeNull();
  lost.count = 0;
});

test("the drives' window asks for Connexions: the window opens there, on a new connection, and says it went", async () => {
  render(<SettingsWindow settings={{ ...settings, go: { seq: 3, to: { kind: "new" } } }} theme={theme} offered={["smb"]} />);
  await act(async () => {});
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Nouvelle connexion");
  expect(screen.getByRole("status").textContent).toBe("Choisissez un type : 1 ou un clic.");
  expect(calls).toContain("went 3");
  // (the window's own bottom line gives way to the form's)
  expect(document.querySelector(".hold-set-foot")?.hasAttribute("hidden")).toBe(true);
});
