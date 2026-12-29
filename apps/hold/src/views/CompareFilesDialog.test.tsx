// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/compare-files.json";
import type { CompareFilesSaved, CompareFilesView } from "../lib/snapshot";
import { isCompareFilesLines, isCompareFilesView } from "../lib/snapshotGuards";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { CompareFilesDialog, marked } = await import("./CompareFilesDialog");

const view = (key: keyof typeof fixture) => fixture[key] as CompareFilesView;

/** What `compare_files_save` answers next (PR 34b), one per call; `saved` once none is left. */
let saves: CompareFilesSaved[] = [];

beforeEach(() => {
  saves = [];
  invoke.mockReset();
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_files_lines"
        ? { ...fixture.rows, start: args.start, rows: fixture.rows.rows.slice(args.start, args.start + args.count) }
        : cmd === "compare_files_save"
          ? (saves.shift() ?? { kind: "saved" })
          : undefined,
    ),
  );
});
afterEach(cleanup);

const calls = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).map(([, args]) => args as Record<string, unknown>);
const rows = () => within(screen.getByRole("table", { name: "Les deux fichiers, ligne à ligne" })).getAllByRole("row");

test("Rust's fixture passes the guards, every state of it", () => {
  for (const key of ["reading", "differences", "ignoring", "same", "notText", "tooBig", "failed"] as const)
    expect(isCompareFilesView(fixture[key]), key).toBe(true);
  expect(isCompareFilesLines(fixture.rows)).toBe(true);
  expect(isCompareFilesView({ ...fixture.differences, state: "other" })).toBe(false);
  expect(isCompareFilesLines({ ...fixture.rows, rows: [{ ...fixture.rows.rows[0], kind: "moved" }] })).toBe(false);
});

test("the two texts: the heads, the counter and where the cursor is, the rows by kind, the current difference", async () => {
  render(<CompareFilesDialog view={view("differences")} />);
  expect(screen.getByRole("dialog", { name: "Comparer les fichiers : logo.svg" })).toBeTruthy();
  const { left, right } = fixture.differences;
  expect(screen.getByTitle(left.path).nextSibling?.textContent).toBe(`${left.size} · ${left.date} · UTF-8 avec BOM · LF`);
  expect(screen.getByTitle(right.path).nextSibling?.textContent).toBe(`${right.size} · ${right.date} · UTF-8 · LF · lecture seule`);
  expect(document.querySelector(".hold-cmpf-count")?.textContent).toBe("2 différencesDifférence 2 sur 2");
  expect(screen.getByRole("note").textContent).toBe(
    "« logo.svg », à droite, est en lecture seule (attribut de Windows) : il se compare, il ne se modifie pas. Les flèches vers lui sont retirées.",
  );
  await waitFor(() => expect(rows()).toHaveLength(6));
  expect(calls("compare_files_lines")[0]).toEqual({ id: 4, start: 0, count: 200 });
  expect(rows().map((r) => r.className)).toEqual([
    "hold-cmpf-row is-same",
    "hold-cmpf-row is-mod",
    "hold-cmpf-row is-mod",
    "hold-cmpf-row is-same",
    "hold-cmpf-row is-mod is-current",
    "hold-cmpf-row is-same",
  ]);
  // (the changed part marked; the number of each side)
  expect(rows()[1]!.querySelectorAll("mark")[0]?.textContent).toBe('fill="#c8553d"/>');
  // (a difference's first row carries its arrow; the right is read only: ← alone)
  expect(rows()[4]!.textContent).toBe("5  <g/>←5  <g/> ");
  expect(rows().map((r) => r.querySelector(".hold-cmpf-g")?.textContent)).toEqual(["", "←", "", "", "←", ""]);
  expect(rows()[4]!.querySelector("mark")?.textContent).toBe(" ");
});

