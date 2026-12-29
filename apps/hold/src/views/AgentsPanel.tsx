import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { agentAnswer, agentShow, agentStop, agentUndo } from "../lib/ipc";
import { keepRunOffPanes } from "../lib/secondPress";
import { send } from "../lib/send";
import type { AgentOpView, AgentRowState, AgentView, AgentsView } from "../lib/snapshot";
import { BADGES } from "./agentGlyphs";
import { AgentLogo, agentName } from "./agentLogos";
import { tabWithin } from "./modalKeys";
import { useSteady } from "./useSteady";

/** A press in one of these is the person going back to the panes: it closes the panel. */
const PANES = ".hold-body, .hold-side, .hold-fkeys, .hold-search, .hold-chip:not(.hold-agents-chip)";

const ASKING: readonly AgentRowState[] = ["approval", "asking"];
/** Under way, or waiting for its turn: « En cours ». */
const LIVE: readonly AgentRowState[] = ["running", "waiting"];
/** Ended without doing what it said: its action in the secondary ink. */
const OFF: readonly AgentRowState[] = ["undone", "refused", "stopped"];

/** An operation and the agent whose it is. */
interface Line {
  agent: AgentView;
  op: AgentOpView;
}

/**
 * When it ended, said from now: « à l’instant », « il y a 2 min », « il y a 3 h », « il y a 2 j ».
 * @param endedAt - In milliseconds since 1970.
 * @param now - Now, the same way.
 * @returns The words.
 */
