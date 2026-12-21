// @vitest-environment jsdom
import { cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import rows from "../../../crates/hold-core/tests/fixtures/rows.json";
import fixture from "../../../crates/hold-core/tests/fixtures/snapshot.json";

const answers: Record<string, unknown> = { get_snapshot: fixture, rows };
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

test("the window shows the snapshot: drives, tabs, path, rows, alert and summary", async () => {
  const { container, getByText, getByTitle, getByRole } = render(<App />);
  await waitFor(() => expect(getByTitle("Système (C:)")).toBeTruthy());
  expect(container.querySelector(".hold-titlebar-path")?.textContent).toBe("D:\\Projets\\berth");
  expect([...container.querySelectorAll('[role="tab"]')].map((t) => t.textContent)).toEqual(["moi", "berth"]);
  expect(getByRole("alert").textContent).toBe("Accès refusé : D:\\System Volume Information");
  await waitFor(() => expect(getByText("README")).toBeTruthy());
  expect(getByText("1 dossier · 2 fichiers, 24,3 Ko")).toBeTruthy();
  expect(getByText("Nom ↑")).toBeTruthy();
});

test("a key of the table goes to Rust as an action", async () => {
  const { getByTitle } = render(<App />);
  await waitFor(() => expect(getByTitle("Système (C:)")).toBeTruthy());
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", cancelable: true }));
  expect(invoke).toHaveBeenCalledWith("act", { action: "down", pageRows: expect.any(Number), columns: 1 });
});
