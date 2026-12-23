import { useImperativeHandle, useLayoutEffect, useRef, useState, type Ref, type RefObject } from "react";
import { previewImageUrl } from "../lib/ipc";
import { fitScale, realSize, VIEW_PAD, zoomTo, type Size } from "../lib/zoom";

/** What the viewer's zoom asks of an image or of the pages. */
export interface ZoomHandle {
  /**
   * Zooms, the point under `at` staying where it is.
   * @param by - A factor, or `"real"` for the real size.
   * @param at - A point of the view, from its top left; its middle by default.
   */
  zoom: (by: number | "real", at?: { x: number; y: number }) => void;
}

/**
 * An image, in an `<img>` (no script of an SVG runs): fitted in the view without being
 * enlarged, or at the zoom. While `coming` it loads out of sight, and the same element is shown
 * once loaded: nothing is asked twice, and no broken image is ever seen.
 * @param props - `token`; `name`, the file's; `file`, its size in pixels; `view`, the view's
 * size, and `box`, its element; `coming`; `zoom` (`null`: the fit) and `onZoom`; `onLoad`; `onError`; `ref`.
 * @returns The image.
 */
export function PreviewImage({
  token,
  name,
  file,
  view,
  box,
  coming,
  zoom,
  onZoom,
  onLoad,
  onError,
  ref,
}: {
  token: number;
  name: string;
  file: { width: number | null; height: number | null };
  view: Size;
  box: RefObject<HTMLElement | null>;
  coming: boolean;
  zoom: number | null;
  onZoom: (zoom: number) => void;
  onLoad: () => void;
  onError: () => void;
  ref?: Ref<ZoomHandle> | undefined;
}) {
  const img = useRef<HTMLImageElement>(null);
  const [natural, setNatural] = useState<Size | null>(null);
  const real = natural && realSize(file, natural, window.devicePixelRatio || 1);
  const fit = real ? fitScale(real, view) : 1;
  const scale = zoom ?? fit;
  // the point of the image to keep under a point of the view, once the new zoom is drawn
  const anchor = useRef<{ x: number; y: number; across: number; down: number } | null>(null);
  useImperativeHandle(
    ref,
    () => ({
      zoom: (by, at) => {
        const [picture, frame] = [img.current?.getBoundingClientRect(), box.current?.getBoundingClientRect()];
        if (!picture || !frame) return;
        const { x, y } = at ?? { x: view.width / 2, y: view.height / 2 };
        anchor.current = {
          x,
          y,
          across: (x + frame.left - picture.left) / (picture.width || 1),
          down: (y + frame.top - picture.top) / (picture.height || 1),
        };
        onZoom(by === "real" ? 1 : zoomTo(scale, by, fit));
      },
    }),
    [box, fit, onZoom, scale, view.height, view.width],
  );
  useLayoutEffect(() => {
    const kept = anchor.current;
    anchor.current = null;
    const [picture, frame] = [img.current?.getBoundingClientRect(), box.current?.getBoundingClientRect()];
    if (!kept || !picture || !frame || !box.current) return;
    box.current.scrollLeft += picture.left + kept.across * picture.width - frame.left - kept.x;
    box.current.scrollTop += picture.top + kept.down * picture.height - frame.top - kept.y;
  }, [box, scale]);
  const size = real && { width: `${real.width * scale}px`, height: `${real.height * scale}px` };
  return (
    <div className={`hold-view-picture${coming ? " is-coming" : ""}`} style={{ padding: `${VIEW_PAD}px` }}>
      <img
        ref={img}
        src={previewImageUrl(token)}
        alt={name}
        draggable={false}
        // (drawn whole at once: decoded apart, it would leave the view blank for a moment)
        decoding="sync"
        className={`hold-view-image${coming ? " is-coming" : ""}`}
        style={size ?? undefined}
        onLoad={(event) => {
          setNatural({ width: event.currentTarget.naturalWidth, height: event.currentTarget.naturalHeight });
          onLoad();
        }}
        onError={onError}
      />
    </div>
  );
}
