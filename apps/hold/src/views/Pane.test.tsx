// @vitest-environment jsdom
import { cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { PaneView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { Pane } = await import("./Pane");

const pane = fixture.panes[0] as PaneView;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue({ generation: pane.tab.generation, start: 0, rows: [] });
});
afterEach(cleanup);

const section = (split: boolean, active: boolean) =>
  render(<Pane pane={pane} active={active} split={split} act={() => {}} onLayout={() => {}} steer={{ current: 0 }} />).container.querySelector(
    "section",
  ) as HTMLElement;

test("a single pane has no coral edge; in two panes the active one has it", () => {
  expect(section(false, true).classList.contains("is-active")).toBe(false);
  cleanup();
  expect(section(true, true).classList.contains("is-active")).toBe(true);
  cleanup();
  expect(section(true, false).classList.contains("is-active")).toBe(false);
});
