// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { TabView } from "../lib/snapshot";
import { READING_DELAY, Summary } from "./Summary";

const ready = fixture.panes[0]!.tab as TabView;
const reading: TabView = { ...ready, path: "D:\\Bench\\100k", listing: "reading", summary: "Lecture… 0 élément" };

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("a folder read in no time never shows « Lecture… »", () => {
  const { container, rerender } = render(<Summary tab={ready} />);
  expect(container.textContent).toBe(ready.summary);
  rerender(<Summary tab={reading} />);
  expect(container.textContent).toBe(ready.summary);
  act(() => vi.advanceTimersByTime(READING_DELAY / 2));
  rerender(<Summary tab={{ ...reading, listing: "ready", summary: "0 dossier · 3 fichiers, 3\u00a0o" }} />);
  expect(container.textContent).toBe("0 dossier · 3 fichiers, 3\u00a0o");
});

test("a longer listing says « Lecture… » after the delay, and counts", () => {
  const { container, rerender } = render(<Summary tab={ready} />);
  rerender(<Summary tab={reading} />);
  act(() => vi.advanceTimersByTime(READING_DELAY));
  expect(container.textContent).toBe("Lecture… 0 élément");
  rerender(<Summary tab={{ ...reading, summary: "Lecture… 41 200 éléments" }} />);
  expect(container.textContent).toBe("Lecture… 41 200 éléments");
});

test("drawn in the command line, the summary takes the class it is given, a folder's and a search's", () => {
  const { container, rerender } = render(<Summary tab={ready} className="hold-cmdline-status" />);
  expect(container.firstElementChild?.className).toBe("hold-cmdline-status");
  expect(container.textContent).toBe(ready.summary);
  const results = { ...ready, results: { status: "Recherche… 12 430 fichiers lus" } } as unknown as TabView;
  rerender(<Summary tab={results} className="hold-cmdline-status" />);
  expect(container.firstElementChild?.className).toBe("hold-cmdline-status");
  expect(container.textContent).toBe("Recherche… 12 430 fichiers lus");
  rerender(<Summary tab={ready} />);
  expect(container.firstElementChild?.className).toBe("hold-summary");
});

test("another tab never shows the tab left's summary", () => {
  const other: TabView = { ...reading, id: ready.id + 1, summary: "Lecture… 12 éléments" };
  const { container, rerender } = render(<Summary tab={ready} />);
  rerender(<Summary tab={other} />);
  expect(container.textContent).toBe("Lecture… 12 éléments");
  // back on the first tab, its new listing holds its own summary for the delay
  rerender(<Summary tab={{ ...ready, listing: "ready", summary: "2 dossiers" }} />);
  rerender(<Summary tab={{ ...reading, id: ready.id }} />);
  expect(container.textContent).toBe("2 dossiers");
});

test("in a Git repository the line starts with the branch, in full ink, a 0 left out; slow, it says so (decision 257)", () => {
  const branch = (ahead: number, behind: number) => ({ ...ready, git: { kind: "branch" as const, head: "main", ahead, behind } });
  const { container, rerender } = render(<Summary tab={branch(2, 1)} />);
  expect(container.textContent).toBe(`main · 2\u00a0↑ 1\u00a0↓ · ${ready.summary}`);
  expect(container.querySelector(".hold-git-branch")!.textContent).toBe("main");
  rerender(<Summary tab={branch(0, 0)} />);
  expect(container.textContent).toBe(`main · ${ready.summary}`);
  rerender(<Summary tab={branch(0, 3)} />);
  expect(container.textContent).toBe(`main · 3\u00a0↓ · ${ready.summary}`);
  rerender(<Summary tab={{ ...ready, git: { kind: "slow" } }} />);
  expect(container.textContent).toBe(`Git trop lent ici\u00a0: état non montré · ${ready.summary}`);
  rerender(<Summary tab={ready} />);
  expect(container.textContent).toBe(ready.summary);
});
