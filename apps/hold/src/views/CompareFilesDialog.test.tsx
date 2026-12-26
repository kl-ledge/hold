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
  expect(rows()[4]!.textContent).toBe("5  <g/>5  <g/> ");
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
  expect(screen.getByText("Rien à modifier : ce fichier se compare, il ne s’ouvre pas en texte.")).toBeTruthy();
  cleanup();
  render(<CompareFilesDialog view={view("failed")} />);
  expect(screen.getByRole("status").textContent).toBe("Lecture impossible : le fichier est utilisé par un autre programme.");
  expect(screen.queryByRole("button", { name: "↓ Suivante" })).toBeNull();
  expect(calls("compare_files_lines")).toEqual([]);
});

test("while reading: the heads and a status, no bar", () => {
  render(<CompareFilesDialog view={view("reading")} />);
  expect(screen.getByRole("status").textContent).toBe("Lecture des deux fichiers…");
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
