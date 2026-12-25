import type { AgentsView } from "../lib/snapshot";
import { GLYPHS } from "./agentGlyphs";

/**
 * How many questions wait, in words: « 1 question », « 2 questions ».
 * @param count - How many.
 * @returns The words.
 */
export function questionsText(count: number): string {
  return `${count} ${count > 1 ? "questions" : "question"}`;
}

/**
 * The agents' indicator in the title bar (mockup `docs/mockups/agents`), at the left of « Deux volets », once an agent
 * came: « Agents » at rest, « 1 en cours » at work, « 1 question » when one waits for an answer, which comes before the
 * rest, and is read out by a screen reader without taking the keyboard. Under 800 px (`hold.css`) it is the icon, a sign and the number. A click opens or closes the panel.
 * @param props - `view`, the snapshot's; `open`, the panel shows; `onToggle`, the click.
 * @returns The button.
 */
export function AgentsIndicator({ view, open, onToggle }: { view: AgentsView; open: boolean; onToggle: () => void }) {
  const [state, count, words, sign] =
    view.asking > 0
      ? (["is-asking", view.asking, questionsText(view.asking), GLYPHS.asking[1]] as const)
      : view.running > 0
        ? (["is-running", view.running, `${view.running} en cours`, GLYPHS.running[1]] as const)
        : (["is-rest", null, "Agents", null] as const);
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
        <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
          <rect x="4" y="8" width="16" height="12" rx="3" />
          <path d="M12 8V4M9 13v2M15 13v2" />
        </svg>
        <span className="hold-agents-words">{words}</span>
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
