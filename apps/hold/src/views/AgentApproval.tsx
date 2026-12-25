import { Fragment, useEffect, useRef, useState } from "react";
import { agentApprove, agentLater } from "../lib/ipc";
import { send } from "../lib/send";
import type { ApprovalView } from "../lib/snapshot";
import { modalKey, tabWithin } from "./modalKeys";

/** How many paths show before « Tout montrer ». */
const FIRST = 12;
/** What the keys scroll the list by, in pixels: a line, a page. */
const SCROLL: Readonly<Record<string, number>> = { ArrowDown: 20, ArrowUp: -20, PageDown: 240, PageUp: -240 };

/**
 * A path as it is: each of its names keeps its place whatever letters it has (names written from right to left would
 * otherwise change places, and `\\` with them).
 * @param props - `path`, whole.
 * @returns The path.
 */
function Path({ path }: { path: string }) {
  return path.split("\\").map((name, i) => (
    <Fragment key={i}>
      {i > 0 && "\\"}
      <bdi dir="ltr">{name}</bdi>
    </Fragment>
  ));
}

/**
 * The permanent deletion an agent asks for (mockup `docs/mockups/agents`, « La demande de suppression définitive »):
 * who asks, the first paths and « Tout montrer » for the others, then « Plus tard » (Échap: nothing is decided, the
 * question stays in the panel), « Refuser », which has the keyboard, and « Supprimer définitivement ». Entrée refuses; a
 * click, or Tab to the red button, is needed to delete. A key held down presses nothing: the one that opened the window
 * does not answer it.
 * @param props - `approval`, the snapshot's; `paths`, every item, whole.
 * @returns The window over everything.
 */
export function AgentApproval({ approval, paths }: { approval: ApprovalView; paths: readonly string[] }) {
  const [all, setAll] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const refuse = useRef<HTMLButtonElement>(null);
  useEffect(() => refuse.current?.focus(), []);
  const title = `${approval.title} ?`;
  const more = all ? 0 : Math.max(0, paths.length - FIRST);
  const later = () => send("agent_later", agentLater());
  const onKeyDown = (event: React.KeyboardEvent) => {
    const by = SCROLL[event.key];
    if (by !== undefined) {
      event.preventDefault();
      if (list.current) list.current.scrollTop += by;
    } else if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
    else if (!box.current || !tabWithin(box.current, event)) modalKey(event, later);
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && e.preventDefault()}>
      <div ref={box} role="alertdialog" aria-modal="true" aria-label={title} className="hold-modal is-wide" onKeyDown={onKeyDown}>
        <div className="hold-modal-title">{title}</div>
        <div className="hold-modal-text">
          <b className="hold-agents-asker">{approval.agent}</b> le demande.{" "}
          {paths.length === 1
            ? "Il n’ira pas à la corbeille et ne pourra pas être récupéré."
            : "Ils n’iront pas à la corbeille et ne pourront pas être récupérés."}
        </div>
        <div className="hold-agents-paths">
          <ul ref={list} aria-label="Éléments à supprimer" className="hold-modal-names" tabIndex={-1}>
            {(all ? paths : paths.slice(0, FIRST)).map((path, i) => (
              <li key={i}>
                <Path path={path} />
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
          <button ref={refuse} type="button" className="hold-modal-button" onClick={() => send("agent_approve", agentApprove(approval.op, false))}>
            Refuser
          </button>
          <button type="button" className="hold-modal-button is-danger" onClick={() => send("agent_approve", agentApprove(approval.op, true))}>
            Supprimer définitivement
          </button>
        </div>
      </div>
    </div>
  );
}
