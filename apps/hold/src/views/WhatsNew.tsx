import { Fragment, useCallback, useEffect, useId, useRef, useState } from "react";
import type { WhatsNewNotes } from "../lib/snapshot";
import { clipOf } from "../lib/whatsNewClips";
import { ClipPlayer, type ClipHandle } from "./ClipPlayer";
import { Logo } from "./Logo";
import { keepFocus, keepRun, tabWithin } from "./modalKeys";
import { clock } from "./PreviewMedia";

/** What the keys scroll the page by, in pixels: a line, a page of the smallest window. */
const SCROLL: Readonly<Record<string, number>> = { ArrowDown: 40, ArrowUp: -40, PageDown: 200, PageUp: -200 };

/**
 * « Quoi de neuf » (mockup `docs/mockups/quoi-de-neuf`): what the last versions bring, a short clip and a sentence or two
 * for each new thing, over the whole window. The first clip starts by itself, the next one follows, the last one stays on
 * its last picture; with Windows' animations off nothing starts by itself. At the right, the list: the clip in front, a
 * tick on those seen, under their version when there are several; none for a single new thing. ← and → change clips,
 * Espace plays or pauses, Échap closes; on a button Espace and Entrée are the button's. ↑ ↓ PgUp PgDn scroll it in a low
 * window. The keyboard stays in the page.
 * It asks nothing of Hold: `onClose` does.
 * @param props - `notes`, newest version first; `from`, the version the person comes from, given with several, and
 * `installed`, the one that runs, which may be newer than its notes; `again`, opened again by hand: no box to check;
 * `behind`, a window or a question is in front: the clip pauses, no key is handled and nothing is clicked, then it goes
 * on and has the keyboard again; `onClose`, told whether « Ne plus afficher pour cette version » is checked (`true`
 * without the box).
 * @returns The page over the window.
 */
