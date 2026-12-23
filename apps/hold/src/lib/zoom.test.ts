import { expect, test } from "vitest";
import { fitScale, realSize, zoomTo } from "./zoom";

test("the real size of an image: one of its pixels on one of the screen's", () => {
  expect(realSize({ width: 800, height: 600 }, { width: 800, height: 600 }, 2)).toEqual({ width: 400, height: 300 });
});

test("the shell's smaller picture stands for the file's own pixels", () => {
  expect(realSize({ width: 8192, height: 4096 }, { width: 2048, height: 1024 }, 1)).toEqual({ width: 8192, height: 4096 });
});

test("a photo turned by its EXIF: the file's size is turned too", () => {
  expect(realSize({ width: 4000, height: 3000 }, { width: 3000, height: 4000 }, 1)).toEqual({ width: 3000, height: 4000 });
});

test("a drawing without pixels (SVG) keeps the size it says", () => {
  expect(realSize({ width: null, height: null }, { width: 300, height: 150 }, 2)).toEqual({ width: 300, height: 150 });
});

test("an image is fitted in the view, never enlarged", () => {
  expect(fitScale({ width: 2000, height: 500 }, { width: 1040, height: 1040 })).toBe(0.5);
  expect(fitScale({ width: 500, height: 2000 }, { width: 1040, height: 1040 })).toBe(0.5);
  expect(fitScale({ width: 50, height: 20 }, { width: 1040, height: 1040 })).toBe(1);
});

test("the zoom stays between a tenth, or the fit when smaller, and eight times", () => {
  expect(zoomTo(1, 1.25, 1)).toBe(1.25);
  expect(zoomTo(7.9, 1.25, 1)).toBe(8);
  expect(zoomTo(0.11, 0.5, 1)).toBe(0.1);
  expect(zoomTo(0.05, 0.5, 0.04)).toBe(0.04);
});
