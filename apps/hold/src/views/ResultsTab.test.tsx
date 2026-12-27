// @vitest-environment jsdom
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { PaneView, ResultsTab, Row } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { Pane } = await import("./Pane");

const base = fixture.panes[0] as PaneView;
const LONG = "2024\\client-moreau\\factures\\trimestre-1\\envoyées";

/** The pane of a results tab, as the core sends it: « Recherche : *.pdf », no drive, two rows. */
function results(more: Partial<ResultsTab> = {}): PaneView {
  return {
    ...base,
    tabs: [base.tabs[0]!, { id: 99, title: "Recherche : *.pdf", locked: false, kind: null }],
    activeTab: 1,
    tab: {
      ...base.tab,
      id: 99,
      path: "<résultats 1>",
      drive: "",
      crumbs: [],
      rowCount: 2,
      cursor: 0,
      empty: false,
      listing: "ready",
      sort: { key: "folder", dir: "asc" },
      results: {
        line: "*.pdf · contenu « facture » · dans D:\\Projets",
        status: "Recherche… 12 430 fichiers lus · 37 trouvés · D:\\Projets\\2024\\…",
        running: true,
        excludedLine: null,
        ...more,
      },
    },
  };
}

const row = (name: string): Row => [name, "pdf", "212 Ko", "28/03/2024 17:02", "file", null, 0, null, null];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation((command: string) =>
    Promise.resolve(
      command === "rows"
        ? {
            generation: base.tab.generation,
            start: 0,
            rows: [row("facture-2024-031.pdf"), row("devis-signé-moreau.pdf")],
            folders: [
              [LONG, `D:\\Projets\\${LONG}`],
              ["", "D:\\Projets"],
            ],
          }
        : undefined,
    ),
  );
});
afterEach(cleanup);

const draw = (pane: PaneView) =>
  render(<Pane pane={pane} active act={() => {}} onLayout={() => {}} steer={{ current: 0 }} />).container.querySelector("section")!;

test("a results tab: the magnifier on its tab, « Résultats » in the chip, the search in words", () => {
  const section = draw(results());
  expect(section.classList.contains("is-results")).toBe(true);
  const [folder, found] = screen.getAllByRole("tab");
  expect(found!.querySelector('[aria-label="Résultats de recherche"]')).not.toBeNull();
  expect(folder!.querySelector('[aria-label="Résultats de recherche"]')).toBeNull();
  const chip = screen.getByRole("button", { name: /Résultats/ });
  expect(chip.getAttribute("title")).toBe("Résultats de recherche");
  const line = section.querySelector(".hold-results-line")!;
  expect(line.textContent).toBe("*.pdf · contenu « facture » · dans D:\\Projets");
  expect(line.getAttribute("title")).toBe(line.textContent);
});

test("the Dossier column follows Nom, sorted by it here; the folder is cut by the middle, whole in its tip", async () => {
  const section = draw(results());
  const heads = [...section.querySelectorAll(".hold-column")].map((h) => h.textContent);
  expect(heads).toEqual(["Nom", "Dossier ↑", "Ext.", "Taille", "Modifié"]);
  await waitFor(() => expect(section.querySelectorAll(".hold-row-folder")).toHaveLength(2));
  const [first, second] = [...section.querySelectorAll(".hold-row-folder")];
  expect([...first!.textContent!].length).toBe(24);
  expect(first!.textContent!.startsWith("2024\\")).toBe(true);
  expect(first!.textContent!.endsWith("envoyées")).toBe(true);
  expect(first!.textContent).toContain("…");
  expect(first!.getAttribute("title")).toBe(`D:\\Projets\\${LONG}`);
  expect(second!.textContent).toBe("");
  expect(second!.getAttribute("title")).toBe("D:\\Projets");
});

test("the status line follows the search, the coral bar runs while it does", () => {
  const { rerender } = render(<Pane pane={results()} active act={() => {}} onLayout={() => {}} steer={{ current: 0 }} />);
  expect(screen.getByRole("status").textContent).toBe("Recherche… 12 430 fichiers lus · 37 trouvés · D:\\Projets\\2024\\…");
  expect(screen.getByRole("progressbar", { name: "Recherche en cours" })).toBeTruthy();
  const done = results({ running: false, status: "37 trouvés dans 12 430 fichiers, en 4,2 s · 12 en ligne non lus · 3 refusés" });
  rerender(<Pane pane={done} active act={() => {}} onLayout={() => {}} steer={{ current: 0 }} />);
  expect(screen.getByRole("status").textContent).toBe("37 trouvés dans 12 430 fichiers, en 4,2 s · 12 en ligne non lus · 3 refusés");
  expect(screen.queryByRole("progressbar", { name: "Recherche en cours" })).toBeNull();
});

test("a search on all the indexed drives has the gray line", () => {
  const excluded = "AppData, node_modules et .git ne sont pas cherchés : choisissez un dossier pour y chercher.";
  const section = draw(results({ excludedLine: excluded }));
  expect(section.querySelector(".hold-results-note")!.textContent).toBe(excluded);
});

test("a folder's tab has none of it", () => {
  const section = draw(base);
  expect(section.classList.contains("is-results")).toBe(false);
  expect(section.querySelector(".hold-results-line")).toBeNull();
  expect([...section.querySelectorAll(".hold-column")].map((h) => h.textContent)).not.toContain("Dossier");
  expect(screen.queryByRole("progressbar", { name: "Recherche en cours" })).toBeNull();
});
