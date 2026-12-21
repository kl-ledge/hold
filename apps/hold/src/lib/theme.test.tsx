// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src/lib/theme.test.tsx at fde6d58, adapted for Hold.
// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { applyTheme, bootTheme, initialTheme, useRootTheme } from "./theme";
import type { ThemeChoice } from "./theme";

type Listener = () => void;

/** A controllable `prefers-color-scheme: light` media query. */
function mockMedia(light: boolean) {
  const listeners = new Set<Listener>();
  const query = {
    matches: light,
    addEventListener: (_: string, l: Listener) => listeners.add(l),
    removeEventListener: (_: string, l: Listener) => listeners.delete(l),
  };
  vi.stubGlobal("matchMedia", () => query);
  return {
    listeners,
    set(next: boolean) {
      query.matches = next;
      for (const l of [...listeners]) l();
    },
  };
}

const theme = () => document.documentElement.dataset.theme;

beforeEach(() => {
  delete document.documentElement.dataset.theme;
  window.history.replaceState({}, "", "/");
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

test("a forced dark theme holds while the system says light, and ignores later changes", () => {
  const media = mockMedia(true);
  applyTheme("dark");
  expect(theme()).toBe("dark");
  media.set(false);
  media.set(true);
  expect(theme()).toBe("dark");
  expect(media.listeners.size).toBe(0);
});

test("a forced light theme holds while the system says dark", () => {
  mockMedia(false);
  applyTheme("light");
  expect(theme()).toBe("light");
});

test("auto and undefined follow the system, and stop when asked", () => {
  const media = mockMedia(true);
  const stop = applyTheme("auto");
  expect(theme()).toBe("light");
  media.set(false);
  expect(theme()).toBe("dark");
  stop();
  media.set(true);
  expect(theme()).toBe("dark");
  applyTheme(undefined);
  expect(theme()).toBe("light");
});

test("the root follows a changed choice without remounting", () => {
  const media = mockMedia(true);
  function Root({ choice }: { choice: ThemeChoice | undefined }) {
    useRootTheme(choice);
    return <div data-testid="same" />;
  }
  const { rerender, getByTestId } = render(<Root choice="auto" />);
  const node = getByTestId("same");
  expect(theme()).toBe("light");
  rerender(<Root choice="dark" />);
  expect(theme()).toBe("dark");
  expect(getByTestId("same")).toBe(node);
  act(() => media.set(false));
  rerender(<Root choice="light" />);
  expect(theme()).toBe("light");
  rerender(<Root choice="auto" />);
  expect(theme()).toBe("dark");
  expect(media.listeners.size).toBe(1);
});

test("the bench's forced theme wins over the setting", () => {
  mockMedia(true);
  window.history.replaceState({}, "", "/?theme=dark");
  bootTheme();
  function Root() {
    useRootTheme("light");
    return null;
  }
  render(<Root />);
  expect(theme()).toBe("dark");
});

test("a window created under a forced theme is in it before any snapshot", () => {
  mockMedia(true);
  window.history.replaceState({}, "", "/?themeset=dark");
  function Root() {
    useRootTheme(undefined);
    return null;
  }
  render(<Root />);
  expect(theme()).toBe("dark");
  expect(initialTheme()).toBe("dark");
});

test("the snapshot's choice then wins over the URL's", () => {
  mockMedia(true);
  window.history.replaceState({}, "", "/?themeset=dark");
  function Root({ choice }: { choice: ThemeChoice | undefined }) {
    useRootTheme(choice);
    return null;
  }
  const { rerender } = render(<Root choice={undefined} />);
  expect(theme()).toBe("dark");
  rerender(<Root choice="light" />);
  expect(theme()).toBe("light");
});

test("a window booted under Auto keeps a theme forced later when Windows' theme changes", () => {
  const media = mockMedia(true);
  bootTheme();
  expect(theme()).toBe("light");
  function Root() {
    useRootTheme("dark");
    return null;
  }
  render(<Root />);
  expect(theme()).toBe("dark");
  act(() => media.set(false));
  act(() => media.set(true));
  expect(theme()).toBe("dark");
  expect(media.listeners.size).toBe(0);
});
