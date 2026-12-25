// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Harness, AgentOpView, AgentRowState, AgentView, AgentsView } from "../lib/snapshot";
import { AgentsIndicator } from "./AgentsIndicator";

afterEach(cleanup);

const op = (id: number, state: AgentRowState, percent: number | null = null): AgentOpView => ({
  id,
  kind: "copy",
  title: "Copier 12 fichiers",
  titleTip: "Copier 12 fichiers",
  action: "Copier 12 fichiers",
  actionTip: "Copier 12 fichiers",
  from: null,
  to: null,
  endedAt: null,
  state,
  status: "",
  percent,
  detail: "",
  detailTip: "",
  errors: [],
  errorsMore: 0,
  canUndo: false,
  canShow: false,
});

const agent = (harness: Harness | null, display: string, ops: AgentOpView[], connected = true): AgentView => ({
  name: display.toLowerCase(),
  client: display.toLowerCase(),
  harness,
  nth: null,
  display,
  connected,
  ops,
});

const view = (agents: AgentView[], asking: number, running: number, label = "Agents"): AgentsView => ({
  agents,
  asking,
  running,
  label,
  approval: null,
});

const chip = () => screen.getByRole("button");
const words = () => chip().querySelector(".hold-agents-words")?.textContent ?? null;
/** The logos stacked in the chip, by what each draws: a mark's path or its initials. */
const faces = () => [...chip().querySelectorAll(".hold-agents-face")].map((f) => f.textContent || f.querySelector("path")!.getAttribute("fill"));

test("a request comes first: coral edge, « 1 demande » and the logo of who asks", () => {
  const label = "Agents : 1 demande, 1 opération en cours";
  render(
    <AgentsIndicator
      view={view([agent("claude", "Claude Code", [op(1, "approval")]), agent("codex", "Codex", [op(2, "running", 40)])], 1, 1, label)}
      open={false}
      onToggle={() => {}}
    />,
  );
  const button = screen.getByRole("button", { name: label });
  expect(button.title).toBe(label);
  expect(button.classList.contains("is-asking")).toBe(true);
  expect(words()).toBe("1 demande");
  // Claude's orange mark alone: Codex works, it does not ask
  expect(faces()).toEqual(["#D97757"]);
  expect(button.querySelector(".hold-agents-mini")).toBeNull();
  // under 800 px: the logos, a sign and the number
  const brief = button.querySelector(".hold-agents-brief")!;
  expect(brief.textContent).toBe("1");
  expect(brief.querySelector("svg circle")).toBeTruthy();
});

test("a single operation at work shows its percent and the 40 × 4 bar", () => {
  render(
    <AgentsIndicator view={view([agent("claude", "Claude Code", [op(1, "running", 62), op(2, "done")])], 0, 1)} open={false} onToggle={() => {}} />,
  );
  expect(chip().classList.contains("is-running")).toBe(true);
  expect(words()).toBe("62\u00a0%");
  expect((chip().querySelector(".hold-agents-mini > span") as HTMLElement).style.width).toBe("62%");
  expect(faces()).toEqual(["#D97757"]);
});

test("two agents at work: both logos and « 2 en cours », no bar", () => {
  render(
    <AgentsIndicator
      view={view([agent("claude", "Claude Code", [op(1, "running", 62)]), agent("codex", "Codex", [op(2, "waiting")])], 0, 2)}
      open={false}
      onToggle={() => {}}
    />,
  );
  expect(words()).toBe("2 en cours");
  expect(faces()).toEqual(["#D97757", "currentColor"]);
  expect(chip().querySelector(".hold-agents-mini")).toBeNull();
});

test("at rest: the logos of the agents who came, gone ones too, without words", () => {
  render(
    <AgentsIndicator
      view={view([agent("claude", "Claude Code", [op(1, "done")]), agent("codex", "Codex", [], false), agent(null, "mon-script", [])], 0, 0)}
      open
      onToggle={() => {}}
    />,
  );
  expect(chip().classList.contains("is-rest")).toBe(true);
  expect(words()).toBeNull();
  expect(chip().querySelector(".hold-agents-brief")).toBeNull();
  expect(faces()).toEqual(["#D97757", "currentColor", "MS"]);
});

test("several requests have their words", () => {
  render(<AgentsIndicator view={view([agent("omp", "OMP", [op(1, "asking"), op(2, "approval")])], 2, 0)} open={false} onToggle={() => {}} />);
  expect(words()).toBe("2 demandes");
  // OMP's π, drawn for Hold
  expect(chip().querySelector(".hold-agents-face linearGradient")).toBeTruthy();
});

test("a click opens or closes, and the button says which", () => {
  const onToggle = vi.fn();
  render(<AgentsIndicator view={view([], 0, 0, "Agents : rien en cours")} open onToggle={onToggle} />);
  const button = screen.getByRole("button", { name: "Agents : rien en cours", expanded: true });
  // no agent to show: the word, not an empty button
  expect(button.textContent).toBe("Agents");
  fireEvent.click(button);
  expect(onToggle).toHaveBeenCalledOnce();
});

/** Read out without taking the keyboard, and only what waits. */
test("a new request is announced politely", () => {
  const claude = (ops: AgentOpView[]) => [agent("claude", "Claude Code", ops)];
  const { rerender } = render(<AgentsIndicator view={view(claude([op(1, "running")]), 0, 1)} open={false} onToggle={() => {}} />);
  const said = screen.getByRole("status");
  expect(said.textContent).toBe("");
  rerender(<AgentsIndicator view={view(claude([op(1, "asking")]), 1, 0)} open={false} onToggle={() => {}} />);
  expect(screen.getByRole("status")).toBe(said);
  expect(said.textContent).toBe("1 demande attend votre réponse");
  rerender(<AgentsIndicator view={view(claude([op(1, "asking"), op(2, "approval")]), 2, 0)} open={false} onToggle={() => {}} />);
  expect(said.textContent).toBe("2 demandes attendent votre réponse");
});

/** « Demande » took the place of « question » in all it shows or says (spec agents-visuel). */
test("no « question » in anything the indicator shows or reads out", () => {
  const cases: [AgentView[], number, number][] = [
    [[agent("claude", "Claude Code", [op(1, "asking")])], 1, 0],
    [[agent("claude", "Claude Code", [op(1, "asking"), op(2, "approval")])], 2, 0],
    [[agent("claude", "Claude Code", [op(1, "running", 10)])], 0, 1],
    [[agent("claude", "Claude Code", [op(1, "done")])], 0, 0],
  ];
  for (const [agents, asking, running] of cases) {
    const { container, unmount } = render(<AgentsIndicator view={view(agents, asking, running)} open={false} onToggle={() => {}} />);
    const said = [
      container.textContent,
      ...[...container.querySelectorAll("[aria-label], [title]")].flatMap((e) => [e.getAttribute("aria-label"), e.getAttribute("title")]),
    ];
    expect(said.join(" ")).not.toMatch(/question/i);
    unmount();
  }
});
