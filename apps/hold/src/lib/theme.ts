// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src/lib/theme.ts at fde6d58, adapted for Hold.
import { useLayoutEffect } from "react";

/** The Theme setting: forced light or dark, or Windows' own. The setting arrives with Paramètres (lot 6). */
export type ThemeChoice = "light" | "dark" | "auto";

/**
 * Puts Hold's theme on the document root, where the tokens key off `data-theme`:
 * light or dark as chosen, or, for Auto or no choice yet, Windows' (through `prefers-color-scheme`),
 * followed as it changes. Windows' own theme is never touched.
 * @param choice - The Theme setting, or `undefined` while there is none.
 * @returns A function that stops following the system (a no-op for a forced theme).
 */
export function applyTheme(choice: ThemeChoice | undefined): () => void {
  const root = document.documentElement;
  if (choice === "light" || choice === "dark") {
    root.dataset.theme = choice;
    return () => {};
  }
  const query = window.matchMedia("(prefers-color-scheme: light)");
  const apply = () => {
    root.dataset.theme = query.matches ? "light" : "dark";
  };
  apply();
  query.addEventListener("change", apply);
  return () => query.removeEventListener("change", apply);
}

/**
 * A theme the window's URL forces.
 * @param key - `theme` (forced for screenshots and the bench, wins over everything) or
 * `themeset` (the Theme setting as Rust read it when it created the window, so that the
 * first paint is right before any snapshot).
 * @returns `"light"` or `"dark"`, else `undefined`.
 */
function forcedBy(key: "theme" | "themeset"): "light" | "dark" | undefined {
  const value = new URLSearchParams(window.location.search).get(key);
  return value === "dark" || value === "light" ? value : undefined;
}

/**
 * The theme the window's URL says the Theme setting forced when Rust created it.
 * @returns `"light"` or `"dark"`, else `undefined` (Auto: follow the system).
 */
export function initialTheme(): "light" | "dark" | undefined {
  return forcedBy("themeset");
}

/**
 * Puts the theme on the root at boot, before React mounts. A theme the URL forces is
 * written as is; under Auto the system's theme of the moment is written once, without
 * following it: the root's `useRootTheme` subscribes before the first paint.
 */
export function bootTheme(): void {
  applyTheme(forcedBy("theme") ?? initialTheme())();
}

/**
 * Keeps the window's root in the theme the setting asks for, the same root across
 * changes, so that no view remounts. A theme forced by the `theme` URL parameter wins.
 * @param choice - The Theme setting, or `undefined` while there is none.
 */
export function useRootTheme(choice: ThemeChoice | undefined): void {
  // Before the paint: a window whose theme differs from Windows' never shows one frame in it.
  useLayoutEffect(() => {
    if (forcedBy("theme")) return;
    return applyTheme(choice ?? initialTheme());
  }, [choice]);
}
