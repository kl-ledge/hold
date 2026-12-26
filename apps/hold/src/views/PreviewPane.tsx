import { useImperativeHandle, useRef, useState, type Ref } from "react";
import type { PreviewView } from "../lib/snapshot";
import { usePreview } from "../lib/usePreview";
import { Facts, PreviewContent, type ContentHandle } from "./PreviewContent";

/** What the window's keyboard asks of the quick view. */
export interface PreviewPaneHandle extends ContentHandle {
  /** Takes the keyboard. */
  focus: () => void;
  /** Gives it back to the list, nothing left selected. */
  leave: () => void;
  /** It has the keyboard. */
  hasKeyboard: () => boolean;
}

/**
 * The quick view (Ctrl Q), in the place of a pane: the entry under the cursor, its name and
 * « Aperçu rapide » above, its facts under. The keyboard stays in the list; Tab or a click
 * gives it to the quick view, whose edge is then the coral one.
 * @param props - `preview`, the snapshot's; `paused`: the viewer is over it and shows the same
 * file, nothing is asked here meanwhile; `ref`.
 * @returns The pane.
 */
export function PreviewPane({ preview, paused = false, ref }: { preview: PreviewView; paused?: boolean; ref?: Ref<PreviewPaneHandle> }) {
  const [held, setHeld] = useState(preview);
  if (!paused && held !== preview) setHeld(preview);
  const shown = usePreview(held);
  const root = useRef<HTMLElement>(null);
  const content = useRef<ContentHandle>(null);
  useImperativeHandle(
    ref,
    () => ({
      run: (action) => content.current?.run(action),
      scroll: (dx, dy) => content.current?.scroll(dx, dy),
      selectAll: () => content.current?.selectAll(),
      hasMedia: () => content.current?.hasMedia() ?? false,
      focus: () => root.current?.focus(),
      leave: () => {
        document.getSelection()?.removeAllRanges();
        (document.activeElement as HTMLElement | null)?.blur();
      },
      hasKeyboard: () => root.current?.contains(document.activeElement) ?? false,
    }),
    [],
  );
  // (a video or a sound: its icon in the head, as in the mockup)
  const { name, facts, content: kind } = (shown.drawn ?? { preview: held }).preview;
  // a video or a sound the WebView does not read: the sentence under the facts, as in the mockup
  const [note, setNote] = useState<string | null>(null);
  return (
    <section ref={root} tabIndex={-1} aria-label="Aperçu rapide" className="hold-pane hold-preview">
      <div className="hold-preview-head">
        <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24">
          {kind?.kind === "media" && kind.video ? (
            <>
              <rect x="3" y="5" width="18" height="14" rx="2" />
              <path d="M10 9.5v5l4.5-2.5z" />
            </>
          ) : kind?.kind === "media" ? (
            <>
              <path d="M9 18V5l11-2v13" />
              <circle cx="6.5" cy="18" r="2.5" />
              <circle cx="17.5" cy="16" r="2.5" />
            </>
          ) : (
            <>
              <path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z" />
              <circle cx="12" cy="12" r="3" />
            </>
          )}
        </svg>
        <span className="hold-preview-name" title={name}>
          {name}
        </span>
        <span className="hold-preview-what">Aperçu rapide</span>
      </div>
      <PreviewContent ref={content} shown={shown} paused={paused} onNote={setNote} />
      <Facts facts={facts} />
      {note && <div className="hold-view-note is-media">{note}</div>}
    </section>
  );
}
