// @vitest-environment jsdom
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { cellsOf, edgeOf, fitCells, tracksOf } from "../lib/columns";
import { RowCache } from "../lib/rowCache";
import type { Column, Row, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { ColumnHeaders } = await import("./ColumnHeaders");
const { FileList, renameSpan } = await import("./FileList");

const base = fixture.panes[0]!.tab as TabView;
const five: Column[] = [
  { id: "name", width: null },
  { id: "attributes", width: null },
  { id: "size", width: 100 },
  { id: "ext", width: null },
  { id: "modified", width: null },
];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("the grid follows the columns: their order, a width pulled, Dossier after Nom in a search's results", () => {
  expect(tracksOf(cellsOf(five, "folder"))).toBe("minmax(0, 1fr) 44px 100px 64px 128px");
  expect(cellsOf(five, "results").map((c) => c.id)).toEqual(["name", "folder", "attributes", "size", "ext", "modified"]);
  expect(tracksOf(cellsOf([five[0]!, five[3]!, five[4]!], "results"))).toBe("minmax(0, 1fr) 168px 32px 116px");
});

test("an edge resizes the column on the far side of Nom, so that it follows the pointer; Dossier takes none", () => {
  const cells = cellsOf(five, "results");
  expect(edgeOf(cells, 0)).toBeNull(); // Nom | Dossier
  expect(edgeOf(cells, 1)).toEqual({ id: "attributes", width: 44, sign: -1 }); // Dossier | Attr.
  expect(edgeOf(cells, 2)).toEqual({ id: "size", width: 100, sign: -1 });
  expect(edgeOf(cells, 5)).toBeNull(); // the last
  // before Nom, the columns are pinned left: an edge resizes the one at its left
  expect(edgeOf(cellsOf([five[2]!, five[0]!, five[3]!], "folder"), 0)).toEqual({ id: "size", width: 100, sign: 1 });
  expect(edgeOf(cellsOf([five[2]!, five[0]!, five[3]!], "folder"), 1)).toEqual({ id: "ext", width: 64, sign: -1 });
});

test("the rename field covers Nom, then Dossier and Ext. when they come right after it", () => {
  expect(renameSpan(cellsOf([five[0]!, five[3]!, five[2]!], "results"))).toBe(3);
  expect(renameSpan(cellsOf(five, "folder"))).toBe(1);
  expect(renameSpan(cellsOf([five[2]!, five[0]!, five[3]!], "folder"))).toBe(2);
});

test("the headers: Attr. says its letters and does not sort; the others sort", () => {
  const { container } = render(<ColumnHeaders tab={base} cells={cellsOf(five, "folder")} onPull={() => {}} />);
  const headers = [...container.querySelectorAll<HTMLButtonElement>(".hold-column")];
  expect(headers.map((h) => h.textContent?.replace(/ [↑↓]$/, ""))).toEqual(["Nom", "Attr.", "Taille", "Ext.", "Modifié"]);
  expect(headers[1]!.title).toBe("Attributs\u00a0: L lecture seule, C caché, S système, A archive");
  fireEvent.click(headers[1]!);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(headers[2]!);
  expect(invoke).toHaveBeenCalledWith("sort_by", expect.objectContaining({ column: "size" }));
});

test("pulling an edge redraws at once and keeps the width on release, said nowhere; a click sends nothing", () => {
  const pulled: unknown[] = [];
  const { container } = render(<ColumnHeaders tab={base} cells={cellsOf(five, "folder")} onPull={(p) => pulled.push(p)} />);
  const edge = container.querySelectorAll<HTMLElement>(".hold-column-edge")[1]!; // Attr. | Taille: Taille
  fireEvent.pointerDown(edge, { clientX: 500, pointerId: 1 });
  fireEvent.pointerMove(edge, { clientX: 470, pointerId: 1, buttons: 1 });
  fireEvent.pointerUp(edge, { clientX: 470, pointerId: 1 });
  expect(pulled).toEqual([{ id: "size", width: 130 }]);
  expect(invoke.mock.calls).toEqual([["column_width", { id: "size", width: 130 }]]);
  invoke.mockClear();
  fireEvent.pointerDown(edge, { clientX: 500, pointerId: 1 });
  fireEvent.pointerUp(edge, { clientX: 500, pointerId: 1 });
  expect(invoke).not.toHaveBeenCalled();
  // (the narrowest width Hold keeps)
  fireEvent.pointerDown(edge, { clientX: 500, pointerId: 1 });
  fireEvent.pointerMove(edge, { clientX: 1000, pointerId: 1, buttons: 1 });
  expect(pulled.at(-1)).toEqual({ id: "size", width: 24 });
});

test("the rows' cells follow the columns; Attr. writes the letters, nothing without any", async () => {
  const rows: Row[] = [
    ["rapport", "pdf", "1 Ko", "21/12/2026 10:12", "file", null, 0, "LA", null],
    ["notes", "txt", "2 Ko", "21/12/2026 10:13", "file", null, 0, "", null],
  ];
  const tab: TabView = { ...base, rowCount: 2, cursor: 0, generation: 3, results: null, rename: null };
  const cache = new RowCache(
    async (_t, generation, start) => ({ generation, start, rows }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 1);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cells={cellsOf(five, "folder")} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const options = [...container.querySelectorAll('[role="option"]')];
  expect([...options[0]!.children].map((c) => c.className)).toEqual([
    "hold-row-name",
    "hold-row-attr",
    "hold-row-size",
    "hold-row-ext",
    "hold-row-date",
  ]);
  expect(options[0]!.querySelector(".hold-row-attr")!.textContent).toBe("LA");
  expect(options[1]!.querySelector(".hold-row-attr")!.textContent).toBe("");
});

test("a pointer lost or Échap during the gesture puts the width back and keeps nothing (review-qa F2)", () => {
  const pulled: unknown[] = [];
  const { container } = render(<ColumnHeaders tab={base} cells={cellsOf(five, "folder")} onPull={(p) => pulled.push(p)} />);
  const edge = container.querySelectorAll<HTMLElement>(".hold-column-edge")[1]!;
  fireEvent.pointerDown(edge, { clientX: 500, pointerId: 1 });
  fireEvent.pointerMove(edge, { clientX: 470, pointerId: 1, buttons: 1 });
  fireEvent(edge, new Event("lostpointercapture", { bubbles: true }));
  fireEvent.pointerMove(edge, { clientX: 440, pointerId: 1, buttons: 1 });
  fireEvent.pointerUp(edge, { clientX: 440, pointerId: 1 });
  expect(pulled).toEqual([{ id: "size", width: 130 }, null]);
  pulled.length = 0;
  fireEvent.pointerDown(edge, { clientX: 500, pointerId: 1 });
  fireEvent.pointerMove(edge, { clientX: 460, pointerId: 1, buttons: 1 });
  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.pointerUp(edge, { clientX: 460, pointerId: 1 });
  expect(pulled).toEqual([{ id: "size", width: 140 }, null]);
  pulled.length = 0;
  // a move with no button held (its release unseen) moves nothing
  fireEvent.pointerDown(edge, { clientX: 500, pointerId: 1 });
  fireEvent.pointerMove(edge, { clientX: 520, pointerId: 1, buttons: 0 });
  fireEvent.pointerCancel(edge, { pointerId: 1 });
  expect(pulled).toEqual([null]);
  expect(invoke).not.toHaveBeenCalled();
});

test("columns stepped aside for lack of room: « ⋯ n » ends the headers, and the name carries its extension again", async () => {
  const rows: Row[] = [
    ["rapport", "pdf", "1 Ko", "21/12/2026 10:12", "file", null, 0, "", null],
    ["Factures", "", "<DIR>", "21/12/2026 10:13", "dir", null, 0, "", null],
  ];
  const tab: TabView = { ...base, rowCount: 2, cursor: 0, generation: 3, results: null, rename: null, sort: { key: "modified", dir: "asc" } };
  const cache = new RowCache(
    async (_t, generation, start) => ({ generation, start, rows }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 1);
  await act(async () => {});
  const { cells, aside } = fitCells(cellsOf([five[0]!, five[3]!, five[2]!, five[4]!], "folder"), 332);
  const headers = render(<ColumnHeaders tab={tab} cells={cells} aside={aside} onPull={() => {}} />).container;
  const more = headers.querySelector(".hold-column-more")!;
  expect(more.textContent).toBe("⋯ 2");
  expect(more.getAttribute("title")).toContain("Masqué faute de place\u00a0: Ext., Modifié.");
  expect(more.getAttribute("title")).toContain("Trié par Modifié.");
  const list = render(<FileList tab={tab} cells={cells} extAside cache={cache} onLayout={() => {}} steer={{ current: 0 }} />).container;
  const names = [...list.querySelectorAll(".hold-row-name .hold-ellipsis")].map((n) => n.textContent);
  expect(names).toEqual(["rapport.pdf", "Factures"]);
  expect(list.querySelector(".hold-row-ext")).toBeNull();
});
