// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { CompareLineView, CompareSideView, CompareView, Sign, SyncConfirmView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { CompareDialog } = await import("./CompareDialog");

const view = (over: Partial<CompareView> = {}): CompareView => ({
  id: 4,
  version: 1,
  left: "D:\\Documents\\Association",
  right: "E:\\Sauvegarde\\Association",
  options: { subfolders: true, contents: false, ignoreDate: false, asymmetric: false },
  filters: { right: true, left: true, differs: true, equal: false, bin: true, bothSides: true, oneSide: true },
  counts: { right: 2, left: 1, differs: 1, equal: 1, bin: 0 },
  shown: 3,
  note: "2 copies vers la droite (470 Ko), 1 vers la gauche (18,4 Ko). Rien n’est supprimé.",
  busy: null,
  canSync: true,
  alert: null,
  end: { stopped: false, unreadable: 0, linksNotEntered: 0, tooDeep: 0 },
  endNote: null,
  said: null,
  confirm: null,
  info: [],
  download: null,
  ...over,
});
const side = (name: string, size: string, date = "24/12/2026 16:40"): CompareSideView => ({ name, dir: false, size, date });
const line = (index: number, over: Partial<CompareLineView> = {}): CompareLineView => ({
  index,
  folder: "",
  left: side(`f${index}.txt`, "1 Ko"),
  right: side(`f${index}.txt`, "2 Ko"),
  base: "right",
  way: "right",
  held: false,
  why: null,
  fixed: false,
  ...over,
});

/** What Rust answers to `compare_lines`, by version; the other commands answer nothing. */
let slices: Record<number, CompareLineView[]> = {};
let version = 1;
beforeEach(() => {
  slices = {
    1: [
      line(0),
      line(2, { left: null, base: "left", way: "left" }),
      line(5, { folder: "Photos", base: "differs", way: "differs", why: "contenu différent" }),
    ],
  };
  version = 1;
  invoke.mockReset();
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    Promise.resolve(
      cmd === "compare_lines"
        ? {
            version,
            start: args.start,
            total: (slices[version] ?? []).length,
            lines: (slices[version] ?? []).slice(args.start, args.start + args.count),
          }
        : undefined,
    ),
  );
});
afterEach(cleanup);

/** The calls of one command, their arguments. */
const calls = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).map(([, args]) => args as Record<string, unknown>);
const rows = () => screen.getAllByRole("row");
const cells = (row: HTMLElement) =>
  within(row)
    .getAllByRole("cell")
    .map((c) => c.textContent);

test("the window: the two folders, the options, the filters with their counts, the list focused, the bilan", async () => {
  render(<CompareDialog view={view()} />);
  expect(screen.getByRole("dialog", { name: "Comparer les dossiers" }).getAttribute("aria-modal")).toBe("true");
  expect((screen.getByLabelText("Dossier de gauche") as HTMLInputElement).value).toBe("D:\\Documents\\Association");
  expect((screen.getByLabelText("Dossier de droite") as HTMLInputElement).value).toBe("E:\\Sauvegarde\\Association");
  expect((screen.getByLabelText("Sous-dossiers") as HTMLInputElement).checked).toBe(true);
  expect((screen.getByLabelText("Par contenu (plus lent)") as HTMLInputElement).checked).toBe(false);
  expect((screen.getByLabelText("Asymétrique : à droite, supprimer ce qui manque à gauche") as HTMLInputElement).checked).toBe(false);
  const filters = within(screen.getByRole("group", { name: "Lignes montrées" })).getAllByRole("button");
  // (× only with « Asymétrique »)
  expect(filters.map((b) => [b.textContent, b.getAttribute("aria-pressed")])).toEqual([
    ["→ 2", "true"],
    ["← 1", "true"],
    ["≠ 1", "true"],
    ["= 1", "false"],
    ["Des deux côtés", "true"],
    ["D’un seul côté", "true"],
  ]);
  expect(document.activeElement).toBe(screen.getByRole("table", { name: "Comparaison" }));
  expect(calls("compare_lines")).toEqual([{ id: 4, start: 0, count: 200 }]);
  expect(screen.getByRole("status").textContent).toBe("2 copies vers la droite (470 Ko), 1 vers la gauche (18,4 Ko). Rien n’est supprimé.");
  expect(screen.queryByRole("button", { name: "Arrêter" })).toBeNull();
});

