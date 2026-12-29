// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/agents.json";
import type { ApprovalView, QuestionView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { AgentSync } = await import("./AgentSync");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
  vi.useFakeTimers();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

type Question = Extract<QuestionView, { kind: "agentSync" }>;
const approval = fixture.sync.agents.approval as ApprovalView;
const question = fixture.sync.ops.question as unknown as Question;
const show = (more: Partial<Question> = {}) => render(<AgentSync approval={approval} question={{ ...question, ...more }} />);
const button = (name: string) => screen.getByRole("button", { name });
const press = (key: string, more = {}) => fireEvent.keyDown(document.activeElement!, { key, ...more });

test("it says who asks, between which folders, and what it would do", () => {
  show();
  const box = screen.getByRole("alertdialog", { name: "Synchroniser Photos → Sauvegarde ?" });
  expect(box.textContent).toContain("claude-code le demande. Rien ne change avant votre accord.");
  expect(screen.getAllByRole("definition").map((d) => d.textContent)).toEqual(["D:\\Photos", "E:\\Sauvegarde"]);
  expect(box.textContent).toMatch(/Copier vers la droite : 2 fichiers, 3\so/);
  expect(box.textContent).toContain("dont remplacer, à droite : 1 fichier");
  expect(box.textContent).toContain("Envoyer à la corbeille, à droite : 1 élément");
  expect(box.textContent).toContain("Sur E:, la corbeille ne prend pas un fichier remplacé");
  expect(screen.queryByRole("list")).toBeNull();
  const bin = "Envoyer à la corbeille, à droite";
  fireEvent.click(button(`Voir : ${bin}`));
  expect(screen.getByRole("list", { name: bin }).textContent).toBe("E:\\Sauvegarde\\vieux · dossier, avec tout ce qu’il contient");
  fireEvent.click(button(`Masquer : ${bin}`));
  expect(screen.queryByRole("list")).toBeNull();
});

test("the copies not listed are counted", () => {
  show({ parts: [{ label: "Copier vers la droite", what: "102 fichiers", items: [{ path: "D:\\a", folder: false }], more: 101 }] });
  fireEvent.click(button("Voir : Copier vers la droite"));
  expect(screen.getAllByRole("listitem").map((l) => l.textContent)).toEqual(["D:\\a", "et 101 autres"]);
});

test("Enter refuses, Escape waits, a key held answers nothing", () => {
  show();
  expect(document.activeElement).toBe(button("Refuser"));
  press("Enter", { repeat: true });
  expect(invoke).not.toHaveBeenCalled();
  press("Enter");
  expect(invoke.mock.calls).toEqual([["agent_approve", { id: question.op, allow: false }]]);
  invoke.mockClear();
  press("Escape");
  expect(invoke.mock.calls).toEqual([["agent_later"]]);
});

test("the button that starts it does nothing for its first 500 ms, and is red when something is lost", () => {
  const { unmount } = show();
  const go = button("Synchroniser");
  expect(go.className).toContain("is-danger");
  vi.advanceTimersToNextFrame();
  vi.advanceTimersByTime(499);
  fireEvent.click(go, { detail: 1 });
  expect(invoke).not.toHaveBeenCalled();
  vi.advanceTimersByTime(1);
  fireEvent.click(go, { detail: 1 });
  expect(invoke.mock.calls).toEqual([["agent_approve", { id: question.op, allow: true }]]);
  unmount();
  show({ erased: [] });
  expect(button("Synchroniser").className).toContain("is-primary");
});
