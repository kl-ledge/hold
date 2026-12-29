import { useEffect, useId, useRef, useState } from "react";
import { agentApprove, agentLater } from "../lib/ipc";
import { send } from "../lib/send";
import type { ApprovalView, QuestionView, SyncAskPart } from "../lib/snapshot";
import { AgentLogo, agentName, type AgentFace } from "./agentLogos";
import { keepFocus, keepRun, modalKey, tabWithin } from "./modalKeys";
import { useArmed } from "./useArmed";

/**
 * One thing the synchronisation would do: what and how many, its items behind « Voir », those replaced or thrown away at once.
 * @param props - `part`, the snapshot's.
 * @returns The line, and its list once open.
 */
function Part({ part }: { part: SyncAskPart }) {
  const [open, setOpen] = useState(part.lost);
  const list = useId();
  return (
    <div className="hold-agents-paths">
      <div className="hold-agents-more is-part">
        <span>
          {part.label} : <b>{part.what}</b>
        </span>
        {part.items.length > 0 && (
          <button
            type="button"
            className="hold-copy-button"
            aria-expanded={open}
            aria-controls={list}
            aria-label={`${open ? "Masquer" : "Voir"} : ${part.label}`}
            onClick={() => setOpen(!open)}
          >
            {open ? "Masquer" : "Voir"}
          </button>
        )}
      </div>
      {open && (
        <ul id={list} aria-label={part.label} className="hold-modal-names" tabIndex={0}>
          {part.items.map(({ path, folder }, i) => (
            <li key={i}>
              {path}
              {folder && <span className="hold-agents-kind"> · dossier, avec tout ce qu’il contient</span>}
            </li>
          ))}
          {part.more > 0 && <li className="hold-agents-kind">{`et ${part.more} ${part.more > 1 ? "autres" : "autre"}`}</li>}
        </ul>
      )}
    </div>
  );
}

/**
 * The synchronisation an agent asks (spec `2026-12-29-hold-agents-synchroniser-design.md`), as the permanent deletion is
 * asked ({@link AgentApproval}): who asks, the two folders whole, each thing it would do with its items, what would be
 * lost for good. « Refuser » has the keyboard; « Synchroniser » waits 500 ms, and is red when something would be lost.
 * @param props - `approval` and `question`, the snapshot's; `face`, the agent who asks, when known.
 * @returns The window over everything.
 */
export function AgentSync({
  approval,
  question,
  face,
}: {
  approval: ApprovalView;
  question: Extract<QuestionView, { kind: "agentSync" }>;
  face?: AgentFace | undefined;
}) {
  const box = useRef<HTMLDivElement>(null);
  const refuse = useRef<HTMLButtonElement>(null);
  useEffect(() => refuse.current?.focus(), []);
  const title = `${approval.title} ?`;
  const sentence = useId();
  const lost = useId();
  const later = () => send("agent_later", agentLater());
  const answer = (allow: boolean) => send("agent_approve", agentApprove(question.op, allow));
  const armed = useArmed(String(question.op));
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
    else if (!box.current || !tabWithin(box.current, event, "button, ul")) modalKey(event, later, () => answer(false));
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        ref={box}
        role="alertdialog"
        aria-modal="true"
        aria-label={title}
        aria-describedby={`${sentence} ${lost}`}
        className="hold-modal is-wide hold-agents-approval is-sync"
        onKeyDown={onKeyDown}
      >
        <div className="hold-agents-top">
          {face && <AgentLogo agent={face} state="approval" />}
          <div className="hold-modal-title">{title}</div>
        </div>
        <div id={sentence} className="hold-modal-text">
          <b className="hold-agents-asker">{face ? agentName(face) : approval.agent}</b> le demande. Rien ne change avant votre accord.
        </div>
        <dl className="hold-agents-sides">
          <dt>Gauche</dt>
          <dd>{question.left}</dd>
          <dt>Droite</dt>
          <dd>{question.right}</dd>
        </dl>
        <div className="hold-agents-parts">
          {question.parts.map((part) => (
            <Part key={part.label} part={part} />
          ))}
        </div>
        <div id={lost} className="hold-modal-text">
          {question.erased.map((line) => (
            <div key={line}>
              <b className="hold-agents-asker">{line}</b>
            </div>
          ))}
          {!question.undoable && <div>Cette synchronisation ne pourra pas être annulée.</div>}
        </div>
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button is-left" onClick={later}>
            Plus tard
          </button>
          <button ref={refuse} type="button" className="hold-modal-button" onClick={() => answer(false)}>
            Refuser
          </button>
          <button
            type="button"
            className={`hold-modal-button ${question.erased.length > 0 ? "is-danger" : "is-primary"}`}
            onClick={(click) => armed(click) && answer(true)}
          >
            Synchroniser
          </button>
        </div>
      </div>
    </div>
  );
}
