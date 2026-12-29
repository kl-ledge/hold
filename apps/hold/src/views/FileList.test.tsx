// @vitest-environment jsdom
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { Steer } from "../lib/followCursor";
import { RowCache } from "../lib/rowCache";
import { ROW_MARKED, type Row, type TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { FileList, ROW_HEIGHT } = await import("./FileList");

const base = fixture.panes[0]!.tab as TabView;
const row = (n: number): Row => [`fichier-${n}`, "dat", "0 o", "21/12/2026 10:12", "file", null, 0, null, null];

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
function instant() {
  return new RowCache(
    async (_tab, generation, start, count) => ({ generation, start, rows: Array.from({ length: count }, (_, n) => row(start + n)) }),
    () => {},
  );
}

test("100 000 rows put fewer than 100 rows in the DOM", async () => {
  const tab: TabView = { ...base, rowCount: 100_000, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  await act(async () => {});
  const options = container.querySelectorAll('[role="option"]');
  expect(options.length).toBeGreaterThan(0);
  expect(options.length).toBeLessThan(100);
  // the list is as tall as all its rows, so the scroll bar is right
  const body = container.querySelector(".hold-list-body") as HTMLElement;
  expect(body.style.height).toBe(`${100_000 * ROW_HEIGHT}px`);
});

test("a root's row is a drive, with what it stands for after its name", async () => {
  for (const [size, note] of [
    ["<LECTEUR>", "Tout le lecteur"],
    ["<PARTAGE>", "Tout le partage"],
    ["<LINUX>", "Toute la distribution"],
  ] as const) {
    const tab: TabView = { ...base, path: "D:\\", rowCount: 1, cursor: 0, generation: 9 };
    const cache = new RowCache(
      async (_tab, generation, start) => ({ generation, start, rows: [["D:\\", "", size, "", "root", null, 0, null, null] as Row] }),
      () => {},
    );
    cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
    cache.ensure(0, 1);
    await act(async () => {});
    const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
    const name = container.querySelector(".hold-row-name")!;
    expect(name.textContent).toBe(`D:\\${note}`);
    expect(name.querySelector(".hold-drive-icon")).not.toBeNull();
    cleanup();
  }
});

test("a row not received yet is drawn empty, at its height and place", () => {
  const tab: TabView = { ...base, rowCount: 3, cursor: 0, generation: 9 };
  const cache = new RowCache(
    () => new Promise(() => {}),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const options = [...container.querySelectorAll<HTMLElement>('[role="option"]')];
  expect(options).toHaveLength(3);
  expect(options[2]!.style.top).toBe(`${2 * ROW_HEIGHT}px`);
  expect(options[2]!.textContent).toBe("");
});

test("a click puts the cursor on the row drawn, with the generation it was drawn at", async () => {
  const tab: TabView = { ...base, rowCount: 4, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 3);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const third = container.querySelectorAll('[role="option"]')[2]!;
  expect(third.textContent).toContain("fichier-2");
  fireEvent.mouseDown(third, { button: 0 });
  expect(invoke).toHaveBeenCalledWith("cursor_to", { tab: tab.id, generation: 9, row: 2 });
  fireEvent.doubleClick(third);
  expect(invoke).toHaveBeenCalledWith("open_row", { tab: tab.id, generation: 9, row: 2 });
});

test("the cursor's row is the current one; aria-selected follows the marks", async () => {
  const tab: TabView = { ...base, rowCount: 4, cursor: 1, generation: 9 };
  const cache = new RowCache(
    async (_tab, generation, start, count) => ({
      generation,
      start,
      rows: Array.from({ length: count }, (_, n): Row => [
        `fichier-${start + n}`,
        "dat",
        "0 o",
        "",
        "file",
        null,
        start + n === 2 ? ROW_MARKED : 0,
        null,
        null,
      ]),
    }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 3);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const options = [...container.querySelectorAll('[role="option"]')];
  expect(options.map((o) => o.getAttribute("aria-selected"))).toEqual(["false", "false", "true", "false"]);
  expect(options.map((o) => o.getAttribute("aria-current"))).toEqual([null, "true", null, null]);
  expect(options[2]!.classList.contains("is-marked")).toBe(true);
  expect(options[1]!.classList.contains("is-marked")).toBe(false);
  expect(container.querySelector('[role="listbox"]')!.getAttribute("aria-multiselectable")).toBe("true");
});

test("Ctrl click marks the row, Shift click the rows from the cursor's", async () => {
  const tab: TabView = { ...base, rowCount: 4, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 3);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const third = container.querySelectorAll('[role="option"]')[2]!;
  fireEvent.mouseDown(third, { button: 0, ctrlKey: true });
  expect(invoke).toHaveBeenCalledWith("mark_row", { tab: tab.id, generation: 9, row: 2 });
  fireEvent.mouseDown(third, { button: 0, shiftKey: true });
  expect(invoke).toHaveBeenCalledWith("mark_range", { tab: tab.id, generation: 9, row: 2 });
  expect(invoke).not.toHaveBeenCalledWith("cursor_to", expect.anything());
});

test("an empty folder says so under ..", () => {
  const tab: TabView = { ...base, rowCount: 1, cursor: 0, generation: 9, empty: true };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  const { getByText } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  expect(getByText("Ce dossier est vide.")).toBeTruthy();
});

/** The list box is `height` px tall, as laid out in a window. */
function tall(height: number) {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(height);
}

test("a key or a click brings the cursor into view; a batch moving it does not fight the wheel", () => {
  tall(10 * ROW_HEIGHT);
  const steer = { current: 0 };
  const cache = instant();
  const at = (cursor: number, generation: number): TabView => ({ ...base, rowCount: 1000, cursor, generation });
  const draw = (tab: TabView) => {
    cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
    return <FileList tab={tab} cache={cache} onLayout={() => {}} steer={steer} />;
  };
  const { container, rerender } = render(draw(at(0, 9)));
  const list = container.querySelector(".hold-list") as HTMLElement;
  expect(list.scrollTop).toBe(0);
  // ↓ pressed 40 times: the view follows
  steer.current++;
  rerender(draw(at(40, 9)));
  expect(list.scrollTop).toBe(4 + 41 * ROW_HEIGHT + 4 - 10 * ROW_HEIGHT);
  // the wheel takes the view elsewhere
  list.scrollTop = 5000;
  fireEvent.scroll(list);
  // a batch sorted entries in before the cursor: its row number changes, the view stays
  rerender(draw(at(45, 10)));
  expect(list.scrollTop).toBe(5000);
  // a key again: the view goes back up to the cursor, its row at the top
  steer.current++;
  rerender(draw(at(46, 10)));
  expect(list.scrollTop).toBe(46 * ROW_HEIGHT);
  vi.restoreAllMocks();
});

test("a batch keeps a cursor in view while the wheel has not moved the list", () => {
  tall(10 * ROW_HEIGHT);
  const steer = { current: 0 };
  const cache = instant();
  const at = (cursor: number, generation: number): TabView => ({ ...base, rowCount: 1000, cursor, generation });
  const draw = (tab: TabView) => <FileList tab={tab} cache={cache} onLayout={() => {}} steer={steer} />;
  const { container, rerender } = render(draw(at(0, 9)));
  const list = container.querySelector(".hold-list") as HTMLElement;
  // Backspace: the folder left comes in a late batch, the view goes to it
  rerender(draw(at(300, 10)));
  expect(list.scrollTop).toBe(4 + 301 * ROW_HEIGHT + 4 - 10 * ROW_HEIGHT);
  vi.restoreAllMocks();
});

test("a change in the folder does not bring the list back to a cursor that did not move", () => {
  tall(10 * ROW_HEIGHT);
  const steer: Steer = { current: 0, places: new Map() };
  const cache = instant();
  const at = (generation: number): TabView => ({ ...base, rowCount: 1000, cursor: 3, generation });
  const draw = (tab: TabView) => <FileList tab={tab} cache={cache} onLayout={() => {}} steer={steer} />;
  const { container, rerender } = render(draw(at(9)));
  const list = container.querySelector(".hold-list") as HTMLElement;
  // Ctrl C, F5, a click on the cursor's own row
  steer.current++;
  rerender(draw(at(9)));
  list.scrollTop = 5000;
  fireEvent.scroll(list);
  rerender(draw(at(10)));
  expect(list.scrollTop).toBe(5000);
  rerender(draw(at(11)));
  expect(list.scrollTop).toBe(5000);
  vi.restoreAllMocks();
});

test("a list drawn again is where it was, its cursor out of view; not once the cursor or the folder has changed", () => {
  tall(10 * ROW_HEIGHT);
  const steer: Steer = { current: 0, places: new Map() };
  const cache = instant();
  const at = (cursor: number, generation: number): TabView => ({ ...base, rowCount: 1000, cursor, generation });
  const draw = (tab: TabView) => <FileList tab={tab} cache={cache} onLayout={() => {}} steer={steer} />;
  const shown = (tab: TabView) => {
    const view = render(draw(tab));
    return { ...view, list: view.container.querySelector(".hold-list") as HTMLElement };
  };
  const leave = () => {
    const view = shown(at(3, 9));
    view.list.scrollTop = 5000;
    fireEvent.scroll(view.list);
    // (a key for the other pane meanwhile)
    steer.current++;
    view.unmount();
  };
  leave();
  const back = shown(at(3, 9));
  expect(back.list.scrollTop).toBe(5000);
  // and stays there when the folder changes
  back.rerender(draw(at(4, 10)));
  expect(back.list.scrollTop).toBe(5000);
  back.unmount();
  leave();
  expect(shown(at(100, 9)).list.scrollTop).toBe(4 + 101 * ROW_HEIGHT + 4 - 10 * ROW_HEIGHT);
  cleanup();
  leave();
  expect(shown(at(3, 10)).list.scrollTop).toBe(0);
  vi.restoreAllMocks();
});

test("another folder starts at the top", () => {
  tall(10 * ROW_HEIGHT);
  const steer = { current: 0 };
  const cache = instant();
  const { container, rerender } = render(<FileList tab={{ ...base, rowCount: 1000, cursor: 0 }} cache={cache} onLayout={() => {}} steer={steer} />);
  const list = container.querySelector(".hold-list") as HTMLElement;
  list.scrollTop = 5000;
  fireEvent.scroll(list);
  rerender(<FileList tab={{ ...base, path: "D:\\Autre", rowCount: 1000, cursor: 2 }} cache={cache} onLayout={() => {}} steer={steer} />);
  expect(list.scrollTop).toBe(0);
  vi.restoreAllMocks();
});

test("only the rows in view ask for their picture; a file's own waits for the list to stop", async () => {
  vi.useFakeTimers();
  // even rows are of a type, odd ones have their own picture
  const keyed = (n: number): Row => [
    `f${n}`,
    "dat",
    "0 o",
    "",
    "file",
    n % 2 ? `f:${n.toString(16).padStart(16, "0")}:16` : "t:dat:16",
    0,
    null,
    null,
  ];
  const cache = new RowCache(
    async (_tab, generation, start, count) => ({ generation, start, rows: Array.from({ length: count }, (_, n) => keyed(start + n)) }),
    () => {},
  );
  const tab: TabView = { ...base, rowCount: 1000, cursor: 0, generation: 9 };
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 200);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const pictures = () =>
    [...container.querySelectorAll<HTMLElement>('[role="option"]')].map((o) => o.querySelector("img")?.getAttribute("src") ?? null);
  // 600 px of list: rows 0 to 21 are in view, the rows of the next page are drawn without a picture
  let now = pictures();
  expect(now.length).toBeGreaterThan(30);
  expect(now[0]).toBe("http://hold-icon.localhost/t%3Adat%3A16?scale=1");
  expect(now[1], "a file's own picture waits").toBeNull();
  expect(now.slice(22).every((p) => p === null)).toBe(true);
  act(() => vi.advanceTimersByTime(150));
  now = pictures();
  expect(now[1]).toBe("http://hold-icon.localhost/f%3A0000000000000001%3A16?scale=1");
  expect(now.slice(22).every((p) => p === null)).toBe(true);
  vi.useRealTimers();
});

test("a right-click opens Windows' menu for the row, or under the rows for the folder; never the browser's", async () => {
  const tab: TabView = { ...base, rowCount: 4, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 3);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const third = container.querySelectorAll('[role="option"]')[2]!;
  const onRow = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 70 });
  third.dispatchEvent(onRow);
  expect(onRow.defaultPrevented).toBe(true);
  expect(invoke).toHaveBeenCalledWith("context_menu", { tab: tab.id, generation: 9, at: { row: 2 }, x: 40, y: 70 });
  expect(invoke).toHaveBeenCalledTimes(1);
  invoke.mockClear();
  fireEvent.contextMenu(container.querySelector(".hold-list")!, { clientX: 5, clientY: 300 });
  expect(invoke).toHaveBeenCalledWith("context_menu", { tab: tab.id, generation: 9, at: "background", x: 5, y: 300 });
  // a right button down does not move the cursor: the menu says what it is for
  invoke.mockClear();
  fireEvent.mouseDown(third, { button: 2 });
  expect(invoke).not.toHaveBeenCalled();
});

/** The pointer moved, the button let go: on the window, where a drag follows it. */
const pointer = (y: number) => fireEvent.mouseMove(window, { clientX: 40, clientY: y, buttons: 1 });
const letGo = () => fireEvent.mouseUp(window, { button: 0 });
/** The middle of row `n` (the list starts at y = 0 in jsdom). */
const yOf = (n: number) => 4 + n * ROW_HEIGHT + ROW_HEIGHT / 2;
/** jsdom draws the list 0 px tall: every pointer is past its edge. The scrolling has its own tests (lib/dragSelect.test.ts). */
const noScroll = () => vi.spyOn(window, "requestAnimationFrame").mockReturnValue(1);

test("a drag from an unmarked row replaces the marks with the rows it crosses (decision 144)", async () => {
  noScroll();
  const tab: TabView = { ...base, rowCount: 6, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 5);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const second = container.querySelectorAll('[role="option"]')[1]!;
  fireEvent.mouseDown(second, { button: 0, clientX: 40, clientY: yOf(1) });
  pointer(yOf(3));
  letGo();
  // (Rust unmarks the others at the drag's first step: decision 161)
  expect(invoke.mock.calls.map(([c]) => c)).toEqual(["cursor_to", "drag_mark", "drag_mark_end"]);
  expect(invoke).toHaveBeenCalledWith("drag_mark", { tab: tab.id, generation: 9, anchor: 1, row: 3, add: false, first: true });
});

test("a press that moves less than 4 px stays a click; one on a marked row starts no selection but carries the marks out (PR 15)", async () => {
  noScroll();
  const tab: TabView = { ...base, rowCount: 6, cursor: 0, generation: 9 };
  const cache = new RowCache(
    async (_tab, generation, start, count) => ({
      generation,
      start,
      rows: Array.from({ length: count }, (_, n): Row => [
        `fichier-${start + n}`,
        "dat",
        "0 o",
        "",
        "file",
        null,
        start + n === 4 ? ROW_MARKED : 0,
        null,
        null,
      ]),
    }),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 5);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const options = container.querySelectorAll('[role="option"]');
  fireEvent.mouseDown(options[1]!, { button: 0, clientX: 40, clientY: yOf(1) });
  pointer(yOf(1) + 3);
  letGo();
  expect(invoke.mock.calls.map(([c]) => c)).toEqual(["cursor_to"]);
  invoke.mockClear();
  invoke.mockImplementation(async (c: string) => (c === "drag_paths" ? [] : undefined));
  fireEvent.mouseDown(options[4]!, { button: 0, clientX: 40, clientY: yOf(4) });
  pointer(yOf(1));
  letGo();
  expect(invoke.mock.calls).toEqual([
    ["cursor_to", { tab: tab.id, generation: 9, row: 4 }],
    ["drag_paths", { tab: tab.id, generation: 9, row: 4 }],
  ]);
  // (no paths: no drag)
  await act(async () => {});
  expect(invoke.mock.calls.some(([c]) => c === "drag_out")).toBe(false);
});

test("Ctrl drag adds to the marks; a drag from the background starts at the nearest row", async () => {
  noScroll();
  const tab: TabView = { ...base, rowCount: 6, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 5);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  const list = container.querySelector('[role="listbox"]')!;
  fireEvent.mouseDown(container.querySelectorAll('[role="option"]')[2]!, { button: 0, ctrlKey: true, clientX: 40, clientY: yOf(2) });
  pointer(yOf(4));
  letGo();
  expect(invoke.mock.calls.map(([c]) => c)).toEqual(["mark_row", "drag_mark", "drag_mark_end"]);
  expect(invoke).toHaveBeenCalledWith("drag_mark", { tab: tab.id, generation: 9, anchor: 2, row: 4, add: true, first: true });
  invoke.mockClear();
  // under the last row: the drag goes up from it
  fireEvent.mouseDown(list, { button: 0, clientX: 40, clientY: yOf(9) });
  expect(invoke).not.toHaveBeenCalled();
  pointer(yOf(3));
  letGo();
  expect(invoke.mock.calls).toEqual([["drag_mark", { tab: tab.id, generation: 9, anchor: 5, row: 3, add: false, first: true }], ["drag_mark_end"]]);
});

test("a drag keeps the generation it was pressed at: after the list changed, Rust drops its steps", async () => {
  noScroll();
  const tab: TabView = { ...base, rowCount: 6, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 5);
  await act(async () => {});
  const steer = { current: 0 };
  const { container, rerender } = render(<FileList tab={tab} cache={cache} onLayout={() => {}} steer={steer} />);
  fireEvent.mouseDown(container.querySelectorAll('[role="option"]')[1]!, { button: 0, clientX: 40, clientY: yOf(1) });
  // a file came: the list is drawn again in another order
  rerender(<FileList tab={{ ...tab, generation: 10, rowCount: 7 }} cache={cache} onLayout={() => {}} steer={steer} />);
  pointer(yOf(3));
  letGo();
  expect(invoke).toHaveBeenCalledWith("drag_mark", { tab: tab.id, generation: 9, anchor: 1, row: 3, add: false, first: true });
});

test("lot 8: a group's header, the tags' dots before the name, the Git column's word", async () => {
  const { cellsOf } = await import("../lib/columns");
  const rows: Row[] = [
    ["Fichiers TXT", "", "2", "", "group", null, 0, null, null],
    ["a", "txt", "1 o", "21/12/2026 10:12", "file", null, 0, null, null],
    ["b", "txt", "1 o", "21/12/2026 10:12", "file", null, 0, null, null],
  ];
  const cache = new RowCache(
    async (_tab, generation, start) => ({ generation, start, rows, tags: [[], ["red", "blue"], []], git: [null, "conflicted", null] }),
    () => {},
  );
  const tab: TabView = { ...base, rowCount: 3, cursor: 1, generation: 9, groupRows: [0] };
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 2);
  await act(async () => {});
  const cells = cellsOf(
    [
      { id: "name", width: null },
      { id: "git", width: null },
    ],
    "folder",
  );
  const { container } = render(<FileList tab={tab} cells={cells} cache={cache} onLayout={() => {}} steer={{ current: 0 }} />);
  await act(async () => {});
  const head = container.querySelector<HTMLElement>('[data-row="0"]')!;
  expect(head.getAttribute("aria-expanded")).toBe("true");
  expect(head.textContent).toBe("Fichiers TXT2");
  const dots = [...container.querySelectorAll('[data-row="1"] .hold-tag-dot')].map((d) => d.className);
  expect(dots).toEqual(["hold-tag-dot is-red", "hold-tag-dot is-blue"]);
  expect(container.querySelector('[data-row="2"] .hold-tag-dots')).toBeNull();
  const git = container.querySelector<HTMLElement>('[data-row="1"] .hold-row-git')!;
  expect([git.textContent, git.className]).toEqual(["en conflit", "hold-row-git is-conflicted"]);
  // a clean row: an empty cell
  expect(container.querySelector('[data-row="2"] .hold-row-git')!.textContent).toBe("");
  // a click on the header folds it; folded, its chevron says so
  fireEvent.mouseDown(head, { button: 0 });
  expect(invoke).toHaveBeenCalledWith("group_toggle", { tab: tab.id, row: 0 });
});
