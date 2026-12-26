import { expect, test } from "vitest";
import { BAND, iconLayout, placeOf, rowAtPoint, rowsBetween, TILE } from "./iconLayout";

const pitchX = TILE.width + TILE.gap;
const pitchY = TILE.height + TILE.gap;

test("without groups, the plain grid: lines of tiles from the top", () => {
  const layout = iconLayout(10, [], 4);
  expect(placeOf(layout, 0)).toEqual({ top: TILE.pad, left: TILE.pad, height: TILE.height, band: false });
  expect(placeOf(layout, 5)).toEqual({ top: TILE.pad + pitchY, left: TILE.pad + pitchX, height: TILE.height, band: false });
  expect(layout.height).toBe(2 * TILE.pad + 3 * pitchY - TILE.gap);
  expect(placeOf(layout, 10)).toBeNull();
  expect(iconLayout(0, [], 4).height).toBe(0);
});

test("a group's band takes the whole line, 8 px below what is above it, and its tiles start a new line (decision 258)", () => {
  // a band at 0, tiles 1-4, a band at 5, tiles 6-11; 3 tiles a line
  const layout = iconLayout(12, [0, 5], 3);
  expect(placeOf(layout, 0)).toEqual({ top: TILE.pad, left: TILE.pad, height: BAND.height, band: true });
  const afterBand = TILE.pad + BAND.height + TILE.gap;
  expect(placeOf(layout, 1)?.top).toBe(afterBand);
  expect(placeOf(layout, 4)).toEqual({ top: afterBand + pitchY, left: TILE.pad, height: TILE.height, band: false });
  // the second band: 8 px below the last line of tiles
  const second = afterBand + 2 * pitchY;
  expect(placeOf(layout, 5)).toEqual({ top: second, left: TILE.pad, height: BAND.height, band: true });
  expect(placeOf(layout, 6)).toEqual({ top: second + BAND.height + TILE.gap, left: TILE.pad, height: TILE.height, band: false });
  expect(layout.height).toBe(second + BAND.height + TILE.gap + 2 * pitchY - TILE.gap + TILE.pad);
  // two folded groups: two bands one under the other
  const folded = iconLayout(3, [1, 2], 3);
  expect([placeOf(folded, 1)?.top, placeOf(folded, 2)?.top]).toEqual([TILE.pad + pitchY, TILE.pad + pitchY + BAND.height + TILE.gap]);
});

test("the row under a point: the band, or the tile of the line nearest it; the rows between two heights", () => {
  const layout = iconLayout(12, [0, 5], 3);
  expect(rowAtPoint(layout, 500, TILE.pad + 4)).toBe(0);
  const afterBand = TILE.pad + BAND.height + TILE.gap;
  expect(rowAtPoint(layout, TILE.pad + pitchX + 5, afterBand + 10)).toBe(2);
  // past the last tile of a short line: the last tile
  expect(rowAtPoint(layout, 9999, afterBand + pitchY + 10)).toBe(4);
  expect(rowAtPoint(layout, 0, -50)).toBe(0);
  expect(rowAtPoint(iconLayout(0, [], 3), 0, 0)).toBeNull();
  expect(rowsBetween(layout, 0, afterBand + 10)).toEqual([0, 3]);
});
