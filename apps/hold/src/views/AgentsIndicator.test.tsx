// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { AgentsView } from "../lib/snapshot";
import { AgentsIndicator } from "./AgentsIndicator";

afterEach(cleanup);

const view = (asking: number, running: number, label: string): AgentsView => ({ agents: [], asking, running, label, approval: null });

test("a question shows on the indicator, before what is under way", () => {
  const label = "Agents : 1 question, 2 opérations en cours";
  render(<AgentsIndicator view={view(1, 2, label)} open={false} onToggle={() => {}} />);
  const chip = screen.getByRole("button", { name: label });
  expect(chip.title).toBe(label);
  expect(chip.classList.contains("is-asking")).toBe(true);
  expect(chip.querySelector(".hold-agents-words")!.textContent).toBe("1 question");
  // under 800 px: the icon, a sign and the number
  const brief = chip.querySelector(".hold-agents-brief")!;
  expect(brief.textContent).toBe("1");
  expect(brief.querySelector("svg circle")).toBeTruthy();
});

test("several questions, work and rest have their words", () => {
  const { rerender } = render(<AgentsIndicator view={view(2, 0, "a")} open={false} onToggle={() => {}} />);
  const words = () => screen.getByRole("button").querySelector(".hold-agents-words")!.textContent;
  expect(words()).toBe("2 questions");
  rerender(<AgentsIndicator view={view(0, 3, "b")} open={false} onToggle={() => {}} />);
  expect(words()).toBe("3 en cours");
  rerender(<AgentsIndicator view={view(0, 0, "c")} open={false} onToggle={() => {}} />);
  expect(words()).toBe("Agents");
  expect(screen.getByRole("button").querySelector(".hold-agents-brief")).toBeNull();
});

test("a click opens or closes, and the button says which", () => {
  const onToggle = vi.fn();
  render(<AgentsIndicator view={view(0, 0, "Agents : rien en cours")} open onToggle={onToggle} />);
  const chip = screen.getByRole("button", { name: "Agents : rien en cours", expanded: true });
  fireEvent.click(chip);
  expect(onToggle).toHaveBeenCalledOnce();
});

/** Read out without taking the keyboard, and only what waits. */
test("a new question is announced politely", () => {
  const { rerender } = render(<AgentsIndicator view={view(0, 1, "a")} open={false} onToggle={() => {}} />);
  const said = screen.getByRole("status");
  expect(said.textContent).toBe("");
  rerender(<AgentsIndicator view={view(1, 0, "b")} open={false} onToggle={() => {}} />);
  expect(screen.getByRole("status")).toBe(said);
  expect(said.textContent).toBe("1 question attend votre réponse");
  rerender(<AgentsIndicator view={view(2, 0, "c")} open={false} onToggle={() => {}} />);
  expect(said.textContent).toBe("2 questions attendent votre réponse");
});