test("a line: the two sides face to face around the sign, a dash where one is missing, a folder's heading, the reason", async () => {
  render(<CompareDialog view={view()} />);
  await waitFor(() => expect(rows()).toHaveLength(5));
  expect(cells(rows()[1]!)).toEqual(["f0.txt", "1 Ko", "24/12/2026 16:40", "→", "24/12/2026 16:40", "2 Ko", "f0.txt"]);
  expect(cells(rows()[2]!)).toEqual(["—", "—", "—", "←", "24/12/2026 16:40", "2 Ko", "f2.txt"]);
  expect(cells(rows()[3]!)).toEqual(["Photos\\", "Photos\\"]);
  expect(cells(rows()[4]!)[0]).toBe("f5.txtcontenu différent");
  expect(within(rows()[4]!).getByRole("button").getAttribute("title")).toBe("Différents : cliquez pour choisir un sens");
  expect(within(rows()[1]!).getByRole("button").className).toBe("hold-cmp-way is-copy");
  expect(within(rows()[4]!).getByRole("button").className).toBe("hold-cmp-way is-doubt");
});

test("a click on a sign turns its way by the line's index; a fixed line's sign is greyed and says why", async () => {
  slices[1] = [line(3), line(7, { base: "differs", way: "differs", fixed: true, why: "Un dossier d’un côté, un fichier de l’autre." })];
  render(<CompareDialog view={view({ shown: 2 })} />);
  await waitFor(() => expect(rows()).toHaveLength(3));
  fireEvent.click(within(rows()[1]!).getByRole("button"));
  expect(calls("compare_way")).toEqual([{ id: 4, index: 3 }]);
  const fixed = within(rows()[2]!).getByRole("button") as HTMLButtonElement;
  expect(fixed.disabled).toBe(true);
  expect(fixed.title).toBe("Un dossier d’un côté, un fichier de l’autre.");
  fireEvent.click(fixed);
  expect(calls("compare_way")).toHaveLength(1);
});

test("each sign and its tip; × in red and the right name struck; a held ← and = dimmed", async () => {
  const signs: [Sign, boolean, string, string][] = [
    ["right", false, "→", "Copier vers la droite"],
    ["left", false, "←", "Copier vers la gauche"],
    ["left", true, "←", "Asymétrique : la gauche ne change pas"],
    ["equal", false, "=", "Identiques"],
    ["bin", false, "×", "Envoyer à la corbeille, à droite"],
    ["nothing", false, "·", "Ignorer"],
  ];
  slices[1] = signs.map(([way, held], i) => line(i, { base: way, way, held, fixed: way === "equal" }));
  render(<CompareDialog view={view({ shown: signs.length })} />);
  await waitFor(() => expect(rows()).toHaveLength(signs.length + 1));
  signs.forEach(([, , mark, title], i) => {
    const button = within(rows()[i + 1]!).getByRole("button");
    expect([button.textContent, button.title]).toEqual([mark, title]);
  });
  expect(within(rows()[5]!).getByRole("button").className).toBe("hold-cmp-way is-delete");
  expect(within(rows()[5]!).getAllByRole("cell").at(-1)!.className).toBe("is-name is-gone");
  expect(within(rows()[3]!).getByRole("button").className).toBe("hold-cmp-way");
  expect(rows().map((r) => r.className.includes("is-off"))).toEqual([false, false, false, true, true, false, true]);
});

