/** The zoom of the viewer: 1 is the real size. */

/** A width and a height, in CSS pixels. */
export interface Size {
  /** The width. */
  width: number;
  /** The height. */
  height: number;
}

/** One press of + or −, one notch of the wheel. */
export const ZOOM_STEP = 1.25;
/** The largest zoom. */
export const ZOOM_MAX = 8;
/** The smallest zoom, but for a content whose fit is smaller. */
const ZOOM_MIN = 0.1;
/** The space around an image or the pages. */
export const VIEW_PAD = 20;

/**
 * The real size of an image on this display, one of its pixels on one of the screen's.
 * @param file - The file's size in pixels as the snapshot gives it, `null` when it has none (SVG).
 * @param natural - The size of the picture served: the shell's is smaller than the file, and a
 * photo turned by its EXIF has its width and height the other way round.
 * @param scale - `devicePixelRatio`.
 * @returns The size in CSS pixels; an image without pixels keeps the size it says.
 */
export function realSize(file: { width: number | null; height: number | null }, natural: Size, scale: number): Size {
  if (file.width === null || file.height === null || !natural.width || !natural.height) return natural;
  const turned = file.width !== file.height && natural.width !== natural.height && file.width > file.height !== natural.width > natural.height;
  const width = (turned ? file.height : file.width) / scale;
  // (the shape is the picture's: the shell rounds)
  return { width, height: (width * natural.height) / natural.width };
}

/**
 * The scale at which `real` is seen whole in the view, its space around, never enlarged.
 * @param real - The content's real size.
 * @param view - The view's size.
 * @returns The scale, at most 1.
 */
export function fitScale(real: Size, view: Size): number {
  if (!real.width || !real.height) return 1;
  const room = (side: number) => Math.max(1, side - 2 * VIEW_PAD);
  return Math.min(1, room(view.width) / real.width, room(view.height) / real.height);
}

/**
 * The zoom after a step.
 * @param from - The zoom now.
 * @param factor - What it is multiplied by.
 * @param fit - The zoom of the fit: a content that needs a small one can go down to it.
 * @returns The zoom, within its limits.
 */
export function zoomTo(from: number, factor: number, fit: number): number {
  return Math.min(ZOOM_MAX, Math.max(Math.min(ZOOM_MIN, fit), from * factor));
}
