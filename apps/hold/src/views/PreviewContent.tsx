import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { iconUrl } from "../lib/icons";
import type { Action, PreviewView } from "../lib/snapshot";
import type { Shown } from "../lib/usePreview";
import { useViewport } from "../lib/useViewport";
import { ZOOM_STEP } from "../lib/zoom";
import { PdfPages } from "./PdfPages";
import { PreviewImage, type ZoomHandle } from "./PreviewImage";
import { PreviewText } from "./PreviewText";
import { RowIcon } from "./RowIcon";

/** What the keyboard asks of a preview. */
export interface ContentHandle {
  /** The scroll's and the zoom's actions of the key table. */
  run: (action: Action) => void;
  /** Scrolls by so many pixels. */
  scroll: (dx: number, dy: number) => void;
  /** Selects the text shown, if it is one. */
  selectAll: () => void;
}

/** What a page of the content keeps of the one before. */
const OVERLAP = 40;

/**
 * The details of a file: type, size, dates…
 * @param props - `facts`, the snapshot's.
 * @returns The list, or nothing without a fact.
 */
export function Facts({ facts }: { facts: PreviewView["facts"] }) {
  if (facts.length === 0) return null;
  return (
    <dl className="hold-facts">
      {facts.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/**
 * What stands for a file that is not drawn: its icon, a sentence when there is one, and its
 * facts where no other place shows them.
 * @param props - `preview`; `line`, the sentence; `facts`: whether to list them.
 * @returns The details.
 */
function Details({ preview, line, facts }: { preview: PreviewView; line: string | null; facts: boolean }) {
  // (the cursor is on nothing: an empty folder)
  if (preview.name === "") return null;
  const up = preview.name === "..";
  const folder = preview.facts.some(([label, value]) => label === "Type" && value === "Dossier");
  const scale = window.devicePixelRatio || 1;
  return (
    <div className="hold-details">
      <RowIcon
        key={preview.icon}
        kind={up ? "up" : folder ? "dir" : "file"}
        size={up || folder ? 72 : 56}
        box={{ width: 96, height: 80 }}
        src={iconUrl(preview.icon, scale)}
        scale={scale}
      />
      {line !== null && <div>{line}</div>}
      {facts && <Facts facts={preview.facts} />}
    </div>
  );
}

/**
 * The content of the quick view and of the viewer: a text, an image, the pages of a PDF, the
 * details, « Lecture… » or a failure, in a box that scrolls. Another file starts at the top
 * and at the fit; the same one read again stays where it was.
 * @param props - `shown`, from `usePreview`; `zoomable`: the viewer's zoom and drag; `facts`:
 * the details list the facts themselves; `ref`.
 * @returns The box.
 */
export function PreviewContent({
  shown,
  zoomable = false,
  facts = false,
  ref,
}: {
  shown: Shown;
  zoomable?: boolean;
  facts?: boolean;
  ref?: Ref<ContentHandle>;
}) {
  const { drawn, coming, loaded, refused } = shown;
  const box = useRef<HTMLDivElement>(null);
  const [view, scrolled] = useViewport(box);
  const file = drawn ? `${drawn.preview.folder}\n${drawn.preview.name}` : "";
  const [zoomed, setZoomed] = useState<{ file: string; zoom: number } | null>(null);
  const zoom = zoomed?.file === file ? zoomed.zoom : null;
  const onZoom = useCallback((to: number) => setZoomed({ file, zoom: to }), [file]);
  const zoomer = useRef<ZoomHandle>(null);
  const content = drawn?.preview.content;
  const movable = zoomable && (content?.kind === "image" || content?.kind === "pdf");

  useLayoutEffect(() => {
    if (!box.current) return;
    box.current.scrollTop = 0;
    box.current.scrollLeft = 0;
    scrolled(0);
  }, [file, scrolled]);

  useImperativeHandle(ref, () => {
    const to = (top: number, left = 0) => {
      if (!box.current) return;
      box.current.scrollTop = Math.max(0, top);
      box.current.scrollLeft += left;
    };
    const page = () => Math.max(OVERLAP, (box.current?.clientHeight ?? 0) - OVERLAP);
    const now = () => box.current?.scrollTop ?? 0;
    return {
      run: (action) => {
        if (action === "scrollPageDown") to(now() + page());
        else if (action === "scrollPageUp") to(now() - page());
        else if (action === "scrollTop") to(0);
        else if (action === "scrollBottom") to(box.current?.scrollHeight ?? 0);
        else if (!movable) return;
        else if (action === "zoomIn") zoomer.current?.zoom(ZOOM_STEP);
        else if (action === "zoomOut") zoomer.current?.zoom(1 / ZOOM_STEP);
        else if (action === "zoomReset") zoomer.current?.zoom("real");
      },
      scroll: (dx, dy) => to(now() + dy, dx),
      selectAll: () => {
        const text = box.current?.querySelector(".hold-view-text");
        if (text) document.getSelection()?.selectAllChildren(text);
      },
    };
  }, [movable]);

  // Ctrl wheel, under the mouse. (Listened to only here and only when it zooms: a wheel
  // listener that may refuse the scroll takes it off the compositor.)
  useEffect(() => {
    const el = box.current;
    if (!el || !movable) return;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      const frame = el.getBoundingClientRect();
      const notches = Math.max(-3, Math.min(3, -event.deltaY / 100));
      zoomer.current?.zoom(ZOOM_STEP ** notches, { x: event.clientX - frame.left, y: event.clientY - frame.top });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [movable]);

  const drag = (event: React.MouseEvent) => {
    const el = box.current;
    if (!el || !movable || event.button !== 0) return;
    const frame = el.getBoundingClientRect();
    // (on a scroll bar)
    if (event.clientX - frame.left >= el.clientWidth || event.clientY - frame.top >= el.clientHeight) return;
    let [x, y] = [event.clientX, event.clientY];
    const stop = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", stop);
      el.classList.remove("is-dragged");
    };
    const move = (e: MouseEvent) => {
      // (let go outside the window)
      if ((e.buttons & 1) === 0) return stop();
      el.scrollLeft -= e.clientX - x;
      el.scrollTop -= e.clientY - y;
      [x, y] = [e.clientX, e.clientY];
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", stop);
    el.classList.add("is-dragged");
  };

  let body = null;
  if (drawn && content) {
    switch (content.kind) {
      case "reading":
        body = <div className="hold-view-words">Lecture…</div>;
        break;
      case "failed":
        body = <div className="hold-view-words">{content.message}</div>;
        break;
      case "info":
        body = <Details preview={drawn.preview} line={content.line} facts={facts} />;
        break;
      case "text":
        // (a new element for each text: a selection in the last one does not stay on this one)
        body = <PreviewText key={drawn.preview.token} text={drawn.text ?? ""} note={content.note} />;
        break;
      case "pdf":
        body = (
          <PdfPages
            key={file}
            ref={zoomer}
            token={drawn.preview.token}
            pages={content.pages}
            view={view}
            box={box}
            scrolled={scrolled}
            zoom={zoom}
            onZoom={onZoom}
          />
        );
        break;
    }
  }
  // the image drawn, and the next one out of sight: the same element goes from one to the other
  const pictures = [];
  if (drawn && content?.kind === "image") pictures.push({ preview: drawn.preview, content, attempt: drawn.attempt, next: false });
  if (coming?.preview.content.kind === "image")
    pictures.push({ preview: coming.preview, content: coming.preview.content, attempt: coming.attempt, next: true });
  return (
    <div ref={box} className={`hold-view-box${movable ? " is-movable" : ""}`} onMouseDown={drag}>
      {body}
      {pictures.map(({ preview, content: image, attempt, next }) => (
        <PreviewImage
          key={`${preview.token}.${attempt}`}
          ref={next ? undefined : zoomer}
          token={preview.token}
          name={preview.name}
          file={image}
          view={view}
          box={box}
          coming={next}
          zoom={next ? null : zoom}
          onZoom={onZoom}
          onLoad={() => loaded(preview.token)}
          onError={() => refused(preview.token)}
        />
      ))}
    </div>
  );
}
