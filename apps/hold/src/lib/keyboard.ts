/**
 * The keyboard: a key pressed anywhere in the window becomes an action of the key table the
 * snapshot carries (`keymap`), and the WebView never gets to do its own thing with it (F5,
 * Ctrl F, Ctrl P, Ctrl R, Ctrl + and −, the arrows scrolling the list, the native context
 * menu, the middle button's scroll). Ctrl wheel zoom is WebView2's `IsZoomControlEnabled`, off
 * in Rust (`window.rs`): no wheel listener here, which would take scrolling off the compositor.
 *
 * The matching mirrors `match_key` in `crates/hold-core/src/keymap.rs`, whose module
 * documentation gives the rules: digits and the keypad's + - * / by their physical key (`code`),
 * other keys by what they type (`key`, letters without case), and with AltGr a typed character
 * drops Alt.
 */

import type { Action, KeyBinding } from "./snapshot";

/** A key press, with the fields of `KeyboardEvent` the matching reads (`KeyPress` in Rust). */
export interface KeyPress {
  /** `KeyboardEvent.key`: the key's name or the character typed. */
  key: string;
  /** `KeyboardEvent.code`: the key's place on the keyboard. */
  code: string;
  /** `ctrlKey`. */
  ctrl: boolean;
  /** `altKey`. */
  alt: boolean;
  /** `shiftKey`. */
  shift: boolean;
  /** `getModifierState("AltGraph")`. */
  altGraph: boolean;
}

/**
 * The number of characters of `text`, by code point, as Rust's `chars().count()`.
 * @param text - A `KeyboardEvent.key`.
 * @returns How many characters it has.
 */
const charCount = (text: string) => [...text].length;

/** The keypad's + - * /, matched by `code`: the main keyboard's characters are not them. */
const KEYPAD_KEYS: readonly string[] = ["NumpadAdd", "NumpadSubtract", "NumpadMultiply", "NumpadDivide"];

/**
 * Whether the combination `keys` matches `press`.
 * @param keys - `Ctrl+Shift+F3`, `Alt+Digit1`, `Ctrl+\\`.
 * @param press - The key pressed.
 * @param alt - Whether Alt counts as held (not when it only comes with AltGr).
 * @returns `true` when it matches.
 */
function matches(keys: string, press: KeyPress, alt: boolean): boolean {
  let parts = keys.split("+");
  let token: string;
  // `Ctrl++` would bind the + key
  if (keys.endsWith("++")) {
    parts = parts.slice(0, -2);
    token = "+";
  } else {
    token = parts.pop() ?? "";
  }
  const has = (m: string) => parts.includes(m);
  if (has("Ctrl") !== press.ctrl || has("Alt") !== alt || has("Shift") !== press.shift) return false;
  const digit = /^Digit([0-9])$/.exec(token);
  if (digit) return press.code === token || (press.code === `Numpad${digit[1]}` && press.key === digit[1]);
  if (KEYPAD_KEYS.includes(token)) return press.code === token;
  if (token === "Space") return press.key === " ";
  if (charCount(token) === 1) return press.key.toUpperCase() === token.toUpperCase();
  return press.key === token;
}

/**
 * What `press` does with `keymap`, by the rules of `match_key` in Rust.
 * @param keymap - The key table of the snapshot.
 * @param press - The key pressed.
 * @returns The action, or `null` when the key is not bound.
 */
export function matchKey(keymap: readonly KeyBinding[], press: KeyPress): Action | null {
  const typed = charCount(press.key) === 1;
  const alt = press.alt && !(press.altGraph && typed);
  return keymap.find((b) => matches(b.keys, press, alt))?.action ?? null;
}

/**
 * The press a keyboard event stands for.
 * @param event - A `keydown`.
 * @returns Its key, code and modifiers.
 */
export function pressOf(event: KeyboardEvent): KeyPress {
  return {
    key: event.key,
    code: event.code,
    ctrl: event.ctrlKey,
    alt: event.altKey,
    shift: event.shiftKey,
    altGraph: typeof event.getModifierState === "function" && event.getModifierState("AltGraph"),
  };
}

/** Keys a text field keeps with Ctrl: select all, copy, paste, cut, undo, redo, move by word. */
const FIELD_CTRL_KEYS = new Set(["a", "c", "v", "x", "z", "y", "ArrowLeft", "ArrowRight", "Backspace", "Delete", "Home", "End", "Insert"]);

/**
 * Whether a key pressed in a text field is one of the WebView's own (F5, Ctrl P, Ctrl F…),
 * which the field must not let through either; editing keys are the field's.
 * @param press - The key pressed.
 * @returns `true` when the WebView would act on it.
 */
function webViewKeyInField(press: KeyPress): boolean {
  if (/^F[0-9]+$/.test(press.key)) return true;
  if (press.ctrl && !press.altGraph) return !FIELD_CTRL_KEYS.has(press.key.length === 1 ? press.key.toLowerCase() : press.key);
  // Alt alone and Alt + a key: the WebView's menu keys; AltGr types characters
  return press.alt && !press.altGraph && press.key !== "Alt";
}

/**
 * Whether `target` is a text field: its keys are its own (Backspace deletes, it does not go up).
 * @param target - Where the key was pressed.
 * @returns `true` for an input or a text area.
 */
function isField(target: EventTarget | null): boolean {
  return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
}

/**
 * What a `keydown` does: in a text field, the field's editing keys work and the WebView's are
 * swallowed; in a menu or a dialog, it handles its keys; anywhere else every key is swallowed but Tab
 * (the focus moves), and a key of the table runs its action.
 * @param event - The `keydown`.
 * @param keymap - The key table of the snapshot.
 * @param run - Runs an action.
 */
export function handleKey(event: KeyboardEvent, keymap: readonly KeyBinding[], run: (action: Action) => void): void {
  if (event.isComposing) return;
  const press = pressOf(event);
  if (isField(event.target)) {
    if (webViewKeyInField(press)) event.preventDefault();
    return;
  }
  if (event.target instanceof Element && event.target.closest('[role="menu"], [role="dialog"]')) return;
  const action = matchKey(keymap, press);
  if (action === null && press.key === "Tab" && !press.ctrl && !press.alt) return;
  event.preventDefault();
  if (action !== null) run(action);
}

/**
 * Listens to the window's keys, and swallows the native context menu and the middle button's
 * scroll. Shift let go is told to `released`: it ends a run of Shift ↑ ↓.
 * @param target - The window.
 * @param current - The key table, the action runner and what to do when Shift is let go, of the moment.
 * @returns A function that stops listening.
 */
export function installKeyboard(
  target: Window,
  current: () => { keymap: readonly KeyBinding[]; run: (action: Action) => void; released?: () => void },
): () => void {
  const onKey = (event: KeyboardEvent) => {
    const { keymap, run } = current();
    handleKey(event, keymap, run);
  };
  const onKeyUp = (event: KeyboardEvent) => {
    if (event.key === "Shift") current().released?.();
  };
  const onMenu = (event: MouseEvent) => event.preventDefault();
  const onDown = (event: MouseEvent) => {
    if (event.button === 1) event.preventDefault();
  };
  target.addEventListener("keydown", onKey);
  target.addEventListener("keyup", onKeyUp);
  target.addEventListener("contextmenu", onMenu);
  target.addEventListener("mousedown", onDown);
  return () => {
    target.removeEventListener("keydown", onKey);
    target.removeEventListener("keyup", onKeyUp);
    target.removeEventListener("contextmenu", onMenu);
    target.removeEventListener("mousedown", onDown);
  };
}
