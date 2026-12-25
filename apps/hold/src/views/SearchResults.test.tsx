// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { SearchRow, SearchView } from "../lib/snapshot";
import { contentTooParts, nameParts, SearchResults, wheelSteps } from "./SearchResults";

afterEach(cleanup);

const row = (name: string, n: number, more: Partial<SearchRow> = {}): SearchRow => ({
  name,
  highlight: [],
  folder: `D:\\Projets\\atelier-bois\\admin\\${n}`,
  isDir: false,
  icon: "t:pdf:16",
  size: null,
  modified: null,
  ...more,
});

/** The view of « facture » as the core's reference test gives it (`search_view_json_for_the_views`). */
const view = (more: Partial<SearchView> = {}): SearchView => ({
  open: true,
  text: "facture",
  rows: Array.from({ length: 12 }, (_, n) => row(`facture-${n}.pdf`, n, { highlight: [[0, 7]] })),
  first: 0,
  total: 1284,
  chosen: 1,
  countLine: "1 284 résultats",
  indexLine: "Index à jour · 3 lecteurs",
  building: null,
  notice: null,
  excludedLine: null,
  emptyLine: null,
  history: [],
  footer: [
    ["Entrée", "ouvrir"],
    ["Ctrl Entrée", "dans l'autre volet"],
  ],
  contentToo: null,
  scope: { everywhere: true, label: "Partout", path: null },
  ...more,
});

const noop = () => {};
const options = () => screen.getAllByRole("option");

test("nameParts cuts a name around its coral parts, in UTF-16 units", () => {
  expect(nameParts("Œuvre été.txt", [[6, 9]])).toEqual([
    { text: "Œuvre ", hit: false },
    { text: "été", hit: true },
    { text: ".txt", hit: false },
  ]);
  expect(
    nameParts("facture-facture", [
      [0, 7],
      [8, 15],
    ]).map((p) => p.hit),
  ).toEqual([true, false, true]);
  // (a part past the end is cut to the name)
  expect(nameParts("abc", [[1, 10]])).toEqual([
    { text: "a", hit: false },
    { text: "bc", hit: true },
  ]);
  expect(nameParts("😀a", [[2, 3]])).toEqual([
    { text: "😀", hit: false },
    { text: "a", hit: true },
  ]);
});

test("highlight_in_coral_bold: the parts found are their own spans, the rest plain", () => {
  render(
    <SearchResults
      view={view({ rows: [row("Œuvre été.txt", 0, { highlight: [[6, 9]] })], total: 1, chosen: 0 })}
      onPick={noop}
      onStep={noop}
      onNotice={noop}
    />,
  );
  const name = document.querySelector(".hold-search-name")!;
  expect(name.textContent).toBe("Œuvre été.txt");
  expect([...name.querySelectorAll(".hold-search-hit")].map((s) => s.textContent)).toEqual(["été"]);
});

test("results_show_12_and_scroll: 12 rows from `first`, the chosen one marked; the wheel steps", () => {
  const onStep = vi.fn();
  const rows = Array.from({ length: 12 }, (_, n) => row(`facture-${12 + n}.pdf`, n));
  render(<SearchResults view={view({ rows, first: 12, chosen: 15 })} onPick={noop} onStep={onStep} onNotice={noop} />);
  expect(options()).toHaveLength(12);
  expect(options().map((o) => o.getAttribute("aria-selected"))).toEqual(Array.from({ length: 12 }, (_, n) => String(n === 3)));
  expect(options()[3]!.classList.contains("is-chosen")).toBe(true);
  fireEvent.wheel(screen.getByRole("listbox"), { deltaY: 120 });
  fireEvent.wheel(screen.getByRole("listbox"), { deltaY: -40 });
  expect(onStep.mock.calls).toEqual([[3], [-1]]);
});

test("the wheel steps a row each 36 px: a touchpad's small events add up, a turn back drops the rest", () => {
  const onStep = vi.fn();
  render(<SearchResults view={view()} onPick={noop} onStep={onStep} onNotice={noop} />);
  const list = screen.getByRole("listbox");
  for (let n = 0; n < 20; n++) fireEvent.wheel(list, { deltaY: 4 });
  // 80 px: two rows, 8 px left
  expect(onStep.mock.calls).toEqual([[1], [1]]);
  onStep.mockClear();
  fireEvent.wheel(list, { deltaY: -30 });
  expect(onStep).not.toHaveBeenCalled();
  fireEvent.wheel(list, { deltaY: -6 });
  expect(onStep.mock.calls).toEqual([[-1]]);
});

test("wheelSteps: lines are rows, a page is the 12 shown", () => {
  expect(wheelSteps(0, { deltaY: 3, deltaMode: 1 })).toEqual({ rows: 3, rest: 0 });
  expect(wheelSteps(0, { deltaY: -1, deltaMode: 2 })).toEqual({ rows: -12, rest: 0 });
  expect(wheelSteps(20, { deltaY: 20, deltaMode: 0 })).toEqual({ rows: 1, rest: 4 });
});

test("header_footer_texts: the count, the index line, the keys and what they do, all Rust's", () => {
  render(<SearchResults view={view()} onPick={noop} onStep={noop} onNotice={noop} />);
  expect(document.querySelector(".hold-search-count")!.textContent).toBe("1 284 résultats");
  expect(document.querySelector(".hold-search-index")!.textContent).toBe("Index à jour · 3 lecteurs");
  const foot = document.querySelector(".hold-search-foot")!;
  expect(foot.textContent).toBe("Entrée\u00a0ouvrir\u00a0\u00a0·\u00a0\u00a0Ctrl Entrée\u00a0dans l'autre volet");
  expect([...foot.querySelectorAll(".hold-search-key")].map((k) => k.textContent)).toEqual(["Entrée", "Ctrl Entrée"]);
});