test("the bar: Suivante, Précédente, Alt ↓ and Alt ↑, Ignorer les espaces; Échap and Fermer close", async () => {
  render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  fireEvent.click(screen.getByRole("button", { name: "↓ Suivante" }));
  fireEvent.click(screen.getByRole("button", { name: "↑ Précédente" }));
  const text = screen.getByRole("table");
  expect(document.activeElement).toBe(text);
  fireEvent.keyDown(text, { key: "ArrowDown", altKey: true });
  fireEvent.keyDown(text, { key: "ArrowUp", altKey: true });
  expect(invoke.mock.calls.map(([c]) => c).filter((c) => c !== "compare_files_lines")).toEqual([
    "compare_files_next",
    "compare_files_prev",
    "compare_files_next",
    "compare_files_prev",
  ]);
  fireEvent.click(screen.getByLabelText("Ignorer les espaces et fins de ligne"));
  expect(calls("compare_files_ignore_spaces")).toEqual([{ id: 4, on: true }]);
  fireEvent.keyDown(text, { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(calls("compare_files_close")).toEqual([{ id: 4 }, { id: 4 }]);
});

test("taking a block: the arrows and Alt ← Alt →, never toward a side read only; Ctrl Z and Ctrl Y", async () => {
  render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  expect(screen.queryByRole("button", { name: "→" })).toBeNull();
  // (the right is read only: « Enregistrer » is the left's from the opening)
  expect(screen.getByRole("button", { name: "Enregistrer à gauche" })).toBeTruthy();
  fireEvent.click(within(rows()[1]!).getByRole("button", { name: "←" }));
  const text = screen.getByRole("table");
  // (Alt ←: the current difference, the second; Alt →: toward the right, read only, nothing)
  fireEvent.keyDown(text, { key: "ArrowLeft", altKey: true });
  fireEvent.keyDown(text, { key: "ArrowRight", altKey: true });
  expect(calls("compare_files_take")).toEqual([
    { id: 4, diff: 0, toward: "left" },
    { id: 4, diff: 1, toward: "left" },
  ]);
  fireEvent.keyDown(text, { key: "z", ctrlKey: true });
  fireEvent.keyDown(text, { key: "Y", ctrlKey: true });
  expect(calls("compare_files_undo")).toEqual([{ id: 4 }]);
  expect(calls("compare_files_redo")).toEqual([{ id: 4 }]);
  // (nothing changed: « Enregistrer » is greyed and Ctrl S does nothing; « Copier vers… » can go)
  const saveButton = screen.getByRole("button", { name: "Enregistrer à gauche" });
  expect(saveButton.getAttribute("aria-disabled")).toBe("true");
  fireEvent.keyDown(text, { key: "s", ctrlKey: true });
  fireEvent.click(saveButton);
  expect(calls("compare_files_save")).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Copier vers la gauche" }));
  expect(calls("compare_files_copy_to")).toEqual([{ id: 4, side: "left" }]);
});

test("a side changed: « ● modifié », Enregistrer and Ctrl S on it, « Copier vers… » greyed, the question before closing", async () => {
  const changed = { ...view("differences"), left: { ...view("differences").left, modified: true } };
  render(<CompareFilesDialog view={changed} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  expect(screen.getByTitle(changed.left.path).nextSibling?.textContent).toMatch(/^● modifié · /);
  const text = screen.getByRole("table");
  fireEvent.keyDown(text, { key: "s", ctrlKey: true });
  // (a save under way: a second one waits for its answer, never two at once)
  fireEvent.click(screen.getByRole("button", { name: "Enregistrer à gauche" }));
  await waitFor(() => expect(calls("compare_files_save")).toHaveLength(1));
  await waitFor(() => expect(document.querySelector(".hold-cmpf-ro[role=alert]")).toBeNull());
  await new Promise((r) => setTimeout(r));
  fireEvent.click(screen.getByRole("button", { name: "Enregistrer à gauche" }));
  await waitFor(() => expect(calls("compare_files_save")).toHaveLength(2));
  expect(calls("compare_files_save")).toEqual([
    { id: 4, side: "left", force: false },
    { id: 4, side: "left", force: false },
  ]);
  const copyLeft = screen.getByRole("button", { name: "Copier vers la gauche" });
  expect(copyLeft.getAttribute("aria-disabled")).toBe("true");
  expect(copyLeft.title).toBe("Enregistrez ou annulez d’abord vos changements");
  fireEvent.click(copyLeft);
  expect(calls("compare_files_copy_to")).toEqual([]);
  // (Échap: the question, not the closing; « Annuler » goes back to the screen)
  fireEvent.keyDown(text, { key: "Escape" });
  const ask = screen.getByRole("alertdialog", { name: "Enregistrer les changements ?" });
  expect(ask.querySelector("p")?.textContent).toBe("« logo.svg », à gauche, a des changements qui ne sont pas enregistrés.");
  expect(calls("compare_files_close")).toEqual([]);
  fireEvent.click(within(ask).getByRole("button", { name: "Annuler" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  // (« Fermer »: the question again; « Ne pas enregistrer » closes without saving)
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Ne pas enregistrer" }));
  expect(calls("compare_files_close")).toEqual([{ id: 4 }]);
  expect(calls("compare_files_save")).toHaveLength(2);
  // (« Enregistrer » in the question: saved, then closed once Rust says it is)
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Enregistrer" }));
  await waitFor(() => expect(calls("compare_files_save")).toHaveLength(3));
  await waitFor(() => expect(invoke.mock.calls.map(([c]) => c).slice(-2)).toEqual(["compare_files_save", "compare_files_close"]));
});

/** Types `text` in the left side of row `i`, as the browser does: the cell's text changes, then `input`. */
const typeLeft = (i: number, text: string) => {
  const cell = rows()[i]!.querySelector<HTMLElement>('[data-edit$=":left"]')!;
  cell.textContent = text;
  fireEvent.input(cell);
  return cell;
};
/** The left side, whole, with row `i` typed in. */
const leftWith = (i: number, text: string) => fixture.rows.rows.flatMap((row, j) => (j === i ? [text] : row.left ? [row.left.text] : [])).join("\n");

test("typing: only a side not read only is typed in; 400 ms after the last key, the side is sent whole", async () => {
  render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  expect(document.querySelectorAll('[data-edit$=":right"]')).toHaveLength(0);
  expect(document.querySelectorAll('[data-edit$=":left"]')).toHaveLength(fixture.rows.rows.filter((r) => r.left).length);
  const cell = typeLeft(1, "<path/>");
  typeLeft(1, "<path d/>");
  // (not at once: after the pause, once)
  expect(calls("compare_files_edit")).toEqual([]);
  await waitFor(() => expect(calls("compare_files_edit")).toEqual([{ id: 4, side: "left", text: leftWith(1, "<path d/>") }]));
  // (in a side, Entrée breaks the line and the WebView's keys do nothing; Échap still leaves)
  expect(fireEvent.keyDown(cell, { key: "Enter" })).toBe(true);
  expect(fireEvent.keyDown(cell, { key: "F5" })).toBe(false);
  expect(fireEvent.keyDown(cell, { key: "r", ctrlKey: true })).toBe(false);
  expect(fireEvent.keyDown(cell, { key: "c", ctrlKey: true })).toBe(true);
  expect(calls("compare_files_close")).toEqual([]);
  fireEvent.keyDown(cell, { key: "Escape" });
  expect(calls("compare_files_close")).toEqual([{ id: 4 }]);
});

test("typing, then Ctrl S, Ctrl Z or Échap at once: what was typed is sent first", async () => {
  render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  const cell = typeLeft(4, "<g>");
  fireEvent.keyDown(cell, { key: "s", ctrlKey: true });
  await waitFor(() => expect(calls("compare_files_save")).toEqual([{ id: 4, side: "left", force: false }]));
  const order = () => invoke.mock.calls.map(([c]) => c).filter((c) => c !== "compare_files_lines");
  expect(order()).toEqual(["compare_files_edit", "compare_files_save"]);
  typeLeft(4, "<g/>");
  fireEvent.keyDown(cell, { key: "z", ctrlKey: true });
  await waitFor(() => expect(order().slice(-2)).toEqual(["compare_files_edit", "compare_files_undo"]));
  // (Échap with something typed: sent, and the question; nothing closed)
  typeLeft(4, "<g />");
  fireEvent.keyDown(cell, { key: "Escape" });
  expect(screen.getByRole("alertdialog", { name: "Enregistrer les changements ?" })).toBeTruthy();
  await waitFor(() => expect(calls("compare_files_edit")).toHaveLength(3));
  expect(calls("compare_files_close")).toEqual([]);
});

test("typing with rows not read yet: they are asked first, the side is sent whole", async () => {
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_files_lines"
        ? {
            ...fixture.rows,
            start: args.start,
            rows: fixture.rows.rows.slice(args.start, Math.min(args.start + args.count, args.start === 0 ? 5 : 6)),
          }
        : undefined,
    ),
  );
  render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(5));
  typeLeft(1, "<path/>");
  await waitFor(() => expect(calls("compare_files_edit")).toEqual([{ id: 4, side: "left", text: leftWith(1, "<path/>") }]));
  expect(calls("compare_files_lines").at(-1)).toEqual({ id: 4, start: 5, count: 1 });
});

test("a new version draws the rows again: what was typed since is put back", async () => {
  const { rerender } = render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_files_lines"
        ? { ...fixture.rows, version: 3, start: args.start, rows: fixture.rows.rows.slice(args.start, args.start + args.count) }
        : undefined,
    ),
  );
  typeLeft(1, "<still typing");
  rerender(<CompareFilesDialog view={{ ...view("differences"), version: 3 }} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  expect(rows()[1]!.querySelector('[data-edit$=":left"]')?.textContent).toBe("<still typing");
});

/** Both sides « modifié », the right not read only. */
const bothChanged = () => {
  const d = view("differences");
  return { ...d, left: { ...d.left, modified: true }, right: { ...d.right, readOnly: false, modified: true } };
};

test("both sides changed: the question names both, « Enregistrer » saves each, and closes once both are saved (review-qa, M1)", async () => {
  render(<CompareFilesDialog view={bothChanged()} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  fireEvent.keyDown(screen.getByRole("table"), { key: "Escape" });
  const ask = screen.getByRole("alertdialog", { name: "Enregistrer les changements ?" });
  expect(ask.querySelector("p")?.textContent).toBe("« logo.svg » a des changements qui ne sont pas enregistrés, à gauche et à droite.");
  fireEvent.click(within(ask).getByRole("button", { name: "Enregistrer" }));
  await waitFor(() => expect(calls("compare_files_close")).toEqual([{ id: 4 }]));
  expect(calls("compare_files_save")).toEqual([
    { id: 4, side: "left", force: false },
    { id: 4, side: "right", force: false },
  ]);
  cleanup();
  // (two names: each with its side)
  const named = bothChanged();
  render(<CompareFilesDialog view={{ ...named, right: { ...named.right, name: "logo-v2.svg" } }} />);
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(screen.getByRole("alertdialog").querySelector("p")?.textContent).toBe(
    "« logo.svg », à gauche, et « logo-v2.svg », à droite, ont des changements qui ne sont pas enregistrés.",
  );
});

test("a refused save is said, the screen stays with its changes; the second side is not tried (review-qa, M3)", async () => {
  saves = [{ kind: "refused", reason: "Windows refuse l'accès à « logo.svg »." }];
  render(<CompareFilesDialog view={bothChanged()} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Enregistrer" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("Enregistrement impossible : Windows refuse l'accès à « logo.svg »."));
  expect(calls("compare_files_save")).toEqual([{ id: 4, side: "left", force: false }]);
  expect(calls("compare_files_close")).toEqual([]);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  // (the next try clears it)
  fireEvent.keyDown(screen.getByRole("table"), { key: "s", ctrlKey: true });
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});

test("changed on the disk: the question of scene 40, nothing in front; « Enregistrer quand même » forces, then closes (M3)", async () => {
  saves = [{ kind: "changedOnDisk", at: "10:42" }];
  render(<CompareFilesDialog view={bothChanged()} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Enregistrer" }));
  const disk = await screen.findByRole("alertdialog", { name: "« logo.svg » a changé sur le disque" });
  expect(disk.querySelector("p")?.textContent).toBe(
    "À gauche, le fichier a été modifié à 10:42 par un autre programme, après l’ouverture de cet écran. L’enregistrer remplacerait ce changement ; l’ancienne version irait à la corbeille.",
  );
  expect([...disk.querySelectorAll("button")].map((b) => [b.textContent, b.className])).toEqual([
    ["Annuler", "hold-modal-button is-left"],
    ["Recharger le fichier", "hold-modal-button"],
    ["Enregistrer quand même", "hold-modal-button"],
  ]);
  expect(calls("compare_files_close")).toEqual([]);
  fireEvent.click(within(disk).getByRole("button", { name: "Enregistrer quand même" }));
  await waitFor(() => expect(calls("compare_files_close")).toEqual([{ id: 4 }]));
  expect(calls("compare_files_save")).toEqual([
    { id: 4, side: "left", force: false },
    { id: 4, side: "left", force: true },
    { id: 4, side: "right", force: false },
  ]);
});

test("changed on the disk: « Recharger le fichier » reloads that side, saves the other, and the screen stays; Annuler, Échap", async () => {
  saves = [{ kind: "changedOnDisk", at: "25/12/2026 10:42" }];
  render(<CompareFilesDialog view={bothChanged()} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Enregistrer" }));
  const disk = await screen.findByRole("alertdialog", { name: "« logo.svg » a changé sur le disque" });
  // (another day: « le 25/12/2026 à 10:42 »)
  expect(disk.querySelector("p")?.textContent).toMatch(/^À gauche, le fichier a été modifié le 25\/12\/2026 à 10:42 par un autre programme/);
  fireEvent.click(within(disk).getByRole("button", { name: "Recharger le fichier" }));
  await waitFor(() => expect(calls("compare_files_save")).toHaveLength(2));
  expect(calls("compare_files_reload")).toEqual([{ id: 4, side: "left" }]);
  expect(calls("compare_files_save")[1]).toEqual({ id: 4, side: "right", force: false });
  expect(calls("compare_files_close")).toEqual([]);
  // (Ctrl S again, changed on the disk again: Échap is « Annuler », nothing saved, nothing closed)
  saves = [{ kind: "changedOnDisk", at: "10:42" }];
  fireEvent.keyDown(screen.getByRole("table"), { key: "s", ctrlKey: true });
  const again = await screen.findByRole("alertdialog");
  fireEvent.keyDown(within(again).getByRole("button", { name: "Annuler" }), { key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(calls("compare_files_save")).toHaveLength(3);
  expect(calls("compare_files_close")).toEqual([]);
});

test("a drive without a recycle bin (decision 242): asked, « Enregistrer quand même » forces; Ctrl S does not close", async () => {
  saves = [{ kind: "noRecycleBin" }];
  const changed = { ...view("differences"), left: { ...view("differences").left, modified: true } };
  render(<CompareFilesDialog view={changed} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  fireEvent.keyDown(screen.getByRole("table"), { key: "s", ctrlKey: true });
  const ask = await screen.findByRole("alertdialog", { name: "Enregistrer « logo.svg » ?" });
  expect(ask.querySelector("p")?.textContent).toBe(
    "Ce lecteur n’a pas de corbeille : l’ancienne version de « logo.svg », à gauche, sera remplacée pour de bon.",
  );
  expect([...ask.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Annuler", "Enregistrer quand même"]);
  fireEvent.click(within(ask).getByRole("button", { name: "Enregistrer quand même" }));
  await waitFor(() => expect(calls("compare_files_save")).toHaveLength(2));
  expect(calls("compare_files_save")[1]).toEqual({ id: 4, side: "left", force: true });
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(calls("compare_files_close")).toEqual([]);
});

test("typing on through a recount (Entrée, then a key before the new rows): the text sent is the one on screen (review-qa, M2)", async () => {
  const { rerender } = render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  typeLeft(1, "A\nB");
  await waitFor(() => expect(calls("compare_files_edit")).toHaveLength(1));
  const cell = typeLeft(1, "A\nBC");
  // (Rust's recount of « A\nB »: row 1 is « A », a new row « B » on the left alone; the others move down)
  const r = fixture.rows.rows;
  const v3 = [
    r[0],
    { ...r[1], left: { ...r[1]!.left!, text: "A", changed: [] } },
    { kind: "left", left: { number: 3, text: "B", changed: [] }, right: null, diff: 0 },
    ...r.slice(2).map((row) => ({ ...row, left: row.left && { ...row.left, number: row.left.number + 1 } })),
  ];
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_files_lines"
        ? { version: 3, start: args.start, total: v3.length, rows: v3.slice(args.start, args.start + args.count) }
        : undefined,
    ),
  );
  rerender(<CompareFilesDialog view={{ ...view("differences"), version: 3 }} />);
  // (the recount's rows wait: the text on screen stays, and goes whole)
  await waitFor(() => expect(calls("compare_files_edit")).toHaveLength(2));
  expect(rows()[1]!.querySelector('[data-edit$=":left"]')).toBe(cell);
  const want = ['<svg width="64" height="64">', "A", "BC", ...r.slice(2).flatMap((row) => (row.left ? [row.left.text] : []))].join("\n");
  expect(calls("compare_files_edit")[1]!.text).toBe(want);
});

test("a second sending Rust finds unchanged: the recount's rows left while typing are asked again (review-qa, m1)", async () => {
  const { rerender } = render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  typeLeft(1, "X");
  await waitFor(() => expect(calls("compare_files_edit")).toHaveLength(1));
  // (a key and its undoing before the recount's rows: the text on screen is the one already sent)
  typeLeft(1, "X");
  const r = fixture.rows.rows;
  const v3 = [r[0], { ...r[1], left: { ...r[1]!.left!, text: "X", changed: [] } }, ...r.slice(2)];
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_files_lines"
        ? { version: 3, start: args.start, total: v3.length, rows: v3.slice(args.start, args.start + args.count) }
        : undefined,
    ),
  );
  rerender(<CompareFilesDialog view={{ ...view("differences"), version: 3 }} />);
  // (the second sending: the same text; Rust's `compare_files_change` returns without a new version)
  await waitFor(() => expect(calls("compare_files_edit")).toHaveLength(2));
  await waitFor(() => expect(document.querySelectorAll(".hold-cmpf-take").length).toBeGreaterThan(0));
  expect(rows()[1]!.querySelector('[data-edit$=":left"]')?.textContent).toBe("X");
});

test("« Enregistrer » in the question right after Échap: the edit goes first, then the save", async () => {
  render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  const cell = typeLeft(4, "<g>");
  fireEvent.keyDown(cell, { key: "Escape" });
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Enregistrer" }));
  await waitFor(() => expect(calls("compare_files_close")).toEqual([{ id: 4 }]));
  expect(invoke.mock.calls.map(([c]) => c).filter((c) => c !== "compare_files_lines")).toEqual([
    "compare_files_edit",
    "compare_files_save",
    "compare_files_close",
  ]);
});

test("the caret goes back to its place in the whole side once the next version is drawn", async () => {
  const { rerender } = render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  // (the caret in row 3's left, at 5: once the recount splits a row before it in two, the same place is in row 4)
  const r = fixture.rows.rows;
  const cell = rows()[3]!.querySelector<HTMLElement>('[data-edit$=":left"]')!;
  // (jsdom gives the focus to a contenteditable only with a tabindex; the WebView without)
  cell.tabIndex = -1;
  cell.focus();
  const range = document.createRange();
  range.setStart(cell.firstChild!, 5);
  range.collapse(true);
  document.getSelection()!.removeAllRanges();
  document.getSelection()!.addRange(range);
  const v3 = [
    r[0],
    { kind: "left", left: { number: 2, text: r[1]!.left!.text, changed: [] }, right: null, diff: 0 },
    { ...r[1], left: null },
    ...r.slice(2),
  ];
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_files_lines"
        ? { version: 3, start: args.start, total: v3.length, rows: v3.slice(args.start, args.start + args.count) }
        : undefined,
    ),
  );
  rerender(<CompareFilesDialog view={{ ...view("differences"), version: 3 }} />);
  await waitFor(() => expect(rows()).toHaveLength(7));
  const now = rows()[4]!.querySelector<HTMLElement>('[data-edit$=":left"]')!;
  expect(now.textContent).toBe("  <title>Logo</title>");
  expect(now.contains(document.getSelection()!.anchorNode)).toBe(true);
  expect(document.getSelection()!.anchorOffset).toBe(5);
});

test("spaces ignored: the count in bold, what is ignored and the place after it", () => {
  render(<CompareFilesDialog view={view("ignoring")} />);
  const count = document.querySelector(".hold-cmpf-count")!;
  expect(count.querySelector("b")?.textContent).toBe("1 différence");
  expect([...count.querySelectorAll("small")].map((s) => s.textContent)).toEqual(["1 d'espaces ignorée", "Différence 1 sur 1"]);
  expect((screen.getByLabelText("Ignorer les espaces et fins de ligne") as HTMLInputElement).checked).toBe(true);
});

test("the verdict alone: the same bytes, not text, too big, a file not read; no rows asked", () => {
  const { unmount } = render(<CompareFilesDialog view={view("same")} />);
  expect(screen.getByRole("status").textContent).toBe("Les deux fichiers ont le même contenu, octet pour octet.");
  expect(screen.getByText("Rien à copier.")).toBeTruthy();
  unmount();
  render(<CompareFilesDialog view={view("tooBig")} />);
  const verdict = screen.getByRole("status");
  expect(within(verdict).getByText("Différents")).toBeTruthy();
  expect(verdict.querySelector("p")?.textContent).toBe("Trop gros pour la vue ligne à ligne (plus de 16 Mo) : le verdict seul.");
  expect([...verdict.querySelectorAll(".hold-cmpf-facts > span")].map((s) => s.textContent)).toEqual([
    "",
    "Gauche",
    "Droite",
    "Taille",
    fixture.tooBig.left.size,
    fixture.tooBig.right.size,
    "Modifié",
    fixture.tooBig.left.date,
    fixture.tooBig.right.date,
    "Premier octet qui diffère",
    fixture.tooBig.verdict.firstDifference.split(" : ")[1],
    "",
  ]);
  expect(fixture.tooBig.verdict.firstDifference.split(" : ")[1]).toMatch(/^à la position 1.042$/);
  // (from « Comparer les dossiers », two files that differ: « Copier vers… » and its note; no « Enregistrer »)
  expect(
    screen.getByText(
      "Rien à modifier : ce fichier se compare, il ne s’ouvre pas en texte. « Copier vers… » copie le fichier entier à la synchronisation.",
    ),
  ).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Copier vers la droite" }));
  expect(calls("compare_files_copy_to")).toEqual([{ id: fixture.tooBig.id, side: "right" }]);
  expect(screen.queryByRole("button", { name: /^Enregistrer/ })).toBeNull();
  cleanup();
  render(<CompareFilesDialog view={{ ...view("tooBig"), fromCompare: false }} />);
  expect(screen.getByText("Rien à modifier : ce fichier se compare, il ne s’ouvre pas en texte.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^Copier/ })).toBeNull();
  cleanup();
  render(<CompareFilesDialog view={view("failed")} />);
  expect(screen.getByRole("status").textContent).toBe("Lecture impossible : le fichier est utilisé par un autre programme.");
  expect(screen.queryByRole("button", { name: "↓ Suivante" })).toBeNull();
  expect(calls("compare_files_lines")).toEqual([]);
});

test("while reading: the heads, then after 300 ms a status, no bar", async () => {
  render(<CompareFilesDialog view={view("reading")} />);
  // (not at once: no flash on a quick opening)
  expect(screen.queryByRole("status")).toBeNull();
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("Lecture des deux fichiers…"));
  expect(screen.queryByRole("table")).toBeNull();
});

test("a new version asks the rows again; an older slice never replaces newer rows", async () => {
  const { rerender } = render(<CompareFilesDialog view={view("differences")} />);
  await waitFor(() => expect(rows()).toHaveLength(6));
  rerender(<CompareFilesDialog view={{ ...view("differences"), version: 3 }} />);
  // (the slice answered is still of version 2: older than the screen's; the rows on screen stay, without their arrows)
  await waitFor(() => expect(calls("compare_files_lines")).toHaveLength(2));
  expect(rows()).toHaveLength(6);
  expect(screen.queryAllByRole("button", { name: "←" })).toHaveLength(0);
});

test("marked: the changed parts in UTF-16 units, overlapping or empty ones left", () => {
  const pieces = marked({
    number: 1,
    text: "a😀bc",
    changed: [
      [1, 3],
      [2, 4],
      [4, 4],
    ],
  });
  render(<div data-testid="m">{pieces}</div>);
  const m = screen.getByTestId("m");
  expect(m.textContent).toBe("a😀bc");
  expect([...m.querySelectorAll("mark")].map((x) => x.textContent)).toEqual(["😀"]);
});

test("marked: a changed blank shows « · » or « ⇥ », its text the real character", () => {
  render(
    <div data-testid="m">
      {marked({
        number: 1,
        text: "a \tb c d",
        changed: [
          [1, 3],
          [4, 7],
        ],
      })}
    </div>,
  );
  const m = screen.getByTestId("m");
  expect(m.textContent).toBe("a \tb c d");
  // (a part of blanks alone shows them; « c d », changed words, keeps its space plain)
  expect([...m.querySelectorAll(".hold-cmpf-blank")].map((x) => [x.textContent, x.getAttribute("data-blank")])).toEqual([
    [" ", "·"],
    ["\t", "⇥"],
  ]);
  expect(m.querySelectorAll("mark")[1]?.textContent).toBe(" c ");
});

test("a file on a server: said in its head, its note, no arrow toward it, the other side saved alone", async () => {
  const base = view("differences");
  const served: CompareFilesView = {
    ...base,
    right: { ...base.right, path: "s3://sauvegardes/site/logo.svg", onServer: true, readOnly: true },
    fromCompare: false,
    serverNote: "« logo.svg », à droite, est sur sauvegardes : il se compare, il ne se modifie pas. Les flèches vers lui sont retirées.",
  };
  expect(isCompareFilesView(served)).toBe(true);
  render(<CompareFilesDialog view={served} />);
  expect(screen.getByTitle(served.right.path).nextSibling?.textContent).toContain("· sur un serveur");
  expect(screen.getByRole("note").textContent).toBe(served.serverNote);
  await waitFor(() => expect(rows()).toHaveLength(6));
  expect(screen.queryByTitle("Reprendre à droite (Alt →)")).toBeNull();
  expect(screen.getByRole("button", { name: "Enregistrer à gauche" })).toBeTruthy();
  expect(screen.getByText(/dans le fichier du disque/)).toBeTruthy();
});

test("while a file is downloaded: how far it is, and « Annuler »", () => {
  const download = { text: "Téléchargement depuis sauvegardes…", amount: "6,1 Mo sur 9,4 Mo", done: 61, total: 94 };
  const reading = { ...view("reading"), download };
  expect(isCompareFilesView(reading)).toBe(true);
  render(<CompareFilesDialog view={reading} />);
  expect(screen.getByText(download.amount)).toBeTruthy();
  expect(screen.getByRole("progressbar", { name: download.text }).getAttribute("value")).toBe("61");
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(calls("compare_files_close")).toEqual([{ id: reading.id }]);
});
