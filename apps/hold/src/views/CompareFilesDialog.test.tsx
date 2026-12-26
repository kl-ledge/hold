// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/compare-files.json";
import type { CompareFilesView } from "../lib/snapshot";
import { isCompareFilesLines, isCompareFilesView } from "../lib/snapshotGuards";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { CompareFilesDialog, marked } = await import("./CompareFilesDialog");

const view = (key: keyof typeof fixture) => fixture[key] as CompareFilesView;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_files_lines"
        ? { ...fixture.rows, start: args.start, rows: fixture.rows.rows.slice(args.start, args.start + args.count) }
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
  fireEvent.click(screen.getByRole("button", { name: "Enregistrer à gauche" }));
  expect(calls("compare_files_save")).toEqual([
    { id: 4, side: "left" },
    { id: 4, side: "left" },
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
  // (« Enregistrer » in the question: saved, then closed)
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Enregistrer" }));
  expect(calls("compare_files_save")).toHaveLength(3);
  expect(invoke.mock.calls.map(([c]) => c).slice(-2)).toEqual(["compare_files_save", "compare_files_close"]);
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
  await waitFor(() => expect(calls("compare_files_save")).toEqual([{ id: 4, side: "left" }]));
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
  // (the slice answered is still of version 2: older than the screen's, not shown)
  await waitFor(() => expect(calls("compare_files_lines")).toHaveLength(2));
  expect(screen.queryAllByRole("row")).toHaveLength(0);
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
