// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { clickWaits, pressToDrag } = await import("./dragSelect");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(() => vi.restoreAllMocks());

const none = () => false;

/** A list of 20 rows of 10 px from y = 0, 100 px tall, scrolled by hand; frames run when asked. */
function fakeList(marked: (row: number) => boolean | undefined = none) {
  const list = document.createElement("div");
  document.body.append(list);
  let top = 0;
  Object.defineProperty(list, "scrollTop", { get: () => top, set: (v: number) => (top = Math.max(0, Math.min(100, v))) });
  list.getBoundingClientRect = () => ({ top: 0, bottom: 100, left: 0, right: 100, width: 100, height: 100, x: 0, y: 0, toJSON: () => ({}) });
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((f) => frames.push(f));
  vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {});
  const steer = { current: 0 };
  const view = {
    list,
    tab: 7,
    generation: 3,
    rowAt: (_x: number, y: number) => Math.min(19, Math.max(0, Math.floor((y + top) / 10))),
    marked,
    steer,
  };
  const frame = () => frames.shift()?.(0);
  return { list, view, frame, steer };
}
const move = (x: number, y: number) => window.dispatchEvent(new MouseEvent("mousemove", { clientX: x, clientY: y, buttons: 1, cancelable: true }));
const up = () => window.dispatchEvent(new MouseEvent("mouseup", {}));
const calls = () =>
  invoke.mock.calls.map(([c, args]) => (args === undefined ? [c] : [c, (args as { row: number }).row, (args as { add: boolean }).add]));
const step = (anchor: number, row: number, add = false, first = false) => ["drag_mark", { tab: 7, generation: 3, anchor, row, add, first }];
/** A row's own element, its name inside: what a press on the row itself hits. */
const cell = (row: number) => {
  const el = document.createElement("div");
  el.dataset.row = String(row);
  el.append(document.createElement("span"));
  return el.firstElementChild!;
};

test("under 4 px a press stays a click; past it each row reached sends Rust the row pressed and that one", () => {
  const { view, steer } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(52, 27);
  move(50, 28);
  expect(invoke).not.toHaveBeenCalled();
  move(50, 29);
  expect(invoke.mock.calls).toEqual([step(2, 2, false, true)]);
  // (the same row again sends nothing)
  move(50, 27);
  move(50, 55);
  move(50, 35);
  expect(invoke.mock.calls).toEqual([step(2, 2, false, true), step(2, 5), step(2, 3)]);
  expect(steer.current).toBe(3);
  up();
  expect(calls().at(-1)).toEqual(["drag_mark_end"]);
  // the button up, the pointer marks nothing more
  move(50, 85);
  expect(invoke).toHaveBeenCalledTimes(4);
});

test("with Ctrl the steps say so: Rust adds to the marks it kept from before the drag (decision 161)", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false }, view);
  move(50, 85);
  move(50, 35);
  up();
  expect(calls()).toEqual([["drag_mark", 8, true], ["drag_mark", 3, true], ["drag_mark_end"]]);
  // the page no longer turns rows over itself, nor unmarks: Rust does, knowing every row
  expect(invoke).not.toHaveBeenCalledWith("mark_row", expect.anything());
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
});

test("each drag's first step says so: Rust starts it from the marks as they are, even if the last drag's end was lost", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false }, view);
  move(50, 45);
  move(50, 55);
  up();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false }, view);
  move(50, 65);
  up();
  const firsts = invoke.mock.calls.filter(([c]) => c === "drag_mark").map(([, args]) => (args as { first: boolean }).first);
  expect(firsts).toEqual([true, false, true]);
});

test("a click that never became a drag tells Rust nothing at the button up", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(51, 26);
  up();
  expect(invoke).not.toHaveBeenCalled();
});

test("a press on a marked row, or with Shift, starts no selection", () => {
  const { view } = fakeList((row) => row === 2);
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false, target: cell(2) }, view);
  move(50, 75);
  pressToDrag({ clientX: 50, clientY: 45, ctrlKey: false, shiftKey: true }, view);
  move(50, 75);
  up();
  expect(invoke).not.toHaveBeenCalled();
});

test("from the list's background, the nearest row marked, the press selects: it carries nothing out", () => {
  const { view, list } = fakeList((row) => row === 2);
  const out = vi.fn();
  const carry = vi.fn(() => out);
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false, target: list }, { ...view, carry });
  move(50, 45);
  up();
  expect(carry).not.toHaveBeenCalled();
  expect(invoke.mock.calls).toEqual([step(2, 4, false, true), ["drag_mark_end"]]);
});

