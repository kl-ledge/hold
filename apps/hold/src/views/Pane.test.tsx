// @vitest-environment jsdom
import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { Copied, PaneView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { Pane } = await import("./Pane");

const pane = fixture.panes[0] as PaneView;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue({ generation: pane.tab.generation, start: 0, rows: [] });
});
afterEach(cleanup);

const section = (split: boolean, active: boolean, name = "Volet gauche") =>
  render(
    <Pane pane={pane} name={name} active={active} split={split} act={() => {}} onLayout={() => {}} steer={{ current: 0 }} />,
  ).container.querySelector("section") as HTMLElement;

test("a single pane has no coral edge; in two panes the active one has it", () => {
  expect(section(false, true).classList.contains("is-active")).toBe(false);
  cleanup();
  expect(section(true, true).classList.contains("is-active")).toBe(true);
  cleanup();
  expect(section(true, false).classList.contains("is-active")).toBe(false);
});

test("each pane is named for screen readers; the inactive one says so to the styles", () => {
  const left = section(true, true);
  expect(left.getAttribute("aria-label")).toBe("Volet gauche");
  expect(left.classList.contains("is-inactive")).toBe(false);
  cleanup();
  const right = section(true, false, "Volet droit");
  expect(right.getAttribute("aria-label")).toBe("Volet droit");
  expect(right.classList.contains("is-inactive")).toBe(true);
  cleanup();
  expect(section(false, true).classList.contains("is-inactive")).toBe(false);
});

test("a click in the inactive pane makes it active; in the active one it sends nothing", () => {
  const right = section(true, false, "Volet droit");
  invoke.mockClear();
  fireEvent.mouseDown(right.querySelector(".hold-pathline") as HTMLElement);
  expect(invoke).toHaveBeenCalledWith("tab_select", { tab: pane.tab.id });
  cleanup();
  const left = section(true, true);
  invoke.mockClear();
  fireEvent.mouseDown(left.querySelector(".hold-pathline") as HTMLElement);
  expect(invoke).not.toHaveBeenCalledWith("tab_select", expect.anything());
});

test("what was just copied lights up: its row in both views, the path line for the folder", () => {
  const lit = (what: Copied["what"], view: "details" | "icons" = "details") => {
    const { container } = render(
      <Pane
        pane={{ ...pane, tab: { ...pane.tab, view } }}
        active
        flash={{ seq: 1, tab: pane.tab.id, what }}
        act={() => {}}
        onLayout={() => {}}
        steer={{ current: 0 }}
      />,
    );
    const lights = [...container.querySelectorAll(".hold-copied")];
    const rows = [...container.querySelectorAll('[role="option"]')];
    const at = lights.map((l) => (l.closest(".hold-crumbs") ? "path" : rows.indexOf(l.parentElement!)));
    cleanup();
    return at;
  };
  expect(lit({ kind: "row", row: 1 })).toEqual([1]);
  expect(lit({ kind: "row", row: 1 }, "icons")).toEqual([1]);
  expect(lit({ kind: "folder" })).toEqual(["path"]);
});
