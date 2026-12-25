import type { AgentRowState, AgentView, AgentsView } from "../lib/snapshot";
import { GLYPHS } from "./agentGlyphs";
import { AgentMark, initials } from "./agentLogos";

/**
 * How many requests wait, in words: « 1 demande », « 2 demandes ».
 * @param count - How many.
 * @returns The words.
 */
export function questionsText(count: number): string {
  return `${count} ${count > 1 ? "demandes" : "demande"}`;
}

const ASKING: readonly AgentRowState[] = ["approval", "asking"];
const RUNNING: readonly AgentRowState[] = ["running", "waiting"];

/** The agents with a line in one of `states`. */
const having = (agents: AgentView[], states: readonly AgentRowState[]) => agents.filter((a) => a.ops.some((o) => states.includes(o.state)));

/**
 * The agents' indicator in the title bar (mockup `docs/mockups/agents-visuel`, version A, `chip`), at the left of
 * « Deux volets », once an agent came. The logos of the agents concerned, stacked, take the robot's place:
 * - « 1 demande » on the coral edge when one waits for an answer, which comes before the rest; the logos of those who ask;
 * - at work, the logos of those who work, and « 62 % » with a 40 × 4 bar for a single operation, else « 2 en cours »;
 * - at rest, the logos of the agents who came, without words.
 *
 * The requests are read out by a screen reader without taking the keyboard. Under 800 px (`hold.css`) the words and
 * the bar go: the logos, a sign and the number stay. A click opens or closes the panel.
 * @param props - `view`, the snapshot's; `open`, the panel shows; `onToggle`, the click.
 * @returns The button.
 */
export function AgentsIndicator({ view, open, onToggle }: { view: AgentsView; open: boolean; onToggle: () => void }) {
  const working = view.agents.flatMap((a) => a.ops).filter((o) => RUNNING.includes(o.state));
  const single = working.length === 1 && view.running === 1 ? working[0]!.percent : null;
  const [state, who, count, words, sign] =
    view.asking > 0
      ? (["is-asking", having(view.agents, ASKING), view.asking, questionsText(view.asking), GLYPHS.asking[1]] as const)
      : view.running > 0
        ? ([
            "is-running",
            having(view.agents, RUNNING),
            view.running,
            single === null ? `${view.running} en cours` : `${single}\u00a0%`,
            GLYPHS.running[1],
          ] as const)
        : (["is-rest", view.agents, null, null, null] as const);
  return (
    <>
      <button
        type="button"
        className={`hold-chip hold-agents-chip ${state}`}
        aria-label={view.label}
        title={view.label}
        aria-expanded={open}
        onClick={onToggle}
      >
        {who.length > 0 ? (
          <span className="hold-agents-set">
            {who.map((a) => (
              <span key={a.name} className="hold-agents-face">
                {a.harness === null ? <span className="hold-agent-initials">{initials(a.display)}</span> : <AgentMark harness={a.harness} />}
              </span>
            ))}
          </span>
        ) : (
          // (no agent to show: the word, not an empty button)
          state === "is-rest" && <span>Agents</span>
        )}
        {state === "is-running" && single !== null && (
          <span className="hold-agents-mini">
            <span style={{ width: `${single}%` }} />
          </span>
        )}
        {words !== null && <span className="hold-agents-words">{words}</span>}
        {count !== null && (
          <span className="hold-agents-brief">
            <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24">
              {sign}
            </svg>
            {count}
          </span>
        )}
      </button>
      {/* (read out when it changes; the button's own name is not) */}
      <span role="status" className="hold-unseen">
        {view.asking > 0 && `${questionsText(view.asking)} ${view.asking > 1 ? "attendent" : "attend"} votre réponse`}
      </span>
    </>
  );
}
