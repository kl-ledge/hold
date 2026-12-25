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
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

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
  return {
    ...all,
    asking: 0,
    running: 0,
    agents: [
      {
        name: "claude-code",
        client: "claude-code",
        harness: "claude",
        nth: null,
        display: "Claude Code",
        connected: true,
        ops: [{ ...base, ...op }],
      },
    ],
  };
}
const buttons = () =>
  within(screen.getAllByRole("group")[0]!)
    .queryAllByRole("button")
    .map((b) => b.textContent);
const press = (key: string, more = {}) => fireEvent.keyDown(document.activeElement ?? document.body, { key, ...more });

test("each agent has its section, and each line its title, state and detail", () => {
  render(panelOf(all));
  const panel = screen.getByRole("dialog", { name: "Agents" });
  expect(panel.querySelector(".hold-copies-title")!.textContent).toBe("Agents · 2 demandes");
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
  vi.useFakeTimers();
  render(panelOf(all));
  vi.advanceTimersByTime(600);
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
  render(
    panelOf({
      ...all,
      asking: 0,
      agents: [{ name: "codex", client: "codex", harness: "codex", nth: null, display: "Codex", connected: true, ops: [] }],
    }),
  );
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

// ---- a line that moves under the pointer --------------------------------------------------------

/** Lays the buttons out as `places` says, by the line's title then the button's word; the others are nowhere. */
function layOut(places: Record<string, [number, number]>) {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const line = this.closest("[data-op]")?.querySelector(".hold-copy-title")?.textContent;
    const [x, y] = places[`${line} ${this.textContent}`] ?? [900, 900];
    return new DOMRect(x, y, 80, 28);
  });
}
/** One agent with these lines. */
const lines = (...ops: Partial<AgentOpView>[]): AgentsView => {
  const base = one({}).agents[0]!.ops[0]!;
  const row = (op: Partial<AgentOpView>, id: number) => ({ ...base, id, canUndo: false, ...op });
  return {
    ...one({}),
    agents: [
      { name: "claude-code", client: "claude-code", harness: "claude", nth: null, display: "Claude Code", connected: true, ops: ops.map(row) },
    ],
  };
};
const waiting = (title: string): Partial<AgentOpView> => ({ id: 7, title, state: "waiting", canShow: false });
const running = (title: string): Partial<AgentOpView> => ({ id: 7, title, state: "running", percent: 1, canShow: true });
const named = (title: string, label: string) =>
  within(screen.getAllByRole("group").find((l) => l.querySelector(".hold-copy-title")!.textContent === title)!).getByRole("button", { name: label });
/** A click of the mouse at `x`, `y`, on what is there now. */
const clickAt = (button: HTMLElement, x: number, y: number, detail = 1) => fireEvent.click(button, { clientX: x, clientY: y, detail });

test("a click aimed at « Montrer » is not « Annuler » of the line that took its place", () => {
  vi.useFakeTimers();
  const copied = { title: "a", canUndo: true };
  const shown = { title: "b" };
  layOut({ "a Montrer": [100, 100], "a Annuler": [180, 100], "b Montrer": [180, 160] });
  const { rerender } = render(panelOf(lines(copied, shown)));
  vi.advanceTimersByTime(600);
  // a line comes over them: « Annuler » is now where « Montrer » was
  layOut({ "n Arrêter": [40, 100], "a Montrer": [100, 160], "a Annuler": [180, 160], "b Montrer": [180, 220] });
  rerender(panelOf(lines(copied, shown, waiting("n"))));
  vi.advanceTimersByTime(300);
  clickAt(named("a", "Annuler"), 200, 170);
  expect(invoke).not.toHaveBeenCalled();
  vi.advanceTimersByTime(300);
  clickAt(named("a", "Annuler"), 200, 170);
  expect(invoke).toHaveBeenCalledWith("agent_undo", { id: 0 });
});

test("« Arrêter » that comes where another button was waits, and one that hardly moves does not", () => {
  vi.useFakeTimers();
  layOut({ "n Arrêter": [40, 100] });
  const { rerender } = render(panelOf(lines(waiting("n"))));
  clickAt(named("n", "Arrêter"), 60, 110);
  expect(invoke).not.toHaveBeenCalled();
  vi.advanceTimersByTime(600);
  layOut({ "n Montrer": [40, 100], "n Arrêter": [128, 100] });
  rerender(panelOf(lines(running("n"))));
  vi.advanceTimersByTime(100);
  clickAt(named("n", "Arrêter"), 150, 110);
  expect(invoke).not.toHaveBeenCalled();
  vi.advanceTimersByTime(600);
  // its detail takes a second line: « Arrêter » is still under the pointer
  layOut({ "n Montrer": [40, 110], "n Arrêter": [128, 110] });
  rerender(panelOf(lines({ ...running("n"), percent: 2 })));
  clickAt(named("n", "Arrêter"), 150, 120);
  expect(invoke).toHaveBeenCalledWith("agent_stop", { id: 7 });
});

