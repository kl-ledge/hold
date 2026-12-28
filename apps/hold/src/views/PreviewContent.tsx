import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { iconUrl } from "../lib/icons";
import { previewImageUrl, previewMediaUrl } from "../lib/ipc";
import type { Action, PreviewView } from "../lib/snapshot";
import type { Shown } from "../lib/usePreview";
import { useViewport } from "../lib/useViewport";
import { ZOOM_STEP } from "../lib/zoom";
import { PdfPages } from "./PdfPages";
import { PreviewImage, type ZoomHandle } from "./PreviewImage";
import { MEDIA_STEP, PreviewMedia, type MediaFailure, type MediaHandle } from "./PreviewMedia";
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
  /** A video or a sound is played here: the player's keys come first (decision 185). */
  hasMedia: () => boolean;
}

/** The sentence under a video or a sound the WebView does not read. */
export const NOT_READ = "Cet aperçu ne lit pas ce format. Entrée l’ouvre avec le programme de Windows.";
/** The alert when the file does not come (a network share, OneDrive). */
export const NO_ANSWER = "Lecture impossible : le fichier ne répond pas.";

/**
 * Whether the WebView plays a container.
 * @param mime - The container, read off the bytes (`video/mp4`, `video/x-matroska`…).
 * @param video - A video, or a sound.
 * @returns `true` when `canPlayType` says it may.
 */
export function canPlay(mime: string, video: boolean): boolean {
  return document.createElement(video ? "video" : "audio").canPlayType(mime) !== "";
}

/** The file's icon, a triangle in it, as the mockup draws a video or a sound it does not show. */
function MediaFile({ label }: { label: string | null }) {
  return (
    <div className="l8-screen is-none">
      <svg aria-hidden="true" width="72" height="72" viewBox="0 0 24 24">
        <path d="M6 3h8l4 4v14H6z" />
        <path d="M14 3v4h4" />
        <path d="M10.5 12v5l4-2.5z" />
      </svg>
      {label && <span>{label}</span>}
    </div>
  );
}

/**
 * Under a format not read: its extension and its codec, `MKV · HEVC`.
 * @param name - The file's name.
 * @param facts - Its facts: the first word of « Vidéo », or of « Son ».
 * @returns The label, or `null` without either.
 */
export function formatLabel(name: string, facts: PreviewView["facts"]): string | null {
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot + 1).toUpperCase() : "";
  const codec = (facts.find(([label]) => label === "Vidéo") ?? facts.find(([label]) => label === "Son"))?.[1].split(/[\s,(]/)[0] ?? "";
  const label = [ext, codec].filter((part) => part !== "").join(" · ");
  return label === "" ? null : label;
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

/** The type of a root, on its row. */
const ROOT_TYPES: readonly string[] = ["Lecteur", "Partage", "Distribution Linux"];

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
  const type = preview.facts.find(([label]) => label === "Type")?.[1] ?? "";
  const folder = type === "Dossier";
  // (the root's row; a file's type is never one of these)
  const root = ROOT_TYPES.includes(type);
  const scale = window.devicePixelRatio || 1;
  return (
    <div className="hold-details">
      <RowIcon
        key={preview.icon}
        kind={up ? "up" : root ? "root" : folder ? "dir" : "file"}
        size={up || root || folder ? 72 : 56}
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
  paused = false,
  onNote,
  ref,
}: {
  shown: Shown;
  zoomable?: boolean;
  facts?: boolean;
  paused?: boolean;
  onNote?: (note: string | null) => void;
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
  const player = useRef<MediaHandle>(null);
  // a media that could not be played, by its token: why
  const [failed, setFailed] = useState<{ token: number; why: MediaFailure } | null>(null);
  const token = drawn?.preview.token ?? null;
  const failure = failed?.token === token ? failed.why : null;
  const playable = content?.kind === "media" && canPlay(content.mime, content.video) && failure === null;
  const notRead = content?.kind === "media" && !playable && failure !== "silent";
  // the sentence under the facts: the quick view draws it under its own (onNote), the viewer here
  const note = notRead ? NOT_READ : null;
  useEffect(() => onNote?.(note), [onNote, note]);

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
        else if (action === "mediaPlay") player.current?.toggle();
        else if (action === "mediaBack") player.current?.seek(-MEDIA_STEP);
        else if (action === "mediaForward") player.current?.seek(MEDIA_STEP);
        else if (action === "mediaMute") player.current?.mute();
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
      hasMedia: () => player.current !== null,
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
      case "media":
        body = playable ? (
          // (a new element per file: the one the cursor left stops)
          <PreviewMedia
            key={drawn.preview.token}
            ref={player}
            src={previewMediaUrl(drawn.preview.token)}
            cover={content.video ? null : previewImageUrl(drawn.preview.token)}
            paused={paused}
            onError={(why) => setFailed({ token: drawn.preview.token, why })}
          />
        ) : failure === "silent" ? (
          <>
            <div role="alert" className="hold-alert">
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
                <circle cx="12" cy="12" r="9" />
                <path d="M12 7v6M12 16.5v.5" />
              </svg>
              <span>{NO_ANSWER}</span>
            </div>
            <MediaFile label={null} />
          </>
        ) : (
          <>
            <MediaFile label={formatLabel(drawn.preview.name, drawn.preview.facts)} />
            {facts && <Facts facts={drawn.preview.facts} />}
            {!onNote && <div className="hold-view-note">{NOT_READ}</div>}
          </>
        );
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
    <div ref={box} className={`hold-view-box${movable ? " is-movable" : ""}${content?.kind === "media" ? " is-media" : ""}`} onMouseDown={drag}>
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