test("an option sends the four of them", async () => {
  render(<CompareDialog view={view()} />);
  fireEvent.click(screen.getByLabelText("Ignorer la date"));
  fireEvent.click(screen.getByLabelText("Asymétrique : à droite, supprimer ce qui manque à gauche"));
  expect(calls("compare_set")).toEqual([
    { id: 4, choices: { subfolders: true, contents: false, ignoreDate: true, asymmetric: false } },
    { id: 4, choices: { subfolders: true, contents: false, ignoreDate: false, asymmetric: true } },
  ]);
});

test("the two folders can be typed: « Comparer » and Entrée in a field compare what is typed (decision 61)", () => {
  render(<CompareDialog view={view()} />);
  const left = screen.getByLabelText("Dossier de gauche") as HTMLInputElement;
  const right = screen.getByLabelText("Dossier de droite") as HTMLInputElement;
  expect(left.readOnly).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Comparer" }));
  expect(calls("compare_set_paths")).toEqual([{ id: 4, left: "D:\\Documents\\Association", right: "E:\\Sauvegarde\\Association" }]);
  fireEvent.change(left, { target: { value: "%USERPROFILE%\\Bureau" } });
  fireEvent.change(right, { target: { value: "..\\Archives" } });
  fireEvent.keyDown(right, { key: "Enter" });
  expect(calls("compare_set_paths").at(-1)).toEqual({ id: 4, left: "%USERPROFILE%\\Bureau", right: "..\\Archives" });
  // (Entrée elsewhere compares nothing; Échap in a field closes)
  fireEvent.keyDown(screen.getByRole("table", { name: "Comparaison" }), { key: "Enter" });
  expect(calls("compare_set_paths")).toHaveLength(2);
  fireEvent.keyDown(left, { key: "Escape" });
  expect(calls("compare_close")).toEqual([{ id: 4 }]);
});

test("a path refused keeps what was typed and Rust's reason; folders compared anew take the fields' place", () => {
  const { rerender } = render(<CompareDialog view={view()} />);
  const left = screen.getByLabelText("Dossier de gauche") as HTMLInputElement;
  fireEvent.change(left, { target: { value: "D:\\a|b" } });
  rerender(<CompareDialog view={view({ version: 2, alert: "Un nom ne peut pas contenir |." })} />);
  expect(left.value).toBe("D:\\a|b");
  expect(screen.getByRole("alert").textContent).toBe("Un nom ne peut pas contenir |.");
  rerender(<CompareDialog view={view({ version: 3, left: "C:\\Users\\max\\Bureau" })} />);
  expect(left.value).toBe("C:\\Users\\max\\Bureau");
  expect((screen.getByLabelText("Dossier de droite") as HTMLInputElement).value).toBe("E:\\Sauvegarde\\Association");
});

test("a filter sends the seven of them, its own turned; × shows with « Asymétrique »", async () => {
  const { rerender } = render(<CompareDialog view={view()} />);
  fireEvent.click(screen.getByRole("button", { name: "= 1" }));
  fireEvent.click(screen.getByRole("button", { name: "D’un seul côté" }));
  expect(calls("compare_filter")).toEqual([
    { id: 4, filters: { right: true, left: true, differs: true, equal: true, bin: true, bothSides: true, oneSide: true } },
    { id: 4, filters: { right: true, left: true, differs: true, equal: false, bin: true, bothSides: true, oneSide: false } },
  ]);
  rerender(<CompareDialog view={view({ options: { ...view().options, asymmetric: true }, counts: { ...view().counts, bin: 2 } })} />);
  const bin = screen.getByRole("button", { name: "× 2" });
  expect(bin.title).toBe("À supprimer");
  fireEvent.click(bin);
  expect(calls("compare_filter").at(-1)).toEqual({
    id: 4,
    filters: { right: true, left: true, differs: true, equal: false, bin: false, bothSides: true, oneSide: true },
  });
});

