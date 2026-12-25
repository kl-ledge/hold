// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { MultiRenameView, RenameLineView, RenameMask } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { MultiRenameDialog } = await import("./MultiRenameDialog");

const MASK: RenameMask = {
  name: "[N]",
  ext: "[E]",
  find: "",
  replace: "",
  caseSensitive: false,
  regex: false,
  casing: "same",
  start: 1,
  step: 1,
  digits: 1,
};
const view = (over: Partial<MultiRenameView> = {}): MultiRenameView => ({
  id: 7,
  version: 1,
  mask: MASK,
  title: "Renommer 2 fichiers",
  count: 2,
  refused: 0,
  summary: "2 fichiers changeront de nom. Ctrl Z défait le tout.",
  button: "Renommer 2 fichiers",
  canRename: true,
  ...over,
});
const line = (from: string, to: string, refusal: string | null = null): RenameLineView => ({ from, to, refusal, changes: from !== to });

/** What Rust answers to `multi_rename_lines`, by version; the other commands answer nothing. */
let slices: Record<number, RenameLineView[]> = {};
let version = 1;
beforeEach(() => {
  slices = { 1: [line("a.txt", "b.txt"), line("c.txt", "d.txt")] };
  version = 1;
  invoke.mockReset();
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "multi_rename_lines"
        ? { version, start: args.start, lines: (slices[version] ?? []).slice(args.start, args.start + args.count) }
        : undefined,
    ),
  );
});
afterEach(cleanup);

/** The calls of one command, their arguments. */
const calls = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).map(([, args]) => args as Record<string, unknown>);
const field = (name: string) => screen.getByLabelText(name) as HTMLInputElement;

test("the window: its title, the masks, the name field focused and selected, the lines of the snapshot's version", async () => {
  render(<MultiRenameDialog view={view()} />);
  const dialog = screen.getByRole("dialog", { name: "Renommer 2 fichiers" });
  expect(dialog.getAttribute("aria-modal")).toBe("true");
  expect(field("Nom").value).toBe("[N]");
  expect(field("Extension").value).toBe("[E]");
  expect(document.activeElement).toBe(field("Nom"));
  expect([field("Nom").selectionStart, field("Nom").selectionEnd]).toEqual([0, 3]);
  for (const words of ["[N]nom", "[N1-3]lettres 1 à 3", "[C]compteur", "[P]dossier", "[A]année", "[M]mois", "[J]jour", "[E]extension"])
    expect(screen.getByRole("button", { name: words })).toBeTruthy();
  expect(calls("multi_rename_lines")).toEqual([{ id: 7, start: 0, count: 200 }]);
  await waitFor(() => expect(screen.getAllByRole("row")).toHaveLength(3));
  expect(screen.getAllByRole("row")[1]!.textContent).toBe("a.txt→b.txt");
  expect(screen.getByRole("status").textContent).toBe("2 fichiers changeront de nom. Ctrl Z défait le tout.");
});

test("each field sends the whole mask", async () => {
  render(<MultiRenameDialog view={view()} />);
  fireEvent.change(field("Nom"), { target: { value: "photo [C]" } });
  fireEvent.change(field("Chercher"), { target: { value: "IMG" } });
  fireEvent.change(field("Remplacer par"), { target: { value: "Noël" } });
  fireEvent.change(field("Extension"), { target: { value: "jpg" } });
  await waitFor(() => expect(calls("multi_rename_set")).toHaveLength(4));
  expect(calls("multi_rename_set").at(-1)).toEqual({ id: 7, mask: { ...MASK, name: "photo [C]", find: "IMG", replace: "Noël", ext: "jpg" } });
});

test("the two boxes and « Casse » go into the mask", async () => {
  render(<MultiRenameDialog view={view()} />);
  fireEvent.click(screen.getByLabelText("Expression régulière"));
  fireEvent.click(screen.getByLabelText("Majuscules et minuscules différentes"));
  const casing = screen.getByLabelText("Casse") as HTMLSelectElement;
  expect([...casing.options].map((o) => o.text)).toEqual(["Inchangée", "minuscules", "MAJUSCULES", "Première lettre en majuscule"]);
  fireEvent.change(casing, { target: { value: "upper" } });
  await waitFor(() => expect(calls("multi_rename_set")).toHaveLength(3));
  expect(calls("multi_rename_set").at(-1)).toEqual({ id: 7, mask: { ...MASK, regex: true, caseSensitive: true, casing: "upper" } });
});

test("a mask's button writes at the caret of its field, and [E] in the extension", async () => {
  render(<MultiRenameDialog view={view({ mask: { ...MASK, name: "ab" } })} />);
  field("Nom").setSelectionRange(1, 1);
  fireEvent.click(screen.getByRole("button", { name: "[C]compteur" }));
  expect(field("Nom").value).toBe("a[C]b");
  fireEvent.click(screen.getByRole("button", { name: "[E]extension" }));
  expect(field("Extension").value).toBe("[E][E]");
  await waitFor(() => expect(calls("multi_rename_set")).toHaveLength(2));
  expect(calls("multi_rename_set").at(-1)).toEqual({ id: 7, mask: { ...MASK, name: "a[C]b", ext: "[E][E]" } });
});

test("the counter: a number goes into the mask, anything else stays on screen and is not sent", async () => {
  render(<MultiRenameDialog view={view()} />);
  const start = field("Compteur : départ");
  const digits = field("chiffres");
  fireEvent.change(start, { target: { value: "x" } });
  fireEvent.change(digits, { target: { value: "0" } });
  fireEvent.change(digits, { target: { value: "21" } });
  fireEvent.change(field("pas"), { target: { value: "1.5" } });
  expect(start.value).toBe("x");
  expect(calls("multi_rename_set")).toHaveLength(0);
  fireEvent.change(start, { target: { value: "-3" } });
  fireEvent.change(digits, { target: { value: "3" } });
  await waitFor(() => expect(calls("multi_rename_set")).toHaveLength(2));
  expect(calls("multi_rename_set").at(-1)).toEqual({ id: 7, mask: { ...MASK, start: -3, digits: 3 } });
});

