import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { agentAnswer, agentShow, agentStop, agentUndo } from "../lib/ipc";
import { keepRunOffPanes } from "../lib/secondPress";
import { send } from "../lib/send";
import type { AgentOpView, AgentsView } from "../lib/snapshot";
import { GLYPHS } from "./agentGlyphs";
import { questionsText } from "./AgentsIndicator";
import { tabWithin } from "./modalKeys";
import { useSteady } from "./useSteady";

/** A press in one of these is the person going back to the panes: it closes the panel. */
const PANES = ".hold-body, .hold-fkeys, .hold-search, .hold-chip:not(.hold-agents-chip)";

/** The states of what has not ended: on a card, as the copies. */
const LIVE: readonly unknown[] = ["approval", "asking", "running", "waiting"] satisfies AgentOpView["state"][];

/** A button of a line. */
interface Act {
  label: string;
  className?: string;
  expanded?: boolean;
  /** It stops or undoes: only for a press on it, never for one on what was there before the lines moved. */
  careful?: boolean;
  run: () => void;
}

/**
 * One operation (mockup, « Une opération, dans chacun de ses états »): what waits or works is on a card, with its bar
 * and its buttons; what has ended takes two lines. « Détails » unfolds what was not done.
 * @param props - `op`, the snapshot's; `cursor`, the keyboard is on it; `onAt`, it takes the keyboard; `onShow`,
 * « Montrer » was pressed; `steady`, whether a click is meant for the button now under it; `onFold`, « Détails » was
 * folded or unfolded.
 * @returns The card or the line.
 */
function Operation({
  op,
  cursor,
  onAt,
  onShow,
  steady,
  onFold,
}: {
  op: AgentOpView;
  cursor: boolean;
  onAt: (id: number) => void;
  onShow: () => void;
  steady: (click: React.MouseEvent) => boolean;
  onFold: () => void;
}) {
  const [details, setDetails] = useState(false);
  useLayoutEffect(onFold, [details, onFold]);
  const live = LIVE.includes(op.state);
  const [kind, drawing] = GLYPHS[op.state];
  const acts: Act[] = [];
  if (op.state === "approval" || op.state === "asking") {
    acts.push({ label: "Répondre", className: " is-answer", run: () => send("agent_answer", agentAnswer(op.id)) });
  }
  if (op.errors.length > 0) acts.push({ label: "Détails", expanded: details, run: () => setDetails(!details) });
  if (op.canShow) {
    acts.push({
      label: "Montrer",
      className: live ? " is-raised" : "",
      run: () => {
        send("agent_show", agentShow(op.id));
        onShow();
      },
    });
  }
  if (op.state === "running" || op.state === "waiting")
    acts.push({ label: "Arrêter", careful: true, run: () => send("agent_stop", agentStop(op.id)) });
  if (op.canUndo) acts.push({ label: "Annuler", careful: true, run: () => send("agent_undo", agentUndo(op.id)) });
  const buttons = acts.map(({ label, className = "", expanded, careful, run }) => (
    <button
      key={label}
      type="button"
      className={`hold-copy-button${className}`}
      aria-expanded={expanded}
      data-steady={careful}
      onClick={(click) => (!careful || steady(click)) && run()}
    >
      {label}
    </button>
  ));
  const detail = (
    <span className="hold-copy-detail" title={op.detailTip}>
      {op.detail}
    </span>
  );
  return (
    <div
      role="group"
      aria-label={`${op.titleTip}, ${op.status}`}
      tabIndex={-1}
      data-op={op.id}
      className={`${live ? "hold-copy-card" : "hold-agents-row"} ${kind}${cursor ? " is-cursor" : ""}`}
      onFocus={() => onAt(op.id)}
    >
      <div className="hold-copy-head">
        <span className={`hold-agents-glyph ${kind}`}>
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
            {drawing}
          </svg>
        </span>
        <span className="hold-copy-title" title={op.titleTip}>
          {op.title}
        </span>
        <span className={`hold-copy-status${op.state === "errors" ? " is-error" : ""}`}>{op.status}</span>
      </div>
      {op.percent !== null && (
        <span role="progressbar" aria-label={op.titleTip} aria-valuemin={0} aria-valuemax={100} aria-valuenow={op.percent} className="hold-copy-bar">
          <span style={{ width: `${op.percent}%` }} />
        </span>
      )}
      {live ? (
        <>
          {detail}
          <div className="hold-copy-buttons">{buttons}</div>
        </>
      ) : (
        <div className="hold-agents-foot">
          {detail}
          <span className="hold-agents-acts">{buttons}</span>
        </div>
      )}
      {details && op.errors.length > 0 && (
        <ul className="hold-copy-errors">
          {op.errors.map((e, i) => (
            <li key={i}>
              <span className="hold-copy-error-name">{e.name}</span> {e.message}
            </li>
          ))}
          {op.errorsMore > 0 && <li>{`et ${op.errorsMore} ${op.errorsMore > 1 ? "autres" : "autre"}`}</li>}
        </ul>
      )}
    </div>
  );
}

