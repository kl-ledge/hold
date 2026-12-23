import { useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type Ref, type RefObject } from "react";
import { previewPageUrl } from "../lib/ipc";
import { askedWidth, layoutPages, pageAt, pagesNear, type PdfLayout } from "../lib/pdfLayout";
import type { Viewport } from "../lib/useViewport";
import { fitScale, zoomTo } from "../lib/zoom";
import type { ZoomHandle } from "./PreviewImage";

/** How long the zoom or the window's width stands still before sharper pages are asked. */
const STEADY_MS = 150;
/** How long before a refused page is asked again, twice as long each time. */
const AGAIN_MS = 500;
/** How many times a page is asked while it stays on screen: Windows cannot draw some. */
const TIMES = 5;

/**
 * A page: an empty sheet at its place, then its picture. The picture drawn stays while
 * another one comes (the zoom); a refused one is asked again, then the sheet says that it
 * cannot be shown.
 * @param props - `src`, its address at the width to draw; `label`; its place.
 * @returns The page.
 */
function Page({ src, label, place }: { src: string; label: string; place: { top: number; left: number; width: number; height: number } }) {
  const [asked, setAsked] = useState({ src, times: 1, refused: false });
  if (asked.src !== src) setAsked({ src, times: 1, refused: false });
  const [drawn, setDrawn] = useState<{ key: string; src: string } | null>(null);
  const { times, refused } = asked;
  useEffect(() => {
    if (!refused || times >= TIMES) return;
    const timer = setTimeout(
      () => setAsked((a) => (a.src === src && a.refused ? { src, times: a.times + 1, refused: false } : a)),
      AGAIN_MS * 2 ** (times - 1),
    );
    return () => clearTimeout(timer);
  }, [src, times, refused]);
  const next = { key: `${src}#${times}`, src };
  const failure = refused && times >= TIMES && !drawn ? "Impossible d'afficher cette page." : null;
  const pictures = drawn && drawn.key !== next.key ? [drawn, next] : [next];
  return (
    <div
      role="img"
      aria-label={failure === null ? label : `${label} : ${failure}`}
      className={`hold-page${drawn ? " is-loaded" : ""}`}
      style={{ top: `${place.top}px`, left: `${place.left}px`, width: `${place.width}px`, height: `${place.height}px` }}
    >
      {pictures.map((picture) => (
        <img
          key={picture.key}
          src={picture.src}
          alt=""
          draggable={false}
          decoding="sync"
          className={picture.key === drawn?.key ? "is-drawn" : undefined}
          onLoad={() => setDrawn(picture)}
          onError={() => setAsked((a) => (a.src === picture.src ? { ...a, refused: true } : a))}
        />
      ))}
      {failure}
    </div>
  );
}

/**
 * The pages of a PDF, one under the other, as wide as the view or at the zoom. Each has its
 * place from the start (the sizes are the snapshot's); only those near the screen are drawn,
 * at the display's own pixels.
 * @param props - `token`; `pages`, their sizes; `view`, the view's scroll and size, `box`, its
 * element, and `scrolled`, told of a scroll made here; `zoom` (`null`: the width of the view)
 * and `onZoom`; `ref`.
 * @returns The pages.
 */
export function PdfPages({
  token,
  pages,
  view,
  box,
  scrolled,
  zoom = null,
  onZoom = () => {},
  ref,
}: {
  token: number;
  pages: readonly [number, number][];
  view: Omit<Viewport, "measured">;
  box?: RefObject<HTMLElement | null>;
  scrolled?: (top: number) => void;
  zoom?: number | null;
  onZoom?: (zoom: number) => void;
  ref?: Ref<ZoomHandle>;
}) {
  // (each snapshot brings the same sizes in another array: laid out again only for another token)
  const [sizes, setSizes] = useState({ token, pages });
  if (sizes.token !== token) setSizes({ token, pages });
  const layout = useMemo(() => layoutPages(sizes.pages, view.width, zoom), [sizes, view.width, zoom]);
  // the pages asked are those of the last layout that stood still
  const [steady, setSteady] = useState({ token, layout });
  useEffect(() => {
    const timer = setTimeout(() => setSteady({ token, layout }), STEADY_MS);
    return () => clearTimeout(timer);
  }, [token, layout]);
  const asked = steady.token === token ? steady.layout : layout;

  const width = Math.max(layout.width, view.width);
  const leftOf = (l: PdfLayout, page: number) => (Math.max(l.width, view.width) - (l.widths[page] ?? 0)) / 2;
  // the point of a page to keep under a point of the view: the one the zoom is on, else the top
  const anchor = useRef<{ x: number; y: number } | null>(null);
  const left = useRef(0);
  const before = useRef(layout);
  useLayoutEffect(() => {
    const from = before.current;
    before.current = layout;
    const at = anchor.current ?? { x: view.width / 2, y: 0 };
    if (!anchor.current) left.current = box?.current?.scrollLeft ?? 0;
    anchor.current = null;
    const el = box?.current;
    if (!el || from === layout || from.tops.length !== layout.tops.length || layout.tops.length === 0) return;
    if (view.top === 0 && at.y === 0) return;
    // (where the view was: a shorter content has already moved the element's own scroll)
    const page = pageAt(from, view.top + at.y);
    const down = (view.top + at.y - from.tops[page]!) / (from.heights[page] || 1);
    const across = (left.current + at.x - leftOf(from, page)) / (from.widths[page] || 1);
    el.scrollLeft = leftOf(layout, page) + across * layout.widths[page]! - at.x;
    el.scrollTop = layout.tops[page]! + down * layout.heights[page]! - at.y;
    scrolled?.(el.scrollTop);
  });
  useImperativeHandle(
    ref,
    () => ({
      zoom: (by, at) => {
        const point = at ?? { x: view.width / 2, y: view.height / 2 };
        const page = pageAt(layout, view.top + point.y);
        const real = pages[page]?.[0] || 1;
        const now = (layout.widths[page] ?? real) / real;
        anchor.current = point;
        left.current = box?.current?.scrollLeft ?? 0;
        onZoom(by === "real" ? 1 : zoomTo(now, by, fitScale({ width: real, height: 1 }, view)));
      },
    }),
    [box, layout, onZoom, pages, view],
  );

  const [first, last] = pagesNear(layout, view.top, view.height);
  const scale = window.devicePixelRatio || 1;
  const near = [];
  for (let page = first; page <= last && page < pages.length; page++) {
    near.push(
      <Page
        key={page}
        src={previewPageUrl(token, page, askedWidth(asked.widths[page]!, scale))}
        label={`Page ${page + 1} sur ${pages.length}`}
        place={{ top: layout.tops[page]!, left: leftOf(layout, page), width: layout.widths[page]!, height: layout.heights[page]! }}
      />,
    );
  }
  return (
    <div className="hold-pages" style={{ width: `${width}px`, height: `${layout.height}px` }}>
      {near}
    </div>
  );
}
