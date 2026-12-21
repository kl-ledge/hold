// @vitest-environment jsdom
import { act, cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import rows from "../../../crates/hold-core/tests/fixtures/rows.json";
import fixture from "../../../crates/hold-core/tests/fixtures/snapshot.json";

const answers: Record<string, unknown> = { get_snapshot: fixture, rows };
/** The fixture in two panes: the right one a copy of the left, on another tab id. */
const split = (): unknown => {
  const right = structuredClone(fixture.panes[0]!);
  right.tab.id = 9;
  right.tabs = [{ id: 9, title: "berth", locked: false }];
  right.activeTab = 0;
  return { ...fixture, split: true, panes: [fixture.panes[0], right], activePane: 0 };
};
const invoke = vi.fn(async (command: string, args?: unknown) => (args === null ? undefined : answers[command]));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string, args: unknown) => invoke(command, args) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));
const { App } = await import("./App");

afterEach(cleanup);

test("the window's root renders its title bar", () => {
  const { container } = render(<App />);
  expect(container.querySelector("header")).not.toBeNull();
});

test("the window shows the snapshot: tabs, path, rows, alert and summary; no sidebar", async () => {
  const { container, getByText, getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  expect(queryByRole("navigation", { name: "Lecteurs" })).toBeNull();
  expect(container.querySelector(".hold-titlebar-path")?.textContent).toBe("D:\\Projets\\berth");
  expect([...container.querySelectorAll('[role="tab"]')].map((t) => t.textContent)).toEqual(["moi", "berth"]);
  expect(getByRole("alert").textContent).toBe("Accès refusé : D:\\System Volume Information");
  await waitFor(() => expect(getByText("README")).toBeTruthy());
  expect(getByText("1 dossier · 2 fichiers, 24,3 Ko")).toBeTruthy();
  expect(getByText("Nom ↑")).toBeTruthy();
});

test("a key of the table goes to Rust as an action", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", cancelable: true }));
  expect(invoke).toHaveBeenCalledWith("act", { action: "down", pageRows: expect.any(Number), columns: 1 });
});

test("Alt F1 and Alt F2 open the drives popup of the only pane, on its drive; Échap closes it", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  for (const key of ["F1", "F2"]) {
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key, code: key, altKey: true, cancelable: true }));
    });
    const menu = getByRole("menu", { name: "Lecteurs, Volet gauche" });
    expect(document.activeElement?.textContent).toContain("Disque local");
    expect(getByRole("button", { name: "D:" }).getAttribute("aria-expanded")).toBe("true");
    act(() => {
      menu.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(queryByRole("menu")).toBeNull();
  }
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
});

test("two panes: named left and right, Alt F2 opens the right one's drives, « Deux volets » pressed", async () => {
  answers.get_snapshot = split();
  try {
    const { getByRole, getAllByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Volet droit" })).toBeTruthy());
    expect(getByRole("region", { name: "Volet gauche" }).classList.contains("is-active")).toBe(true);
    expect(getByRole("button", { name: "Deux volets" }).getAttribute("aria-pressed")).toBe("true");
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "F2", code: "F2", altKey: true, cancelable: true }));
    });
    expect(getByRole("menu", { name: "Lecteurs, Volet droit" })).toBeTruthy();
    expect(getAllByRole("menu")).toHaveLength(1);
    invoke.mockClear();
    act(() => {
      getByRole("button", { name: "Deux volets" }).click();
    });
    expect(invoke).toHaveBeenCalledWith("act", { action: "twoPanes", pageRows: expect.any(Number), columns: 1 });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Num+ opens « Marquer » on the active tab, Num- « Démarquer »; the state is not asked", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "+", code: "NumpadAdd", cancelable: true }));
  });
  const field = getByRole("textbox", { name: "Marquer" });
  expect(document.activeElement).toBe(field);
  act(() => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  });
  expect(queryByRole("dialog")).toBeNull();
  expect(invoke).toHaveBeenCalledWith("mark_mask", { tab: fixture.panes[0]!.tab.id, mask: "*.*", mark: true });
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "-", code: "NumpadSubtract", cancelable: true }));
  });
  expect(getByRole("dialog", { name: "Démarquer" })).toBeTruthy();
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
});

test("letting Shift go tells Rust the run of Shift ↑ ↓ is over", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  window.dispatchEvent(new KeyboardEvent("keyup", { key: "Shift", code: "ShiftLeft" }));
  expect(invoke).toHaveBeenCalledWith("end_mark_run", undefined);
});
