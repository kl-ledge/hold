import { useEffect, useRef, useState } from "react";
import { agentLater, answerConflict, type ConflictChoice } from "../lib/ipc";
import { send } from "../lib/send";
import type { QuestionView } from "../lib/snapshot";
import { AskerLine, type Asker } from "./AskerLine";
import { keepFocus, keepRun, modalKey } from "./modalKeys";
import { useArmed } from "./useArmed";

/**
 * « Ce nom existe déjà »: one conflict of an operation at a time (spec, « Conflits de noms »),
 * in the prototype's 460 px modal. The text, then the new and the existing file on two Geist
 * Mono lines; « Annuler la copie » at the left, then « Remplacer » (greyed with its tip between
 * a file and a folder), « Ignorer » (the focus: nothing is lost), « Garder les deux » and
 * « Renommer… », which turns the text into a field « Nouveau nom : » holding the free name
 * (Entrée renames, a name refused is written under it); the box « Faire de même pour les N
 * autres conflits » while some are left. Entrée presses the button that has the focus, Échap
 * cancels the copy. An agent's says who waits and on what, and has « Plus tard » (Échap): nothing
 * is decided, the question stays in the « Agents » panel. « Remplacer » does nothing for a press
 * made in the first 500 ms of each conflict, nor for the second click of a double click: neither was meant for it. The
 * keyboard does not wait on the person's own conflicts, or the next Maj Tab would leave « Remplacer » for « Annuler la
 * copie ». A key held down answers nothing, and a conflict drawn once is answered once.
 * @param props - `question`, the snapshot's conflict; `agent`, whose it is, `null` for the person's own.
 * @returns The window over the panes.
 */
export function ConflictDialog({ question, agent = null }: { question: Extract<QuestionView, { kind: "conflict" }>; agent?: Asker | null }) {
  const [all, setAll] = useState(false);
  const [naming, setNaming] = useState<string | null>(null);
  const skip = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => skip.current?.focus(), []);
  const renaming = naming !== null;
  useEffect(() => {
    if (renaming) field.current?.focus();
  }, [renaming]);
  // the drawing already answered: a key pressed before the next one is for no other button
  const answered = useRef<typeof question | null>(null);
  const answer = (choice: ConflictChoice) => {
    if (answered.current === question) return;
    const call = answerConflict(question.op, question.at, choice, all && typeof choice === "string");
    send("answer_conflict", call);
    // (a name may be refused, and an answer that did not reach Hold is given again)
    if (typeof choice === "string") {
      answered.current = question;
      call.catch(() => (answered.current = null));
    }
  };
  const armed = useArmed(`${question.op}:${question.at}`);
  const later = () => send("agent_later", agentLater());
  const rename = () => {
    if (naming === null) setNaming(question.freeName);
    else answer({ rename: naming });
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Ce nom existe déjà"
        className={`hold-modal is-wide${agent ? " is-agent" : ""}`}
        onKeyDown={(event) => {
          // (held down since the last window, Entrée would answer unread)
          if (event.repeat && event.key === "Enter") event.preventDefault();
          else modalKey(event, agent ? later : () => answer("cancel"), naming !== null ? rename : undefined);
        }}
      >
        <div className="hold-modal-title">Ce nom existe déjà</div>
        <AskerLine agent={agent} />
        {naming === null ? (
          <div className="hold-modal-text">{question.text}</div>
        ) : (
          <>
            <label htmlFor="hold-conflict-name" className="hold-modal-text">
              Nouveau nom :
            </label>
            <input
              id="hold-conflict-name"
              ref={field}
              className="hold-modal-field"
              value={naming}
              spellCheck={false}
              onChange={(e) => setNaming(e.target.value)}
            />
            {question.refusal !== null && <div className="hold-modal-refusal">{question.refusal}</div>}
          </>
        )}
        <div className="hold-conflict-lines">
          <div className="hold-conflict-line">{question.newLine}</div>
          <div className="hold-conflict-line">{question.existingLine}</div>
        </div>
        {question.forRest !== null && (
          <label className="hold-modal-check">
            <input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} />
            <span>{question.forRest}</span>
          </label>
        )}
        <div className="hold-modal-buttons">
          {agent && (
            <button type="button" className="hold-modal-button" onClick={later}>
              Plus tard
            </button>
          )}
          <button type="button" className="hold-modal-button is-left" onClick={() => answer("cancel")}>
            Annuler la copie
          </button>
          <button
            type="button"
            className="hold-modal-button"
            aria-disabled={question.canReplace ? undefined : "true"}
            title={question.replaceTip ?? undefined}
            onClick={(click) => question.canReplace && ((!agent && click.detail === 0) || armed(click)) && answer("replace")}
          >
            Remplacer
          </button>
          <button ref={skip} type="button" className="hold-modal-button" onClick={() => answer("skip")}>
            Ignorer
          </button>
          <button type="button" className="hold-modal-button" onClick={() => answer("keepBoth")}>
            Garder les deux
          </button>
          <button type="button" className={`hold-modal-button${renaming ? " is-primary" : ""}`} onClick={rename}>
            {renaming ? "Renommer" : "Renommer…"}
          </button>
        </div>
      </div>
    </div>
  );
}
