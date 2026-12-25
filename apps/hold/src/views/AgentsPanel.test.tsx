// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/agents.json";
import type { AgentOpView, AgentsView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { AgentsPanel } = await import("./AgentsPanel");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

/** The panel as Rust gives it: a line in each state. */
const all = fixture.conflict.agents as AgentsView;

const onClose = vi.fn();
beforeEach(() => onClose.mockReset());

/** Ctrl Maj J closes it. */
const closes = (e: KeyboardEvent) => e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "j";
const panelOf = (view: AgentsView, covered = false) => <AgentsPanel view={view} byKey covered={covered} closes={closes} onClose={onClose} />;

/** One agent with `op` over a finished rename. */
function one(op: Partial<AgentOpView>): AgentsView {
  const base = all.agents[0]!.ops.find((o) => o.state === "done")!;
  return { ...all, asking: 0, running: 0, agents: [{ name: "claude-code", connected: true, ops: [{ ...base, ...op }] }] };
}
const buttons = () =>
  within(screen.getAllByRole("group")[0]!)
    .queryAllByRole("button")
    .map((b) => b.textContent);
const press = (key: string, more = {}) => fireEvent.keyDown(document.activeElement ?? document.body, { key, ...more });

test("each agent has its section, and each line its title, state and detail", () => {
  render(panelOf(all));
  const panel = screen.getByRole("dialog", { name: "Agents" });
  expect(panel.querySelector(".hold-copies-title")!.textContent).toBe("Agents · 2 questions");
  const claude = screen.getByRole("region", { name: "claude-code" });
  expect(claude.querySelector(".hold-agents-who")!.textContent).toBe("claude-codeconnecté");
  expect(screen.getByRole("region", { name: "codex" }).textContent).toContain("déconnecté");
  const lines = within(claude).getAllByRole("group");
  expect(lines.map((l) => l.querySelector(".hold-copy-status")!.textContent)).toEqual([
    "attend votre réponse",
    "attend votre réponse",
    "62\u00a0%",
    "en attente",
    "fini",
    "refusé",
    "arrêté",
    "annulé",
    "erreurs",
    "fini",
  ]);
  expect(lines[7]!.textContent).toContain("les 12 fichiers sont revenus dans C:\\Scans");
  expect(within(claude).getAllByRole("progressbar")).toHaveLength(1);
  // what waits or works is on a card, what ended is not
  expect(lines.map((l) => l.classList.contains("hold-copy-card"))).toEqual([true, true, true, true, false, false, false, false, false, false]);
});

test("the buttons of each state", () => {
  const cases: [Partial<AgentOpView>, string[]][] = [
    [{ state: "approval", canShow: false, canUndo: false }, ["Répondre"]],
    [{ state: "asking", canShow: false, canUndo: false }, ["Répondre"]],
    [{ state: "running", canShow: true, canUndo: false }, ["Montrer", "Arrêter"]],
    [{ state: "waiting", canShow: false, canUndo: false }, ["Arrêter"]],
    [{ state: "done", canShow: true, canUndo: true }, ["Montrer", "Annuler"]],
    [{ state: "done", canShow: true, canUndo: false }, ["Montrer"]],
    [{ state: "undone", canShow: true, canUndo: false }, ["Montrer"]],
    [{ state: "refused", canShow: true, canUndo: false }, ["Montrer"]],
    [{ state: "stopped", canShow: true, canUndo: true }, ["Montrer", "Annuler"]],
    [{ state: "errors", canUndo: true, errors: [{ name: "a", message: "b", check: null }] }, ["Détails", "Montrer", "Annuler"]],
  ];
  for (const [op, expected] of cases) {
    render(panelOf(one(op)));
    expect(buttons(), op.state).toEqual(expected);
    cleanup();
  }
});

test("each button sends its command; « Montrer » closes the panel", () => {
  render(panelOf(all));
  const claude = screen.getByRole("region", { name: "claude-code" });
  const lines = within(claude).getAllByRole("group");
  const click = (line: number, name: string) => fireEvent.click(within(lines[line]!).getByRole("button", { name }));
  const id = (line: number) => all.agents[0]!.ops[line]!.id;
  click(0, "Répondre");
  expect(invoke).toHaveBeenLastCalledWith("agent_answer", { id: id(0) });
  click(2, "Arrêter");
  expect(invoke).toHaveBeenLastCalledWith("agent_stop", { id: id(2) });
  click(4, "Annuler");
  expect(invoke).toHaveBeenLastCalledWith("agent_undo", { id: id(4) });
  expect(onClose).not.toHaveBeenCalled();
  click(4, "Montrer");
  expect(invoke).toHaveBeenLastCalledWith("agent_show", { id: id(4) });
  expect(onClose).toHaveBeenCalledOnce();
});

test("« Détails » unfolds what was not done, and says how many more there are", () => {
  const errors = [{ name: "notes.db", message: "Accès refusé.", check: null }];
  render(panelOf(one({ state: "errors", errors, errorsMore: 2 })));
  expect(screen.queryByText("notes.db")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Détails", expanded: false }));
  expect(screen.getByRole("button", { name: "Détails", expanded: true })).toBeTruthy();
  expect(screen.getAllByRole("listitem").map((l) => l.textContent)).toEqual(["notes.db Accès refusé.", "et 2 autres"]);
});

test("an agent that did nothing yet has its sentence", () => {
  render(panelOf({ ...all, asking: 0, agents: [{ name: "codex", connected: true, ops: [] }] }));
  expect(screen.getByText("Rien pour l’instant. Ses copies, ses rangements et ses questions s’afficheront ici.")).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole("dialog"));
  press("Escape");
  expect(onClose).toHaveBeenCalledOnce();
});

test("the panel takes the keyboard on the first question; ↑ ↓ Début Fin go between the operations", () => {
  render(panelOf(all));
  const lines = screen.getAllByRole("group");
  expect(document.activeElement).toBe(lines[0]);
  expect(lines[0]!.classList.contains("is-cursor")).toBe(true);
  press("ArrowDown");
  expect(document.activeElement).toBe(lines[1]);
  press("End");
  expect(document.activeElement).toBe(lines.at(-1));
  press("ArrowDown");
  expect(document.activeElement).toBe(lines.at(-1));
  press("Home");
  expect(document.activeElement).toBe(lines[0]);
});

test("Entrée presses the line's first button, → ← reach the others", () => {
  render(panelOf(all));
  press("Enter");
  expect(invoke).toHaveBeenLastCalledWith("agent_answer", { id: all.agents[0]!.ops[0]!.id });
  press("ArrowDown");
  press("ArrowDown");
  press("ArrowRight");
  expect(document.activeElement!.textContent).toBe("Arrêter");
  press("ArrowRight");
  expect(document.activeElement!.textContent).toBe("Arrêter");
  press("ArrowLeft");
  expect(document.activeElement!.textContent).toBe("Montrer");
  // a key held down presses nothing
  invoke.mockClear();
  press("ArrowDown");
  press("Enter", { repeat: true });
  expect(invoke).not.toHaveBeenCalled();
});

test("Échap and the key that opened it close it; the panes' keys go nowhere", () => {
  const panes = vi.fn();
  window.addEventListener("keydown", panes);
  render(panelOf(all));
  press("Escape");
  press("J", { ctrlKey: true, shiftKey: true });
  expect(onClose).toHaveBeenCalledTimes(2);
  press("F8");
  press("Delete");
  (document.activeElement as HTMLElement).blur();
  press("F5");
  window.removeEventListener("keydown", panes);
  expect(panes).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog").contains(document.activeElement)).toBe(true);
  expect(invoke).not.toHaveBeenCalled();
});

test("Tab goes round the panel's buttons and never out of it", () => {
  render(panelOf(one({ state: "done", canShow: true, canUndo: true })));
  const seen = [1, 2, 3, 4].map(() => {
    press("Tab");
    return document.activeElement!.textContent;
  });
  expect(seen).toEqual(["Montrer", "Annuler", "", "Montrer"]);
  press("Tab", { shiftKey: true });
  expect(document.activeElement!.getAttribute("aria-label")).toBe("Réduire dans la barre de titre");
});

test("it closes when the person goes back to a pane, not when the window loses the front", () => {
  render(
    <>
      <div className="hold-body">
        <input aria-label="chemin" />
      </div>
      <button type="button">ailleurs</button>
      {panelOf(all)}
    </>,
  );
  fireEvent.blur(window);
  fireEvent.mouseDown(screen.getByRole("button", { name: "ailleurs" }));
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.mouseDown(document.querySelector(".hold-body")!);
  expect(onClose).toHaveBeenCalledTimes(1);
  screen.getByLabelText("chemin").focus();
  expect(onClose).toHaveBeenCalledTimes(2);
});

test("a window over it has the keyboard, which comes back to the same line", () => {
  const { rerender } = render(panelOf(all));
  press("ArrowDown");
  rerender(panelOf(all, true));
  (document.activeElement as HTMLElement).blur();
  rerender(panelOf(all, true));
  expect(document.activeElement).toBe(document.body);
  press("Escape");
  expect(onClose).not.toHaveBeenCalled();
  rerender(panelOf(all, false));
  expect(document.activeElement).toBe(screen.getAllByRole("group")[1]);
});

test("a button that goes leaves the keyboard on its line", () => {
  const { rerender } = render(panelOf(one({ state: "done", canUndo: true })));
  screen.getByRole("button", { name: "Annuler" }).focus();
  rerender(panelOf(one({ state: "undone", canUndo: false })));
  expect(document.activeElement).toBe(screen.getAllByRole("group")[0]);
});
