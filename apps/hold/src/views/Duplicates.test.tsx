// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import written from "../../../../crates/hold-core/tests/fixtures/disk_usage.json";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { isSnapshot } from "../lib/snapshotGuards";
import type { DiskUsageView, DuplicatesView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const { DiskUsagePane } = await import("./DiskUsagePane");

const USERS = "C:\\Users\\Moi";
const copy = (folder: string, date: string, more: Partial<DuplicatesView["groups"][0]["copies"][0]> = {}) => ({
  folder,
  path: `${folder}\\IMG_2041.jpg`,
  date,
  modifiedMs: 0,
  marked: false,
  protected: false,
  links: 0,
  ...more,
});

/** The mockup's scene 15, as `DuplicatesView` writes it (TODO(PR 21 fixture): read dev-rust3's file). */
function dups(change: Partial<DuplicatesView> = {}): DuplicatesView {
  const view: DuplicatesView = {
    path: "C:\\",
    min: 1_048_576,
    minText: "1 Mo",
    running: false,
    read: 0,
    toRead: 0,
    readingText: "",
    cancelled: false,
    groups: [
      {
        title: "4 exemplaires de IMG_2041.jpg, 3,8 Mo chacun · 11,4 Mo à gagner",
        name: "IMG_2041.jpg",
        size: 3_984_588,
        wasted: 11_953_766,
        copies: [
          copy(`${USERS}\\Pictures\\Téléphone`, "12/08/2026 14:03", { marked: true }),
          copy(`${USERS}\\Pictures\\Vacances 2026`, "20/08/2026 21:15"),
          copy(`${USERS}\\Desktop\\à trier`, "02/09/2026 10:44"),
          copy("C:\\Program Files\\Berth", "01/10/2026 12:00", { protected: true }),
        ],
      },
    ],
    summary: "1 groupe · 11,4 Mo à gagner",
    skippedText: "3 fichiers illisibles : sautés.",
    noneText: "",
    say: "",
    footer: "1 exemplaire marqué · 3,8 Mo · F8 les envoie à la corbeille",
    marked: 1,
    markedBytes: 3_984_588,
    cursor: [0, 1],
    ...change,
  };
  expect(isSnapshot({ ...fixture, duplicates: view })).toBe(true);
  return view;
}

const measure = written.stopped as DiskUsageView;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("without a search: the map and the list, « Chercher les doublons » not pressed, which starts one", async () => {
  render(<DiskUsagePane view={measure} />);
  const button = screen.getByRole("button", { name: "Chercher les doublons" });
  expect(button.getAttribute("aria-pressed")).toBe("false");
  expect(document.querySelector(".l8-map")).not.toBeNull();
  expect(screen.getByRole("textbox", { name: "Taille minimale" })).toHaveProperty("value", "1 Mo");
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
  const sum = document.querySelector(".l8-dsum")!;
  expect(sum.querySelector("b")!.textContent).toBe("11,4 Mo");
  expect(sum.querySelector("small")!.textContent).toBe("3 fichiers illisibles : sautés.");
  const group = screen.getByRole("group", { name: "IMG_2041.jpg" });
  expect(group.querySelector(".l8-dgroup b")!.textContent).toBe("4 exemplaires de IMG_2041.jpg");
  const rows = group.querySelectorAll(".l8-dup");
  expect(rows).toHaveLength(4);
  expect(rows[0]!.className).toContain("is-marked");
  expect(rows[0]!.getAttribute("aria-pressed")).toBe("true");
  expect(rows[1]!.className).toContain("is-cursor");
  expect(rows[1]!.querySelector(".l8-dpath")!.getAttribute("title")).toBe(`${USERS}\\Pictures\\Vacances 2026\\IMG_2041.jpg`);
  expect(rows[3]!.className).toContain("is-off");
  expect(rows[3]!.querySelector(".l8-dwhy")!.textContent).toBe("Fichier de Windows ou d’un programme : à laisser.");
  expect(screen.getByRole("status").textContent).toBe("1 exemplaire marqué · 3,8 Mo · F8 les envoie à la corbeille");
});

test("a click on a copy, « Marquer tous sauf… » and « Chercher les doublons » again send their commands", async () => {
  render(<DiskUsagePane view={measure} dups={dups()} />);
  fireEvent.click(document.querySelectorAll(".l8-dup")[2]!);
  expect(invoke).toHaveBeenCalledWith("duplicates_toggle", { group: 0, copy: 2 });
  fireEvent.click(screen.getByRole("button", { name: "Marquer tous sauf le plus ancien" }));
  expect(invoke).toHaveBeenCalledWith("duplicates_mark_all_but", { keep: "oldest" });
  fireEvent.click(screen.getByRole("button", { name: "… sauf le plus récent" }));
  expect(invoke).toHaveBeenCalledWith("duplicates_mark_all_but", { keep: "newest" });
  fireEvent.click(screen.getByRole("button", { name: "Chercher les doublons" }));
  await vi.waitFor(() => expect(invoke.mock.calls.map((c) => c[0])).toContain("duplicates_close"));
});

test("a refusal is said above the groups", () => {
  render(<DiskUsagePane view={measure} dups={dups({ say: "Gardez au moins un exemplaire de IMG_2041.jpg." })} />);
  expect(screen.getByRole("alert").textContent).toBe("Gardez au moins un exemplaire de IMG_2041.jpg.");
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
  expect(field).toHaveProperty("value", "1 Mo");
  fireEvent.blur(field);
  expect(invoke).not.toHaveBeenCalled();
});

test("while the files are read: the reading, its bar and « Arrêter », which stops it; no group yet", async () => {
  render(
    <DiskUsagePane
      view={measure}
      dups={dups({ running: true, read: 1_200, toRead: 8_400, readingText: "Lecture… 1,2 Go sur 8,4 Go", groups: [], summary: "" })}
    />,
  );
  expect(screen.getByRole("status").textContent).toContain("Lecture… 1,2 Go sur 8,4 Go");
  expect(screen.getByRole("progressbar", { name: "Lecture" }).getAttribute("aria-valuenow")).toBe("14");
  expect(document.querySelector(".l8-dsum")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Arrêter" }));
  await vi.waitFor(() => expect(invoke.mock.calls.map((c) => c[0])).toContain("duplicates_stop"));
});

test("nothing found: Rust's sentence and the hint to lower the size", () => {
  render(<DiskUsagePane view={measure} dups={dups({ groups: [], summary: "", noneText: "Aucun doublon de 1 Mo ou plus dans C:\\" })} />);
  expect(screen.getByRole("status").textContent).toBe("Aucun doublon de 1 Mo ou plus dans C:\\Baissez la taille minimale pour chercher plus petit.");
  expect(screen.queryByRole("button", { name: "Marquer tous sauf le plus ancien" })).toBeNull();
});
