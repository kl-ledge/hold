import { useCallback, useEffect, useState } from "react";
import { previewText } from "./ipc";
import type { PreviewView } from "./snapshot";

/** How long a text or an image may take before « Lecture… » takes the place of the previous file. */
export const LATE_MS = 300;
/**
 * How long a refused token is given to be replaced: Rust holds the next content already, and
 * its snapshot comes within 380 ms.
 */
export const REFUSED_MS = 500;

/** What is on screen: a preview whose text or image is there. */
export interface Drawn {
  /** The preview, its name and facts with its content. */
  preview: PreviewView;
  /** Its text, when it is one. */
  text: string | null;
  /** Which asking of its image it is. */
  attempt: number;
}

/** What to draw of a preview, and what to tell of its image. */
export interface Shown {
  /** What is on screen; `null` before the first content. */
  drawn: Drawn | null;
  /** The next image, to load out of sight. */
  coming: { preview: PreviewView; attempt: number } | null;
  /** Its image is there. */
  loaded: (token: number) => void;
  /** Its image did not come. */
  refused: (token: number) => void;
}

/**
 * Follows the preview of the snapshot, and keeps the previous file on screen, under its own
 * name, until the text or the image of the next one is there. After {@link LATE_MS} without
 * it: « Lecture… ». A token Rust refuses (`null`, 404) is about to be replaced: what is drawn
 * stays; one refused for good (a picture the WebView cannot read) leaves the details.
 * @param preview - The snapshot's.
 * @returns What to draw.
 */
export function usePreview(preview: PreviewView): Shown {
  const { token, content } = preview;
  const kind = content.kind;
  const [ready, setReady] = useState<{ token: number; text: string | null } | null>(null);
  const [refusal, setRefusal] = useState<{ token: number; times: number; over: boolean } | null>(null);
  const [late, setLate] = useState<number | null>(null);
  const [last, setLast] = useState<Drawn | null>(null);
  // the token whose image is asked a second time
  const [retried, setRetried] = useState<number | null>(null);

  const refused = useCallback(
    (of: number) => setRefusal((r) => (r?.token === of ? { ...r, times: r.times + 1 } : { token: of, times: 1, over: false })),
    [],
  );
  const loaded = useCallback((of: number) => setReady({ token: of, text: null }), []);
  useEffect(() => {
    if (kind !== "text") return;
    let live = true;
    previewText(token)
      .catch((error: unknown) => {
        console.error("preview_text failed", error);
        return null;
      })
      .then((text) => {
        if (!live) return;
        if (text === null) refused(token);
        else setReady({ token, text });
      });
    return () => {
      live = false;
    };
  }, [token, kind, refused]);

  const mine = refusal?.token === token ? refusal : null;
  const refusals = mine?.times ?? 0;
  const attempt = retried === token ? 1 : 0;
  useEffect(() => {
    if (refusals === 0) return;
    const timer = setTimeout(() => {
      // (a text is asked once; an image once more)
      if (kind === "image" && refusals === 1) setRetried(token);
      else setRefusal((r) => (r?.token === token ? { ...r, over: true } : r));
    }, REFUSED_MS);
    return () => clearTimeout(timer);
  }, [token, kind, refusals]);

  const waits = kind === "text" || kind === "image";
  const here = waits && ready?.token === token;
  let now: Drawn | null = null;
  if (mine?.over && !here) now = { preview: { ...preview, content: { kind: "info", line: null } }, text: null, attempt };
  else if (!waits || here) now = { preview, text: here ? ready.text : null, attempt };
  const waiting = now === null;
  useEffect(() => {
    // (refused: what is drawn stays until the next content, or the second asking)
    if (!waiting || refusals > attempt) return;
    const timer = setTimeout(() => setLate(token), LATE_MS);
    return () => clearTimeout(timer);
  }, [waiting, token, refusals, attempt]);

  if (now && (last?.preview.token !== token || last.preview.content.kind !== now.preview.content.kind || last.text !== now.text)) setLast(now);
  let drawn = now ?? last;
  if (!now && late === token) drawn = { preview: { ...preview, content: { kind: "reading" } }, text: null, attempt };
  const coming = waiting && kind === "image" ? { preview, attempt } : null;
  return { drawn, coming, loaded, refused };
}
