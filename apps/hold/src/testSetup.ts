/**
 * Vitest setup: jsdom has no `matchMedia`, which the window root asks for to follow
 * the system theme. A dark system, never changing, stands in; a test that needs another
 * stubs its own.
 */
if (typeof window !== "undefined" && typeof window.matchMedia !== "function") {
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
      onchange: null,
    }) as MediaQueryList;
}