test("while it compares: the count of files read and « Arrêter »; then what was left aside follows the bilan", async () => {
  const { rerender } = render(<CompareDialog view={view({ busy: "Comparaison… 1 240 fichiers lus", end: null })} />);
  expect(screen.getByRole("status").textContent).toBe("Comparaison… 1 240 fichiers lusArrêter");
  fireEvent.click(screen.getByRole("button", { name: "Arrêter" }));
  expect(calls("compare_stop")).toEqual([{ id: 4 }]);
  rerender(
    <CompareDialog
      view={view({
        version: 2,
        end: { stopped: true, unreadable: 2, linksNotEntered: 1, tooDeep: 3 },
        endNote:
          "Comparaison arrêtée : tout n’a pas été vu. 2 emplacements illisibles. 1 lien vers un dossier, non suivi. 3 dossiers trop profonds, non ouverts.",
      })}
    />,
  );
  expect(screen.getByRole("status").textContent).toBe(
    "2 copies vers la droite (470 Ko), 1 vers la gauche (18,4 Ko). Rien n’est supprimé. Comparaison arrêtée : tout n’a pas été vu. 2 emplacements illisibles. 1 lien vers un dossier, non suivi. 3 dossiers trop profonds, non ouverts.",
  );
  expect(screen.queryByRole("button", { name: "Arrêter" })).toBeNull();
});

test("a starting folder that could not be listed: the alert line", () => {
  render(<CompareDialog view={view({ alert: "Accès refusé : E:\\Sauvegarde\\Association" })} />);
  expect(screen.getByRole("alert").textContent).toBe("Accès refusé : E:\\Sauvegarde\\Association");
});

