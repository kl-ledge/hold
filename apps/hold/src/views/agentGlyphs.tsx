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
