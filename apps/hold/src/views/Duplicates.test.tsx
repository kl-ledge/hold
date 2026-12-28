// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import written from "../../../../crates/hold-core/tests/fixtures/disk_usage.json";
import found from "../../../../crates/hold-core/tests/fixtures/duplicates.json";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { isSnapshot } from "../lib/snapshotGuards";
import type { DiskUsageView, DuplicatesView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const { DiskUsagePane } = await import("./DiskUsagePane");

const USERS = "C:\\Users\\Moi";

/** One of dev-rust3's states (`reading`, `none`, `found`: the mockup's scenes 19, 20 and 15), as Rust writes it. */
function dups(state: keyof typeof found = "found", change: Partial<DuplicatesView> = {}): DuplicatesView {
  const view = { ...(found[state] as DuplicatesView), ...change };
  expect(isSnapshot({ ...fixture, duplicates: view })).toBe(true);
  return view;
}

const measure = written.stopped as DiskUsageView;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("a copy's folder is cut by the middle to the width of its column, only the root kept at the start, the whole path in the tip (decision 253)", () => {
  // (jsdom lays nothing out: the column is 139 px: 34 px for the button, 14 characters of 7.5 px)
  const box = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    return { width: this.classList.contains("l8-dwhere") ? 139 : 0 } as DOMRect;
  });
  try {
    render(<DiskUsagePane view={measure} dups={dups()} />);
    const row = screen.getByRole("group", { name: "IMG_2041.jpg" }).querySelector(".l8-dup")!;
    const path = row.querySelector(".l8-dpath")!;
    expect(path.textContent).toBe("C:\\…\\Téléphone");
    expect([...path.textContent!]).toHaveLength(14);
    expect(path.getAttribute("title")).toBe(`${USERS}\\Pictures\\Téléphone\\IMG_2041.jpg`);
  } finally {
    box.mockRestore();
  }
});

test("with room, or before anything is laid out, a copy's folder is shown whole", () => {
  render(<DiskUsagePane view={measure} dups={dups()} />);
  const row = screen.getByRole("group", { name: "IMG_2041.jpg" }).querySelector(".l8-dup")!;
  expect(row.querySelector(".l8-dpath")!.textContent).toBe(`${USERS}\\Pictures\\Téléphone`);
});

test("without a search: the map and the list, only « Chercher les doublons », not pressed, which starts one", async () => {
  render(<DiskUsagePane view={measure} />);
  const button = screen.getByRole("button", { name: "Chercher les doublons" });
  expect(button.getAttribute("aria-pressed")).toBe("false");
  expect(document.querySelector(".l8-map")).not.toBeNull();
  expect(screen.queryByRole("textbox", { name: "Taille minimale" })).toBeNull();
  fireEvent.click(button);
  await vi.waitFor(() => expect(invoke.mock.calls.map((c) => c[0])).toContain("duplicates_start"));
});

