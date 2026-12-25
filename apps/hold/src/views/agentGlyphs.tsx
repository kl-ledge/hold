import type { ReactNode } from "react";
import type { AgentRowState } from "../lib/snapshot";

const ask = (
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M9.6 9.6a2.5 2.5 0 1 1 3.4 2.3c-.7.3-1 .8-1 1.6M12 16.8h.01" />
  </>
);

/** Each state's class and drawing (mockup `docs/mockups/agents`): a state is never told by its colour alone. */
export const GLYPHS: Record<AgentRowState, readonly [string, ReactNode]> = {
  approval: ["is-ask", ask],
  asking: ["is-ask", ask],
  running: ["is-run", <path key="run" d="M8 5l11 7-11 7z" />],
  waiting: [
    "is-wait",
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </>,
  ],
  done: ["is-done", <path key="done" d="M5 12.5l4.5 4.5L19 7.5" />],
  undone: ["is-undone", <path key="undone" d="M9 7L4 12l5 5M4 12h11a5 5 0 0 1 0 10h-2" />],
  stopped: ["is-stop", <rect key="stop" x="6" y="6" width="12" height="12" rx="2" />],
  refused: [
    "is-no",
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M6 6l12 12" />
    </>,
  ],
  errors: ["is-err", <path key="err" d="M12 4l9.5 16h-19zM12 10v4M12 17h.01" />],
};

const askBadge = <path d="M8.5 9a3.5 3.5 0 1 1 5 3.2c-1 .5-1.5 1.1-1.5 2.3M12 19h.01" />;

/**
 * The badge on an agent's logo for each state (mockup `agents-visuel`, `G`): its class and drawing, 11 px in a 17 px
 * disc. A state is never told by its colour alone.
 */
export const BADGES: Record<AgentRowState, readonly [string, ReactNode]> = {
  approval: ["is-ask", askBadge],
  asking: ["is-ask", askBadge],
  running: ["is-run", <path key="run" d="M8 5l11 7-11 7z" fill="currentColor" />],
  waiting: ["is-wait", <path key="wait" d="M12 5v7l5 3" />],
  done: ["is-done", <path key="done" d="M5 12.5l4.5 4.5L19 7.5" />],
  undone: ["is-undone", <path key="undone" d="M9 6L4 11l5 5M4 11h10a5 5 0 0 1 0 9h-2" />],
  stopped: ["is-stop", <rect key="stop" x="7" y="7" width="10" height="10" rx="1" fill="currentColor" />],
  refused: ["is-no", <path key="no" d="M6 6l12 12M18 6L6 18" />],
  errors: ["is-err", <path key="err" d="M12 5v9M12 19h.01" />],
};

/** Each state in words, after the agent's name in its logo's tooltip (mockup `agents-visuel`, `SAY`). */
export const STATE_WORDS: Record<AgentRowState, string> = {
  approval: "attend votre réponse",
  asking: "attend votre réponse",
  running: "en cours",
  waiting: "attend son tour",
  done: "fini",
  undone: "annulé",
  stopped: "arrêté",
  refused: "refusé",
  errors: "des erreurs",
};
