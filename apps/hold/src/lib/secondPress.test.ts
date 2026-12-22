// @vitest-environment jsdom
import { fireEvent } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { swallowSecondPress } from "./secondPress";

const at = { clientX: 10, clientY: 10, detail: 1 };
let pane: HTMLElement;
let reached: string[];

beforeEach(() => {
  vi.useFakeTimers();
  reached = [];
  pane = document.createElement("div");
  for (const type of ["mousedown", "mouseup", "click", "dblclick"]) pane.addEventListener(type, (e) => reached.push(e.type));
  document.body.append(pane);
});
afterEach(() => {
  vi.advanceTimersByTime(60_000);
  vi.useRealTimers();
  pane.remove();
});

/** The end of a press, as the WebView sends it: at once. */
const release = (where = at) => {
  fireEvent.mouseUp(pane, where);
  fireEvent.click(pane, where);
  fireEvent.dblClick(pane, where);
};

test("the second press reaches nothing, the third does", () => {
  swallowSecondPress(at);
  vi.advanceTimersByTime(150);
  fireEvent.mouseDown(pane, { ...at, clientX: 12 });
  release({ ...at, clientX: 12 });
  expect(reached).toEqual([]);
  vi.advanceTimersByTime(1);
  fireEvent.mouseDown(pane, at);
  release();
  expect(reached).toEqual(["mousedown", "mouseup", "click", "dblclick"]);
});

test("a second press held past the double click's time, or let go elsewhere, reaches nothing", () => {
  swallowSecondPress(at);
  vi.advanceTimersByTime(450);
  fireEvent.mouseDown(pane, at);
  vi.advanceTimersByTime(1000);
  release({ ...at, clientX: 90 });
  expect(reached).toEqual([]);
});

test("a press elsewhere, or later, goes through whole", () => {
  swallowSecondPress(at);
  fireEvent.mouseDown(pane, { ...at, clientX: 200 });
  release({ ...at, clientX: 200 });
  expect(reached).toHaveLength(4);
  reached = [];
  swallowSecondPress(at);
  vi.advanceTimersByTime(500);
  fireEvent.mouseDown(pane, at);
  release();
  expect(reached).toHaveLength(4);
});

test("a press whose release never comes does not stop the next one", () => {
  swallowSecondPress(at);
  fireEvent.mouseDown(pane, at);
  fireEvent.mouseDown(pane, at);
  release();
  expect(reached).toEqual(["mousedown", "mouseup", "click", "dblclick"]);
  reached = [];
  swallowSecondPress(at);
  fireEvent.mouseDown(pane, at);
  vi.advanceTimersByTime(5000);
  release();
  expect(reached).toEqual(["mouseup", "click", "dblclick"]);
});

test("a click made by the keyboard is followed by no press", () => {
  swallowSecondPress({ ...at, detail: 0 });
  fireEvent.mouseDown(pane, at);
  expect(reached).toEqual(["mousedown"]);
});