test("while the measure walks, « Chercher les doublons » waits greyed", () => {
  render(<DiskUsagePane view={{ ...measure, running: true }} />);
  const button = screen.getByRole("button", { name: "Chercher les doublons" });
  expect(button.getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(button);
  expect(invoke).not.toHaveBeenCalled();
});

test("the groups replace the map: the summary, the title's head in bold, each copy with its folder and date", () => {
  render(<DiskUsagePane view={measure} dups={dups()} />);
  expect(document.querySelector(".l8-map")).toBeNull();
  expect(screen.getByRole("button", { name: "Chercher les doublons" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("textbox", { name: "Taille minimale" })).toHaveProperty("value", "1\u00a0Mo");
  const sum = document.querySelector(".l8-dsum")!;
  expect(sum.querySelector("b")!.textContent).toBe("426,2\u00a0Mo");
  expect(sum.querySelector("small")!.textContent).toBe("3 fichiers illisibles : sautés.");
  expect(screen.getAllByRole("group").map((g) => g.getAttribute("aria-label"))).toEqual(["demo-berth.mp4", "IMG_2041.jpg", "ffmpeg.dll"]);
  const group = screen.getByRole("group", { name: "IMG_2041.jpg" });
  expect(group.querySelector(".l8-dgroup b")!.textContent).toBe("4 exemplaires de IMG_2041.jpg");
  const rows = group.querySelectorAll(".l8-dup");
  expect(rows).toHaveLength(4);
  // (the oldest first, as the mockup: decision 202)
  expect(rows[0]!.className).toContain("is-cursor");
  expect(rows[0]!.className).not.toContain("is-marked");
  expect(rows[0]!.querySelector(".l8-dpath")!.getAttribute("title")).toBe(`${USERS}\\Pictures\\Téléphone\\IMG_2041.jpg`);
  expect(rows[0]!.querySelector(".l8-ddate")!.textContent).toBe("12/08/2026 14:03");
  expect(rows[1]!.className).toContain("is-marked");
  expect(rows[1]!.getAttribute("aria-selected")).toBe("true");
  const dll = screen.getByRole("group", { name: "ffmpeg.dll" }).querySelectorAll(".l8-dup");
  expect(dll[0]!.className).toContain("is-off");
  expect(dll[0]!.querySelector(".l8-dwhy")!.textContent).toBe("Fichier de Windows ou d’un programme : à laisser.");
  expect(dll[2]!.className).not.toContain("is-off");
  expect(screen.getByRole("status").textContent).toBe("4 exemplaires marqués · 423,4\u00a0Mo · F8 les envoie à la corbeille");
});

test("a click on a copy, « Marquer tous sauf… » and « Chercher les doublons » again send their commands", async () => {
  render(<DiskUsagePane view={measure} dups={dups()} />);
  fireEvent.click(screen.getByRole("group", { name: "IMG_2041.jpg" }).querySelectorAll(".l8-dup")[2]!);
  expect(invoke).toHaveBeenCalledWith("duplicates_toggle", { group: 1, copy: 2 });
  fireEvent.click(screen.getByRole("button", { name: "Marquer tous sauf le plus ancien" }));
  expect(invoke).toHaveBeenCalledWith("duplicates_mark_all_but", { keep: "oldest" });
  fireEvent.click(screen.getByRole("button", { name: "… sauf le plus récent" }));
  expect(invoke).toHaveBeenCalledWith("duplicates_mark_all_but", { keep: "newest" });
  fireEvent.click(screen.getByRole("button", { name: "Chercher les doublons" }));
  await vi.waitFor(() => expect(invoke.mock.calls.map((c) => c[0])).toContain("duplicates_close"));
});

test("a copy's button opens its folder in the pane beside, a protected one too, and marks nothing", async () => {
  render(<DiskUsagePane view={measure} dups={dups()} side="right" />);
  const row = screen.getByRole("group", { name: "ffmpeg.dll" }).querySelector(".l8-dup")!;
  expect(row.className).toContain("is-off");
  fireEvent.click(row.querySelector('[aria-label="Ouvrir dans le volet droit"]')!);
  await vi.waitFor(() => expect(invoke).toHaveBeenCalled());
  expect(invoke.mock.calls).toEqual([["disk_usage_open", { item: { kind: "copy", group: 2, copy: 0 }, newTab: false }]]);
});

test("a refusal is said above the groups, and nothing when there is none", () => {
  render(<DiskUsagePane view={measure} dups={dups()} />);
  expect(screen.getByRole("alert").textContent).toBe("Gardez au moins un exemplaire de IMG_2041.jpg.");
  cleanup();
  render(<DiskUsagePane view={measure} dups={dups("found", { say: "" })} />);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("« Taille illisible » is said while the files are read and when nothing was found too", () => {
  const say = "Taille illisible : écrivez par exemple 1 Mo, 500 Ko ou 1,5 Go.";
  for (const state of ["reading", "none"] as const) {
    render(<DiskUsagePane view={measure} dups={dups(state, { say })} />);
    expect(screen.getByRole("alert").textContent).toBe(say);
    cleanup();
  }
});

test("« Taille minimale »: Entrée sends the text typed, Échap puts back the size Rust wrote, the same text sends nothing", () => {
  render(<DiskUsagePane view={measure} dups={dups()} />);
  const field = screen.getByRole("textbox", { name: "Taille minimale" });
  fireEvent.change(field, { target: { value: "500 Ko" } });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(invoke).toHaveBeenCalledWith("duplicates_set_min", { text: "500 Ko" });
  invoke.mockClear();
  fireEvent.change(field, { target: { value: "2 Go" } });
  fireEvent.keyDown(field, { key: "Escape" });
  expect(field).toHaveProperty("value", "1\u00a0Mo");
  fireEvent.blur(field);
  expect(invoke).not.toHaveBeenCalled();
});

test("« Taille minimale » shows the size Rust read back, and a new one replaces what was typed", () => {
  const { rerender } = render(<DiskUsagePane view={measure} dups={dups()} />);
  const field = screen.getByRole("textbox", { name: "Taille minimale" });
  fireEvent.change(field, { target: { value: "500 ko" } });
  rerender(<DiskUsagePane view={measure} dups={dups("found", { minText: "500\u00a0Ko" })} />);
  expect(screen.getByRole("textbox", { name: "Taille minimale" })).toHaveProperty("value", "500\u00a0Ko");
});

test("while the files are read: the reading, its bar and « Arrêter », which closes the list; no group yet", async () => {
  render(<DiskUsagePane view={measure} dups={dups("reading")} />);
  expect(screen.getByRole("status").textContent).toContain("Lecture… 1,2\u00a0Go sur 8,4\u00a0Go");
  expect(screen.getByRole("progressbar", { name: "Lecture" }).getAttribute("aria-valuenow")).toBe("14");
  expect(document.querySelector(".l8-dsum")).toBeNull();
  expect(screen.queryByRole("group")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Arrêter" }));
  await vi.waitFor(() => expect(invoke.mock.calls.map((c) => c[0])).toContain("duplicates_close"));
});

test("« Arrêter » gives the map back, « Chercher les doublons » released, the minimum kept (decision 204)", async () => {
  const { rerender } = render(<DiskUsagePane view={measure} dups={dups("reading")} />);
  fireEvent.click(screen.getByRole("button", { name: "Arrêter" }));
  await vi.waitFor(() => expect(invoke.mock.calls.map((c) => c[0])).toContain("duplicates_close"));
  expect(invoke.mock.calls.map((c) => c[0])).not.toContain("duplicates_stop");
  // (Rust drops the list: no `duplicates` in the next snapshot)
  rerender(<DiskUsagePane view={measure} />);
  expect(document.querySelector(".l8-map")).not.toBeNull();
  expect(screen.getByRole("button", { name: "Chercher les doublons" }).getAttribute("aria-pressed")).toBe("false");
  expect(document.querySelector(".l8-dread")).toBeNull();
});

test("nothing found: Rust's sentence and the hint to lower the size", () => {
  render(<DiskUsagePane view={measure} dups={dups("none")} />);
  expect(screen.getByRole("status").textContent).toBe(
    "Aucun doublon de 1\u00a0Mo ou plus dans C:\\Users\\MoiBaissez la taille minimale pour chercher plus petit.",
  );
  expect(screen.queryByRole("button", { name: "Marquer tous sauf le plus ancien" })).toBeNull();
  // (the folder in the monospace font, scene 20)
  expect(document.querySelector(".l8-dnone .hold-mono")?.textContent).toBe("C:\\Users\\Moi");
});
