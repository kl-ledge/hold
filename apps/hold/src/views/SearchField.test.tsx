// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { SearchView } from "../lib/snapshot";

const calls: unknown[][] = [];
const record =
  (name: string) =>
  (...args: unknown[]) => {
    calls.push([name, ...args]);
    return Promise.resolve();
  };
vi.mock("../lib/ipc", () => ({
  intents: { act: record("act"), installUpdate: record("installUpdate") },
  searchText: record("searchText"),
  searchStep: record("searchStep"),
  searchPick: record("searchPick"),
  searchLeave: record("searchLeave"),
  indexAddDrive: record("indexAddDrive"),
  indexRetry: record("indexRetry"),
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));

const { SearchField } = await import("./SearchField");
const { TitleBar, pathBesideSearch } = await import("./TitleBar");

const view = (more: Partial<SearchView> = {}): SearchView => ({
  open: true,
  text: "",
  rows: [],
  first: 0,
  total: 0,
  chosen: null,
  countLine: null,
  indexLine: "Index à jour · 3 lecteurs",
  building: null,
  notice: null,
  excludedLine: null,
  emptyLine: null,
  history: [],
  footer: null,
  contentToo: null,
  scope: { everywhere: true, label: "Partout", path: null },
  ...more,
});

const width = window.innerWidth;
beforeEach(() => {
  calls.length = 0;
});
afterEach(() => {
  cleanup();
  window.innerWidth = width;
});

const box = () => screen.getByRole("searchbox", { name: "Rechercher" }) as HTMLInputElement;
const idle = { state: "idle" } as const;
const LONG = "C:\\Users\\jdupont\\Documents\\Comptabilité\\2025\\Relevés bancaires\\Banque postale\\Trimestre 4";

test("the field: its placeholder, Ctrl F in gray, the index's state in its tooltip", () => {
  render(<SearchField view={null} tip="Index à jour · 3 lecteurs" />);
  expect(box().placeholder).toBe("Rechercher dans ce dossier");
  expect(document.querySelector(".hold-search-scope")).toBeNull();
  expect(document.querySelector(".hold-search-kbd")!.textContent).toBe("Ctrl F");
  expect(document.querySelector(".hold-search-field")!.getAttribute("title")).toBe("Index à jour · 3 lecteurs");
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("field_grows_to_480_and_path_shortens: open, it is wide and the path is cut by the middle", () => {
  window.innerWidth = 1280;
  const { rerender } = render(<TitleBar path={LONG} update={idle} split={false} onSplit={() => {}} search={null} />);
  expect(document.querySelector(".hold-search")!.classList.contains("is-open")).toBe(false);
  expect(document.querySelector(".hold-titlebar-path")!.textContent).toBe(LONG);
  rerender(<TitleBar path={LONG} update={idle} split={false} onSplit={() => {}} search={view({ text: "facture" })} />);
  expect(document.querySelector(".hold-search")!.classList.contains("is-open")).toBe(true);
  const path = document.querySelector(".hold-titlebar-path")!.textContent!;
  expect([...path].length).toBe(56);
  expect(path.startsWith("C:\\Users\\")).toBe(true);
  expect(path.endsWith("\\Trimestre 4")).toBe(true);
  expect(path).toContain("…");
});

test("beside the open field the path is as long as the window lets it: shorter under 1280 px, never under 12", () => {
  expect(pathBesideSearch(1280)).toBe(56);
  expect(pathBesideSearch(1100)).toBe(30);
  expect(pathBesideSearch(960)).toBe(12);
  expect(pathBesideSearch(1600)).toBe(101);
  window.innerWidth = 1100;
  render(<TitleBar path={LONG} update={idle} split={false} onSplit={() => {}} search={view({ text: "facture" })} />);
  const path = document.querySelector(".hold-titlebar-path")!.textContent!;
  expect([...path].length).toBe(30);
  expect(path.endsWith("\\Trimestre 4")).toBe(true);
});

test("below_960_px_it_is_a_magnifier, which opens the field with the cursor in it", () => {
  window.innerWidth = 900;
  render(<SearchField view={null} tip="Index à jour · 3 lecteurs" />);
  expect(screen.queryByRole("searchbox")).toBeNull();
  const glass = screen.getByRole("button", { name: "Rechercher" });
  expect(glass.classList.contains("hold-search-magnifier")).toBe(true);
  fireEvent.click(glass);
  expect(document.activeElement).toBe(box());
  expect(calls).toEqual([["act", "searchEverywhere", 1, 1]]);
});

test("the window narrowed below 960 px turns the closed field into the magnifier", () => {
  render(<SearchField view={null} tip="" />);
  expect(box()).toBeTruthy();
  act(() => {
    window.innerWidth = 959;
    window.dispatchEvent(new Event("resize"));
  });
  expect(screen.queryByRole("searchbox")).toBeNull();
  expect(screen.getByRole("button", { name: "Rechercher" })).toBeTruthy();
});

test("focus() puts the cursor in the field and selects its text; Rust is told once", () => {
  const ref = createRef<import("./SearchField").SearchFieldHandle>();
  render(<SearchField ref={ref} view={view({ open: false, text: "facture" })} tip="" />);
  act(() => ref.current!.focus());
  expect(document.activeElement).toBe(box());
  expect([box().selectionStart, box().selectionEnd]).toEqual([0, 7]);
  expect(calls).toEqual([["act", "searchEverywhere", 1, 1]]);
});

test("each letter goes to Rust; its echo, late, never takes back what was typed since", () => {
  const { rerender } = render(<SearchField view={view()} tip="" />);
  fireEvent.change(box(), { target: { value: "f" } });
  fireEvent.change(box(), { target: { value: "fa" } });
  fireEvent.change(box(), { target: { value: "fac" } });
  expect(calls).toEqual([
    ["searchText", "f"],
    ["searchText", "fa"],
    ["searchText", "fac"],
  ]);
  rerender(<SearchField view={view({ text: "f" })} tip="" />);
  expect(box().value).toBe("fac");
  // (another snapshot of the same moment: the size of a row read)
  rerender(<SearchField view={view({ text: "f", total: 1 })} tip="" />);
  expect(box().value).toBe("fac");
  rerender(<SearchField view={view({ text: "fac" })} tip="" />);
  expect(box().value).toBe("fac");
});

test("a text Rust sets itself replaces the field's: Échap empties it, a past search is taken again", () => {
  const { rerender } = render(<SearchField view={view()} tip="" />);
  fireEvent.change(box(), { target: { value: "facture" } });
  rerender(<SearchField view={view({ text: "facture" })} tip="" />);
  rerender(<SearchField view={view({ text: "" })} tip="" />);
  expect(box().value).toBe("");
  rerender(<SearchField view={view({ text: "*.pdf contrat" })} tip="" />);
  expect(box().value).toBe("*.pdf contrat");
});

test("Rust closing the list takes the keyboard back; the field losing it tells Rust", () => {
  const ref = createRef<import("./SearchField").SearchFieldHandle>();
  const { rerender } = render(<SearchField ref={ref} view={view({ open: false })} tip="" />);
  act(() => ref.current!.focus());
  rerender(<SearchField ref={ref} view={view()} tip="" />);
  calls.length = 0;
  // Entrée opened a result: Rust closed it
  rerender(<SearchField ref={ref} view={null} tip="" />);
  expect(document.activeElement).not.toBe(box());
  expect(calls).toEqual([]);
  // a click elsewhere
  rerender(<SearchField ref={ref} view={view()} tip="" />);
  act(() => box().focus());
  act(() => box().blur());
  expect(calls).toEqual([["searchLeave"]]);
});

test("the list shows while open with a text or past searches; its buttons and rows reach Rust", () => {
  const notice = { kind: "retry", letter: "D", label: "Réessayer" } as const;
  const { rerender } = render(<SearchField view={view()} tip="" />);
  expect(screen.queryByRole("listbox")).toBeNull();
  rerender(
    <SearchField
      view={view({
        text: "x",
        notice,
        rows: [{ name: "x.txt", highlight: [[0, 1]], folder: "D:\\", isDir: false, icon: "t:txt:16", size: null, modified: null }],
        total: 1,
        chosen: 0,
      })}
      tip=""
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Réessayer" }));
  fireEvent.click(screen.getByRole("option"));
  expect(calls).toEqual([
    ["indexRetry", "D"],
    ["searchPick", 0],
  ]);
  calls.length = 0;
  rerender(
    <SearchField
      view={view({
        notice: { kind: "addDrive", letter: "E", label: "Indexer E: (clé USB)" },
        history: [{ text: "facture", date: "hier 18:05" }],
        chosen: 0,
      })}
      tip=""
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Indexer E: (clé USB)" }));
  expect(calls).toEqual([["indexAddDrive", "E"]]);
  // (the cross « Ne plus proposer pour E: » comes with lot 6)
  expect(screen.queryByRole("button", { name: "Ne plus proposer pour E:" })).toBeNull();
  rerender(<SearchField view={view({ open: false, text: "x" })} tip="" />);
  expect(screen.queryByRole("listbox")).toBeNull();
});

test("the scope shows before the text while open: the folder or « Partout »; a click changes it and leaves the cursor in the field", () => {
  const scope = { everywhere: false, label: "Projets", path: "D:\\Projets" };
  const { rerender } = render(<SearchField view={view({ scope })} tip="Index à jour · 3 lecteurs" />);
  act(() => box().focus());
  calls.length = 0;
  const pill = () => document.querySelector<HTMLElement>(".hold-search-scope")!;
  expect(pill().textContent).toBe("Projets");
  expect(pill().getAttribute("title")).toBe("D:\\Projets");
  expect(box().placeholder).toBe("Rechercher dans ce dossier");
  // (a press on it does not take the cursor from the field)
  expect(fireEvent.mouseDown(pill())).toBe(false);
  fireEvent.click(pill());
  expect(calls).toEqual([["act", "searchScope", 1, 1]]);
  expect(document.activeElement).toBe(box());
  rerender(<SearchField view={view()} tip="Index à jour · 3 lecteurs" />);
  expect(pill().textContent).toBe("Partout");
  expect(pill().getAttribute("title")).toBe("Index à jour · 3 lecteurs");
  expect(box().placeholder).toBe("Rechercher partout");
  rerender(<SearchField view={view({ open: false, text: "x" })} tip="" />);
  act(() => box().blur());
  expect(document.querySelector(".hold-search-scope")).toBeNull();
});

test("a long folder name is cut by the middle in the scope", () => {
  render(<SearchField view={view({ scope: { everywhere: false, label: "Relevés bancaires 2025 trimestre 4", path: "C:\\x" } })} tip="" />);
  const pill = document.querySelector(".hold-search-scope")!.textContent!;
  expect([...pill].length).toBe(18);
  expect(pill).toContain("…");
});

test("a press on the magnifier or « Ctrl F » keeps the cursor in the field, or puts it there", () => {
  render(<SearchField view={view()} tip="" />);
  for (const part of [".hold-search-glass", ".hold-search-kbd"]) {
    act(() => box().blur());
    expect(fireEvent.mouseDown(document.querySelector(part)!), part).toBe(false);
    expect(document.activeElement, part).toBe(box());
  }
  calls.length = 0;
  fireEvent.click(document.querySelector(".hold-search-glass")!);
  expect(calls).toEqual([]);
  // (in the text, the press places the caret)
  expect(fireEvent.mouseDown(box())).toBe(true);
});
