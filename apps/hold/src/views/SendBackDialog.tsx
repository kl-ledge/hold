import { useEffect, useRef } from "react";
import { answerSendBack, type SendBackChoice } from "../lib/ipc";
import { send } from "../lib/send";
import type { QuestionView } from "../lib/snapshot";
import { keepFocus, keepRun, modalKey } from "./modalKeys";
import { useArmed } from "./useArmed";

/** The longest name drawn whole in the title and the line of « Garder les deux »: a longer one is cut in its middle. */
const NAME_MAX = 32;

/**
 * `name` cut in its middle with « … » when longer than `max` characters, so that its start and its extension show.
 * @param name - A file's name.
 * @param max - The characters it may take.
 * @returns The name drawn.
 */
export function cutMiddle(name: string, max = NAME_MAX): string {
  const chars = [...name];
  if (chars.length <= max) return name;
  const tail = Math.floor((max - 1) / 2);
  return `${chars.slice(0, max - 1 - tail).join("")}…${chars.slice(chars.length - tail).join("")}`;
}

/** « Renvoyer nginx.conf → vps-prod » with the file's name cut in its middle; the title as it is when it is not of that form. */
function drawnTitle(title: string): string {
  const prefix = "Renvoyer ";
  const arrow = title.lastIndexOf(" → ");
  if (!title.startsWith(prefix) || arrow < prefix.length) return title;
  return `${prefix}${cutMiddle(title.slice(prefix.length, arrow))}${title.slice(arrow)}`;
}

/**
 * « Renvoyer nginx.conf → vps-prod » (F4 on a server's file, PR 8b1; design-ux, 2026-12-27, the form of « Ce nom existe
 * déjà »): the file may have changed on the server since it was received or last sent. The text as one sentence; under it
 * the note when Hold cannot know; then « Garder les deux envoie votre version sous le nom nginx (2).conf. », the name in
 * Geist Mono (a write on the server: the name shows before the choice). The replacing button, quiet at the left, is the
 * only one that loses something: a press in the first 500 ms, or the second click of a double click, replaces nothing.
 * « Garder les deux », then « Annuler », coral, which has the keyboard: Entrée presses the button that has it, Échap cancels
 * (nothing is sent, the next save asks again), a key held down answers nothing, and a question drawn once is answered once.
 * @param props - `question`, the snapshot's.
 * @returns The window over the panes.
 */
export function SendBackDialog({ question }: { question: Extract<QuestionView, { kind: "sendBack" }> }) {
  const cancelButton = useRef<HTMLButtonElement>(null);
  useEffect(() => cancelButton.current?.focus(), []);
  const answered = useRef<typeof question | null>(null);
  const answer = (choice: SendBackChoice | null) => {
    if (answered.current === question) return;
    answered.current = question;
    const call = answerSendBack(question.op, choice);
    send("answer_send_back", call);
    // (an answer that did not reach Hold is given again)
    call.catch(() => (answered.current = null));
  };
  const armed = useArmed(`${question.op}`);
  const title = drawnTitle(question.title);
  const free = cutMiddle(question.freeName);
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={question.title}
        className="hold-modal is-send-back"
        onKeyDown={(event) => {
          // (held down since the editor, Entrée would answer unread)
          if (event.repeat && event.key === "Enter") event.preventDefault();
          else modalKey(event, () => answer(null));
        }}
      >
        <div className="hold-modal-title" title={title === question.title ? undefined : question.title}>
          {title}
        </div>
        <div className="hold-modal-text">{question.text}</div>
        {question.note !== null && <div className="hold-modal-small">{question.note}</div>}
        <div className="hold-modal-small">
          Garder les deux envoie votre version sous le nom{" "}
          <span className="hold-modal-address" title={free === question.freeName ? undefined : question.freeName}>
            {free}
          </span>
          .
        </div>
        <div className="hold-modal-buttons">
          <button
            type="button"
            className="hold-modal-button is-quiet is-left"
            onClick={(click) => (click.detail === 0 || armed(click)) && answer("replace")}
          >
            {question.replace}
          </button>
          <button type="button" className="hold-modal-button" onClick={() => answer("keepBoth")}>
            Garder les deux
          </button>
          <button ref={cancelButton} type="button" className="hold-modal-button is-primary" onClick={() => answer(null)}>
            Annuler
          </button>
        </div>
      </div>
    </div>
  );
}
