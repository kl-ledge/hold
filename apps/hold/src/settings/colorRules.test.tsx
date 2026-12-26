// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { ColorRule, ColorRules, LastChange, SettingChange, SettingsView, ThemeView } from "../lib/snapshot";

const applied: SettingChange[] = [];
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: () => Promise.resolve(), close: () => Promise.resolve() }) }));
vi.mock("../lib/ipc", () => ({
  tagNames: () => Promise.resolve(["Rouge", "Orange", "Jaune", "Vert", "Bleu", "Violet"]),
  tagOrphans: () => Promise.resolve(0),
  tagRename: () => Promise.resolve(),
  tagForgetOrphans: () => Promise.resolve(0),
  settingsApply: (change: SettingChange) => (applied.push(change), Promise.resolve()),
  settingsUndo: () => Promise.resolve(),
  filesFocus: () => Promise.resolve(),
}));

const { SettingsWindow } = await import("./SettingsWindow");
const { moveRule } = await import("./colorRules");
const { changeText, NO_DETAIL } = await import("./footer");
const { resetList } = await import("./facts");

/** The fixture's settings, saved (the fixture pins a disk full in `notSaved`). */
const settings = { ...(fixture.settings as unknown as SettingsView), notSaved: null };
const theme = fixture.theme as unknown as ThemeView;
const programs: ColorRule = { name: "Programmes", masks: "*.exe *.msi *.bat *.cmd *.ps1", color: "#e07a5f" };
const archives: ColorRule = { name: "Archives", masks: "*.zip *.7z *.rar *.tar *.gz", color: "#c9a24a" };
const hidden: ColorRule = { name: "Fichiers cachés", attribute: "hidden", color: "#8a847c" };
const three: ColorRules = { enabled: true, rules: [programs, archives, hidden] };
const withRules = (colorRules: ColorRules, last: LastChange | null = null): SettingsView => ({
  ...settings,
  last,
  values: { ...settings.values, display: { ...settings.values.display, colorRules } },
});
const ctx = { berth: true, followsBerth: true, terminals: null };

beforeEach(() => {
  applied.length = 0;
});
afterEach(cleanup);

/**
 * The Settings window on Affichage.
 * @param view - The settings.
 * @returns What `render` gives.
 */
function open(view: SettingsView) {
  const r = render(<SettingsWindow settings={view} theme={theme} />);
  fireEvent.click(screen.getByRole("button", { name: /^Affichage/ }));
  return r;
}

