// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ShortcutsView, ShortcutView, ShortcutWindow } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const pick = vi.fn();
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: (...args: unknown[]) => pick(...args) }));

const { fitting, ShortcutBar } = await import("./ShortcutBar");
const { ShortcutWindows } = await import("./ShortcutWindows");

const EDITOR = "C:\\Outils\\editeur.exe";
let preview: unknown;
beforeEach(() => {
  preview = { command: `"${EDITOR}"`, off: "", valid: true };
  pick.mockReset();
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string) => (cmd === "shortcut_preview" ? preview : undefined));
});
afterEach(cleanup);
const sent = (cmd: string) => invoke.mock.calls.filter(([name]) => name === cmd).map(([, args]) => args);

const blank: ShortcutView = { at: 0, kind: "separator", name: "", does: "", off: "", action: null, missing: false, icon: null };
const items: ShortcutView[] = [
  { ...blank, kind: "function", name: "Renommage multiple", does: "Fonction de Hold", action: "multiRename" },
  { ...blank, at: 1 },
  { ...blank, at: 2, kind: "program", name: "Éditeur", does: "Ouvre le dossier du volet actif", icon: "f:12:16" },
  { ...blank, at: 3, kind: "program", name: "Fusion", does: "Ouvre les dossiers des deux volets", off: "Il faut deux volets" },
  { ...blank, at: 5, kind: "program", name: "Disparu", off: "Programme introuvable", missing: true },
];
const view: ShortcutsView = { shown: true, names: false, rev: 7, items, window: null };
const button = (name: string) => screen.getByRole("button", { name });

test("a function runs as its key would, a program by Rust; one that cannot does nothing, one gone asks", async () => {
  const run = vi.fn();
  render(<ShortcutBar view={view} act={run} />);
  fireEvent.click(button("Renommage multiple"));
  expect(run).toHaveBeenCalledWith("multiRename");
  fireEvent.click(button("Éditeur"));
  fireEvent.click(button("Fusion"));
  fireEvent.click(button("Disparu"));
  await waitFor(() =>
    expect(sent("shortcut_run")).toEqual([
      { rev: 7, at: 2 },
      { rev: 7, at: 5 },
    ]),
  );
  expect(button("Fusion").title).toBe("Fusion\nIl faut deux volets");
  expect(button("Éditeur").title).toBe("Éditeur\nOuvre le dossier du volet actif");
  // the keyboard stays in the pane
  expect(fireEvent.mouseDown(button("Éditeur"))).toBe(false);
});

test("a program's own icon, a plain picture when it does not come", () => {
  render(<ShortcutBar view={view} act={vi.fn()} />);
  const icon = button("Éditeur").querySelector("img")!;
  expect(icon.src).toContain(encodeURIComponent("f:12:16"));
  fireEvent.error(icon);
  expect(button("Éditeur").querySelector("img")).toBeNull();
  expect(button("Éditeur").querySelector("svg")).toBeTruthy();
});

test("empty, it says how to add one", async () => {
  render(<ShortcutBar view={{ ...view, items: [] }} act={vi.fn()} />);
  expect(button("Ajouter un raccourci").textContent).toBe("Ajouter un raccourci");
  fireEvent.click(button("Ajouter un raccourci"));
  await waitFor(() => expect(sent("shortcut_form")).toEqual([{ rev: 7, at: null, before: null, file: null }]));
});

test("the right click's menu, on a program, a separator and the bar", async () => {
  render(<ShortcutBar view={view} act={vi.fn()} />);
  const labels = () => screen.getAllByRole("menuitem").map((item) => item.textContent);
  fireEvent.contextMenu(button("Éditeur"));
  expect(labels()).toEqual(["Lancer", "Modifier…", "Séparateur après", "Retirer", "Ajouter un raccourci…", "Icônes et noms"]);
  fireEvent.click(screen.getByText("Séparateur après"));
  await waitFor(() => expect(sent("shortcut_edit")).toEqual([{ rev: 7, edit: { kind: "add", shortcut: { separator: true }, before: 3 } }]));
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.contextMenu(document.querySelector(".sc-sep")!);
  expect(labels()[0]).toBe("Retirer le séparateur");
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  fireEvent.contextMenu(screen.getByRole("toolbar"));
  expect(labels()).toEqual(["Ajouter un raccourci…", "Icônes et noms"]);
  fireEvent.click(screen.getByText("Icônes et noms"));
  await waitFor(() => expect(sent("shortcut_names")).toEqual([{ on: true }]));
});

