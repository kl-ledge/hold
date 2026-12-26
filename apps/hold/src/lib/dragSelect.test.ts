// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { dragSteps, pressToDrag } = await import("./dragSelect");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(() => vi.restoreAllMocks());

const none = () => false;

test("the first row reached marks from the anchor to it, the cursor ending there", () => {
  expect(dragSteps(2, null, 5, none)).toEqual([
    { to: "cursor", row: 2 },
    { to: "range", row: 5 },
  ]);
  expect(dragSteps(2, null, 2, none)).toEqual([
    { to: "cursor", row: 2 },
    { to: "range", row: 2 },
  ]);
});

test("further on the same side, only the new rows; back towards the anchor, the rows left lose their mark", () => {
  expect(dragSteps(2, 5, 7, none)).toEqual([
    { to: "cursor", row: 5 },
    { to: "range", row: 7 },
  ]);
  expect(dragSteps(2, 7, 4, none)).toEqual([
    { to: "toggle", row: 5 },
    { to: "toggle", row: 6 },
    { to: "toggle", row: 7 },
    { to: "cursor", row: 4 },
  ]);
  expect(dragSteps(2, 4, 4, none)).toEqual([]);
});

test("past the anchor, the other side is unmarked and this one marked from the anchor", () => {
  expect(dragSteps(5, 7, 3, none)).toEqual([
    { to: "toggle", row: 6 },
    { to: "toggle", row: 7 },
    { to: "cursor", row: 5 },
    { to: "range", row: 3 },
  ]);
  // back on the anchor, from above
  expect(dragSteps(5, 3, 5, none)).toEqual([
    { to: "toggle", row: 3 },
    { to: "toggle", row: 4 },
    { to: "cursor", row: 5 },
  ]);
});

test("with Ctrl, a row marked before the drag keeps its mark when the drag leaves it", () => {
  const before = (row: number) => row === 6;
  expect(dragSteps(2, 7, 4, before)).toEqual([
    { to: "toggle", row: 5 },
    { to: "toggle", row: 7 },
    { to: "cursor", row: 4 },
  ]);
});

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
  invoke.mock.calls.map(([c, args]) => [c, (args as { row?: number; action?: string }).row ?? (args as { action?: string }).action]);

test("under 4 px a press stays a click; at 4 px the drag replaces the marks", () => {
  const { view, steer } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(52, 27);
  move(50, 28);
  expect(invoke).not.toHaveBeenCalled();
  move(50, 29);
  expect(calls()).toEqual([
    ["act", "unmarkAll"],
    ["cursor_to", 2],
    ["mark_range", 2],
  ]);
  move(50, 55);
  expect(calls().slice(3)).toEqual([
    ["cursor_to", 2],
    ["mark_range", 5],
  ]);
  expect(invoke).toHaveBeenCalledWith("mark_range", { tab: 7, generation: 3, row: 5 });
  expect(steer.current).toBe(5);
  up();
  // the button up, the pointer marks nothing more
  move(50, 85);
  expect(invoke).toHaveBeenCalledTimes(5);
});

test("with Ctrl the marks are kept: no « Tout démarquer »", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false }, view);
  move(50, 45);
  expect(calls()).toEqual([
    ["cursor_to", 2],
    ["mark_range", 4],
  ]);
  up();
});

test("a press on a marked row, or with Shift, starts no selection", () => {
  const { view } = fakeList((row) => row === 2);
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(50, 75);
  pressToDrag({ clientX: 50, clientY: 45, ctrlKey: false, shiftKey: true }, view);
  move(50, 75);
  up();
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
  expect(invoke.mock.calls.at(-1)).toEqual(["mark_range", { tab: 7, generation: 3, row: Math.floor((99 + list.scrollTop) / 10) }]);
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

test("with Ctrl, a drag that goes and comes back leaves the marks it found, and those it could not read", () => {
  // f04 marked before the drag, f07 not received yet
  const { view } = fakeList((row) => (row === 7 ? undefined : row === 4));
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: true, shiftKey: false }, view);
  move(50, 85);
  move(50, 35);
  up();
  const turned = invoke.mock.calls.filter(([c]) => c === "mark_row").map(([, args]) => (args as { row: number }).row);
  expect(turned).toEqual([5, 6, 8]);
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
});

test("only the left button let go ends the drag; leaving the window ends it too", () => {
  const { view } = fakeList();
  pressToDrag({ clientX: 50, clientY: 25, ctrlKey: false, shiftKey: false }, view);
  move(50, 45);
  window.dispatchEvent(new MouseEvent("mouseup", { button: 2 }));
  move(50, 65);
  expect(invoke).toHaveBeenLastCalledWith("mark_range", { tab: 7, generation: 3, row: 6 });
  window.dispatchEvent(new Event("blur"));
  invoke.mockClear();
  move(50, 85);
  expect(invoke).not.toHaveBeenCalled();
});
