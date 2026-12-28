import { useState } from "react";
import { cutDiscard, cutResume, opCancel, opDeleteKept, opDismiss, opPause, opResume, opsWindow } from "../lib/ipc";
import { send } from "../lib/send";
import type { CutCard, OpCard, OpsView } from "../lib/snapshot";

/**
 * One card: the title on one line (cut by …) and the state at its right, the 6 px bar, the
 * detail in Geist Mono, then its buttons: « Pause » or « Reprendre » and « Annuler » while it
 * runs, « Annuler » while it waits or asks, « Fermer » once it ended in error or tested an
 * archive, with « Détails » when something was wrong. A copy with a server has its end line under
 * the detail (what it kept there, the files sent again from their start), and its buttons left of
 * « Fermer » (« Supprimer les sources sur vps-prod… », « Supprimer les 2 anciens… »; design-ux, PR 9).
 * @param props - `card`, the snapshot's.
 * @returns The card.
 */
function Card({ card }: { card: OpCard }) {
  const [details, setDetails] = useState(false);
  const failed = card.state === "errors";
  const waiting = card.state === "waiting";
  const cancel = (
    <button type="button" className="hold-copy-button" onClick={() => send("op_cancel", opCancel(card.id))}>
      Annuler
    </button>
  );
  let buttons = null;
  if (card.state === "running" || card.state === "paused") {
    const paused = card.state === "paused";
    buttons = (
      <>
        <button
          type="button"
          className="hold-copy-button is-raised"
          onClick={() => send(paused ? "op_resume" : "op_pause", paused ? opResume(card.id) : opPause(card.id))}
        >
          {paused ? "Reprendre" : "Pause"}
        </button>
        {cancel}
      </>
    );
  } else if (waiting || card.state === "asking") {
    buttons = cancel;
  } else if (card.close) {
    buttons = (
      <>
        {card.actions.map((a) => (
          <button
            key={a.kind}
            type="button"
            className="hold-copy-button is-raised"
            onClick={() => send("op_delete_kept", opDeleteKept(card.id, a.kind))}
          >
            {a.label}
          </button>
        ))}
        {card.errors.length > 0 && (
          <button type="button" className="hold-copy-button is-raised" aria-expanded={details} onClick={() => setDetails(!details)}>
            Détails
          </button>
        )}
        <button type="button" className="hold-copy-button" onClick={() => send("op_dismiss", opDismiss(card.id))}>
          Fermer
        </button>
      </>
    );
  }
  return (
    <div role="group" aria-label={card.title} className="hold-copy-card">
      <div className="hold-copy-head">
        <span className="hold-copy-title">{card.title}</span>
        <span className={`hold-copy-status${failed ? " is-error" : ""}`}>{card.status}</span>
      </div>
      <span
        role="progressbar"
        aria-label={card.title}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={card.percent}
        className={`hold-copy-bar${waiting ? " is-waiting" : ""}`}
      >
        <span style={{ width: `${card.percent}%` }} />
      </span>
      <span className="hold-copy-detail">{card.detail}</span>
      {card.end !== null && <span className="hold-copy-end">{card.end}</span>}
      {failed && details && (
        <ul className="hold-copy-errors">
          {card.errors.map((e, i) => (
            <li key={i}>
              {/* (an empty name: the message is a whole sentence, « Une partie de photos/ ne peut pas être lue… ») */}
              {e.name !== "" && (
                <>
                  <span className="hold-copy-error-name">{e.name}</span>{" "}
                </>
              )}
              {e.message}
            </li>
          ))}
        </ul>
      )}
      {buttons && <div className="hold-copy-buttons">{buttons}</div>}
    </div>
  );
}

/**
 * A copy Hold stopped in the middle of (lot 8's mockup, « Reprendre une copie coupée »): the title
 * and « coupée » in coral, the bar of what is copied in grey, the detail, the coral line of a missing
 * disk, then « Reprendre » and « Abandonner ». Nothing starts again by itself (decision 26). A
 * missing disk greys « Reprendre » (`aria-disabled`, its tip from Rust): it stays in the Tab order
 * and does nothing.
 * @param props - `cut`, the snapshot's.
 * @returns The card.
 */
