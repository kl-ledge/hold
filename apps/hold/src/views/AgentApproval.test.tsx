// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/agents.json";
import type { ApprovalView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { AgentApproval } = await import("./AgentApproval");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const approval = fixture.delete.agents.approval as ApprovalView;
const paths = (fixture.delete.ops.question as unknown as { paths: string[] }).paths;
const show = () => render(<AgentApproval approval={approval} paths={paths} />);
const button = (name: string) => screen.getByRole("button", { name });
const press = (key: string, more = {}) => fireEvent.keyDown(document.activeElement!, { key, ...more });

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

test("one item has its own sentence", () => {
  render(<AgentApproval approval={{ ...approval, title: "Supprimer définitivement a.txt", items: ["D:\\a.txt"], more: 0 }} paths={["D:\\a.txt"]} />);
  expect(screen.getByRole("alertdialog").textContent).toContain("Il n’ira pas à la corbeille et ne pourra pas être récupéré.");
  expect(screen.queryByRole("button", { name: "Tout montrer" })).toBeNull();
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

/** Letters written from right to left must not move the folders and the name about. */
test("each name of a path keeps its place", () => {
  render(<AgentApproval approval={approval} paths={["D:\\צילום\\a.pdf"]} />);
  const item = screen.getByRole("listitem");
  expect(item.textContent).toBe("D:\\צילום\\a.pdf");
  expect([...item.querySelectorAll('bdi[dir="ltr"]')].map((b) => b.textContent)).toEqual(["D:", "צילום", "a.pdf"]);
});
