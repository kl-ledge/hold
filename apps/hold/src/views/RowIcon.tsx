import { useState } from "react";
import type { RowKind } from "../lib/snapshot";

/** A drive, for the root's row, as the drives' menu draws a disk. */
const DRIVE = (
  <>
    <rect x="3" y="7" width="18" height="10" rx="2" />
    <path d="M7 12h.01M11 12h6" />
  </>
);

/**
 * The mockup's folder or file icon: the coral-gold folder, the outlined page, or the root's drive; an S3 prefix, the
 * folder's outline dashed.
 * @param props - `kind` of the row, `size` in pixels, `dim` for a hidden entry, `prefix` for an S3 prefix.
 * @returns The icon.
 */
function StandIn({ kind, size, dim, prefix }: { kind: RowKind; size: number; dim: boolean; prefix: boolean }) {
  if (kind === "file") {
    return (
      <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" className="hold-icon-file" strokeWidth={size > 16 ? 1.2 : 1.8}>
        <path d="M6 3h8l4 4v14H6z" />
        <path d="M14 3v4h4" />
      </svg>
    );
  }
  if (kind === "dir" && prefix) {
    // (a prefix is no folder of its own: the mockup draws its outline dashed, unfilled)
    return (
      <svg
        aria-hidden="true"
        width={size}
        height={size}
        viewBox="0 0 24 24"
        className="hold-icon-prefix"
        strokeWidth={size > 16 ? 1.2 : 1.8}
        strokeDasharray="3 2"
        opacity={dim ? 0.45 : 1}
      >
        <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
      </svg>
    );
  }
  if (kind === "root") {
    return (
      <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" className="hold-drive-icon" strokeWidth={size > 16 ? 1.2 : 1.8}>
        {DRIVE}
      </svg>
    );
  }
  return (
    <svg
      aria-hidden="true"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      className="hold-icon-folder"
      fillOpacity={dim ? 0.45 : size > 16 ? 0.9 : 0.85}
    >
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    </svg>
  );
}

/**
 * A row's picture: the shell's icon or thumbnail from `src` once it has loaded, the mockup's
 * folder or page until then, or for good when it does not come. Both sit in a box of a fixed
 * size, so that the picture's arrival moves nothing.
 * @param props - `kind` of the row, `size` of the stand-in in pixels, `box` (the box, the
 * stand-in's size by default), `dim` for a hidden entry, `prefix` for an S3 prefix, `src` (the picture's URL, none for
 * a row not to be painted yet), `generation` of the listing the row comes from: a
 * picture that did not come is asked again by the next listing (a refresh), `scale` the
 * display's, at which the picture was painted: it is laid out at its size in CSS pixels (a
 * 72 px icon painted at 144 at 200 % takes 72), never scaled by the browser.
 * @returns The picture.
 */
export function RowIcon({
  kind,
  size,
  box = { width: size, height: size },
  dim = false,
  prefix = false,
  src,
  generation = 0,
  scale = 1,
}: {
  kind: RowKind;
  size: number;
  box?: { width: number; height: number };
  dim?: boolean;
  prefix?: boolean;
  src?: string | undefined;
  generation?: number;
  scale?: number;
}) {
  const [state, setState] = useState<{ src: string; generation: number; done: "loaded" | "failed" } | null>(null);
  // (an S3 prefix keeps its dashed folder: the shell's folder icon would draw it as a folder of its own)
  if (prefix && kind === "dir") src = undefined;
  const loaded = src !== undefined && state?.src === src && state.done === "loaded";
  const failed = src !== undefined && state?.src === src && state.generation === generation && state.done === "failed";
  return (
    <span className={`hold-pic${loaded ? " is-loaded" : ""}${dim ? " is-dim" : ""}`} style={{ width: `${box.width}px`, height: `${box.height}px` }}>
      {!loaded && <StandIn kind={kind} size={size} dim={dim} prefix={prefix} />}
      {src !== undefined && !failed && (
        <img
          src={src}
          srcSet={`${src} ${scale}x`}
          alt=""
          draggable={false}
          onLoad={() => setState({ src, generation, done: "loaded" })}
          onError={() => setState({ src, generation, done: "failed" })}
        />
      )}
    </span>
  );
}