function Cut({ cut }: { cut: CutCard }) {
  const off = cut.resumeOff !== null;
  return (
    <div role="group" aria-label={cut.title} className="hold-copy-card">
      <div className="hold-copy-head">
        <span className="hold-copy-title">{cut.title}</span>
        <span className="hold-copy-status is-error">{cut.status}</span>
      </div>
      <span
        role="progressbar"
        aria-label={cut.title}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={cut.percent}
        className="hold-copy-bar is-waiting"
      >
        <span style={{ width: `${cut.percent}%` }} />
      </span>
      <span className="hold-copy-detail">{cut.detail}</span>
      {cut.missing !== null && <span className="l8-cut-say is-missing">{cut.missing}</span>}
      {cut.refused !== null && <span className="l8-cut-say is-missing">{cut.refused}</span>}
      <div className="hold-copy-buttons">
        <button
          type="button"
          className="hold-copy-button is-raised"
          aria-disabled={off || undefined}
          title={cut.resumeOff ?? undefined}
          onClick={() => {
            if (!off) send("cut_resume", cutResume(cut.id));
          }}
        >
          Reprendre
        </button>
        <button type="button" className="hold-copy-button" onClick={() => send("cut_discard", cutDiscard(cut.id))}>
          Abandonner
        </button>
      </div>
    </div>
  );
}

/**
 * The copies window (`canvas/Main.dc.html`'s floating card, the queue of `Apercu.dc.html`): over
 * the panes at the bottom right, without moving them. The header « Copies · 1 sur 3 » and its
 * Réduire button (into the title bar), a card per operation running, asking or just ended, then
 * « File d'attente (N) », which unfolds the waiting ones. It takes the keyboard only from a click
 * in it (Tab between its buttons); Échap tucks it away and gives the keyboard back to the pane.
 * Shown only while `ops.window` is `open`.
 * @param props - `ops`, the snapshot's.
 * @returns The window, or nothing.
 */
export function CopiesWindow({ ops }: { ops: OpsView }) {
  const [unfolded, setUnfolded] = useState(false);
  if (ops.window !== "open") return null;
  const tuck = () => send("ops_window", opsWindow("minimized"));
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      tuck();
      (document.activeElement as HTMLElement | null)?.blur();
    } else if (!["Tab", " ", "Enter", "Shift"].includes(event.key)) {
      // (the WebView's own keys, F5 and the like, never act from here)
      event.preventDefault();
    }
  };
  return (
    <section
      role="dialog"
      aria-modal="false"
      aria-label={ops.cards.length === 0 && ops.cut.length > 0 ? "Copies coupées" : "Copies en cours"}
      className="hold-copies"
      onKeyDown={onKeyDown}
    >
      <div className="hold-copies-head">
        <span className="hold-copies-title">{ops.header}</span>
        <button
          type="button"
          className="hold-copies-tuck"
          aria-label="Réduire dans la barre de titre"
          title="Réduire dans la barre de titre"
          onClick={tuck}
        >
          <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
            <path d="M0 5h10" />
          </svg>
        </button>
      </div>
      {ops.cutNote !== null && <span className="l8-cut-say">{ops.cutNote}</span>}
      {ops.cards.map((card) => (
        <Card key={card.id} card={card} />
      ))}
      {ops.cut.map((cut) => (
        <Cut key={`cut-${cut.id}`} cut={cut} />
      ))}
      {ops.waitingButton !== null && (
        <>
          <div className="hold-copy-buttons">
            <button type="button" className="hold-copy-button" aria-expanded={unfolded} onClick={() => setUnfolded(!unfolded)}>
              {ops.waitingButton}
            </button>
          </div>
          {unfolded && ops.waiting.map((card) => <Card key={card.id} card={card} />)}
        </>
      )}
    </section>
  );
}
