// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import written from "../../../../crates/hold-core/tests/fixtures/disk_usage.json";
import { isSnapshot } from "../lib/snapshotGuards";
import type { DiskUsageView } from "../lib/snapshot";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const { DiskUsagePane, usageNotes } = await import("./DiskUsagePane");

/** The no-break spaces Hold writes: in a number (`1 234`) and before a unit (`24,0 Ko`, `96 %`). */
const nb = (s: string) => s.replace(/(\d) (?=\d|[KMGT]?o(?![a-zé])|%)/g, "$1\u00a0");

/** A measure as Rust writes it (`disk_usage.json`, written by hold-core's tests), through the snapshot's guards. */
function measure(which: "running" | "stopped", change: Partial<DiskUsageView> = {}): DiskUsageView {
  const view = { ...(written[which] as DiskUsageView), ...change };
  expect(isSnapshot({ ...fixture, diskUsage: view })).toBe(true);
  return view;
}

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("the header: the folder seen and « Utilisation du disque »; the total and the counts once the walk is done", () => {
  render(<DiskUsagePane view={measure("stopped", { stopped: false, unreadable: 0, onlineOnly: 0 })} />);
  const pane = screen.getByRole("region", { name: "Utilisation du disque" });
  expect(pane.querySelector(".hold-preview-head")!.textContent).toBe("D:\\Projets\\berthUtilisation du disque");
  expect(pane.querySelector(".l8-usage-sum")!.textContent).toBe(nb("97,7 Ko5 fichiers, 2 dossiers"));
  expect(screen.queryByRole("button", { name: "Arrêter" })).toBeNull();
  expect(pane.querySelector(".l8-usage-notes")).toBeNull();
});

test("while the walk goes on: « Mesure… N fichiers » and « Arrêter », which stops it", async () => {
  render(<DiskUsagePane view={measure("running")} />);
  expect(screen.getByRole("status").textContent).toBe(nb("Mesure… 1 234 fichiers"));
  fireEvent.click(screen.getByRole("button", { name: "Arrêter" }));
  await vi.waitFor(() => expect(invoke.mock.calls.map((c) => c[0])).toEqual(["disk_usage_stop"]));
});

test("the list: the biggest first, its bar against the biggest, its size and its share", () => {
  render(<DiskUsagePane view={measure("stopped")} />);
  const rows = [...document.querySelectorAll(".l8-urow")];
  expect(rows.map((r) => [...r.children].map((c) => c.textContent))).toEqual([
    ["target", "", nb("93,8 Ko"), nb("96 %")],
    ["Cargo.toml", "", nb("3,9 Ko"), nb("4 %")],
    ["note0.md", "", nb("2 o"), nb("0 %")],
    ["note1.md", "", nb("2 o"), nb("0 %")],
    ["note2.md", "", nb("2 o"), nb("0 %")],
  ]);
  const bars = rows.map((r) => (r.querySelector(".l8-bar > span") as HTMLElement).style.width);
  expect(bars[0]).toBe("100%");
  expect(parseFloat(bars[1]!)).toBeCloseTo((4000 / 96000) * 100);
  expect(rows[0]!.className).toBe("l8-urow is-cursor");
  expect(rows[1]!.className).toBe("l8-urow is-file");
  expect(rows[0]!.querySelector(".is-folder")).not.toBeNull();
  expect(rows[0]!.querySelector("span[title]")!.getAttribute("title")).toBe("target : 1 fichier");
});

test("the map: one cell a row in the colour of its kind, the smallest in « N autres »; a name only where it fits", () => {
  render(<DiskUsagePane view={measure("stopped")} />);
  const cells = [...document.querySelectorAll<HTMLElement>(".l8-cell")];
  expect(cells.map((c) => c.className)).toEqual(["l8-cell is-dir is-cursor", "l8-cell is-file", "l8-cell is-rest"]);
  expect(cells.map((c) => c.title)).toEqual([nb("target : 93,8 Ko"), nb("Cargo.toml : 3,9 Ko"), nb("3 autres : 6 o")]);
  expect(cells[0]!.textContent).toBe(nb("target93,8 Ko · 96 %"));
  // (4 % wide: too narrow for its name)
  expect(cells[1]!.textContent).toBe("");
  expect(cells[0]!.style.left).toBe("0%");
  expect(parseFloat(cells[1]!.style.left)).toBeCloseTo(95.99);
  expect(cells[0]!.style.getPropertyValue("--l8-mix")).toBe("70%");
});

