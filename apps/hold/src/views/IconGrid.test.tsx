// @vitest-environment jsdom
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { Steer } from "../lib/followCursor";
import { RowCache } from "../lib/rowCache";
import { ROW_MARKED, type Row, type TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { IconGrid, TILE } = await import("./IconGrid");

const base = { ...(fixture.panes[0]!.tab as TabView), view: "icons" } as TabView;
const row = (n: number): Row => [`IMG_${n}`, "jpg", "0 o", "21/12/2026 10:12", "file", null, 0, null, null];
const pitchX = TILE.width + TILE.gap;
const pitchY = TILE.height + TILE.gap;
// the box before layout (useViewport's stand-in): 900 × 600, so 7 tiles a line, 4 lines a page
const COLUMNS = 7;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(() => {
  // (a press the test did not let go ends here, as the button would)
  fireEvent.mouseUp(window, { button: 0 });
  cleanup();
  vi.restoreAllMocks();
});

/** A cache that answers every page at once, generated. */
function instant(tab: TabView) {
  const cache = new RowCache(
    async (_tab, generation, start, count) => ({ generation, start, rows: Array.from({ length: count }, (_, n) => row(start + n)) }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  return cache;
}

test("100 000 entries put fewer than 200 tiles in the DOM, laid out in lines", async () => {
  const tab: TabView = { ...base, rowCount: 100_000, cursor: 0, generation: 9 };
  const cache = instant(tab);
  cache.ensure(0, 20);
  await act(async () => {});
  const layout = vi.fn();
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={layout} steer={{ current: 0 }} />);
  await act(async () => {});
  const tiles = [...container.querySelectorAll<HTMLElement>('[role="option"]')];
  expect(tiles.length).toBeGreaterThan(0);
  expect(tiles.length).toBeLessThan(200);
  // PgDn moves a page of tiles, its lines times its columns; ↑ and ↓ a line
  expect(layout).toHaveBeenLastCalledWith(4 * COLUMNS, COLUMNS);
  // the 9th tile starts the second line, second column
  expect(tiles[8]!.style.left).toBe(`${TILE.pad + pitchX}px`);
  expect(tiles[8]!.style.top).toBe(`${TILE.pad + pitchY}px`);
  // the whole name, extension included
  expect(tiles[8]!.textContent).toBe("IMG_8.jpg");
});

test("a click puts the cursor on the tile, a double click opens it", async () => {
  const tab: TabView = { ...base, rowCount: 10, cursor: 0, generation: 9 };
  const cache = instant(tab);
  cache.ensure(0, 9);
  await act(async () => {});
  const steer = { current: 0 };
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={steer} />);
  const tile = container.querySelectorAll('[role="option"]')[3]!;
  fireEvent.mouseDown(tile, { button: 0 });
  expect(invoke).toHaveBeenCalledWith("cursor_to", { tab: tab.id, generation: 9, row: 3 });
  fireEvent.doubleClick(tile);
  expect(invoke).toHaveBeenCalledWith("open_row", { tab: tab.id, generation: 9, row: 3 });
  expect(steer.current).toBe(2);
});

test("Ctrl click marks a tile, Shift click the tiles from the cursor's; a marked tile is selected", async () => {
  const tab: TabView = { ...base, rowCount: 4, cursor: 0, generation: 9 };
  const cache = new RowCache(
    async (_tab, generation, start, count) => ({
      generation,
      start,
      rows: Array.from({ length: count }, (_, n): Row => [
        `f${start + n}`,
        "txt",
        "1 Ko",
        "",
        "file",
        null,
        start + n === 1 ? ROW_MARKED : 0,
        null,
        null,
      ]),
    }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 3);
  await act(async () => {});
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const tiles = [...container.querySelectorAll('[role="option"]')];
  expect(tiles.map((t) => t.getAttribute("aria-selected"))).toEqual(["false", "true", "false", "false"]);
  expect(tiles[1]!.classList.contains("is-marked")).toBe(true);
  expect(container.querySelector('[role="listbox"]')!.getAttribute("aria-multiselectable")).toBe("true");
  fireEvent.mouseDown(tiles[3]!, { button: 0, ctrlKey: true });
  expect(invoke).toHaveBeenCalledWith("mark_row", { tab: tab.id, generation: 9, row: 3 });
  fireEvent.mouseDown(tiles[3]!, { button: 0, shiftKey: true });
  expect(invoke).toHaveBeenCalledWith("mark_range", { tab: tab.id, generation: 9, row: 3 });
});

test("a key brings the cursor's line into view", () => {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
  const steer = { current: 0 };
  const tab: TabView = { ...base, rowCount: 1000, cursor: 0, generation: 9 };
  const cache = instant(tab);
  const { container, rerender } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={steer} />);
  const grid = container.querySelector(".hold-grid") as HTMLElement;
  expect(grid.scrollTop).toBe(0);
  steer.current++;
  // entry 70 is on line 10
  rerender(<IconGrid tab={{ ...tab, cursor: 70 }} cache={cache} onLayout={() => {}} steer={steer} />);
  expect(grid.scrollTop).toBe(TILE.pad + 10 * pitchY + TILE.height + 4 - 600);
  const selected = container.querySelector('[aria-current="true"]') as HTMLElement;
  expect(selected.style.top).toBe(`${TILE.pad + 10 * pitchY}px`);
});

test("a grid drawn again is where it was, at a width of another number of columns than the stand-in's", () => {
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(400);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(300);
  const steer: Steer = { current: 0, places: new Map() };
  const tab: TabView = { ...base, rowCount: 1000, cursor: 70, generation: 9 };
  const cache = instant(tab);
  const draw = () => render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={steer} />);
  const first = draw();
  const grid = first.container.querySelector(".hold-grid") as HTMLElement;
  grid.scrollTop = 9000;
  fireEvent.scroll(grid);
  first.unmount();
  expect((draw().container.querySelector(".hold-grid") as HTMLElement).scrollTop).toBe(9000);
});