test("the first walk shows its coral bar, the excluded folders their gray line, no name its own line", () => {
  render(
    <SearchResults
      view={view({
        rows: [],
        total: 0,
        chosen: null,
        countLine: null,
        building: 62,
        excludedLine: "AppData, node_modules et .git ne sont pas indexés",
        emptyLine: "Aucun nom ne contient « facture 2025 ».",
        footer: null,
      })}
      onPick={noop}
      onStep={noop}
      onNotice={noop}
    />,
  );
  const bar = screen.getByRole("progressbar", { name: "Construction de l'index" });
  expect(bar.getAttribute("aria-valuenow")).toBe("62");
  expect((bar.firstElementChild as HTMLElement).style.width).toBe("62%");
  expect(screen.getByText("AppData, node_modules et .git ne sont pas indexés")).toBeTruthy();
  expect(screen.getByText("Aucun nom ne contient « facture 2025 ».")).toBeTruthy();
  expect(document.querySelector(".hold-search-foot")).toBeNull();
});

test("no name found: « Chercher aussi dans le contenu » is the chosen option, its keys apart; a click asks for it", () => {
  const onContent = vi.fn();
  render(
    <SearchResults
      view={view({
        rows: [],
        total: 0,
        chosen: null,
        countLine: null,
        emptyLine: "Aucun nom ne contient « facture 2025 ».",
        contentToo: "Chercher aussi dans le contenu (Alt Maj F7)",
      })}
      onPick={noop}
      onStep={noop}
      onNotice={noop}
      onContent={onContent}
    />,
  );
  const option = screen.getByRole("option", { name: /Chercher aussi dans le contenu/ });
  expect(option.getAttribute("aria-selected")).toBe("true");
  expect(screen.getByText("Alt Maj F7").className).toBe("hold-search-key-mono");
  fireEvent.click(option);
  expect(onContent).toHaveBeenCalledTimes(1);
});

test("contentTooParts: the words, then the keys in their parentheses", () => {
  expect(contentTooParts("Chercher aussi dans le contenu (Alt Maj F7)")).toEqual(["Chercher aussi dans le contenu", "Alt Maj F7"]);
  expect(contentTooParts("Chercher dans le contenu")).toEqual(["Chercher dans le contenu", ""]);
});

test("click_opens_like_enter: a click picks the row by its index among all the results", () => {
  const onPick = vi.fn();
  render(<SearchResults view={view({ first: 12, chosen: 12 })} onPick={onPick} onStep={noop} onNotice={noop} />);
  fireEvent.click(options()[2]!);
  expect(onPick).toHaveBeenCalledWith(14);
});

test("the field empty: the past searches with their dates, a click takes one again", () => {
  const onPick = vi.fn();
  const history = [
    { text: "facture", date: "aujourd'hui 09:12" },
    { text: "*.pdf contrat", date: "hier 18:05" },
  ];
  render(
    <SearchResults
      view={view({
        text: "",
        rows: [],
        total: 0,
        chosen: 0,
        countLine: null,
        history,
        footer: [
          ["Entrée", "reprendre"],
          ["Suppr", "retirer de la liste"],
        ],
      })}
      onPick={onPick}
      onStep={noop}
      onNotice={noop}
    />,
  );
  expect(options().map((o) => o.textContent)).toEqual(["factureaujourd'hui 09:12", "*.pdf contrathier 18:05"]);
  expect(options()[0]!.getAttribute("aria-selected")).toBe("true");
  fireEvent.click(options()[1]!);
  expect(onPick).toHaveBeenCalledWith(1);
});

test("late_size_and_date_do_not_move_the_chosen_row: their cells are there before they come", () => {
  const before = view({ rows: [row("a.pdf", 0), row("b.pdf", 1)], total: 2, chosen: 1 });
  const { rerender } = render(<SearchResults view={before} onPick={noop} onStep={noop} onNotice={noop} />);
  const chosen = options()[1]!;
  const cells = chosen.children.length;
  expect(chosen.querySelector(".hold-search-size")!.textContent).toBe("");
  const after = view({
    rows: [
      row("a.pdf", 0, { size: "184\u00a0Ko", modified: "22/12/2026 16:08" }),
      row("b.pdf", 1, { size: "176\u00a0Ko", modified: "15/12/2026 09:31" }),
    ],
    total: 2,
    chosen: 1,
  });
  rerender(<SearchResults view={after} onPick={noop} onStep={noop} onNotice={noop} />);
  // the same row, the same cells: only their text came
  expect(options()[1]).toBe(chosen);
  expect(chosen.children.length).toBe(cells);
  expect(chosen.getAttribute("aria-selected")).toBe("true");
  expect(chosen.querySelector(".hold-search-size")!.textContent).toBe("176\u00a0Ko");
  expect(chosen.querySelector(".hold-search-date")!.textContent).toBe("15/12/2026 09:31");
});

test("add_drive_button_sends_the_letter: the index line's button hands its notice over", () => {
  const onNotice = vi.fn();
  const notice = { kind: "addDrive", letter: "E", label: "Indexer E: (clé USB)" } as const;
  render(
    <SearchResults view={view({ indexLine: "2 lecteurs indexés · E: et F: non indexés", notice })} onPick={noop} onStep={noop} onNotice={onNotice} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Indexer E: (clé USB)" }));
  expect(onNotice.mock.calls).toEqual([[notice]]);
  expect(screen.getAllByRole("button")).toHaveLength(1);
});

test("a press on the list leaves the keyboard in the field", () => {
  render(<SearchResults view={view()} onPick={noop} onStep={noop} onNotice={noop} />);
  const press = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
  options()[0]!.dispatchEvent(press);
  expect(press.defaultPrevented).toBe(true);
});