test("a button dragged is moved, and is not clicked; Échap lets it go", async () => {
  render(<ShortcutBar view={view} act={vi.fn()} />);
  [...document.querySelectorAll<HTMLElement>("[data-item]")].forEach((el, i) => {
    el.getBoundingClientRect = () => new DOMRect(i * 30, 0, 28, 28);
  });
  const editor = button("Éditeur");
  const drag = (x: number) => {
    fireEvent.pointerDown(editor, { button: 0, clientX: 70, pointerId: 1 });
    act(() => void editor.onpointermove?.(new MouseEvent("pointermove", { clientX: x, buttons: 1 }) as PointerEvent));
  };
  drag(3);
  expect(document.querySelector(".sc-mark")).toBeTruthy();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(document.querySelector(".sc-mark")).toBeNull();
  expect(editor.onpointermove).toBeNull();
  drag(3);
  act(() => void editor.onpointerup?.(new MouseEvent("pointerup") as PointerEvent));
  fireEvent.click(editor);
  await waitFor(() => expect(sent("shortcut_edit")).toEqual([{ rev: 7, edit: { kind: "move", at: 2, before: 0 } }]));
  expect(sent("shortcut_run")).toEqual([]);
});

test("a press let go off the button drags nothing", () => {
  render(<ShortcutBar view={view} act={vi.fn()} />);
  const editor = button("Éditeur");
  fireEvent.pointerDown(editor, { button: 0, clientX: 70, pointerId: 1 });
  act(() => void editor.onpointermove?.(new MouseEvent("pointermove", { clientX: 3, buttons: 0 }) as PointerEvent));
  expect(document.querySelector(".sc-mark")).toBeNull();
  expect(editor.onpointermove).toBeNull();
});

test("a snapshot that comes with the menu open does not move its place", async () => {
  const { rerender } = render(<ShortcutBar view={view} act={vi.fn()} />);
  fireEvent.contextMenu(button("Éditeur"));
  rerender(<ShortcutBar view={structuredClone(view)} act={vi.fn()} />);
  fireEvent.click(screen.getByText("Séparateur après"));
  await waitFor(() => expect(sent("shortcut_edit")).toEqual([{ rev: 7, edit: { kind: "add", shortcut: { separator: true }, before: 3 } }]));
});

test("what does not fit goes under « » »", () => {
  expect(fitting([30, 30, 30], 96, 30)).toBe(3);
  expect(fitting([30, 30, 30], 95, 30)).toBe(1);
  expect(fitting([30, 30, 30], 10, 30)).toBe(0);
  expect(fitting([], 0, 30)).toBe(0);
});

const form = (more: Partial<Extract<ShortcutWindow, { kind: "form" }>> = {}) =>
  render(
    <ShortcutWindows
      rev={7}
      view={{
        kind: "form",
        id: 1,
        at: null,
        before: null,
        program: null,
        functions: [
          { action: "multiRename", label: "Renommage multiple", category: "Fichiers", there: true },
          { action: "diskUsage", label: "Utilisation du disque", category: "Fichiers", there: false },
        ],
        ...more,
      }}
    />,
  );
const field = (name: string) => screen.getByRole<HTMLInputElement>("textbox", { name });

