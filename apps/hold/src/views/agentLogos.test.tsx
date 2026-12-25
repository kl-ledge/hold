// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { AgentRowState, AgentView } from "../lib/snapshot";
import { BADGES } from "./agentGlyphs";
import { type AgentFace, AgentLogo, agentName, initials, shownName } from "./agentLogos";

afterEach(cleanup);

const claude: AgentFace = { harness: "claude", nth: null, display: "Claude Code", connected: true };

test("unknown agents have their initials", () => {
  expect(initials("mon-script")).toBe("MS");
  expect(initials("my_tool v2")).toBe("MT");
  expect(initials("aider")).toBe("AI");
  expect(initials("MyAgent")).toBe("MA");
  expect(initials("é")).toBe("É");
  expect(initials("--")).toBe("?");
});

test("the name, with the session's number from the second", () => {
  expect(agentName(claude)).toBe("Claude Code");
  expect(agentName({ ...claude, nth: 2 })).toBe("Claude Code 2");
});

test("the name an agent gave, shown as its logo names it; as it gave it when no agent goes by it", () => {
  const agent = (name: string, more: Partial<AgentView> = {}): AgentView => ({
    name,
    client: name,
    harness: null,
    nth: null,
    display: name,
    connected: true,
    ops: [],
    ...more,
  });
  const agents = [
    agent("claude-code", { harness: "claude", display: "Claude Code" }),
    agent("claude-code-2", { harness: "claude", display: "Claude Code", nth: 2 }),
    agent("mon-script"),
  ];
  expect(shownName(agents, "claude-code")).toBe("Claude Code");
  expect(shownName(agents, "claude-code-2")).toBe("Claude Code 2");
  // (an unknown harness: Rust's display is the raw name already)
  expect(shownName(agents, "mon-script")).toBe("mon-script");
  expect(shownName(agents, "inconnu")).toBe("inconnu");
  expect(shownName(undefined, "claude-code")).toBe("claude-code");
});

test("a known harness draws its mark, named for a screen reader and in the tooltip", () => {
  render(<AgentLogo agent={claude} dot />);
  const logo = screen.getByRole("img", { name: "Claude Code, connecté" });
  expect(logo.title).toBe("Claude Code, connecté");
  expect(logo.querySelector("path")!.getAttribute("fill")).toBe("#D97757");
  expect(logo.querySelector(".hold-agent-initials")).toBeNull();
  // connected, no state: the green dot
  expect(logo.querySelector(".hold-agent-on")).toBeTruthy();
  expect(logo.classList.contains("is-panel")).toBe(true);
});

test("each harness has its own drawing", () => {
  const { container } = render(
    <>
      {(["claude", "codex", "cursor", "omp"] as const).map((h) => (
        <AgentLogo key={h} agent={{ ...claude, harness: h, display: h }} />
      ))}
    </>,
  );
  const drawn = [...container.querySelectorAll(".hold-agent-logo path")].map((p) => p.getAttribute("d"));
  expect(new Set(drawn).size).toBe(4);
  // OMP's π in its gradient, each with its own id
  expect(container.querySelector("linearGradient")).toBeTruthy();
});

test("an unknown agent: its initials and its own name", () => {
  render(<AgentLogo agent={{ harness: null, nth: null, display: "mon-script", connected: true }} />);
  const logo = screen.getByRole("img", { name: "mon-script, connecté" });
  expect(logo.querySelector(".hold-agent-initials")!.textContent).toBe("MS");
  expect(logo.querySelector("svg")).toBeNull();
});

test("a second session carries its number, in sight and in its name", () => {
  render(<AgentLogo agent={{ ...claude, nth: 2 }} size="head" />);
  const logo = screen.getByRole("img", { name: "Claude Code 2, connecté" });
  expect(logo.querySelector(".hold-agent-nth")!.textContent).toBe("2");
  expect(logo.classList.contains("is-head")).toBe(true);
});

test("a gone agent is greyed, without the green dot", () => {
  render(<AgentLogo agent={{ ...claude, display: "Codex", harness: "codex", connected: false }} dot />);
  const logo = screen.getByRole("img", { name: "Codex, déconnecté" });
  expect(logo.classList.contains("is-gone")).toBe(true);
  expect(logo.querySelector(".hold-agent-on")).toBeNull();
});

test("the state's badge: a drawing for each state, and its words in the name", () => {
  const states: [AgentRowState, string][] = [
    ["approval", "attend votre réponse"],
    ["asking", "attend votre réponse"],
    ["running", "en cours"],
    ["waiting", "attend son tour"],
    ["done", "fini"],
    ["undone", "annulé"],
    ["stopped", "arrêté"],
    ["refused", "refusé"],
    ["errors", "des erreurs"],
  ];
  const drawings = new Set<string>();
  for (const [state, words] of states) {
    const { unmount } = render(<AgentLogo agent={claude} state={state} dot />);
    const logo = screen.getByRole("img", { name: `Claude Code, connecté : ${words}` });
    const badge = logo.querySelector(".hold-agent-badge")!;
    expect(badge.classList.contains(BADGES[state][0])).toBe(true);
    // the badge takes the dot's place
    expect(logo.querySelector(".hold-agent-on")).toBeNull();
    drawings.add(badge.querySelector("svg")!.innerHTML);
    unmount();
  }
  // never the colour alone: the two kinds of request share one drawing, every other state has its own
  expect(drawings.size).toBe(states.length - 1);
});
