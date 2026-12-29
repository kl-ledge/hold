/**
 * Vitest setup: jsdom has no `matchMedia`, which the window root asks for to follow
 * the system theme. A dark system, never changing, stands in; a test that needs another
 * stubs its own.
 *
 * It also stamps its events with `Date.now()`, when a browser counts from the page's start as `performance.now()` does.
 *
 * Nor does it play media: its `play()` returns nothing, when a browser's returns a promise, which the clips of « Quoi de neuf »
 * wait for. A player that starts at once stands in; a test that looks at the playing stubs its own.
 *
 * The views' tests look at what each gesture sends, at once: there an intent does not wait for the answer to the one before it.
 * What needs the real order takes it back (`vi.unmock`, `lib/intentOrder.test.tsx`).
 */
import { vi } from "vitest";

vi.mock("./lib/intentOrder", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  return {
    intent: (command: string, ...args: [Record<string, unknown>?]) => invoke(command, ...args),
    afterIntents: (then: () => void) => then(),
  };
});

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
if (typeof window !== "undefined") {
  Object.defineProperty(window.Event.prototype, "timeStamp", { configurable: true, get: () => performance.now() });
}
if (typeof HTMLMediaElement !== "undefined") {
  HTMLMediaElement.prototype.play = () => Promise.resolve();
  HTMLMediaElement.prototype.pause = () => {};
}