test("a second click on « Refuser » is not for the line behind the window", () => {
  vi.useFakeTimers();
  layOut({ "a Annuler": [180, 100] });
  const view = lines({ title: "a", canUndo: true });
  const { rerender } = render(panelOf(view));
  vi.advanceTimersByTime(600);
  rerender(panelOf(view, true));
  vi.advanceTimersByTime(2000);
  rerender(panelOf(view));
  vi.advanceTimersByTime(300);
  clickAt(named("a", "Annuler"), 200, 110);
  expect(invoke).not.toHaveBeenCalled();
});

test("Entrée on a line whose first button just became « Arrêter » does nothing; on the button itself, it does", () => {
  vi.useFakeTimers();
  layOut({ "n Arrêter": [40, 100], "a Montrer": [100, 160] });
  const { rerender } = render(panelOf(lines({ title: "a" })));
  vi.advanceTimersByTime(600);
  rerender(panelOf(lines(waiting("n"))));
  press("Enter");
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.keyUp(document.body, { key: "Enter" });
  vi.advanceTimersByTime(600);
  // the line moves, the button keeps the keyboard
  named("n", "Arrêter").focus();
  layOut({ "n Arrêter": [40, 300] });
  rerender(panelOf(lines(waiting("n"))));
  fireEvent.click(named("n", "Arrêter"), { detail: 0 });
  expect(invoke).toHaveBeenCalledWith("agent_stop", { id: 7 });
});

/** The mouse's press and release on `button`, the `detail`th in a row. */
const pressAt = (button: HTMLElement, x: number, y: number, detail: number) => {
  fireEvent(button, new MouseEvent("pointerdown", { bubbles: true }));
  fireEvent(button, new MouseEvent("pointerup", { bubbles: true }));
  clickAt(button, x, y, detail);
};

test("« Arrêter » clicked again and again in a hurry stops the operation, once", () => {
  vi.useFakeTimers();
  layOut({ "n Arrêter": [40, 100] });
  render(panelOf(lines(waiting("n"))));
  vi.advanceTimersToNextFrame();
  for (const [detail, wait] of [
    [1, 250],
    [2, 300],
    [3, 200],
    [4, 0],
  ] as const) {
    pressAt(named("n", "Arrêter"), 60, 110, detail);
    vi.advanceTimersByTime(wait);
  }
  expect(invoke.mock.calls).toEqual([["agent_stop", { id: 7 }]]);
});

test("the same hurry on « Montrer » never reaches « Annuler » or « Arrêter » of the line that takes its place", () => {
  vi.useFakeTimers();
  for (const [label, taking] of [
    ["Annuler", { title: "n", id: 7, canUndo: true }],
    ["Arrêter", waiting("n")],
  ] as const) {
    layOut({ "a Montrer": [100, 100] });
    const { rerender, unmount } = render(panelOf(lines({ title: "a" })));
    vi.advanceTimersByTime(600);
    pressAt(named("a", "Montrer"), 120, 110, 1);
    invoke.mockClear();
    layOut({ "a Montrer": [100, 160], [`n ${label}`]: [100, 100] });
    rerender(panelOf(lines({ title: "a" }, taking)));
    vi.advanceTimersByTime(250);
    pressAt(named("n", label), 120, 110, 2);
    expect(invoke, label).not.toHaveBeenCalled();
    unmount();
    // (the page was busy: the second press, on the other line, comes after the 500 ms)
    layOut({ "a Montrer": [100, 100], [`n ${label}`]: [100, 160] });
    render(panelOf(lines({ title: "a" }, taking)));
    vi.advanceTimersByTime(600);
    pressAt(named("a", "Montrer"), 120, 110, 1);
    invoke.mockClear();
    pressAt(named("n", label), 120, 170, 2);
    expect(invoke, label).not.toHaveBeenCalled();
    cleanup();
  }
});

test("« Annuler » clicked again and again undoes once, and not the line that moves up", () => {
  vi.useFakeTimers();
  const [a, b] = [
    { title: "a", canUndo: true },
    { title: "b", canUndo: true },
  ];
  layOut({ "a Annuler": [180, 100], "b Annuler": [180, 160] });
  const { rerender } = render(panelOf(lines(a, b)));
  vi.advanceTimersByTime(600);
  pressAt(named("a", "Annuler"), 200, 110, 1);
  pressAt(named("a", "Annuler"), 200, 110, 2);
  layOut({ "b Annuler": [180, 100] });
  rerender(panelOf(lines({ title: "a" }, b)));
  for (const detail of [3, 4, 5]) {
    vi.advanceTimersByTime(250);
    pressAt(named("b", "Annuler"), 200, 110, detail);
  }
  expect(invoke.mock.calls).toEqual([["agent_undo", { id: 0 }]]);
});