/**
 * The « Agents » panel (mockup `docs/mockups/agents`), under the title bar at the right: each agent with its operations,
 * those that wait for an answer first. It has the keyboard while it is open (the panes' keys do nothing): ↑ ↓ Début Fin
 * from an operation to the other, starting on the first question, else on the first line; Entrée presses the line's first
 * button, → ← reach the others; Échap and the key that opened it close it. It closes as soon as the person goes back to
 * a pane, and after « Montrer »; never because another application comes to the front. Its lines move by themselves as
 * operations start and end: « Arrêter » and « Annuler » do nothing for a press meant for what was in their place.
 * @param props - `view`, the snapshot's; `byKey`, it was opened by the keyboard; `covered`, a window is over it, which
 * has the keyboard; `closes`, whether a key is the one that opens and closes it; `onClose`, closes it.
 * @returns The panel.
 */
export function AgentsPanel({
  view,
  byKey,
  covered,
  closes,
  onClose,
}: {
  view: AgentsView;
  byKey: boolean;
  covered: boolean;
  closes: (event: KeyboardEvent) => boolean;
  onClose: () => void;
}) {
  const panel = useRef<HTMLElement>(null);
  const ops = view.agents.flatMap((agent) => agent.ops);
  const [at, setAt] = useState<number | null>(null);
  const { steady, moved } = useSteady(panel, covered);
  // the line under the keyboard shows once a key is used
  const [keys, setKeys] = useState(byKey);
  const first = ops.find((op) => op.state === "approval" || op.state === "asking") ?? ops[0];
  const on = (ops.find((op) => op.id === at) ?? first)?.id ?? null;
  const focusOn = useCallback((id: number | null) => {
    const line = id === null ? null : panel.current?.querySelector<HTMLElement>(`[data-op="${id}"]`);
    (line ?? panel.current)?.focus();
    line?.scrollIntoView?.({ block: "nearest" });
  }, []);
  // the keyboard is its own, from the start and each time what had it is gone (a button, the window over it)
  const started = useRef(false);
  useLayoutEffect(() => {
    if (covered) return;
    const has = document.activeElement;
    if (!started.current || has === null || has === document.body) focusOn(on);
    started.current = true;
  });

  const onKey = (event: KeyboardEvent) => {
    const box = panel.current;
    if (!box) return;
    if (closes(event)) {
      event.preventDefault();
      if (!event.repeat) onClose();
      return;
    }
    if (tabWithin(box, event)) {
      setKeys(true);
      return;
    }
    const button = event.target instanceof HTMLButtonElement ? event.target : null;
    if (["Shift", "Control", "Alt"].includes(event.key)) return;
    if (event.ctrlKey || event.altKey || event.shiftKey) {
      // (the WebView's own keys never act from here)
      event.preventDefault();
      return;
    }
    if ((event.key === "Enter" || event.key === " ") && button && !event.repeat) return;
    event.preventDefault();
    const line = on === null ? null : box.querySelector<HTMLElement>(`[data-op="${on}"]`);
    const buttons = line ? [...line.querySelectorAll("button")] : [];
    const rank = ops.findIndex((op) => op.id === on);
    const go = (to: number) => {
      const op = ops[Math.max(0, Math.min(ops.length - 1, to))];
      if (op) focusOn(op.id);
    };
    setKeys(true);
    switch (event.key) {
      case "Escape":
        onClose();
        return;
      case "ArrowDown":
        go(rank + 1);
        return;
      case "ArrowUp":
        go(rank - 1);
        return;
      case "Home":
        go(0);
        return;
      case "End":
        go(ops.length - 1);
        return;
      case "ArrowRight":
      case "ArrowLeft": {
        // (Entrée on the line is its first button already: → goes to the second)
        const now = Math.max(0, button ? buttons.indexOf(button) : 0);
        buttons[Math.max(0, Math.min(buttons.length - 1, now + (event.key === "ArrowRight" ? 1 : -1)))]?.focus();
        return;
      }
      case "Enter":
        if (!event.repeat && !button) buttons[0]?.click();
        return;
    }
  };
  const key = useRef(onKey);
  useLayoutEffect(() => {
    key.current = onKey;
  });
  useEffect(() => {
    if (covered) return;
    // a key pressed from nowhere, or from a button of the title bar that has no use for it, is the panel's: never the panes'
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      const inside = panel.current?.contains(target) ?? false;
      const nowhere = target === null || target === document.body || target === document.documentElement;
      const inBar = target?.closest(".hold-titlebar") && !["Tab", "Enter", " "].includes(event.key);
      if (!inside && !nowhere && !inBar) return;
      event.stopPropagation();
      if (!inside) panel.current?.focus();
      key.current(event);
    };
    const back = (event: Event) => {
      if (event.target instanceof Element && event.target.closest(PANES)) onClose();
    };
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("mousedown", back, true);
    document.addEventListener("focusin", back);
    return () => {
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("mousedown", back, true);
      document.removeEventListener("focusin", back);
    };
  }, [covered, onClose]);

  return (
    <section
      ref={panel}
      role="dialog"
      aria-modal="false"
      aria-label="Agents"
      tabIndex={-1}
      className="hold-copies hold-agents"
      onMouseDown={() => setKeys(false)}
      // (it closes, or a line that ends makes it shorter: the next presses would open the row behind)
      onClick={(click) => keepRunOffPanes(click, ".hold-agents, .hold-modal-backdrop")}
    >
      <div className="hold-copies-head">
        <span className="hold-copies-title">{view.asking > 0 ? `Agents · ${questionsText(view.asking)}` : "Agents"}</span>
        <button
          type="button"
          className="hold-copies-tuck"
          aria-label="Réduire dans la barre de titre"
          title="Réduire dans la barre de titre"
          onClick={onClose}
        >
          <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
            <path d="M0 5h10" />
          </svg>
        </button>
      </div>
      {view.agents.map((agent) => (
        <section key={agent.name} className="hold-agents-one" aria-label={agent.name}>
          <div className="hold-agents-who">
            <span className="hold-agents-name" title={agent.name}>
              {agent.name}
            </span>
            <span className="hold-copy-status">{agent.connected ? "connecté" : "déconnecté"}</span>
          </div>
          {agent.ops.map((op) => (
            <Operation key={op.id} op={op} cursor={keys && op.id === on} onAt={setAt} onShow={onClose} steady={steady} onFold={moved} />
          ))}
          {agent.ops.length === 0 && (
            <p className="hold-agents-none">Rien pour l’instant. Ses copies, ses rangements et ses questions s’afficheront ici.</p>
          )}
        </section>
      ))}
    </section>
  );
}