test("the last cell counts its entries as the summary does: « 1 autre », « 1 500 autres »", () => {
  const stopped = measure("stopped");
  const rest = (n: number) => ({ ...stopped, cells: stopped.cells.map((c) => (c.row === null ? { ...c, rest: n } : c)) });
  const { rerender } = render(<DiskUsagePane view={rest(1)} />);
  expect(document.querySelector<HTMLElement>(".l8-cell.is-rest")!.title).toBe(nb("1 autre : 6 o"));
  rerender(<DiskUsagePane view={rest(1500)} />);
  expect(document.querySelector<HTMLElement>(".l8-cell.is-rest")!.title).toBe(nb("1 500 autres : 6 o"));
});

test("a click on a folder goes into it, on « .. » up; a file does nothing", async () => {
  render(<DiskUsagePane view={measure("stopped", { canGoUp: true })} />);
  const rows = [...document.querySelectorAll<HTMLElement>(".l8-urow")];
  expect(rows[0]!.textContent).toBe("..");
  fireEvent.click(rows[2]!);
  fireEvent.click(rows[1]!);
  fireEvent.click(document.querySelector(".l8-cell.is-dir")!);
  fireEvent.click(rows[0]!);
  await vi.waitFor(() => expect(invoke).toHaveBeenCalledTimes(3));
  expect(invoke.mock.calls.map((c) => [c[0], c[1]])).toEqual([
    ["disk_usage_enter", { row: 0 }],
    ["disk_usage_enter", { row: 0 }],
    ["disk_usage_up", undefined],
  ]);
});

test("with the keyboard (Tab), its edge is the coral one", () => {
  const { rerender } = render(<DiskUsagePane view={measure("stopped", { keys: false })} />);
  expect(screen.getByRole("region").className).toBe("hold-pane hold-preview l8-usage");
  rerender(<DiskUsagePane view={measure("stopped", { keys: true })} />);
  expect(screen.getByRole("region").className).toBe("hold-pane hold-preview l8-usage is-keys");
});

test("the status line says what was not counted, and why the totals stop", () => {
  const stopped = measure("stopped");
  expect(usageNotes(stopped)).toEqual([
    "Mesure arrêtée : les chiffres sont ceux trouvés jusque-là.",
    "3 dossiers illisibles : non comptés.",
    "2 fichiers en ligne seulement : non lus.",
  ]);
  expect(usageNotes({ ...stopped, gone: true, unreadable: 1, onlineOnly: 1 })).toEqual([
    "Le dossier mesuré n’est plus là : les chiffres sont ceux trouvés avant.",
    "1 dossier illisible : non compté.",
    "1 fichier en ligne seulement : non lu.",
  ]);
  expect(usageNotes({ ...stopped, stopped: false, unreadable: 0, onlineOnly: 0 })).toEqual([]);
  render(<DiskUsagePane view={stopped} />);
  expect(document.querySelectorAll(".l8-usage-notes > span")).toHaveLength(3);
});

test("a row's button opens it in the pane beside, and does not go into it; « .. » has none", async () => {
  render(<DiskUsagePane view={measure("stopped", { canGoUp: true })} />);
  const rows = [...document.querySelectorAll<HTMLElement>(".l8-urow")];
  expect(rows[0]!.querySelector(".l8-go")).toBeNull();
  fireEvent.click(rows[1]!.querySelector('[aria-label="Ouvrir dans le volet gauche"]')!);
  await vi.waitFor(() => expect(invoke).toHaveBeenCalled());
  expect(invoke.mock.calls).toEqual([["disk_usage_open", { item: { kind: "row", row: 0 }, newTab: false }]]);
});

test("a right click on a row or a cell offers the pane beside and a new tab; Échap closes it, « N autres » has none", async () => {
  render(<DiskUsagePane view={measure("stopped")} side="right" />);
  fireEvent.contextMenu(document.querySelector(".l8-cell.is-rest")!);
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.contextMenu(document.querySelectorAll(".l8-urow")[1]!);
  const items = screen.getAllByRole("menuitem");
  expect(items.map((i) => i.textContent)).toEqual(["Ouvrir dans le volet droit", "Ouvrir dans un nouvel onglet"]);
  expect(document.activeElement).toBe(items[0]);
  fireEvent.keyDown(items[0]!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(items[1]);
  fireEvent.keyDown(items[1]!, { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.contextMenu(document.querySelector(".l8-cell.is-file")!);
  fireEvent.click(screen.getByRole("menuitem", { name: "Ouvrir dans un nouvel onglet" }));
  expect(screen.queryByRole("menu")).toBeNull();
  await vi.waitFor(() => expect(invoke).toHaveBeenCalled());
  expect(invoke.mock.calls).toEqual([["disk_usage_open", { item: { kind: "row", row: 1 }, newTab: true }]]);
});

test("an entry gone is said above the map", () => {
  const say = "« target » est introuvable : supprimé, déplacé ou renommé depuis la mesure.";
  render(<DiskUsagePane view={measure("stopped", { say })} />);
  expect(screen.getByRole("alert").textContent).toBe(say);
});
