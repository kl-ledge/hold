// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { followCursor } from "./followCursor";

/** A scrolled box `height` px tall, scrolled to `top`. */
function box(height: number, top = 0) {
  const el = document.createElement("div");
  Object.defineProperty(el, "clientHeight", { value: height });
  el.scrollTop = top;
  return el;
}

afterEach(() => vi.restoreAllMocks());

test("a cursor in view does not scroll", () => {
  const el = box(280, 100);
  const key = { current: "1:D:\\" };
  expect(followCursor(el, "1:D:\\", 150, 28, key)).toBeNull();
  expect(el.scrollTop).toBe(100);
});

test("a cursor below the view scrolls the least to show it, with the padding", () => {
  const el = box(280);
  const key = { current: "1:D:\\" };
  expect(followCursor(el, "1:D:\\", 400, 28, key)).toBe(400 + 28 + 4 - 280);
});

test("a cursor above the view puts it at the top, with the padding", () => {
  const el = box(280, 1000);
  const key = { current: "1:D:\\" };
  expect(followCursor(el, "1:D:\\", 200, 28, key)).toBe(196);
  // the first row: never above 0
  expect(followCursor(el, "1:D:\\", 2, 28, key)).toBe(0);
});

test("another list starts at the top, then shows its cursor", () => {
  const el = box(280, 1000);
  const key = { current: "1:D:\\" };
  expect(followCursor(el, "1:D:\\Autre", 4, 28, key)).toBe(0);
  expect(key.current).toBe("1:D:\\Autre");
  el.scrollTop = 1000;
  expect(followCursor(el, "2:D:\\", 600, 28, key)).toBe(600 + 28 + 4 - 280);
});

test("a box not laid out yet keeps its scroll", () => {
  const el = box(0, 50);
  const key = { current: "1:D:\\" };
  expect(followCursor(el, "1:D:\\", 400, 28, key)).toBeNull();
});
