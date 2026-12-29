// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { FlatTab, PaneView, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { FlatNote } = await import("./FlatNote");
const { Pane } = await import("./Pane");

afterEach(cleanup);

const FLAT: FlatTab = {
  root: "D:\\Factures",
  title: "Vue à plat",
  status: "19 fichiers dans 10 dossiers",
  hint: "Ctrl B ou Retour arrière pour revenir",
  reading: false,
  skipped: null,
  skippedFolders: [],
  empty: null,
};
const READING: FlatTab = { ...FLAT, title: "Lecture…", status: "7 fichiers dans 4 dossiers", hint: "Échap arrête", reading: true };

test("the gray line, its keys, and the bar only while it reads", () => {
  const { container, rerender } = render(<FlatNote flat={READING} />);
  const line = () => container.querySelector(".hold-flat-note")!;
  expect(line().textContent).toBe("Lecture… 7 fichiers dans 4 dossiers · Échap arrête");
  expect(screen.getByRole("progressbar", { name: "Lecture en cours" })).toBeTruthy();
  rerender(<FlatNote flat={FLAT} />);
  expect(line().textContent).toBe("Vue à plat · 19 fichiers dans 10 dossiers · Ctrl B ou Retour arrière pour revenir");
  expect([...line().querySelectorAll("kbd")].map((k) => k.textContent)).toEqual(["Ctrl B", "Retour arrière"]);
  expect(screen.queryByRole("progressbar")).toBeNull();
});

test("the end of the reading is said once, not each file nor each mark", () => {
  const { rerender } = render(<FlatNote flat={READING} />);
  const said = () => screen.getByRole("status").textContent;
  expect(said()).toBe("");
  rerender(<FlatNote flat={{ ...READING, status: "9 fichiers dans 5 dossiers" }} />);
  expect(said()).toBe("");
  rerender(<FlatNote flat={FLAT} />);
  expect(said()).toBe("Vue à plat · 19 fichiers dans 10 dossiers");
  rerender(<FlatNote flat={{ ...FLAT, status: `${FLAT.status} · 1 marqué` }} />);
  expect(said()).toBe("Vue à plat · 19 fichiers dans 10 dossiers");
});

test("the folders skipped: a button unfolds them with why, and folds them back", () => {
  const skippedFolders = [
    { path: "D:\\Factures\\Privé", reason: "accès refusé" },
    { path: "D:\\Factures\\Nuage", reason: "en ligne seulement" },
  ];
  render(<FlatNote flat={{ ...FLAT, skipped: "2 dossiers illisibles, sautés", skippedFolders }} />);
  const button = screen.getByRole("button", { name: "2 dossiers illisibles, sautés" });
  expect(button.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(button);
  expect(button.getAttribute("aria-expanded")).toBe("true");
  expect(screen.getAllByRole("listitem").map((l) => l.textContent)).toEqual(["Privé : accès refusé", "Nuage : en ligne seulement"]);
  fireEvent.click(button);
  expect(screen.queryByRole("listitem")).toBeNull();
});

test("the pane: the chip, the mask, the Chemin column, and what an empty view says", () => {
  const pane = fixture.panes[0] as PaneView;
  invoke.mockResolvedValue({ generation: pane.tab.generation, start: 0, rows: [] });
  const draw = (more: Partial<TabView>) => {
    cleanup();
    const tab = { ...pane.tab, ...more };
    return render(<Pane pane={{ ...pane, tab }} active act={() => {}} onLayout={() => {}} steer={{ current: 0 }} />).container;
  };
  const flat = draw({ flat: FLAT });
  expect(screen.getByRole("img", { name: "Vue à plat, sous-dossiers compris (Ctrl B)" }).textContent).toBe("À plat");
  expect(flat.querySelector(".hold-crumb-tail")?.textContent).toBe("**\\*.*");
  expect(flat.querySelector(".hold-columns")?.textContent).toContain("Chemin");
  const empty = { title: "Aucun fichier", text: "« Vide » ne contient aucun fichier." };
  for (const view of ["details", "icons"] as const) {
    expect(draw({ flat: { ...FLAT, empty }, empty: true, view }).querySelector(".hold-flat-empty")?.textContent).toBe(
      "Aucun fichier« Vide » ne contient aucun fichier.",
    );
    // while it reads, nothing is said of the folder
    expect(draw({ flat: READING, empty: true, view }).textContent).not.toContain("vide");
    expect(draw({ empty: true, view }).textContent).toContain("Ce dossier est vide.");
  }
  expect(draw({}).querySelector(".hold-crumb-tail")?.textContent).toBe("*.*");
});
