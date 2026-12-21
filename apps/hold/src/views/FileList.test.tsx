// @vitest-environment jsdom
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { RowCache } from "../lib/rowCache";
import type { Row, TabView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { FileList, ROW_HEIGHT } = await import("./FileList");

const base = fixture.panes[0]!.tab as TabView;
const row = (n: number): Row => [`fichier-${n}`, "dat", "0 o", "21/12/2026 10:12", "file", null, 0];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

/** A cache that answers every page at once, generated. */
function instant() {
  return new RowCache(
    async (_tab, generation, start, count) => ({ generation, start, rows: Array.from({ length: count }, (_, n) => row(start + n)) }),
    () => {},
  );
}

test("100 000 rows put fewer than 100 rows in the DOM", async () => {
  const tab: TabView = { ...base, rowCount: 100_000, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  const { container } = render(<FileList tab={tab} cache={cache} onPageRows={() => {}} />);
  await act(async () => {});
  const options = container.querySelectorAll('[role="option"]');
  expect(options.length).toBeGreaterThan(0);
  expect(options.length).toBeLessThan(100);
  // the list is as tall as all its rows, so the scroll bar is right
  const body = container.querySelector(".hold-list-body") as HTMLElement;
  expect(body.style.height).toBe(`${100_000 * ROW_HEIGHT}px`);
});

test("a row not received yet is drawn empty, at its height and place", () => {
  const tab: TabView = { ...base, rowCount: 3, cursor: 0, generation: 9 };
  const cache = new RowCache(
    () => new Promise(() => {}),
    () => {},
  );
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  const { container } = render(<FileList tab={tab} cache={cache} onPageRows={() => {}} />);
  const options = [...container.querySelectorAll<HTMLElement>('[role="option"]')];
  expect(options).toHaveLength(3);
  expect(options[2]!.style.top).toBe(`${2 * ROW_HEIGHT}px`);
  expect(options[2]!.textContent).toBe("");
});

test("a click puts the cursor on the row drawn, with the generation it was drawn at", async () => {
  const tab: TabView = { ...base, rowCount: 4, cursor: 0, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  cache.ensure(0, 3);
  await act(async () => {});
  const { container } = render(<FileList tab={tab} cache={cache} onPageRows={() => {}} />);
  const third = container.querySelectorAll('[role="option"]')[2]!;
  expect(third.textContent).toContain("fichier-2");
  fireEvent.mouseDown(third, { button: 0 });
  expect(invoke).toHaveBeenCalledWith("cursor_to", { tab: tab.id, generation: 9, row: 2 });
  fireEvent.doubleClick(third);
  expect(invoke).toHaveBeenCalledWith("open_row", { tab: tab.id, generation: 9, row: 2 });
});

test("the cursor's row is marked selected", async () => {
  const tab: TabView = { ...base, rowCount: 4, cursor: 1, generation: 9 };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  const { container } = render(<FileList tab={tab} cache={cache} onPageRows={() => {}} />);
  const selected = [...container.querySelectorAll('[role="option"]')].map((o) => o.getAttribute("aria-selected"));
  expect(selected).toEqual(["false", "true", "false", "false"]);
});

test("an empty folder says so under ..", () => {
  const tab: TabView = { ...base, rowCount: 1, cursor: 0, generation: 9, empty: true };
  const cache = instant();
  cache.setList(`${tab.id}:${tab.path}`, tab.id, tab.generation, tab.rowCount);
  const { getByText } = render(<FileList tab={tab} cache={cache} onPageRows={() => {}} />);
  expect(getByText("Ce dossier est vide.")).toBeTruthy();
});