export function WhatsNew({
  notes,
  from,
  installed,
  again = false,
  behind,
  onClose,
}: {
  notes: WhatsNewNotes[];
  from?: string;
  installed: string;
  again?: boolean;
  behind: boolean;
  onClose: (keep: boolean) => void;
}) {
  const page = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const player = useRef<ClipHandle>(null);
  const [keep, setKeep] = useState(true);
  // the clip in front, by its place among all of them, and those left behind
  const [at, setAt] = useState(0);
  const [seen, setSeen] = useState<ReadonlySet<number>>(new Set());
  const [still] = useState(() => window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const title = useId();

  // the keyboard is the page's: it takes it as it opens, once a question is gone, and from a button that goes
  const takeKeyboard = useCallback(() => {
    if (behind || !page.current) return;
    const on = document.activeElement;
    if (!on || !page.current.contains(on) || on.matches(":disabled")) page.current.focus({ preventScroll: true });
  }, [behind]);
  useEffect(takeKeyboard, [takeKeyboard, at]);
  // (the list may be under the video, in a narrow window: another clip is shown from its top)
  useEffect(() => {
    if (body.current) body.current.scrollTop = 0;
  }, [at]);

  const clips = notes.flatMap(({ version, features }) => features.map((feature) => ({ ...feature, version })));
  const clip = clips[at];
  if (!clip) return null;
  const one = clips.length === 1;
  const last = at === clips.length - 1;
  const several = notes.length > 1;
  const total = clips.reduce((sum, { seconds }) => sum + seconds, 0);
  const count = one ? "Une nouveauté" : `${clips.length} nouveautés`;
  const jump = from === undefined ? "" : `Vous passez de la ${from} à la ${installed} · `;

  const go = (to: number) => {
    if (to < 0 || to >= clips.length || to === at) return;
    setSeen(new Set(seen).add(at));
    setAt(to);
  };
  const close = () => onClose(again || keep);
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (behind || !page.current || tabWithin(page.current, event)) return;
    const { key, target } = event;
    const onControl = target instanceof HTMLButtonElement || target instanceof HTMLInputElement;
    // (from a button in the body, the WebView scrolls it; from the header or the footer it would scroll nothing)
    const by = body.current?.contains(target as Node) ? undefined : SCROLL[key];
    if (event.ctrlKey || event.altKey || event.metaKey || /^F\d+$/.test(key)) {
      // (the WebView's own: F5, Ctrl R, Alt ←)
      event.preventDefault();
    } else if (by !== undefined) {
      event.preventDefault();
      if (body.current) body.current.scrollTop += by;
    } else if (event.repeat) {
      // (a key held down acts once, one held since a question that closed not at all)
      if (key === " " || key === "Enter") event.preventDefault();
    } else if (key === "Escape") {
      event.preventDefault();
      close();
    } else if (key === "ArrowRight" || key === "ArrowLeft") {
      event.preventDefault();
      go(at + (key === "ArrowRight" ? 1 : -1));
    } else if (key === " " && !onControl) {
      event.preventDefault();
      player.current?.toggle();
    }
  };

  // each version's first clip, by its place
  const starts = notes.map((_, i) => notes.slice(0, i).reduce((sum, { features }) => sum + features.length, 0));
  return (
    <div className="hold-modal-backdrop hold-news-back" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        ref={page}
        role="dialog"
        aria-modal="true"
        aria-labelledby={title}
        tabIndex={-1}
        inert={behind}
        className={`hold-news${one ? " is-one" : ""}`}
        onKeyDown={onKeyDown}
      >
        <header className="hold-news-head">
          <Logo size={24} />
          <div>
            <h2 id={title} className="hold-news-title">
              Quoi de neuf dans Hold{several ? "" : ` ${clip.version}`}
            </h2>
            <div className="hold-news-sub">{`${jump}${count} · ${clock(total)}`}</div>
          </div>
          <span className="hold-news-fill" />
          <button type="button" className="hold-news-close" aria-label="Fermer (Échap)" title="Fermer (Échap)" onClick={close}>
            <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
              <path d="M0 0l10 10M10 0L0 10" />
            </svg>
          </button>
        </header>
        <div ref={body} className="hold-news-body">
          <div>
            <ClipPlayer
              key={at}
              ref={player}
              {...clipOf(clip.version, clip.id)}
              seconds={clip.seconds}
              autoplay={!still}
              paused={behind}
              onEnd={() => go(at + 1)}
              onFace={takeKeyboard}
            />
            <div className="hold-news-text" aria-live="polite">
              <h3>{clip.title}</h3>
              <p>{clip.text}</p>
            </div>
          </div>
          {!one && (
            <div>
              {notes.map(({ version, features }, v) => (
                <Fragment key={version}>
                  {several && <div className="hold-news-version">Hold {version}</div>}
                  {features.map((feature, f) => {
                    const k = starts[v]! + f;
                    const ticked = seen.has(k) && k !== at;
                    return (
                      <button
                        key={feature.id}
                        type="button"
                        className={`hold-news-item${ticked ? " is-seen" : ""}`}
                        aria-current={k === at ? "true" : undefined}
                        onClick={() => go(k)}
                      >
                        <span className="hold-news-n">{ticked ? "✓" : k + 1}</span>
                        <span>{feature.title}</span>
                        <span className="hold-news-d">{clock(feature.seconds)}</span>
                      </button>
                    );
                  })}
                </Fragment>
              ))}
            </div>
          )}
        </div>
        <footer className="hold-news-foot">
          {!again && (
            <label className="hold-news-check">
              <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} />
              Ne plus afficher pour cette version
            </label>
          )}
          <span className="hold-news-fill" />
          {at > 0 && (
            <button type="button" className="hold-news-go" title="Précédente (←)" onClick={() => go(at - 1)}>
              Précédente
            </button>
          )}
          {!last && (
            <button type="button" className="hold-news-go" onClick={close}>
              Passer
            </button>
          )}
          {last ? (
            // (another button than « Suivante », and not for the second press of a double click on it)
            <button key="end" type="button" className="hold-news-go is-primary" onClick={(e) => (one || e.detail < 2) && close()}>
              {one ? "Fermer" : "Terminer"}
            </button>
          ) : (
            <button key="next" type="button" className="hold-news-go is-primary" title="Suivante (→)" onClick={() => go(at + 1)}>
              Suivante
            </button>
          )}
        </footer>
      </div>
    </div>
  );
}
