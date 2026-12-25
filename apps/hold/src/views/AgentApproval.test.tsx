// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/agents.json";
import type { ApprovalItem, ApprovalView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { AgentApproval } = await import("./AgentApproval");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
  vi.useFakeTimers();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const approval = fixture.delete.agents.approval as ApprovalView;
const items = (fixture.delete.ops.question as unknown as { items: ApprovalItem[] }).items;
const paths = items.map((item) => item.path);
const show = () => render(<AgentApproval approval={approval} items={items} />);
/** The window for these alone, named `title`. */
const showOnly = (title: string, ...only: ApprovalItem[]) =>
  render(<AgentApproval approval={{ ...approval, title, items: only, more: 0 }} items={only} />);
const sentence = () => {
  const box = screen.getByRole("alertdialog");
  return document.getElementById(box.getAttribute("aria-describedby")!)!.textContent;
};
const button = (name: string) => screen.getByRole("button", { name });
const press = (key: string, more = {}) => fireEvent.keyDown(document.activeElement!, { key, ...more });

/** The window's first frame, then `ms`. */
const drawnFor = (ms: number) => {
  vi.advanceTimersToNextFrame();
  vi.advanceTimersByTime(ms);
};

test("it says who asks, for what, and shows the first paths, then all of them", () => {
  show();
  const box = screen.getByRole("alertdialog", { name: "Supprimer définitivement 102 éléments ?" });
  expect(box.querySelector(".hold-modal-text")!.textContent).toBe(
    "claude-code le demande. Ils n’iront pas à la corbeille et ne pourront pas être récupérés.",
  );
  expect(screen.getAllByRole("listitem")).toHaveLength(12);
  expect(screen.getAllByRole("listitem")[0]!.textContent).toBe(paths[0]);
  expect(screen.getByText("et 90 autres")).toBeTruthy();
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Tout montrer", "Plus tard", "Refuser", "Supprimer définitivement"]);
  fireEvent.click(button("Tout montrer"));
  expect(screen.getAllByRole("listitem").map((l) => l.textContent)).toEqual(paths);
  expect(document.activeElement).toBe(button("Refuser"));
});

test("one item has its own sentence, read with the title", () => {
  showOnly("Supprimer définitivement a.txt", { path: "D:\\a.txt", folder: false });
  expect(sentence()).toBe("claude-code le demande. Il n’ira pas à la corbeille et ne pourra pas être récupéré.");
  expect(screen.getByRole("listitem").textContent).toBe("D:\\a.txt");
  expect(screen.queryByRole("button", { name: "Tout montrer" })).toBeNull();
});

test("a folder says that all it holds goes too", () => {
  const folder = { path: "D:\\Factures\\2019", folder: true };
  const { unmount } = showOnly("Supprimer définitivement le dossier 2019", folder);
  expect(screen.getByRole("alertdialog", { name: "Supprimer définitivement le dossier 2019 ?" })).toBeTruthy();
  expect(sentence()).toBe(
    "claude-code le demande. Il partira avec tout ce qu’il contient, sans aller à la corbeille, et ne pourra pas être récupéré.",
  );
  expect(screen.getByRole("listitem").textContent).toBe("D:\\Factures\\2019 · dossier, avec tout ce qu’il contient");
  unmount();
  showOnly("Supprimer définitivement 2 éléments", { path: "D:\\a.txt", folder: false }, folder);
  expect(sentence()).toBe(
    "claude-code le demande. Ils n’iront pas à la corbeille et ne pourront pas être récupérés. Un dossier part avec tout ce qu’il contient.",
  );
  expect(screen.getAllByRole("listitem").map((l) => l.querySelector(".hold-agents-kind") !== null)).toEqual([false, true]);
});

test("Enter refuses, Escape waits", () => {
  show();
  expect(document.activeElement).toBe(button("Refuser"));
  // (the Entrée that opened it, still held down, answers nothing)
  press("Enter", { repeat: true });
  expect(invoke).not.toHaveBeenCalled();
  press("Enter");
  expect(invoke.mock.calls).toEqual([["agent_approve", { id: approval.op, allow: false }]]);
  invoke.mockClear();
  press("Escape");
  expect(invoke.mock.calls).toEqual([["agent_later"]]);
});

test("the delete button needs a click or Tab", () => {
  show();
  drawnFor(500);
  press("Tab");
  expect(document.activeElement).toBe(button("Supprimer définitivement"));
  press("Enter");
  expect(invoke.mock.calls).toEqual([["agent_approve", { id: approval.op, allow: true }]]);
  invoke.mockClear();
  fireEvent.click(button("Supprimer définitivement"));
  expect(invoke.mock.calls).toEqual([["agent_approve", { id: approval.op, allow: true }]]);
});

test("the keyboard stays in the window", () => {
  show();
  press("Tab");
  press("Tab");
  expect(document.activeElement).toBe(button("Tout montrer"));
  press("Tab", { shiftKey: true });
  expect(document.activeElement).toBe(button("Supprimer définitivement"));
});

test("a click on the sentence, or on a path, leaves Entrée and Échap theirs", () => {
  show();
  expect(fireEvent.mouseDown(screen.getByRole("alertdialog").querySelector(".hold-modal-text")!)).toBe(false);
  expect(document.activeElement).toBe(button("Refuser"));
  screen.getByRole("list").focus();
  press("Enter");
  expect(invoke.mock.calls).toEqual([["agent_approve", { id: approval.op, allow: false }]]);
  invoke.mockClear();
  press("Escape");
  expect(invoke.mock.calls).toEqual([["agent_later"]]);
});

test("the red button does nothing for its first 500 ms, nor for a second click", () => {
  show();
  const red = button("Supprimer définitivement");
  const look = red.outerHTML;
  fireEvent.click(red, { detail: 1 });
  drawnFor(499);
  fireEvent.click(red, { detail: 1 });
  red.focus();
  press("Enter");
  fireEvent.keyUp(red, { key: "Enter", code: "Enter" });
  expect(invoke).not.toHaveBeenCalled();
  expect(button("Supprimer définitivement").outerHTML).toBe(look);
  vi.advanceTimersByTime(1);
  fireEvent.click(red, { detail: 2 });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(red, { detail: 1 });
  expect(invoke.mock.calls).toEqual([["agent_approve", { id: approval.op, allow: true }]]);
});

/** An event of `node` made `at` ms after the page's start, whenever it is handled. */
const at = (ms: number, event: Event) => Object.defineProperty(event, "timeStamp", { value: ms });

test("the red button judges the press, not when its click is handled", () => {
  show();
  const red = button("Supprimer définitivement");
  vi.advanceTimersToNextFrame();
  const drawn = performance.now();
  const press = (ms: number) => fireEvent(red, at(ms, new MouseEvent("pointerdown", { bubbles: true })));
  const click = (ms: number) => {
    fireEvent(red, at(ms, new MouseEvent("pointerup", { bubbles: true })));
    fireEvent(red, at(ms, new MouseEvent("click", { bubbles: true, detail: 1 })));
  };
  // the page was blocked: a click made at 120 ms is handled at 1,2 s
  vi.advanceTimersByTime(1200);
  press(drawn + 120);
  click(drawn + 180);
  // pressed too early, held past the delay
  press(drawn + 100);
  click(drawn + 1000);
  expect(invoke).not.toHaveBeenCalled();
  vi.runAllTimers();
  press(drawn + 1200);
  click(drawn + 1260);
  expect(invoke).toHaveBeenCalledOnce();
});

test("a click without a press, as a screen reader's, counts after the delay, whatever was pressed before", () => {
  show();
  fireEvent(document.body, new MouseEvent("pointerdown", { bubbles: true }));
  fireEvent(document.body, new MouseEvent("pointerup", { bubbles: true }));
  drawnFor(500);
  fireEvent.click(button("Supprimer définitivement"));
  expect(invoke).toHaveBeenCalledOnce();
});

test("another question in the same window waits its own 500 ms", () => {
  const { rerender } = show();
  vi.advanceTimersByTime(600);
  rerender(<AgentApproval approval={{ ...approval, op: approval.op + 1 }} items={items} />);
  fireEvent.click(button("Supprimer définitivement"), { detail: 1 });
  expect(invoke).not.toHaveBeenCalled();
});

/** The logo comes beside the title; nothing that protects goes (coord's decision, 2026-12-25). */
test("the agent's logo, with a request's badge, beside the title; « Plus tard » and the sentence stay", () => {
  render(<AgentApproval approval={approval} items={items} face={{ harness: "claude", nth: null, display: "Claude Code", connected: true }} />);
  const dialog = screen.getByRole("alertdialog");
  expect(dialog.querySelector(".hold-agents-top [role=img]")!.getAttribute("aria-label")).toBe("Claude Code, connecté : attend votre réponse");
  expect(dialog.querySelector(".hold-agent-badge.is-ask")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Plus tard" })).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Refuser" }));
  expect(dialog.textContent).toContain("le demande.");
});

/** One name for one agent: the sentence says the logo's name (pilot-lead, 2026-12-25). */
test("the sentence names the agent as its logo does, its number too", () => {
  const face = { harness: "claude", nth: null, display: "Claude Code", connected: true } as const;
  const { rerender } = render(<AgentApproval approval={approval} items={items} face={face} />);
  const asker = () => document.querySelector(".hold-agents-asker")!.textContent;
  expect(asker()).toBe("Claude Code");
  rerender(<AgentApproval approval={approval} items={items} face={{ ...face, nth: 2 }} />);
  expect(asker()).toBe("Claude Code 2");
});

test("without a known agent the window has no logo, and the rest", () => {
  show();
  expect(screen.getByRole("alertdialog").querySelector(".hold-agent-logo")).toBeNull();
  // (the name the agent gave, as it came)
  expect(document.querySelector(".hold-agents-asker")!.textContent).toBe("claude-code");
});
