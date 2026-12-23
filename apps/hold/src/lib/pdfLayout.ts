/** Where the pages of a PDF go, one under the other, known before any is drawn. */

import { VIEW_PAD } from "./zoom";

/** The pages' places in the content, in CSS pixels. */
export interface PdfLayout {
  /** The top of each page. */
  tops: number[];
  /** The width of each page. */
  widths: number[];
  /** The height of each page. */
  heights: number[];
  /** The width of the content, the space around included. */
  width: number;
  /** Its height. */
  height: number;
}

/** The space between two pages. */
const GAP = 12;
/** The height the pages may take: Chromium lays nothing out past 33 554 431 px. */
const TALLEST = 30_000_000;
/** The widths the protocol draws a page at (`crates/hold-win/src/pdf.rs`). */
const NARROWEST = 64;
const WIDEST = 4096;

/**
 * Lays the pages out.
 * @param pages - Their widths and heights, in 1/96 inch: a CSS pixel each at the real size.
 * @param view - The width of the view.
 * @param zoom - The zoom, or `null` for pages as wide as the view.
 * @returns Their places.
 */
export function layoutPages(pages: readonly (readonly [number, number])[], view: number, zoom: number | null): PdfLayout {
  const fitted = Math.max(1, view - 2 * VIEW_PAD);
  let widths = pages.map(([width]) => (zoom === null ? fitted : width * zoom));
  const heightAt = (width: number, i: number) => (width * pages[i]![1]) / Math.max(1, pages[i]![0]);
  const total = widths.reduce((sum, width, i) => sum + heightAt(width, i), 0);
  if (total > TALLEST) widths = widths.map((width) => (width * TALLEST) / total);
  const heights = widths.map(heightAt);
  const tops: number[] = [];
  let top = VIEW_PAD;
  let widest = 0;
  for (const [i, height] of heights.entries()) {
    tops.push(top);
    top += height + GAP;
    widest = Math.max(widest, widths[i]!);
  }
  return { tops, widths, heights, width: widest + 2 * VIEW_PAD, height: top - (pages.length > 0 ? GAP : 0) + VIEW_PAD };
}

/**
 * The page at `y`, or the last one above it.
 * @param layout - The places.
 * @param y - A height in the content.
 * @returns The page, from 0.
 */
export function pageAt(layout: PdfLayout, y: number): number {
  let low = 0;
  let high = layout.tops.length - 1;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (layout.tops[middle]! <= y) low = middle;
    else high = middle - 1;
  }
  return Math.max(0, low);
}

/**
 * The pages in view and half a screen around it: those to draw.
 * @param layout - The places.
 * @param top - The view's top in the content.
 * @param height - The view's height.
 * @returns The first and the last.
 */
export function pagesNear(layout: PdfLayout, top: number, height: number): [first: number, last: number] {
  return [pageAt(layout, top - height / 2), pageAt(layout, top + height * 1.5)];
}

/**
 * The width to ask a page at: the display's pixels, within the protocol's limits.
 * @param width - The page's width in CSS pixels.
 * @param scale - `devicePixelRatio`.
 * @returns The width.
 */
export function askedWidth(width: number, scale: number): number {
  return Math.min(WIDEST, Math.max(NARROWEST, Math.round(width * scale)));
}
