import { useEffect, useRef, useState } from "react";
import { answerReplaceConfirm, type SendBackChoice } from "../lib/ipc";
import { send } from "../lib/send";
import type { QuestionView } from "../lib/snapshot";
import { keepFocus, keepRun, modalKey } from "./modalKeys";
import { Warn } from "./RemoteQuestionDialog";
import { useArmed } from "./useArmed";

/** Under the files, when « Garder les deux » is offered (maquette remplacer-sans-condition, word for word). */
export const KEEP_BOTH_SAFE = "« Garder les deux » est sans risque : le nouveau prend un autre nom.";

/**
 * « Remplacer sur ovh-perso », « Remplacer 3 fichiers sur ovh-perso » (maquette remplacer-sans-condition; spec l.311 and
 * l.314): a server that cannot replace safely, asked before each replacing copy or send back. The coral triangle before the
 * title, the sentence, the files in a Geist Mono box, then the line of « Garder les deux » when it is offered, or a send
 * back F4's box (unticked). The replacing button, quiet at the left, is the only one that loses something: a press in the
 * first 500 ms, or the second click of a double click, replaces nothing. « Garder les deux », then « Annuler », coral,
 * which has the keyboard: Échap cancels, a key held down answers nothing, and a question drawn once is answered once.
 * @param props - `question`, the snapshot's.
 * @returns The window over the panes.
 */
export function ReplaceConfirmDialog({ question }: { question: Extract<QuestionView, { kind: "replaceConfirm" }> }) {
  const cancelButton = useRef<HTMLButtonElement>(null);
  useEffect(() => cancelButton.current?.focus(), []);
  const [dontAsk, setDontAsk] = useState(false);
  const answered = useRef<typeof question | null>(null);
  const answer = (choice: SendBackChoice | null) => {
    if (answered.current === question) return;
    answered.current = question;
    // (« Annuler » never takes the box with it: nothing was replaced)
    const call = answerReplaceConfirm(question.op, choice, choice === "replace" && dontAsk);
    send("answer_replace_confirm", call);
    // (an answer that did not reach Hold is given again)
    call.catch(() => (answered.current = null));
  };
  const armed = useArmed(`${question.op}`);
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        role="alertdialog"
        aria-modal="true"
        aria-label={question.title}
        className="hold-modal is-replace"
        onKeyDown={(event) => {
          // (held down since the copy's window, Entrée would answer unread)
          if (event.repeat && event.key === "Enter") event.preventDefault();
          else modalKey(event, () => answer(null));
        }}
      >
        <div className="hold-modal-title">
          <Warn />
          <span className="hold-modal-title-text" title={question.title}>
            {question.title}
          </span>
        </div>
        <div className="hold-modal-text">{question.text}</div>
        <div className="hold-modal-keys" role="list" aria-label="Fichiers remplacés">
          {/* (keyed by place: index.php here and in blog/ are two lines with one name) */}
          {question.files.map((file, at) => (
            <div key={`${at}:${file}`} role="listitem" className="hold-modal-file">
              {file}
            </div>
          ))}
          {question.more !== null && (
            <div role="listitem" className="hold-modal-file is-more">
              {question.more}
            </div>
          )}
        </div>
        {question.keepBoth && <div className="hold-modal-text">{KEEP_BOTH_SAFE}</div>}
        {question.ask !== null && (
          <label className="hold-modal-check">
            <input type="checkbox" checked={dontAsk} onChange={(e) => setDontAsk(e.target.checked)} />
            <span>{question.ask}</span>
          </label>
        )}
        <div className="hold-modal-buttons">
          <button
            type="button"
            className="hold-modal-button is-quiet is-left"
            onClick={(click) => (click.detail === 0 || armed(click)) && answer("replace")}
          >
            {question.replace}
          </button>
          {question.keepBoth && (
            <button type="button" className="hold-modal-button" onClick={() => answer("keepBoth")}>
              Garder les deux
            </button>
          )}
          <button ref={cancelButton} type="button" className="hold-modal-button is-primary" onClick={() => answer(null)}>
            Annuler
          </button>
        </div>
      </div>
    </div>
  );
}
