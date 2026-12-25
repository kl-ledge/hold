// @vitest-environment jsdom
import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { FLASH_MS, lights, useCopyFlash } from "./copyFlash";
import type { Copied, Snapshot } from "./snapshot";

const base = fixture as unknown as Snapshot;
const tab = base.panes[0]!.tab;
const copy = (seq: number): Copied => ({ seq, tab: tab.id, what: { kind: "row", row: 1 } });
/** The window once `copied`, its tab changed by `more`. */
const after = (copied: Copied | null, more: object = {}): Snapshot => ({
  ...base,
  panes: [{ ...base.panes[0]!, tab: { ...tab, ...more } }, ...base.panes.slice(1)],
  copied,
});
const flashes = (first: Snapshot | null) => renderHook(({ s }: { s: Snapshot | null }) => useCopyFlash(s), { initialProps: { s: first } });

beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("a copy lights up, then goes out; the next one lights up again", () => {
  const { result, rerender } = flashes(after(null));
  expect(result.current).toBeNull();
  rerender({ s: after(copy(1)) });
  expect(result.current?.seq).toBe(1);
  // (a snapshot that comes meanwhile does not put it out, nor make it last)
  act(() => void vi.advanceTimersByTime(FLASH_MS / 2));
  rerender({ s: after(copy(1), { cursor: 3 }) });
  expect(result.current?.seq).toBe(1);
  act(() => void vi.advanceTimersByTime(FLASH_MS / 2));
  expect(result.current).toBeNull();
  rerender({ s: after(copy(1), { cursor: 4 }) });
  expect(result.current).toBeNull();
  rerender({ s: after(copy(2)) });
  expect(result.current?.seq).toBe(2);
});

test("a copy made before the window's first snapshot does not light up", () => {
  const { result, rerender } = flashes(null);
  rerender({ s: after(copy(4)) });
  expect(result.current).toBeNull();
  rerender({ s: after(copy(5)) });
  expect(result.current?.seq).toBe(5);
});

test("another folder or other marks put it out", () => {
  for (const more of [{ path: "D:\\ailleurs" }, { marked: tab.marked + 1 }]) {
    const { result, rerender, unmount } = flashes(after(null));
    rerender({ s: after(copy(1)) });
    expect(result.current).not.toBeNull();
    rerender({ s: after(copy(1), more) });
    expect(result.current).toBeNull();
    unmount();
  }
});

test("the row copied lights up, or the marked ones; none for the folder", () => {
  const of = (what: Copied["what"]) => [0, 1, 2].map((row) => lights({ seq: 1, tab: tab.id, what }, row, row === 2));
  expect(of({ kind: "row", row: 1 })).toEqual([false, true, false]);
  expect(of({ kind: "marked" })).toEqual([false, false, true]);
  expect(of({ kind: "folder" })).toEqual([false, false, false]);
  expect(lights(null, 1, true)).toBe(false);
});