test("Échap and « Fermer » close the window; « Synchroniser… » is greyed when nothing would be done", () => {
  const { rerender } = render(<CompareDialog view={view()} />);
  fireEvent.keyDown(screen.getByRole("table", { name: "Comparaison" }), { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(calls("compare_close")).toEqual([{ id: 4 }, { id: 4 }]);
  expect(screen.getByRole("button", { name: "Synchroniser…" }).getAttribute("aria-disabled")).toBeNull();
  rerender(<CompareDialog view={view({ canSync: false })} />);
  expect(screen.getByRole("button", { name: "Synchroniser…" }).getAttribute("aria-disabled")).toBe("true");
});

test("a new version asks for the lines again; a slice of an older version is left", async () => {
  const { rerender } = render(<CompareDialog view={view()} />);
  await waitFor(() => expect(cells(rows()[1]!)[0]).toBe("f0.txt"));
  slices[1] = [line(0, { left: side("old.txt", "1 Ko") })];
  rerender(<CompareDialog view={view({ version: 2 })} />);
  await waitFor(() => expect(calls("compare_lines")).toHaveLength(2));
  await act(() => Promise.resolve());
  expect(cells(rows()[1]!)[0]).toBe("f0.txt");
  slices[3] = [line(0, { left: side("new.txt", "1 Ko") })];
  version = 3;
  rerender(<CompareDialog view={view({ version: 3, shown: 1 })} />);
  await waitFor(() => expect(cells(rows()[1]!)[0]).toBe("new.txt"));
  expect(rows()).toHaveLength(2);
});

test("answers back out of order: the older one, come last, does not replace the newer lines", async () => {
  const held: ((version: number) => void)[] = [];
  invoke.mockImplementation((cmd: string) =>
    cmd === "compare_lines"
      ? new Promise((resolve) =>
          held.push((v) => resolve({ version: v, start: 0, total: 1, lines: [line(0, { left: side(v === 1 ? "v1.txt" : "v2.txt", "1 Ko") })] })),
        )
      : Promise.resolve(undefined),
  );
  const { rerender } = render(<CompareDialog view={view({ shown: 1 })} />);
  rerender(<CompareDialog view={view({ shown: 1, version: 2 })} />);
  await waitFor(() => expect(held).toHaveLength(2));
  await act(async () => held[1]!(2));
  expect(cells(rows()[1]!)[0]).toBe("v2.txt");
  await act(async () => held[0]!(1));
  expect(cells(rows()[1]!)[0]).toBe("v2.txt");
});

test("a later slice of a newer version, come before that version's first one, is not shown at the top", async () => {
  const held: { start: number; answer: (version: number) => void }[] = [];
  invoke.mockImplementation((cmd: string, args: { start: number; count: number }) =>
    cmd === "compare_lines"
      ? new Promise((resolve) =>
          held.push({
            start: args.start,
            answer: (v) =>
              resolve({
                version: v,
                start: args.start,
                total: 450,
                lines: Array.from({ length: 200 }, (_, i) => line(args.start + i, { left: side(`v${v}-${args.start + i}.txt`, "1 Ko") })),
              }),
          }),
        )
      : Promise.resolve(undefined),
  );
  const { rerender } = render(<CompareDialog view={view({ shown: 450 })} />);
  await waitFor(() => expect(held).toHaveLength(1));
  await act(async () => held[0]!.answer(1));
  expect(rows()).toHaveLength(201);
  const list = screen.getByRole("table", { name: "Comparaison" });
  Object.defineProperty(list, "scrollHeight", { value: 6000, configurable: true });
  Object.defineProperty(list, "clientHeight", { value: 300, configurable: true });
  list.scrollTop = 5650;
  fireEvent.scroll(list);
  rerender(<CompareDialog view={view({ shown: 450, version: 2 })} />);
  await waitFor(() => expect(held.map((h) => h.start)).toEqual([0, 200, 0]));
  // (the slice from 200, of version 2, answers first: the version 1 lines stay as they are)
  await act(async () => held[1]!.answer(2));
  expect(cells(rows()[1]!)[0]).toBe("v1-0.txt");
  expect(rows()).toHaveLength(201);
  await act(async () => held[2]!.answer(2));
  expect(cells(rows()[1]!)[0]).toBe("v2-0.txt");
  expect(rows()).toHaveLength(201);
});

test("the next slice comes when the list is scrolled near its end", async () => {
  slices[1] = Array.from({ length: 450 }, (_, i) => line(i));
  render(<CompareDialog view={view({ shown: 450 })} />);
  await waitFor(() => expect(rows()).toHaveLength(201));
  const list = screen.getByRole("table", { name: "Comparaison" });
  Object.defineProperty(list, "scrollHeight", { value: 6000, configurable: true });
  Object.defineProperty(list, "clientHeight", { value: 300, configurable: true });
  list.scrollTop = 5650;
  fireEvent.scroll(list);
  await waitFor(() => expect(rows()).toHaveLength(401));
  expect(calls("compare_lines").at(-1)).toEqual({ id: 4, start: 200, count: 200 });
  expect(cells(rows()[201]!)[0]).toBe("f200.txt");
});

test("« Marquer dans les volets » marks and closes; « Synchroniser… » opens the confirmation, not when greyed", () => {
  const { rerender } = render(<CompareDialog view={view()} />);
  fireEvent.click(screen.getByRole("button", { name: "Marquer dans les volets" }));
  expect(calls("compare_mark")).toEqual([{ id: 4 }]);
  fireEvent.click(screen.getByRole("button", { name: "Synchroniser…" }));
  expect(calls("compare_sync")).toEqual([{ id: 4 }]);
  rerender(<CompareDialog view={view({ canSync: false })} />);
  fireEvent.click(screen.getByRole("button", { name: "Synchroniser…" }));
  expect(calls("compare_sync")).toHaveLength(1);
});

test("the list's cursor: ↓ ↑ Début Fin and a click move it, F3 opens its line by its index", async () => {
  render(<CompareDialog view={view()} />);
  const list = screen.getByRole("table", { name: "Comparaison" });
  await waitFor(() => expect(cells(rows()[1]!)[0]).toBe("f0.txt"));
  const selected = () => rows().findIndex((row) => row.getAttribute("aria-selected") === "true");
  // (rows: the head, f0, the left-only line 2, the heading « Photos\ », line 5)
  expect(selected()).toBe(1);
  expect(rows()[1]!.className).toContain("is-cursor");
  fireEvent.keyDown(list, { key: "F3" });
  fireEvent.keyDown(list, { key: "ArrowDown" });
  expect(selected()).toBe(2);
  fireEvent.keyDown(list, { key: "F3" });
  fireEvent.keyDown(list, { key: "End" });
  expect(selected()).toBe(4);
  fireEvent.keyDown(list, { key: "ArrowDown" });
  expect(selected()).toBe(4);
  fireEvent.keyDown(list, { key: "F3" });
  fireEvent.keyDown(list, { key: "Home" });
  fireEvent.keyDown(list, { key: "ArrowUp" });
  expect(selected()).toBe(1);
  fireEvent.mouseDown(rows()[2]!);
  expect(selected()).toBe(2);
  // (a key with Ctrl, Maj or Alt is not the list's)
  fireEvent.keyDown(list, { key: "F3", shiftKey: true });
  expect(calls("compare_view")).toEqual([
    { id: 4, index: 0 },
    { id: 4, index: 2 },
    { id: 4, index: 5 },
  ]);
  expect(calls("compare_close")).toEqual([]);
});

test("under the viewer (F3), the window waits below it; the list has the keyboard again when it closes", async () => {
  const { rerender, container } = render(<CompareDialog view={view()} />);
  const list = screen.getByRole("table", { name: "Comparaison" });
  rerender(<CompareDialog view={view()} under />);
  expect(container.querySelector(".hold-modal-backdrop")!.className).toContain("hold-cmp-under");
  list.blur();
  expect(document.activeElement).not.toBe(list);
  rerender(<CompareDialog view={view()} />);
  expect(container.querySelector(".hold-modal-backdrop")!.className).not.toContain("hold-cmp-under");
  expect(document.activeElement).toBe(list);
});

test("under « Comparer les fichiers », the window is not drawn; it comes back as it was, the list with the keyboard", () => {
  const { rerender, container } = render(<CompareDialog view={view()} />);
  const list = screen.getByRole("table", { name: "Comparaison" });
  rerender(<CompareDialog view={view()} under covered />);
  const backdrop = container.querySelector<HTMLElement>(".hold-modal-backdrop")!;
  expect(backdrop.hidden).toBe(true);
  // (kept, not drawn again: the same list, its cursor where it was)
  expect(screen.getByRole("table", { name: "Comparaison", hidden: true })).toBe(list);
  list.blur();
  rerender(<CompareDialog view={view()} />);
  expect(backdrop.hidden).toBe(false);
  expect(document.activeElement).toBe(list);
});

/** A confirmation as Rust publishes it (`SyncConfirmView`). */
const confirm = (over: Partial<SyncConfirmView> = {}): SyncConfirmView => ({
  toRight: { label: "Copier vers la droite : 2 fichiers, 470 Ko", extra: null, on: true, enabled: true },
  toLeft: { label: "Copier vers la gauche : aucun fichier", extra: "Asymétrique : la gauche ne change pas.", on: false, enabled: false },
  bin: {
    label: "Envoyer à la corbeille, à droite : 2 fichiers, 12 Ko",
    extra: "Ils n’existent qu’à droite. Ctrl Z les rend.",
    on: true,
    enabled: true,
  },
  binPaths: ["E:\\Sauvegarde\\Association\\vieux.txt", "E:\\Sauvegarde\\Association\\Brouillons\\note.txt"],
  notes: [],
  checking: false,
  button: "Synchroniser et supprimer 2 fichiers",
  canGo: true,
  ...over,
});

test("the confirmation: a box per part with its small line, the left greyed, the bin name by name, Rust's button", () => {
  render(<CompareDialog view={view({ confirm: confirm() })} />);
  const dialog = screen.getByRole("dialog", { name: "Synchroniser" });
  const boxes = within(dialog).getAllByRole("checkbox") as HTMLInputElement[];
  expect(boxes.map((b) => [b.closest("label")!.querySelector("span")!.textContent, b.checked, b.disabled])).toEqual([
    ["Copier vers la droite : 2 fichiers, 470 Ko", true, false],
    ["Copier vers la gauche : aucun fichier", false, true],
    ["Envoyer à la corbeille, à droite : 2 fichiers, 12 Ko", true, false],
  ]);
  expect(boxes[1]!.closest("label")!.className).toContain("is-off");
  expect(within(dialog).getByText("Asymétrique : la gauche ne change pas.").tagName).toBe("SMALL");
  expect(within(dialog).getByText("Envoyer à la corbeille, à droite : 2 fichiers, 12 Ko").className).toBe("is-del");
  const dels = within(dialog).getByRole("list", { name: "Envoyés à la corbeille" });
  expect(
    within(dels)
      .getAllByRole("listitem")
      .map((li) => li.textContent),
  ).toEqual(["E:\\Sauvegarde\\Association\\vieux.txt", "E:\\Sauvegarde\\Association\\Brouillons\\note.txt"]);
  expect(within(dialog).getByText(/Ctrl Z défait la synchronisation entière/)).toBeTruthy();
  expect(within(dialog).getByRole("button", { name: "Synchroniser et supprimer 2 fichiers" }).getAttribute("aria-disabled")).toBeNull();
  // (the keyboard on the first box: Entrée never deletes)
  expect(document.activeElement).toBe(boxes[0]);
  fireEvent.keyDown(boxes[0]!, { key: "Enter" });
  expect(calls("compare_sync_go")).toEqual([]);
});

test("the confirmation's boxes, « Retour », Échap and the button send their commands; never the window's Échap", () => {
  render(<CompareDialog view={view({ confirm: confirm() })} />);
  const dialog = screen.getByRole("dialog", { name: "Synchroniser" });
  const boxes = within(dialog).getAllByRole("checkbox");
  fireEvent.click(boxes[0]!);
  fireEvent.click(boxes[2]!);
  expect(calls("compare_sync_set")).toEqual([
    { id: 4, part: "right", on: false },
    { id: 4, part: "bin", on: false },
  ]);
  fireEvent.click(within(dialog).getByRole("button", { name: "Retour" }));
  fireEvent.keyDown(boxes[0]!, { key: "Escape" });
  expect(calls("compare_sync_back")).toEqual([{ id: 4 }, { id: 4 }]);
  expect(calls("compare_close")).toEqual([]);
  fireEvent.click(within(dialog).getByRole("button", { name: "Synchroniser et supprimer 2 fichiers" }));
  expect(calls("compare_sync_go")).toEqual([{ id: 4 }]);
});

test("the confirmation without the bin, the bin still asked, a note: the button waits", () => {
  render(
    <CompareDialog
      view={view({
        confirm: confirm({
          bin: null,
          binPaths: [],
          checking: true,
          canGo: false,
          button: "Synchroniser",
          notes: ["Le lecteur Z: n’a pas de corbeille."],
        }),
      })}
    />,
  );
  const dialog = screen.getByRole("dialog", { name: "Synchroniser" });
  expect(within(dialog).getAllByRole("checkbox")).toHaveLength(2);
  expect(within(dialog).queryByRole("list")).toBeNull();
  expect(within(dialog).getByText("Le lecteur Z: n’a pas de corbeille.").className).toBe("is-del");
  const go = within(dialog).getByRole("button", { name: "Synchroniser" });
  expect(go.getAttribute("aria-disabled")).toBe("true");
  expect(go.getAttribute("aria-busy")).toBe("true");
  fireEvent.click(go);
  expect(calls("compare_sync_go")).toEqual([]);
});

test("back from the confirmation, the list has the keyboard again", () => {
  const { rerender } = render(<CompareDialog view={view({ confirm: confirm() })} />);
  expect(document.activeElement).not.toBe(screen.getByRole("table", { name: "Comparaison" }));
  rerender(<CompareDialog view={view()} />);
  expect(screen.queryByRole("dialog", { name: "Synchroniser" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("table", { name: "Comparaison" }));
});

test("what « Copier vers… » of « Comparer les fichiers » did follows the bilan", () => {
  render(<CompareDialog view={view({ note: "1 à choisir (≠).", said: "logo.svg : copié vers la droite à la synchronisation." })} />);
  expect(screen.getByRole("status").textContent).toBe("1 à choisir (≠). logo.svg : copié vers la droite à la synchronisation.");
});

test("the bilan's counts in bold, the sizes between parentheses plain (mockup)", () => {
  render(
    <CompareDialog
      view={view({ note: "4 copies vers la droite (8,3 Mo), 3 vers la gauche (1,3 Mo). 1 à choisir (≠) : un clic donne un sens. 1 248 identiques." })}
    />,
  );
  const status = screen.getByRole("status");
  expect([...status.querySelectorAll("b")].map((b) => b.textContent)).toEqual(["4", "3", "1", "1 248"]);
  expect(status.textContent).toBe(
    "4 copies vers la droite (8,3 Mo), 3 vers la gauche (1,3 Mo). 1 à choisir (≠) : un clic donne un sens. 1 248 identiques.",
  );
});

test("« Comparer les fichiers », a double click or Entrée on a line opens the two files' screen on it (decision 234)", async () => {
  render(<CompareDialog view={view()} />);
  await waitFor(() => expect(rows()).toHaveLength(5));
  fireEvent.click(screen.getByRole("button", { name: "Comparer les fichiers" }));
  fireEvent.doubleClick(rows()[4]!);
  const list = screen.getByRole("table", { name: "Comparaison" });
  fireEvent.keyDown(list, { key: "ArrowDown" });
  fireEvent.keyDown(list, { key: "Enter" });
  expect(calls("compare_files_from_compare")).toEqual([
    { compareId: 4, index: 0 },
    { compareId: 4, index: 5 },
    { compareId: 4, index: 2 },
  ]);
  // (Entrée on the list does not close nor press anything else)
  expect(calls("compare_close")).toEqual([]);
});

test("with a server: what to know of its dates, and « Synchroniser… » greyed; a key's number is not in bold", () => {
  const note = "1 copie vers la droite (1 Ko). Vers un serveur, pas de synchronisation : « Marquer dans les volets », puis F5.";
  const info = ["sauvegardes (S3) : la date comparée est celle du fichier, pas celle de l’envoi."];
  render(<CompareDialog view={view({ right: "s3://sauvegardes/photos", note, info, canSync: false })} />);
  expect(screen.getByText(info[0]!)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Synchroniser…" }).getAttribute("aria-disabled")).toBe("true");
  expect([...screen.getAllByRole("status")[0]!.querySelectorAll("b")].map((b) => b.textContent)).toEqual(["1"]);
});

test("a download is asked: what and how much; the keyboard on the no, Échap says no", () => {
  const download = {
    lead: "Pour comparer le contenu, Hold télécharge depuis sauvegardes les fichiers de même taille des deux côtés :",
    amount: "2 fichiers, 2,9 Mo.",
    warning: "Ils sont lus puis jetés : rien n’est gardé sur ce PC.",
    button: "Télécharger 2,9 Mo et comparer",
  };
  render(<CompareDialog view={view({ download })} />);
  const asked = screen.getByRole("dialog", { name: "Comparer par contenu" });
  expect(within(asked).getByText(download.amount)).toBeTruthy();
  const no = within(asked).getByRole("button", { name: "Comparer sans le contenu" });
  expect(document.activeElement).toBe(no);
  fireEvent.keyDown(no, { key: "Escape" });
  fireEvent.click(within(asked).getByRole("button", { name: download.button }));
  expect(calls("compare_download")).toEqual([
    { id: 4, yes: false },
    { id: 4, yes: true },
  ]);
  expect(calls("compare_close")).toEqual([]);
});