test("a tile shows its thumbnail in the art box once the grid stands still", async () => {
  vi.useFakeTimers();
  const tab: TabView = { ...base, rowCount: 3, cursor: 0, generation: 9 };
  const cache = new RowCache(
    async (_tab, generation, start) => ({
      generation,
      start,
      rows: [
        ["Noël", "", "<DOSSIER>", "", "dir", "t:.folder:72", 0, null, null],
        ["IMG_4102", "jpg", "4,1 Mo", "", "file", "m:0000000000000abc:96x80", 0, null, null],
        ["liste", "txt", "1 Ko", "", "file", "t:txt:72", 0, null, null],
      ] satisfies Row[],
    }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 2);
  await act(async () => {});
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const arts = () => [...container.querySelectorAll<HTMLElement>(".hold-tile-art .hold-pic")];
  expect(arts().map((a) => [a.style.width, a.style.height])).toEqual([
    ["96px", "80px"],
    ["96px", "80px"],
    ["96px", "80px"],
  ]);
  expect(arts()[1]!.querySelector("img")).toBeNull();
  expect(arts()[2]!.querySelector("img")?.getAttribute("src")).toBe("http://hold-icon.localhost/t%3Atxt%3A72?scale=1");
  act(() => vi.advanceTimersByTime(150));
  expect(arts()[1]!.querySelector("img")?.getAttribute("src")).toBe("http://hold-icon.localhost/m%3A0000000000000abc%3A96x80?scale=1");
  vi.useRealTimers();
});

test("a right-click opens Windows' menu for the tile, or under the tiles for the folder", async () => {
  const tab: TabView = { ...base, rowCount: 10, cursor: 0, generation: 9 };
  const cache = instant(tab);
  cache.ensure(0, 9);
  await act(async () => {});
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  fireEvent.contextMenu(container.querySelectorAll('[role="option"]')[3]!, { clientX: 12, clientY: 34 });
  expect(invoke).toHaveBeenCalledWith("context_menu", { tab: tab.id, generation: 9, at: { row: 3 }, x: 12, y: 34 });
  expect(invoke).toHaveBeenCalledTimes(1);
  fireEvent.contextMenu(container.querySelector(".hold-grid")!, { clientX: 1, clientY: 2 });
  expect(invoke).toHaveBeenCalledWith("context_menu", { tab: tab.id, generation: 9, at: "background", x: 1, y: 2 });
});

test("a drag across tiles marks them in their order (decision 144)", async () => {
  // (jsdom draws the grid 0 px tall: every pointer is past its edge; the scrolling has its own tests)
  vi.spyOn(window, "requestAnimationFrame").mockReturnValue(1);
  const tab: TabView = { ...base, rowCount: 40, cursor: 0, generation: 9 };
  const cache = instant(tab);
  cache.ensure(0, 39);
  await act(async () => {});
  let across = 0;
  const { container } = render(
    <IconGrid
      tab={tab}
      cache={cache}
      onLayout={(_page, columns) => {
        across = columns;
      }}
      steer={{ current: 0 }}
    />,
  );
  const tiles = container.querySelectorAll('[role="option"]');
  const at = (line: number, column: number) => ({ clientX: TILE.pad + column * pitchX + 10, clientY: TILE.pad + line * pitchY + TILE.height / 2 });
  fireEvent.mouseDown(tiles[1]!, { button: 0, ...at(0, 1) });
  fireEvent.mouseMove(window, { ...at(1, 0), buttons: 1 });
  fireEvent.mouseUp(window, { button: 0 });
  expect(across).toBeGreaterThan(1);
  // the tile under the pointer, a line down: all the tiles between, in their order
  expect(
    invoke.mock.calls.map(([c, args]) => [c, (args as { anchor?: number } | undefined)?.anchor, (args as { row?: number } | undefined)?.row]),
  ).toEqual([
    ["cursor_to", undefined, 1],
    ["drag_mark", 1, across],
    ["drag_mark_end", undefined, undefined],
  ]);
});

test("grouped (decision 258): each header is a band across the width, its tiles start a new line, a click folds it", async () => {
  const heads = [0, 5];
  const grouped = (n: number): Row =>
    heads.includes(n) ? [n === 0 ? "Dossiers" : "Fichiers JPG", "", n === 0 ? "4" : "6", "", "group", null, 0, null, null] : row(n);
  const tab: TabView = { ...base, rowCount: 12, cursor: 6, generation: 9, groupRows: heads };
  const cache = new RowCache(
    async (_tab, generation, start, count) => ({ generation, start, rows: Array.from({ length: count }, (_, n) => grouped(start + n)) }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 11);
  await act(async () => {});
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  await act(async () => {});
  const band = container.querySelector<HTMLElement>('[data-row="5"]')!;
  expect(band.classList.contains("hold-group-head")).toBe(true);
  expect(band.getAttribute("aria-expanded")).toBe("true");
  expect(band.textContent).toBe("Fichiers JPG6");
  expect([band.style.left, band.style.right]).toEqual([`${TILE.pad}px`, `${TILE.pad}px`]);
  const first = container.querySelector<HTMLElement>('[data-row="1"]')!;
  const sixth = container.querySelector<HTMLElement>('[data-row="6"]')!;
  // the tile after a band: the line's first column, below it
  expect(sixth.style.left).toBe(`${TILE.pad}px`);
  expect(parseInt(sixth.style.top)).toBeGreaterThan(parseInt(band.style.top));
  expect(first.style.top).toBe(`${TILE.pad + 28 + TILE.gap}px`);
  expect(sixth.getAttribute("aria-current")).toBe("true");
  fireEvent.mouseDown(band, { button: 0 });
  expect(invoke).toHaveBeenCalledWith("group_toggle", { tab: tab.id, row: 5 });
});

test("a tile's tags (lot 8): their dots before its name, as in Détails; none without tags", async () => {
  const tab: TabView = { ...base, rowCount: 3, cursor: 0, generation: 9 };
  const cache = new RowCache(
    async (_tab, generation, start, count) => ({
      generation,
      start,
      rows: Array.from({ length: count }, (_, n) => row(start + n)),
      tags: [[], ["red", "blue"], []],
    }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 2);
  await act(async () => {});
  const { container } = render(<IconGrid tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  await act(async () => {});
  const name = container.querySelector<HTMLElement>('[data-row="1"] .hold-tile-name')!;
  const dots = [...name.querySelectorAll(".hold-tag-dot")].map((d) => d.className);
  expect(dots).toEqual(["hold-tag-dot is-red", "hold-tag-dot is-blue"]);
  // the dots first, then the name
  expect(name.firstElementChild?.classList.contains("hold-tag-dots")).toBe(true);
  expect(name.lastElementChild?.classList.contains("hold-tile-label")).toBe(true);
  expect(container.querySelector('[data-row="2"] .hold-tag-dots')).toBeNull();
});