test("a new version asks for the lines again; a slice of an older version is left", async () => {
  const { rerender } = render(<MultiRenameDialog view={view()} />);
  await waitFor(() => expect(screen.getAllByRole("row")[1]!.textContent).toBe("a.txt→b.txt"));
  // the snapshot says 2 while Rust still answers version 1, with other names: that slice is left
  slices[1] = [line("a.txt", "old.txt"), line("c.txt", "old (1).txt")];
  rerender(<MultiRenameDialog view={view({ version: 2 })} />);
  await waitFor(() => expect(calls("multi_rename_lines")).toHaveLength(2));
  await act(() => Promise.resolve());
  expect(screen.getAllByRole("row")[1]!.textContent).toBe("a.txt→b.txt");
  // version 3 answers its own lines: they replace the old ones
  slices[3] = [line("a.txt", "e.txt"), line("c.txt", "f.txt")];
  version = 3;
  rerender(<MultiRenameDialog view={view({ version: 3 })} />);
  await waitFor(() => expect(screen.getAllByRole("row")[1]!.textContent).toBe("a.txt→e.txt"));
  expect(calls("multi_rename_lines").at(-1)).toEqual({ id: 7, start: 0, count: 200 });
  expect(screen.getAllByRole("row")).toHaveLength(3);
});

test("answers back out of order: the older one, come last, does not replace the newer names (review-qa2)", async () => {
  // each ask waits for its answer by hand: version 1's is held while version 2's comes
  const held: ((version: number) => void)[] = [];
  invoke.mockImplementation((cmd: string) =>
    cmd === "multi_rename_lines"
      ? new Promise((resolve) =>
          held.push((v) => resolve({ version: v, start: 0, lines: v === 1 ? [line("a.txt", "v1.txt")] : [line("a.txt", "v2.txt")] })),
        )
      : Promise.resolve(undefined),
  );
  const { rerender } = render(<MultiRenameDialog view={view({ count: 1 })} />);
  rerender(<MultiRenameDialog view={view({ count: 1, version: 2 })} />);
  await waitFor(() => expect(held).toHaveLength(2));
  await act(async () => held[1]!(2));
  expect(screen.getAllByRole("row")[1]!.textContent).toBe("a.txt→v2.txt");
  // (the first ask, sent at version 1, answers version 1 now)
  await act(async () => held[0]!(1));
  expect(screen.getAllByRole("row")[1]!.textContent).toBe("a.txt→v2.txt");
});

test("a refused line says why; the summary is in coral; the button stays greyed and neither it nor Entrée renames", async () => {
  slices[1] = [line("a.txt", "x.txt", "Un autre fichier recevrait ce nom."), line("c.txt", "x.txt", "Un autre fichier recevrait ce nom.")];
  render(<MultiRenameDialog view={view({ refused: 2, canRename: false, summary: "2 noms refusés : rien ne sera renommé tant qu’il en reste." })} />);
  await waitFor(() => expect(screen.getAllByRole("row")).toHaveLength(3));
  const row = screen.getAllByRole("row")[1]!;
  expect(row.className).toContain("is-refused");
  expect(row.textContent).toContain("Un autre fichier recevrait ce nom.");
  expect(screen.getByRole("status").className).toContain("is-refused");
  const button = screen.getByRole("button", { name: "Renommer 2 fichiers" });
  expect(button.getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(button);
  fireEvent.keyDown(field("Nom"), { key: "Enter" });
  await act(() => Promise.resolve());
  expect(calls("multi_rename_confirm")).toHaveLength(0);
});

test("Entrée and the button rename when nothing is refused", async () => {
  render(<MultiRenameDialog view={view()} />);
  expect(screen.getByRole("button", { name: "Renommer 2 fichiers" }).getAttribute("aria-disabled")).toBeNull();
  fireEvent.keyDown(field("Nom"), { key: "Enter" });
  fireEvent.click(screen.getByRole("button", { name: "Renommer 2 fichiers" }));
  await waitFor(() => expect(calls("multi_rename_confirm")).toEqual([{ id: 7 }, { id: 7 }]));
});

test("Échap and « Annuler » close without renaming", async () => {
  render(<MultiRenameDialog view={view()} />);
  fireEvent.keyDown(field("Chercher"), { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  await waitFor(() => expect(calls("multi_rename_cancel")).toEqual([{ id: 7 }, { id: 7 }]));
  expect(calls("multi_rename_confirm")).toHaveLength(0);
});

test("the next slice comes when the list is scrolled near its end", async () => {
  slices[1] = Array.from({ length: 450 }, (_, i) => line(`f${i}.txt`, `g${i}.txt`));
  render(<MultiRenameDialog view={view({ count: 450 })} />);
  await waitFor(() => expect(screen.getAllByRole("row")).toHaveLength(201));
  const list = screen.getByRole("table", { name: "Nouveaux noms" });
  Object.defineProperty(list, "scrollHeight", { value: 5600, configurable: true });
  Object.defineProperty(list, "clientHeight", { value: 250, configurable: true });
  list.scrollTop = 5300;
  fireEvent.scroll(list);
  await waitFor(() => expect(screen.getAllByRole("row")).toHaveLength(401));
  expect(calls("multi_rename_lines").at(-1)).toEqual({ id: 7, start: 200, count: 200 });
  expect(screen.getAllByRole("row")[201]!.textContent).toBe("f200.txt→g200.txt");
});
