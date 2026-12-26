import { useEffect, useImperativeHandle, useRef, type Ref } from "react";
import { viewerClose, viewerOpen, viewerStep } from "../lib/ipc";
import { send } from "../lib/send";
import type { Action, Alert, ViewerView } from "../lib/snapshot";
import { swallowSecondPress } from "../lib/secondPress";
import { useNarrow } from "../lib/useNarrow";
import { usePreview } from "../lib/usePreview";
import { AlertLine } from "./AlertLine";
import { Facts, PreviewContent, type ContentHandle } from "./PreviewContent";

/** What the window's keyboard asks of the viewer. */
export interface ViewerHandle {
  /** The scroll's and the zoom's actions of the key table. */
  run: (action: Action) => void;
  /** Tab: the next button, or the previous one, the first after the last. */
  tab: (back: boolean) => void;
  /** It plays a video or a sound. */
  hasMedia: () => boolean;
}

/**
 * « Précédent » or « Suivant ». Greyed, it keeps the focus it has: disabled, it would lose it.
 * @param props - `label`; `enabled`; `delta`, the files to go; `path`, its arrow.
 * @returns The button.
 */
function Step({ label, enabled, delta, path }: { label: string; enabled: boolean; delta: number; path: string }) {
  return (
    <button
      type="button"
      className="hold-viewer-button"
      aria-label={label}
      title={label}
      aria-disabled={enabled ? undefined : "true"}
      onClick={() => enabled && send("viewer_step", viewerStep(delta))}
    >
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        <path d={path} />
      </svg>
    </button>
  );
}

/**
 * The viewer (F3), after `canvas/Apercu.dc.html`: a card over the whole window but 32 px
 * around, the file's name, folder and place above, its content, and its facts at the right in
 * a window of 900 px or more. A dialog: it takes the focus and gives it back as it closes. Its
 * keys are the window's (`handleKey`), so that they work wherever the focus is; a click never
 * leaves the focus on a button, whose Entrée and Espace would then not be the viewer's.
 * @param props - `viewer`, the snapshot's; `alert`, the active tab's (a file that did not open),
 * whose own line is behind the viewer; `covered`: another window is over it and has the
 * focus; `ref`.
 * @returns The viewer over the window.
 */
export function Viewer({
  viewer,
  alert = null,
  covered = false,
  ref,
}: {
  viewer: ViewerView;
  alert?: Alert | null;
  covered?: boolean;
  ref?: Ref<ViewerHandle>;
}) {
  const shown = usePreview(viewer.preview);
  const narrow = useNarrow();
  const card = useRef<HTMLDivElement>(null);
  const content = useRef<ContentHandle>(null);
  useEffect(() => {
    const before = document.activeElement;
    return () => {
      if (before instanceof HTMLElement && before !== document.body && before.isConnected) before.focus();
    };
  }, []);
  useEffect(() => {
    if (!covered) card.current?.focus();
  }, [covered]);
  useImperativeHandle(
    ref,
    () => ({
      run: (action) => content.current?.run(action),
      hasMedia: () => content.current?.hasMedia() ?? false,
      tab: (back) => {
        const buttons = [...(card.current?.querySelectorAll("button") ?? [])];
        const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
        const next = at < 0 ? (back ? -1 : 0) : (at + (back ? -1 : 1)) % buttons.length;
        buttons.at(next)?.focus();
      },
    }),
    [],
  );
  // the press in progress began on the veil
  const pressed = useRef(false);
  const close = (event: React.MouseEvent) => {
    swallowSecondPress(event);
    send("viewer_close", viewerClose());
  };
  const { name, folder, facts } = (shown.drawn ?? viewer).preview;
  return (
    <div
      className="hold-viewer-veil"
      onMouseDown={(event) => {
        const onVeil = event.target === event.currentTarget;
        pressed.current = onVeil && event.button === 0;
        if (onVeil) event.preventDefault();
      }}
      onMouseUp={(event) => {
        if (event.target !== event.currentTarget) pressed.current = false;
      }}
      // (pressed and let go on the veil: a selection or a drag that begins or ends there closes nothing)
      onClick={(event) => {
        if (event.target === event.currentTarget && pressed.current) close(event);
      }}
    >
      <div ref={card} role="dialog" aria-modal="true" aria-label={`Aperçu de ${name}`} tabIndex={-1} className="hold-viewer">
        <div className="hold-viewer-head" onMouseDown={(event) => (event.target as Element).closest("button") && event.preventDefault()}>
          <span className="hold-viewer-name" title={name}>
            {name}
          </span>
          <span className="hold-viewer-folder" title={folder}>
            {folder}
          </span>
          {viewer.position !== null && <span className="hold-viewer-place">{viewer.position}</span>}
          <Step label="Fichier précédent" enabled={viewer.canPrevious} delta={-1} path="M15 18l-6-6 6-6" />
          <Step label="Fichier suivant" enabled={viewer.canNext} delta={1} path="M9 18l6-6-6-6" />
          <button type="button" className="hold-viewer-open" onClick={() => send("viewer_open", viewerOpen())}>
            {viewer.openLabel}
          </button>
          <button type="button" className="hold-viewer-button is-close" aria-label="Fermer l'aperçu" title="Fermer l'aperçu" onClick={close}>
            <svg aria-hidden="true" width="12" height="12" viewBox="0 0 10 10">
              <path d="M0 0l10 10M10 0L0 10" />
            </svg>
          </button>
        </div>
        {alert && <AlertLine alert={alert} />}
        <div className="hold-viewer-body">
          <PreviewContent ref={content} shown={shown} zoomable facts={narrow} />
          {!narrow && (
            <aside aria-label="Informations" className="hold-viewer-facts">
              <div className="hold-viewer-title">INFORMATIONS</div>
              <Facts facts={facts} />
              <div className="hold-viewer-rule" />
              <div className="hold-viewer-hint">L'aperçu suit le curseur du volet : le fichier voisin s'affiche sans quitter le volet.</div>
            </aside>
          )}
        </div>
      </div>
    </div>
  );
}
