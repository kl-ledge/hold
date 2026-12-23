import { expect, test } from "vitest";
import { askedWidth, layoutPages, pageAt, pagesNear } from "./pdfLayout";

const A4: [number, number] = [800, 1100];

test("the pages are one under the other, each at the width of the view, its shape kept", () => {
  const layout = layoutPages([A4, [1100, 800]], 440, null);
  // (20 px around, 12 px between)
  expect(layout.widths).toEqual([400, 400]);
  expect(layout.heights[0]).toBeCloseTo(550);
  expect(layout.heights[1]).toBeCloseTo((400 * 800) / 1100);
  expect(layout.tops[0]).toBe(20);
  expect(layout.tops[1]).toBeCloseTo(20 + 550 + 12);
  expect(layout.width).toBe(440);
});

test("zoomed, a page has its real size times the zoom, and the content is as wide as the widest", () => {
  const layout = layoutPages([A4, [1100, 800]], 440, 0.5);
  expect(layout.widths).toEqual([400, 550]);
  expect(layout.width).toBe(590);
});

test("only the pages at half a screen or less of the view are near", () => {
  const layout = layoutPages(Array<[number, number]>(100).fill(A4), 440, null);
  expect(pagesNear(layout, 0, 600)).toEqual([0, 1]);
  const [first, last] = pagesNear(layout, 50 * 562, 600);
  expect(first).toBeGreaterThanOrEqual(48);
  expect(last).toBeLessThanOrEqual(52);
  expect(first).toBeLessThanOrEqual(50);
  expect(last).toBeGreaterThanOrEqual(51);
  expect(pageAt(layout, 0)).toBe(0);
  expect(pageAt(layout, 562 * 3 + 100)).toBe(3);
  expect(pageAt(layout, 1e9)).toBe(99);
});

test("ten thousand pages stay under the height a browser can lay out, whatever the zoom", () => {
  const pages = Array<[number, number]>(10_000).fill(A4);
  expect(layoutPages(pages, 3800, null).height).toBeLessThan(33_000_000);
  expect(layoutPages(pages, 3800, 8).height).toBeLessThan(33_000_000);
});

test("a page is asked in device pixels, within the protocol's limits", () => {
  expect(askedWidth(900.4, 1.5)).toBe(1351);
  expect(askedWidth(3000, 2)).toBe(4096);
  expect(askedWidth(10, 1)).toBe(64);
});