test("past 4 px from a marked row the marks are carried out, once, and the press hears nothing more (PR 15)", () => {
  const { view } = fakeList((row) => row === 2);
  const out = vi.fn();
  const carry = vi.fn(() => out);
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false, target: cell(2) }, { ...view, carry });
  // (what leaves is asked at the press: the list may be read again before the pointer moves)
  expect(carry).toHaveBeenCalledWith(2);
  move(52, 27);
  expect(out).not.toHaveBeenCalled();
  move(50, 30);
  move(50, 75);
  up();
  expect(out).toHaveBeenCalledTimes(1);
  expect(out).toHaveBeenCalledTimes(1);
  expect(invoke).not.toHaveBeenCalled();
});

test("Ctrl on a marked row: let go without a drag, the row is unmarked; dragged, it stays marked and is carried", () => {
  const { view, steer } = fakeList((row) => row === 2);
  const out = vi.fn();
  const carry = vi.fn(() => out);
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false, target: cell(2) }, { ...view, carry });
  up();
  expect(calls()).toEqual([["mark_row", 2, undefined]]);
  expect(steer.current).toBe(1);
  invoke.mockClear();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false, target: cell(2) }, { ...view, carry });
  move(50, 35);
  up();
  expect(out).toHaveBeenCalledTimes(1);
  expect(invoke).not.toHaveBeenCalled();
});

test("the right button carries a marked row's marks out, and selects nothing from an unmarked one (decision 23)", () => {
  const { view } = fakeList((row) => row === 2);
  const out = vi.fn();
  const carry = vi.fn(() => out);
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false, button: 2, target: cell(2) }, { ...view, carry });
  window.dispatchEvent(new MouseEvent("mousemove", { clientX: 50, clientY: 35, buttons: 2 }));
  expect(out).toHaveBeenCalledTimes(1);
  pressToDrag({ clientX: 50, clientY: 45, ctrlKey: false, shiftKey: false, button: 2 }, { ...view, carry });
  window.dispatchEvent(new MouseEvent("mousemove", { clientX: 50, clientY: 75, buttons: 2 }));
  window.dispatchEvent(new MouseEvent("mouseup", { button: 2 }));
  expect(out).toHaveBeenCalledTimes(1);
  expect(invoke).not.toHaveBeenCalled();
});

test("a row's own click waits for the press only with Ctrl alone on a marked row", () => {
  expect(clickWaits({ ctrlKey: true, shiftKey: false }, true)).toBe(true);
  expect(clickWaits({ ctrlKey: true, shiftKey: false }, false)).toBe(false);
  expect(clickWaits({ ctrlKey: false, shiftKey: false }, true)).toBe(false);
  expect(clickWaits({ ctrlKey: true, shiftKey: true }, true)).toBe(false);
});

test("Échap, or a move without the button, ends a press on a marked row: nothing is carried", () => {
  const { view } = fakeList((row) => row === 2);
  const out = vi.fn();
  const carry = vi.fn(() => out);
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false, target: cell(2) }, { ...view, carry });
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  move(50, 75);
  up();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false, target: cell(2) }, { ...view, carry });
  window.dispatchEvent(new MouseEvent("mousemove", { clientX: 50, clientY: 75, buttons: 0 }));
  move(50, 75);
  expect(out).not.toHaveBeenCalled();
  expect(invoke).not.toHaveBeenCalled();
});

test("near the bottom edge the list scrolls and the rows it brings are marked; the button up stops it", () => {
  const { list, view, frame } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(50, 99);
  expect(list.scrollTop).toBe(0);
  frame();
  expect(list.scrollTop).toBeGreaterThan(0);
  const scrolled = list.scrollTop;
  frame();
  expect(list.scrollTop).toBeGreaterThan(scrolled);
  expect(invoke.mock.calls.at(-1)).toEqual(step(2, Math.floor((99 + list.scrollTop) / 10)));
  expect(Math.floor((99 + list.scrollTop) / 10)).toBeGreaterThan(9);
  up();
  const stopped = list.scrollTop;
  frame();
  expect(list.scrollTop).toBe(stopped);
});

test("in the middle of the list it does not scroll", () => {
  const { list, view, frame } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(50, 50);
  frame();
  expect(list.scrollTop).toBe(0);
  up();
});

test("a move without the left button ends the press: the button was let go out of the window", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  window.dispatchEvent(new MouseEvent("mousemove", { clientX: 50, clientY: 75, buttons: 0 }));
  move(50, 75);
  expect(invoke).not.toHaveBeenCalled();
});

test("only the left button let go ends the drag; leaving the window ends it too", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(50, 45);
  window.dispatchEvent(new MouseEvent("mouseup", { button: 2 }));
  move(50, 65);
  expect(invoke.mock.calls.at(-1)).toEqual(step(2, 6));
  window.dispatchEvent(new Event("blur"));
  expect(calls().at(-1)).toEqual(["drag_mark_end"]);
  invoke.mockClear();
  move(50, 85);
  expect(invoke).not.toHaveBeenCalled();
});

test("Échap ends the drag", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(50, 45);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  expect(calls().at(-1)).toEqual(["drag_mark_end"]);
  invoke.mockClear();
  move(50, 85);
  expect(invoke).not.toHaveBeenCalled();
});