export function ago(endedAt: number, now: number): string {
  const minutes = Math.floor((now - endedAt) / 60_000);
  if (minutes < 1) return "à l’instant";
  if (minutes < 60) return `il y a ${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `il y a ${hours} h` : `il y a ${Math.floor(hours / 24)} j`;
}

/**
 * The three groups, in this order, every agent mixed: what waits for an answer, what is under way or waits for its
 * turn, what has ended, the latest first. A group without a line is left out.
 * @param agents - The snapshot's.
 * @returns Each group's title and lines.
 */
export function byUrgency(agents: AgentView[]): [string, Line[]][] {
  const lines = agents.flatMap((agent) => agent.ops.map((op) => ({ agent, op })));
  const ended = lines.filter(({ op }) => !ASKING.includes(op.state) && !LIVE.includes(op.state));
  // (stable: the snapshot's own order for those that ended together, or not yet told when)
  ended.sort((a, b) => (b.op.endedAt ?? 0) - (a.op.endedAt ?? 0));
  const groups: [string, Line[]][] = [
    ["À vous de répondre", lines.filter(({ op }) => ASKING.includes(op.state))],
    ["En cours", lines.filter(({ op }) => LIVE.includes(op.state))],
    ["Terminé", ended],
  ];
  return groups.filter(([, group]) => group.length > 0);
}

const folderIcon = (
  <svg aria-hidden="true" className="hold-agents-folder" viewBox="0 0 24 24">
    <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18z" />
  </svg>
);

/**
 * A folder of a line: its icon and its name, the whole path in the tooltip; the whole path in sight for `whole`, cut
 * at its start when it is too long, so that the folder's own name stays.
 * @param props - `path`; `className`; `whole`.
 * @returns The folder.
 */
function Place({ path, className = "", whole = false }: { path: string; className?: string; whole?: boolean }) {
  const name = path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  return (
    <span className={`hold-agents-place${className}`} title={path}>
      {folderIcon}
      {whole ? (
        <em className="is-whole">
          <bdi>{path}</bdi>
        </em>
      ) : (
        <em>{name}</em>
      )}
    </span>
  );
}

/**
 * A permanent deletion, asked, refused, stopped or done, and any request to allow (`AgentRowState::Approval`): a
 * synchronisation shows its folders whole too. A deletion is told by its kind (`AgentOpKind::DeletePermanently`), never by its words, which may change.
 * @param op - A line.
 * @returns Whether its path shows whole (spec `2026-12-25-hold-agents-visuel-design.md`, « Une suppression définitive
 * montre toujours le chemin entier »).
 */
const deletesForGood = (op: AgentOpView): boolean => op.state === "approval" || op.kind === "deletePermanently";

/** A button of a line. */
interface Act {
  label: string;
  className: string;
  expanded?: boolean;
  /** Drawn as an icon, this is its drawing: its label is then its tooltip and its name. */
  icon?: React.ReactNode;
  /** It stops or undoes: only for a press on it, never for one on what was there before the lines moved. */
  careful?: boolean;
  run: () => void;
}

const showIcon = <path d="M3 18V6h6l2 2.5h7V11M3 18l3-7h15l-3 7z" />;

/**
 * One line (mockup `agents-visuel`, version A, `op`): the agent's logo with the state's badge, the action in bold and
 * under it where from and where to; at the right « Répondre », or the percent over a neutral bar with « Montrer » and
 * « Arrêter », or once ended its time, « Montrer dans Hold » and « Annuler » as icons. « Détails » unfolds what was not done.
 * @param props - `line`; `cursor`, the keyboard is on it; `now`, for the time; `onAt`, it takes the keyboard; `onShow`,
 * « Montrer » was pressed; `steady`, whether a click is meant for the button now under it; `onFold`, « Détails » was
 * folded or unfolded.
 * @returns The line.
 */
function Operation({
  line: { agent, op },
  cursor,
  now,
  onAt,
  onShow,
  steady,
  onFold,
}: {
  line: Line;
  cursor: boolean;
  now: number;
  onAt: (id: number) => void;
  onShow: () => void;
  steady: (click: React.MouseEvent) => boolean;
  onFold: () => void;
}) {
  const [details, setDetails] = useState(false);
  useLayoutEffect(onFold, [details, onFold]);
  const asking = ASKING.includes(op.state);
  const live = LIVE.includes(op.state);
  const show = () => {
    send("agent_show", agentShow(op.id));
    onShow();
  };
  const acts: Act[] = [];
  if (asking) acts.push({ label: "Répondre", className: " is-answer", run: () => send("agent_answer", agentAnswer(op.id)) });
  if (op.errors.length > 0) acts.push({ label: "Détails", className: "", expanded: details, run: () => setDetails(!details) });
  if (op.canShow)
    acts.push(live ? { label: "Montrer", className: "", run: show } : { label: "Montrer dans Hold", className: "", icon: showIcon, run: show });
  if (live) acts.push({ label: "Arrêter", className: "", careful: true, run: () => send("agent_stop", agentStop(op.id)) });
  if (op.canUndo)
    acts.push({ label: "Annuler", className: "", icon: BADGES.undone[1], careful: true, run: () => send("agent_undo", agentUndo(op.id)) });
  const buttons = acts.map(({ label, className, expanded, icon, careful, run }) => (
    <button
      key={label}
      type="button"
      className={icon ? "hold-agents-icon" : `hold-copy-button${className}`}
      aria-expanded={expanded}
      aria-label={icon ? label : undefined}
      title={icon ? label : undefined}
      data-steady={careful}
      onClick={(click) => (!careful || steady(click)) && run()}
    >
      {icon ? (
        <svg aria-hidden="true" viewBox="0 0 24 24">
          {icon}
        </svg>
      ) : (
        label
      )}
    </button>
  ));
  const kind = asking ? "is-ask" : live ? "is-live" : "is-ended";
  return (
    <div
      role="group"
      aria-label={op.status === "" ? op.actionTip : `${op.actionTip}, ${op.status}`}
      tabIndex={-1}
      data-op={op.id}
      className={`hold-agents-op ${kind}${OFF.includes(op.state) ? " is-off" : ""}${cursor ? " is-cursor" : ""}`}
      onFocus={() => onAt(op.id)}
    >
      <AgentLogo agent={agent} state={op.state} />
      <div className="hold-agents-body">
        <div className="hold-agents-what" title={op.actionTip}>
          {agent.harness === null && <span className="hold-agents-by">{`${agentName(agent)} · `}</span>}
          {op.action}
        </div>
        <div className="hold-agents-flow">
          {op.from !== null && (
            <Place path={op.from} className={op.state === "approval" && op.to === null ? " is-to" : ""} whole={deletesForGood(op)} />
          )}
          {op.from !== null && op.to !== null && (
            <svg aria-hidden="true" className="hold-agents-arrow" viewBox="0 0 24 24">
              <path d="M4 12h16M14 6l6 6-6 6" />
            </svg>
          )}
          {op.to !== null && <Place path={op.to} className=" is-to" />}
          {op.state === "done" && op.endedAt !== null && (
            <time>{op.from === null && op.to === null ? ago(op.endedAt, now) : `· ${ago(op.endedAt, now)}`}</time>
          )}
        </div>
      </div>
      {op.state === "running" ? (
        <>
          <span className="hold-agents-side">{op.status}</span>
          {op.percent !== null && (
            <span
              role="progressbar"
              aria-label={op.actionTip}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={op.percent}
              className="hold-agents-bar"
            >
              <span style={{ width: `${op.percent}%` }} />
            </span>
          )}
          <div className="hold-agents-foot">
            <span className="hold-agents-detail" title={op.detailTip}>
              {op.detail}
            </span>
            {buttons}
          </div>
        </>
      ) : (
        <div className="hold-agents-acts">
          {!asking && op.status !== "" && <span className={`hold-agents-word${op.state === "errors" ? " is-error" : ""}`}>{op.status}</span>}
          {buttons}
        </div>
      )}
      {details && op.errors.length > 0 && (
        <ul className="hold-agents-why">
          {op.errors.map((e, i) => (
            <li key={i}>
              {/* (an empty name: the message is a whole sentence) */}
              {e.name !== "" && (
                <>
                  <b>{e.name}</b>{" "}
                </>
              )}
              {e.message}
            </li>
          ))}
          {op.errorsMore > 0 && <li>{`et ${op.errorsMore} ${op.errorsMore > 1 ? "autres" : "autre"}`}</li>}
        </ul>
      )}
    </div>
  );
}

/**
 * The « Agents » panel (mockup `docs/mockups/agents-visuel`, version A, « par urgence »), under the title bar at the
 * right: in its head the agents who came, a green dot for those connected; then « À vous de répondre », « En cours » and
 * « Terminé », every agent mixed. It has the keyboard while it is open (the panes' keys do nothing): ↑ ↓ Début Fin from
 * a line to the other in the order shown, starting on the first request, else on the first line; Entrée presses the
 * line's first button, → ← reach the others; Échap and the key that opened it close it. It closes as soon as the person
 * goes back to a pane, and after « Montrer »; never because another application comes to the front. Its lines move by
 * themselves as operations start and end: « Arrêter » and « Annuler » do nothing for a press meant for what was in
 * their place.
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
  const groups = byUrgency(view.agents);
  const ops = groups.flatMap(([, lines]) => lines.map(({ op }) => op));
  const [at, setAt] = useState<number | null>(null);
  const { steady, moved } = useSteady(panel, covered);
  // the line under the keyboard shows once a key is used
  const [keys, setKeys] = useState(byKey);
  // « il y a 2 min » moves on while the panel shows
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const minute = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(minute);
  }, []);
  const first = ops.find((op) => ASKING.includes(op.state)) ?? ops[0];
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

  const who = (
    <span className="hold-agents-who">
      {view.agents.map((agent) => (
        <AgentLogo key={agent.name} agent={agent} size="head" dot />
      ))}
    </span>
  );
  const [only] = view.agents;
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
      <div className="hold-agents-head">
        <span className="hold-agents-title">Agents</span>
        {who}
        <button
          type="button"
          className="hold-agents-icon"
          aria-label="Réduire dans la barre de titre"
          title="Réduire dans la barre de titre"
          onClick={onClose}
        >
          <svg aria-hidden="true" viewBox="0 0 24 24">
            <path d="M5 12h14" />
          </svg>
        </button>
      </div>
      {groups.map(([title, lines]) => (
        <section key={title} className="hold-agents-group" aria-label={title}>
          <h4>
            {title} <i>{lines.length}</i>
          </h4>
          {lines.map((line) => (
            <Operation
              key={line.op.id}
              line={line}
              cursor={keys && line.op.id === on}
              now={now}
              onAt={setAt}
              onShow={onClose}
              steady={steady}
              onFold={moved}
            />
          ))}
        </section>
      ))}
      {ops.length === 0 && (
        <div className="hold-agents-none">
          <p>
            Rien pour l’instant.
            <br />
            {view.agents.length === 1 && only
              ? `Ce que ${agentName(only)} fera dans vos fichiers s’affichera ici.`
              : "Ce que vos agents feront dans vos fichiers s’affichera ici."}
          </p>
        </div>
      )}
    </section>
  );
}
