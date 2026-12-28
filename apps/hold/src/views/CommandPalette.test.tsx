// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { KeyBinding, PaletteView, ShortcutView, TabView } from "../lib/snapshot";
import { CommandPalette } from "./CommandPalette";

afterEach(cleanup);

const view: PaletteView = {
  lines: [
    { action: "refresh", label: "Actualiser", category: "Affichage", keys: "Ctrl R", off: "" },
    { action: "diskUsage", label: "Utilisation du disque", category: "Fichiers", keys: "Ctrl Maj U", off: "" },
    { action: "findDuplicates", label: "Chercher les doublons", category: "Fichiers", keys: "", off: "Ouvrez d’abord l’utilisation du disque" },
  ],
  recent: [1],
  programs: [],
};
const tab: TabView = { ...(fixture.panes[0]!.tab as TabView), path: "D:\\Projets", marked: 0, cursorName: "README.md" };

function open(change: Partial<TabView> = {}) {
  const onRun = vi.fn();
  const onProgram = vi.fn();
  const onClose = vi.fn();
  render(
    <CommandPalette
      view={view}
      keymap={fixture.keymap as KeyBinding[]}
      tab={{ ...tab, ...change }}
      onRun={onRun}
      onProgram={onProgram}
      onClose={onClose}
    />,
  );
  const field = screen.getByRole("combobox");
  const type = (value: string) => fireEvent.change(field, { target: { value } });
  const key = (name: string, more: KeyboardEventInit = {}) => fireEvent.keyDown(field, { key: name, ...more });
  const cursor = () => document.querySelector('[aria-selected="true"]')?.textContent;
  return { onRun, onProgram, onClose, field, type, key, cursor };
}

test("it opens empty, the keyboard in its field, on the last action used; its foot says what the action acts on", () => {
  const { field, cursor } = open();
  expect(document.activeElement).toBe(field);
  expect(field).toHaveProperty("value", "");
  expect(cursor()).toBe("Utilisation du disqueFichiersCtrl Maj U");
  expect(field.getAttribute("aria-activedescendant")).toBe(document.querySelector('[aria-selected="true"]')!.id);
  expect(document.querySelector(".hold-pal-foot")!.textContent).toBe("Sur D:\\Projets · README.md sous le curseur");
  cleanup();
  open({ marked: 3 });
  expect(document.querySelector(".hold-pal-foot")!.textContent).toBe("Sur D:\\Projets · 3 éléments marqués");
  cleanup();
  open({ marked: 1 });
  expect(document.querySelector(".hold-pal-foot")!.textContent).toBe("Sur D:\\Projets · 1 élément marqué");
});

test("↑ ↓ move the cursor and stop at the ends, Entrée runs its action", () => {
  const { key, cursor, onRun } = open();
  key("ArrowUp");
  expect(cursor()).toContain("Utilisation du disque");
  key("ArrowDown");
  expect(cursor()).toBe("ActualiserCtrl R");
  key("PageDown");
  expect(cursor()).toBe("Utilisation du disqueCtrl Maj U");
  key("PageUp");
  key("Enter", { repeat: true });
  expect(onRun).not.toHaveBeenCalled();
  key("Enter");
  expect(onRun.mock.calls).toEqual([["diskUsage"]]);
});

test("what is typed shows in the name, the cursor on the first one; nothing found is said", () => {
  const { type, key, cursor } = open();
  key("ArrowDown");
  type("disq");
  expect(cursor()).toContain("Utilisation du disque");
  expect(document.querySelector(".hold-pal-name b")!.textContent).toBe("disq");
  type("imprimer ");
  expect(screen.getByRole("status").textContent).toBe("Rien trouvéRien ne contient « imprimer ».");
  key("Enter");
});

test("a greyed action says why, and neither Entrée nor a click runs it", () => {
  const { type, key, onRun } = open();
  type("doubl");
  const row = screen.getByRole("option");
  expect(row.getAttribute("aria-disabled")).toBe("true");
  expect(row.querySelector(".hold-pal-cat")!.textContent).toBe("Ouvrez d’abord l’utilisation du disque");
  key("Enter");
  fireEvent.click(row);
  expect(onRun).not.toHaveBeenCalled();
});

test("a click runs an action; Échap, Ctrl K, Ctrl Maj P and a click elsewhere close it", () => {
  const { type, key, onRun, onClose } = open();
  type("actu");
  fireEvent.click(screen.getByRole("option"));
  expect(onRun.mock.calls).toEqual([["refresh"]]);
  expect(onClose).not.toHaveBeenCalled();
  key("Escape");
  key("k", { code: "KeyK", ctrlKey: true });
  key("P", { code: "KeyP", ctrlKey: true, shiftKey: true });
  fireEvent.click(document.querySelector(".hold-pal-layer")!);
  expect(onClose).toHaveBeenCalledTimes(4);
  // (its foot or a heading is not elsewhere)
  fireEvent.click(document.querySelector(".hold-pal-foot")!);
  expect(onClose).toHaveBeenCalledTimes(4);
});

test("a server's folder is said by its address, never by Hold's identifier", () => {
  render(
    <CommandPalette
      view={view}
      keymap={fixture.keymap as KeyBinding[]}
      tab={{ ...tab, path: "<sftp c1>/depot", cursorName: "fichier.txt" }}
      place="sftp://vps-prod/depot"
      onProgram={vi.fn()}
      onRun={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(document.querySelector(".hold-pal-foot")!.textContent).toBe("Sur sftp://vps-prod/depot · fichier.txt sous le curseur");
});

test("a program of the toolbar is found by its name, and runs as a click on the bar", () => {
  const program: ShortcutView = {
    at: 4,
    kind: "program",
    name: "Éditeur",
    does: "Ouvre le dossier du volet actif",
    off: "",
    action: null,
    missing: false,
    icon: null,
  };
  const onProgram = vi.fn();
  render(
    <CommandPalette
      view={{ ...view, programs: [program, { ...program, at: 5, name: "Éditeur distant", off: "Pas sur un serveur" }] }}
      keymap={[]}
      tab={tab}
      onRun={vi.fn()}
      onProgram={onProgram}
      onClose={vi.fn()}
    />,
  );
  expect(screen.queryByText("Éditeur")).toBeNull();
  const field = screen.getByRole("combobox");
  fireEvent.change(field, { target: { value: "edi" } });
  const rows = screen.getAllByRole("option");
  expect(rows.map((row) => row.textContent)).toEqual(["ÉditeurProgramme", "Éditeur distantPas sur un serveur"]);
  fireEvent.keyDown(field, { key: "ArrowDown" });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(onProgram).not.toHaveBeenCalled();
  fireEvent.keyDown(field, { key: "ArrowUp" });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(onProgram).toHaveBeenCalledWith(program);
});