test("a program is added: its name follows its path, the command is shown, Entrée adds it", async () => {
  form({ before: 3 });
  expect(document.activeElement).toBe(field("Programme"));
  expect(screen.getByRole("status").textContent).toBe("Choisissez d’abord un programme.");
  fireEvent.keyDown(field("Programme"), { key: "Enter" });
  pick.mockResolvedValue(EDITOR);
  fireEvent.click(button("Parcourir…"));
  await waitFor(() => expect(field("Nom").value).toBe("editeur"));
  await waitFor(() => expect(screen.getByRole("status").textContent).toContain(`"${EDITOR}"`));
  expect(sent("shortcut_edit")).toEqual([]);
  fireEvent.change(field("Nom"), { target: { value: " Éditeur " } });
  await waitFor(() => expect(button("Ajouter").getAttribute("aria-disabled")).toBeNull());
  fireEvent.keyDown(field("Nom"), { key: "Enter" });
  const shortcut = { name: "Éditeur", program: EDITOR, give: "marked" };
  await waitFor(() => expect(sent("shortcut_edit")).toEqual([{ rev: 7, edit: { kind: "add", shortcut, before: 3 } }]));
});

test("a file that is no program is refused; one that cannot run now may be kept", async () => {
  preview = { command: "", off: "Ce fichier n’est pas un programme", valid: false };
  form();
  fireEvent.change(field("Programme"), { target: { value: "C:\\a.txt" } });
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("Ce fichier n’est pas un programme"));
  fireEvent.click(button("Ajouter"));
  preview = { command: "", off: "Il faut deux volets", valid: true };
  fireEvent.change(field("Programme"), { target: { value: EDITOR } });
  await waitFor(() => expect(screen.getByRole("status").textContent).toContain("Il faut deux volets"));
  expect(sent("shortcut_edit")).toEqual([]);
  fireEvent.click(button("Ajouter"));
  await waitFor(() => expect(sent("shortcut_edit")).toHaveLength(1));
});

test("« Autre chose… »: its own line, a word put at the caret", async () => {
  form({ at: 2, program: { name: "Terminal", program: EDITOR, give: "own", line: "-d" } });
  expect(screen.getByRole("dialog", { name: "Modifier le raccourci" })).toBeTruthy();
  field("Sa ligne").setSelectionRange(2, 2);
  fireEvent.click(button("Dossier ouvert"));
  expect(field("Sa ligne").value).toBe("-d {dossier}");
  await waitFor(() => expect(button("Enregistrer").getAttribute("aria-disabled")).toBeNull());
  fireEvent.click(button("Enregistrer"));
  const program = { name: "Terminal", program: EDITOR, give: "own", line: "-d {dossier}" };
  await waitFor(() => expect(sent("shortcut_edit")).toEqual([{ rev: 7, edit: { kind: "set", at: 2, program } }]));
});

test("a function is found and added; one already there is not", async () => {
  form();
  fireEvent.click(button("Fonction de Hold"));
  fireEvent.click(screen.getByText("Renommage multiple"));
  expect(button("Ajouter").getAttribute("aria-disabled")).toBe("true");
  fireEvent.change(field("Chercher une fonction"), { target: { value: "disque" } });
  expect(screen.queryByText("Renommage multiple")).toBeNull();
  fireEvent.click(screen.getByText("Utilisation du disque"));
  fireEvent.click(button("Ajouter"));
  const edit = { kind: "add", shortcut: { function: "diskUsage" }, before: null };
  await waitFor(() => expect(sent("shortcut_edit")).toEqual([{ rev: 7, edit }]));
});

test("« … est introuvable »: find it again, take it out, or leave it", async () => {
  render(<ShortcutWindows rev={7} view={{ kind: "missing", id: 2, at: 5, name: "Disparu", program: EDITOR }} />);
  const box = screen.getByRole("alertdialog", { name: "Disparu est introuvable" });
  expect(document.activeElement).toBe(button("Le retrouver…"));
  fireEvent.click(button("Le retrouver…"));
  fireEvent.click(button("Retirer le raccourci"));
  fireEvent.keyDown(box, { key: "Escape" });
  await waitFor(() => expect(sent("shortcut_close")).toHaveLength(1));
  expect(sent("shortcut_form")).toEqual([{ rev: 7, at: 5, before: null, file: null }]);
  expect(sent("shortcut_edit")).toEqual([{ rev: 7, edit: { kind: "remove", at: 5 } }]);
});
