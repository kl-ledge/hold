import { useEffect, useId, useRef, useState } from "react";
import { agentApprove, agentLater } from "../lib/ipc";
import { send } from "../lib/send";
import type { ApprovalItem, ApprovalView } from "../lib/snapshot";
import { AgentLogo, agentName, type AgentFace } from "./agentLogos";
import { keepFocus, keepRun, modalKey, tabWithin } from "./modalKeys";
import { useArmed } from "./useArmed";

/** How many paths show before « Tout montrer ». */
const FIRST = 12;
/** What the keys scroll the list by, in pixels: a line, a page. */
const SCROLL: Readonly<Record<string, number>> = { ArrowDown: 20, ArrowUp: -20, PageDown: 240, PageUp: -240 };

/**
 * What becomes of the items: a folder goes with all it holds.
 * @param items - Them.
 * @returns The sentence, after who asks.
 */
function fate(items: readonly ApprovalItem[]): string {
  const folder = items.some((item) => item.folder);
  if (items.length === 1) {
    return folder
      ? "Il partira avec tout ce qu’il contient, sans aller à la corbeille, et ne pourra pas être récupéré."
      : "Il n’ira pas à la corbeille et ne pourra pas être récupéré.";
  }
  const all = "Ils n’iront pas à la corbeille et ne pourront pas être récupérés.";
  return folder ? `${all} Un dossier part avec tout ce qu’il contient.` : all;
}

/**
 * The permanent deletion an agent asks for (mockup `docs/mockups/agents`, « La demande de suppression définitive »):
 * who asks, the first paths and « Tout montrer » for the others, then « Plus tard » (Échap: nothing is decided, the
 * question stays in the panel), « Refuser », which has the keyboard, and « Supprimer définitivement ». Entrée refuses; a
 * click, or Tab to the red button, is needed to delete. A key held down presses nothing: the one that opened the window
 * does not answer it, nor does the second click of the double click that did: the red button waits 500 ms.
 * The agent's logo, with the badge of a request, is beside the title (mockup `agents-visuel`, `dlg`); all the rest stays
 * (coord's decision, 2026-12-25).
 * @param props - `approval`, the snapshot's; `items`, every one, its path whole; `face`, the agent who asks, when known.
 * @returns The window over everything.
 */
export function AgentApproval({ approval, items, face }: { approval: ApprovalView; items: readonly ApprovalItem[]; face?: AgentFace | undefined }) {
  const [all, setAll] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const refuse = useRef<HTMLButtonElement>(null);
  useEffect(() => refuse.current?.focus(), []);
  const title = `${approval.title} ?`;
  const more = all ? 0 : Math.max(0, items.length - FIRST);
  const later = () => send("agent_later", agentLater());
  const refused = () => send("agent_approve", agentApprove(approval.op, false));
  const armed = useArmed(String(approval.op));
  const sentence = useId();
  const onKeyDown = (event: React.KeyboardEvent) => {
    const by = SCROLL[event.key];
    if (by !== undefined) {
      event.preventDefault();
      if (list.current) list.current.scrollTop += by;
    } else if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
    else if (!box.current || !tabWithin(box.current, event)) modalKey(event, later, refused);
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        ref={box}
        role="alertdialog"
        aria-modal="true"
        aria-label={title}
        aria-describedby={sentence}
        className="hold-modal is-wide hold-agents-approval"
        onKeyDown={onKeyDown}
      >
        <div className="hold-agents-top">
          {face && <AgentLogo agent={face} state="approval" />}
          <div className="hold-modal-title">{title}</div>
        </div>
        <div id={sentence} className="hold-modal-text">
          <b className="hold-agents-asker">{face ? agentName(face) : approval.agent}</b> le demande. {fate(items)}
        </div>
        <div className="hold-agents-paths">
          <ul ref={list} aria-label="Éléments à supprimer" className="hold-modal-names" tabIndex={-1}>
            {(all ? items : items.slice(0, FIRST)).map(({ path, folder }, i) => (
              <li key={i}>
                {path}
                {folder && <span className="hold-agents-kind"> · dossier, avec tout ce qu’il contient</span>}
              </li>
            ))}
          </ul>
          {more > 0 && (
            <div className="hold-agents-more">
              <span>{`et ${more} ${more > 1 ? "autres" : "autre"}`}</span>
              <button
                type="button"
                className="hold-copy-button"
                onClick={() => {
                  setAll(true);
                  // (the button goes: the keyboard stays in the window, where Entrée refuses)
                  refuse.current?.focus();
                }}
              >
                Tout montrer
              </button>
            </div>
          )}
        </div>
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button is-left" onClick={later}>
            Plus tard
          </button>
          <button ref={refuse} type="button" className="hold-modal-button" onClick={refused}>
            Refuser
          </button>
          <button
            type="button"
            className="hold-modal-button is-danger"
            onClick={(click) => armed(click) && send("agent_approve", agentApprove(approval.op, true))}
          >
            Supprimer définitivement
          </button>
        </div>
      </div>
    </div>
  );
}