test("the list as the mockup: masks or name, then name or attribute; the switch; the two buttons", () => {
  open(withRules(three));
  const list = screen.getByRole("listbox", { name: "Règles de couleur" });
  const rows = within(list).getAllByRole("option");
  expect(rows.map((r) => r.textContent)).toEqual([
    "*.exe *.msi *.bat *.cmd *.ps1Programmes",
    "*.zip *.7z *.rar *.tar *.gzArchives",
    "Fichiers cachésAttribut H",
  ]);
  expect(screen.getByRole("switch", { name: "Couleurs des fichiers" }).getAttribute("aria-checked")).toBe("true");
  expect(document.body.textContent).toContain("La première règle qui s’applique colore le nom");
  expect(screen.getByRole("button", { name: "Ajouter une règle" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Modifier…" })).toBeTruthy();
});

test("the switch sends the whole list, and the bottom line says it", () => {
  open(withRules(three));
  fireEvent.click(screen.getByRole("switch", { name: "Couleurs des fichiers" }));
  expect(applied.pop()).toEqual({ key: "colorRules", value: { enabled: false, rules: three.rules } });
  const off = { change: { key: "colorRules" as const, value: { ...three, enabled: false } }, seq: 1, undoable: true, undone: false };
  expect(changeText(off, ctx, NO_DETAIL)).toBe("Couleurs des fichiers : désactivées.");
  expect(changeText({ ...off, change: { key: "colorRules", value: three } }, ctx, NO_DETAIL)).toBe("Couleurs des fichiers : activées.");
  expect(changeText({ ...off, undone: true }, ctx, NO_DETAIL)).toBe("Annulé : les couleurs des fichiers reviennent comme avant.");
});

test("a new rule: empty masks keep Ajouter grey, the name follows the masks, it goes at the end", () => {
  open(withRules(three));
  fireEvent.click(screen.getByRole("button", { name: "Ajouter une règle" }));
  const dialog = screen.getByRole("dialog", { name: "Nouvelle règle de couleur" });
  const add = within(dialog).getByRole("button", { name: "Ajouter" }) as HTMLButtonElement;
  expect(add.disabled).toBe(true);
  expect(dialog.textContent).toContain("La règle s’ajoute à la fin de la liste.");
  fireEvent.change(within(dialog).getByRole("textbox", { name: "Masques" }), { target: { value: " *.pdf  *.docx " } });
  expect((within(dialog).getByRole("textbox", { name: "Nom" }) as HTMLInputElement).value).toBe("pdf, docx");
  fireEvent.click(within(dialog).getByRole("radio", { name: "Bleu" }));
  expect(add.disabled).toBe(false);
  fireEvent.click(add);
  expect(applied.pop()).toEqual({
    key: "colorRules",
    value: { enabled: true, rules: [...three.rules, { name: "pdf, docx", masks: "*.pdf *.docx", color: "#5f9ec9" }] },
  });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a code that is not #RRGGBB puts the field in red and greys Enregistrer", () => {
  open(withRules(three));
  fireEvent.doubleClick(screen.getAllByRole("option")[1]!);
  const dialog = screen.getByRole("dialog", { name: "Modifier la règle « Archives »" });
  const hex = within(dialog).getByRole("textbox", { name: "Code de la couleur" });
  expect((hex as HTMLInputElement).value).toBe("#C9A24A");
  fireEvent.change(hex, { target: { value: "#C9A24" } });
  expect(hex.getAttribute("data-wrong")).not.toBeNull();
  expect((within(dialog).getByRole("button", { name: "Enregistrer" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.change(hex, { target: { value: "#4FB0A5" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Enregistrer" }));
  expect(applied.pop()).toEqual({ key: "colorRules", value: { ...three, rules: [programs, { ...archives, color: "#4FB0A5" }, hidden] } });
});

test("by attribute: five attributes, the amber sentence when a rule before takes the same files", () => {
  open(withRules(three));
  fireEvent.click(screen.getByRole("button", { name: "Ajouter une règle" }));
  const dialog = screen.getByRole("dialog");
  fireEvent.click(within(dialog).getByRole("radio", { name: "Par attribut" }));
  const attrs = within(within(dialog).getByRole("radiogroup", { name: "Attribut" })).getAllByRole("radio");
  expect(attrs.map((a) => a.textContent)).toEqual(["Caché", "Système", "Lecture seule", "Compressé", "Chiffré"]);
  fireEvent.click(within(dialog).getByRole("radio", { name: "Lecture seule" }));
  expect(dialog.textContent).toContain("La règle « Fichiers cachés » vient avant : un fichier caché et en lecture seule prend sa couleur.");
  expect((within(dialog).getByRole("textbox", { name: "Nom" }) as HTMLInputElement).value).toBe("Lecture seule");
  fireEvent.click(within(dialog).getByRole("button", { name: "Ajouter" }));
  expect(applied.pop()).toEqual({
    key: "colorRules",
    value: { enabled: true, rules: [...three.rules, { name: "Lecture seule", attribute: "readonly", color: "#e07a5f" }] },
  });
});

test("Échap closes the dialog with nothing sent, and not the window", () => {
  open(withRules(three));
  fireEvent.click(screen.getByRole("button", { name: "Modifier…" }));
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(applied).toEqual([]);
});

test("Supprimer la règle asks nothing; the bottom line says it, with Annuler", () => {
  const { rerender } = open(withRules(three));
  fireEvent.click(screen.getAllByRole("option")[2]!);
  fireEvent.click(screen.getByRole("button", { name: "Modifier…" }));
  fireEvent.click(screen.getByRole("button", { name: "Supprimer la règle" }));
  expect(applied.pop()).toEqual({ key: "colorRules", value: { enabled: true, rules: [programs, archives] } });
  const left = { enabled: true, rules: [programs, archives] };
  rerender(
    <SettingsWindow
      settings={withRules(left, { change: { key: "colorRules", value: left }, seq: 2, undoable: true, undone: false })}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toContain("Règle supprimée : Fichiers cachés.");
});

test("Alt ↓ moves a rule; the order is sent, and the bottom line names the rule moved", () => {
  const { rerender } = open(withRules(three));
  fireEvent.keyDown(screen.getAllByRole("option")[0]!, { key: "ArrowDown", altKey: true });
  expect(applied.pop()).toEqual({ key: "colorRules", value: { enabled: true, rules: [archives, programs, hidden] } });
  expect(moveRule(three.rules, 2, 0, false)).toEqual([hidden, programs, archives]);
  expect(moveRule(three.rules, 0, 0, false)).toBeNull();
  const moved = { enabled: true, rules: [archives, programs, hidden] };
  rerender(
    <SettingsWindow
      settings={withRules(moved, { change: { key: "colorRules", value: moved }, seq: 3, undoable: true, undone: false })}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toContain("Règle déplacée : Programmes.");
});

test("Rétablir Affichage puts the colours back too", () => {
  const items = resetList("display", withRules(three).values, settings.defaults, ctx);
  expect(items.find((i) => i.key === "colorRules")).toEqual({
    key: "colorRules",
    label: "Couleurs des fichiers",
    before: "3 règles, activées",
    after: "Aucune règle, désactivées",
  });
});

test("an empty list says « Aucune règle pour l’instant. » above Ajouter une règle; adding and changing are said by name", () => {
  const none = { enabled: false, rules: [] };
  const { rerender } = open(withRules(none));
  expect(screen.queryByRole("listbox", { name: "Règles de couleur" })).toBeNull();
  const empty = screen.getByText("Aucune règle pour l’instant.");
  const add = screen.getByRole("button", { name: "Ajouter une règle" });
  expect(empty.compareDocumentPosition(add) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  fireEvent.click(add);
  fireEvent.change(screen.getByRole("textbox", { name: "Masques" }), { target: { value: "*.zip *.7z" } });
  fireEvent.change(screen.getByRole("textbox", { name: "Nom" }), { target: { value: "Archives" } });
  fireEvent.click(screen.getByRole("button", { name: "Ajouter" }));
  const one = { enabled: false, rules: [{ name: "Archives", masks: "*.zip *.7z", color: "#e07a5f" }] };
  expect(applied.pop()).toEqual({ key: "colorRules", value: one });
  rerender(
    <SettingsWindow settings={withRules(one, { change: { key: "colorRules", value: one }, seq: 4, undoable: true, undone: false })} theme={theme} />,
  );
  expect(screen.getByRole("status").textContent).toContain("Règle ajoutée : Archives.");
  expect(screen.queryByText("Aucune règle pour l’instant.")).toBeNull();
  fireEvent.doubleClick(screen.getAllByRole("option")[0]!);
  fireEvent.click(screen.getByRole("radio", { name: "Sauge" }));
  fireEvent.click(screen.getByRole("button", { name: "Enregistrer" }));
  const green = { enabled: false, rules: [{ ...one.rules[0]!, color: "#7fae6e" }] };
  expect(applied.pop()).toEqual({ key: "colorRules", value: green });
  rerender(
    <SettingsWindow
      settings={withRules(green, { change: { key: "colorRules", value: green }, seq: 5, undoable: true, undone: false })}
      theme={theme}
    />,
  );
  expect(screen.getByRole("status").textContent).toContain("Règle modifiée : Archives.");
});
