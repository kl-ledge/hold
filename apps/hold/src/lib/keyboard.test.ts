// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { handleKey, installKeyboard, matchKey, type KeyPress } from "./keyboard";
import type { Action, KeyBinding } from "./snapshot";

const keymap = fixture.keymap as KeyBinding[];

/** A press: `key` and `code` as `KeyboardEvent` gives them, then the modifiers. */
function press(key: string, code: string, mods: Partial<Omit<KeyPress, "key" | "code">> = {}): KeyPress {
  return { key, code, ctrl: false, alt: false, shift: false, altGraph: false, ...mods };
}

// The cases of `match_key` in crates/hold-core/src/keymap.rs: the view gives the same answers.
test("digits match by their physical key, as in Rust", () => {
  expect(matchKey(keymap, press("1", "Digit1", { alt: true }))).toEqual({ tabGo: 1 });
  // AZERTY: Alt and the « & » key
  expect(matchKey(keymap, press("&", "Digit1", { alt: true }))).toEqual({ tabGo: 1 });
  expect(matchKey(keymap, press("ç", "Digit9", { alt: true }))).toEqual({ tabGo: 9 });
  expect(matchKey(keymap, press("4", "Numpad4", { alt: true }))).toEqual({ tabGo: 4 });
  expect(matchKey(keymap, press("End", "Numpad1", { alt: true }))).toBeNull();
  expect(matchKey(keymap, press("End", "Numpad1"))).toBe("last");
  expect(matchKey(keymap, press("1", "Digit1"))).toBeNull();
});

test("Ctrl \\ is Ctrl AltGr 8 on AZERTY, and AltGr never makes Alt", () => {
  expect(matchKey(keymap, press("\\", "Backslash", { ctrl: true }))).toBe("driveRoot");
  expect(matchKey(keymap, press("\\", "Digit8", { ctrl: true, alt: true, altGraph: true }))).toBe("driveRoot");
  expect(matchKey(keymap, press("€", "KeyE", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
  expect(matchKey(keymap, press("~", "Digit2", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
});

test("AltGr ← is not Alt ←: a key that types nothing keeps every modifier", () => {
  // Windows: AltGr is Ctrl and Alt, so AltGr ← is Ctrl Alt ←, which is not bound
  expect(matchKey(keymap, press("ArrowLeft", "ArrowLeft", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
  // AltGr held, Alt kept: a named key never drops Alt, only a typed character does
  expect(matchKey(keymap, press("ArrowLeft", "ArrowLeft", { alt: true, altGraph: true }))).toBe("back");
});

test("letters follow the layout and named keys their name", () => {
  expect(matchKey(keymap, press("w", "KeyZ", { ctrl: true }))).toBe("tabClose");
  expect(matchKey(keymap, press("z", "KeyW", { ctrl: true }))).toBeNull();
  expect(matchKey(keymap, press("W", "KeyZ", { ctrl: true, shift: true }))).toBe("tabCloseOthers");
  expect(matchKey(keymap, press("F3", "F3", { ctrl: true, shift: true }))).toBe("sortReverse");
  expect(matchKey(keymap, press("ArrowLeft", "ArrowLeft", { alt: true }))).toBe("back");
  expect(matchKey(keymap, press("Tab", "Tab", { ctrl: true, shift: true }))).toBe("tabPrev");
  expect(matchKey(keymap, press("F5", "F5"))).toBeNull();
});

/** Dispatches a keydown on `target` and returns the event and what `handleKey` ran. */
function keydown(init: KeyboardEventInit, target: EventTarget = document.body, altGraph = false) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  if (altGraph) Object.defineProperty(event, "getModifierState", { value: (m: string) => m === "AltGraph" });
  Object.defineProperty(event, "target", { value: target });
  const ran: Action[] = [];
  handleKey(event, keymap, (action) => ran.push(action));
  return { event, ran };
}

test("Alt 1 goes to tab 1 and Ctrl Shift F3 reverses the sort", () => {
  const alt1 = keydown({ key: "1", code: "Digit1", altKey: true });
  expect(alt1.ran).toEqual([{ tabGo: 1 }]);
  expect(alt1.event.defaultPrevented).toBe(true);
  expect(keydown({ key: "F3", code: "F3", ctrlKey: true, shiftKey: true }).ran).toEqual(["sortReverse"]);
});

test("AZERTY: Alt & is Alt 1, Ctrl AltGr 8 the drive's root, € nothing", () => {
  expect(keydown({ key: "&", code: "Digit1", altKey: true }).ran).toEqual([{ tabGo: 1 }]);
  expect(keydown({ key: "\\", code: "Digit8", ctrlKey: true, altKey: true }, document.body, true).ran).toEqual(["driveRoot"]);
  expect(keydown({ key: "€", code: "KeyE", ctrlKey: true, altKey: true }, document.body, true).ran).toEqual([]);
});

test("the WebView's own keys are swallowed and do nothing", () => {
  for (const init of [
    { key: "F5", code: "F5" },
    { key: "f", code: "KeyF", ctrlKey: true },
    { key: "p", code: "KeyP", ctrlKey: true },
    { key: "+", code: "Equal", ctrlKey: true, shiftKey: true },
    { key: "-", code: "Minus", ctrlKey: true },
    { key: "F12", code: "F12" },
  ]) {
    const { event, ran } = keydown(init);
    expect(ran, init.key).toEqual([]);
    expect(event.defaultPrevented, init.key).toBe(true);
  }
});

test("the arrows move the cursor; ← and → are the Icons view's, and still move a caret in the field", () => {
  expect(keydown({ key: "ArrowUp", code: "ArrowUp" }).ran).toEqual(["up"]);
  expect(keydown({ key: "ArrowDown", code: "ArrowDown" }).ran).toEqual(["down"]);
  expect(keydown({ key: "ArrowLeft", code: "ArrowLeft" }).ran).toEqual(["left"]);
  const right = keydown({ key: "ArrowRight", code: "ArrowRight" });
  expect(right.ran).toEqual(["right"]);
  expect(right.event.defaultPrevented).toBe(true);
  const field = document.createElement("input");
  const caret = keydown({ key: "ArrowLeft", code: "ArrowLeft" }, field);
  expect(caret.ran).toEqual([]);
  expect(caret.event.defaultPrevented).toBe(false);
});

test("Ctrl R refreshes the folder, not the page", () => {
  const { event, ran } = keydown({ key: "r", code: "KeyR", ctrlKey: true });
  expect(ran).toEqual(["refresh"]);
  expect(event.defaultPrevented).toBe(true);
});

test("Tab goes to the other pane; Shift Tab still moves the focus", () => {
  const tab = keydown({ key: "Tab", code: "Tab" });
  expect(tab.ran).toEqual(["otherPane"]);
  expect(tab.event.defaultPrevented).toBe(true);
  expect(keydown({ key: "Tab", code: "Tab", shiftKey: true }).event.defaultPrevented).toBe(false);
});

test("Ctrl F11, Ctrl U, Ctrl ← and Ctrl → are the two panes' keys", () => {
  expect(matchKey(keymap, press("F11", "F11", { ctrl: true }))).toBe("twoPanes");
  expect(matchKey(keymap, press("u", "KeyU", { ctrl: true }))).toBe("swapPanes");
  expect(matchKey(keymap, press("ArrowLeft", "ArrowLeft", { ctrl: true }))).toBe("openLeft");
  expect(matchKey(keymap, press("ArrowRight", "ArrowRight", { ctrl: true }))).toBe("openRight");
});

test("Space, Insert and Shift ↑ ↓ mark; the keypad's + - * / are told from the main keyboard's", () => {
  expect(matchKey(keymap, press(" ", "Space"))).toBe("mark");
  expect(matchKey(keymap, press("Insert", "Insert"))).toBe("markNoSize");
  expect(matchKey(keymap, press("ArrowUp", "ArrowUp", { shift: true }))).toBe("markUp");
  expect(matchKey(keymap, press("ArrowDown", "ArrowDown", { shift: true }))).toBe("markDown");
  expect(matchKey(keymap, press("a", "KeyQ", { ctrl: true }))).toBe("markAll");
  expect(matchKey(keymap, press("A", "KeyQ", { ctrl: true, shift: true }))).toBe("unmarkAll");
  expect(matchKey(keymap, press("+", "NumpadAdd"))).toBe("markMask");
  expect(matchKey(keymap, press("-", "NumpadSubtract"))).toBe("unmarkMask");
  expect(matchKey(keymap, press("*", "NumpadMultiply"))).toBe("invertMarks");
  expect(matchKey(keymap, press("/", "NumpadDivide"))).toBe("restoreMarks");
  expect(matchKey(keymap, press("+", "NumpadAdd", { ctrl: true }))).toBe("markAll");
  expect(matchKey(keymap, press("-", "NumpadSubtract", { ctrl: true }))).toBe("unmarkAll");
  expect(matchKey(keymap, press("+", "NumpadAdd", { alt: true }))).toBe("markSameExt");
  // the main keyboard's + - * / are characters, for the command line (task 4)
  expect(matchKey(keymap, press("+", "Equal", { shift: true }))).toBeNull();
  expect(matchKey(keymap, press("+", "BracketRight"))).toBeNull();
  expect(matchKey(keymap, press("*", "Backslash"))).toBeNull();
  expect(matchKey(keymap, press("-", "Digit6"))).toBeNull();
  expect(matchKey(keymap, press("/", "Slash", { shift: true }))).toBeNull();
  expect(matchKey(keymap, press("-", "Minus", { ctrl: true }))).toBeNull();
  const space = keydown({ key: " ", code: "Space" });
  expect(space.ran).toEqual(["mark"]);
  expect(space.event.defaultPrevented, "the list does not scroll").toBe(true);
});

test("Alt Shift Enter computes the folders' sizes, Enter still opens", () => {
  expect(matchKey(keymap, press("Enter", "Enter", { alt: true, shift: true }))).toBe("folderSizes");
  expect(matchKey(keymap, press("Enter", "Enter"))).toBe("open");
  const sizes = keydown({ key: "Enter", code: "Enter", altKey: true, shiftKey: true });
  expect(sizes.ran).toEqual(["folderSizes"]);
});

test("letting Shift go ends a run of Shift ↑ ↓", () => {
  const run = vi.fn();
  const released = vi.fn();
  const stop = installKeyboard(window, () => ({ keymap, run, released }));
  document.body.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true, key: "ArrowDown", code: "ArrowDown", shiftKey: true }));
  expect(released).not.toHaveBeenCalled();
  document.body.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true, key: "Shift", code: "ShiftLeft" }));
  expect(released).toHaveBeenCalledTimes(1);
  stop();
  document.body.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true, key: "Shift", code: "ShiftLeft" }));
  expect(released).toHaveBeenCalledTimes(1);
});

test("Backspace in the Ctrl L field edits the field and does not go up", () => {
  const field = document.createElement("input");
  const { event, ran } = keydown({ key: "Backspace", code: "Backspace" }, field);
  expect(ran).toEqual([]);
  expect(event.defaultPrevented).toBe(false);
});

test("in the field, editing keys work and the WebView's are swallowed", () => {
  const field = document.createElement("input");
  for (const key of ["a", "c", "v", "x", "z"]) {
    expect(keydown({ key, code: `Key${key.toUpperCase()}`, ctrlKey: true }, field).event.defaultPrevented, key).toBe(false);
  }
  for (const init of [
    { key: "F5", code: "F5" },
    { key: "p", code: "KeyP", ctrlKey: true },
    { key: "w", code: "KeyW", ctrlKey: true },
  ]) {
    const { event, ran } = keydown(init, field);
    expect(ran).toEqual([]);
    expect(event.defaultPrevented, init.key).toBe(true);
  }
});

test("a key inside a menu is left to the menu", () => {
  const menu = document.createElement("div");
  menu.setAttribute("role", "menu");
  const item = document.createElement("button");
  menu.append(item);
  document.body.append(menu);
  expect(keydown({ key: "Enter", code: "Enter" }, item).ran).toEqual([]);
  menu.remove();
});

afterEach(() => vi.restoreAllMocks());

test("the window swallows the native context menu and the middle button's scroll", () => {
  const run = vi.fn();
  const listened = vi.spyOn(window, "addEventListener");
  const stop = installKeyboard(window, () => ({ keymap, run }));
  // no wheel listener: it would take scrolling off the compositor; WebView2's zoom is off in Rust
  expect(listened.mock.calls.map(([type]) => type)).not.toContain("wheel");
  const menu = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
  document.body.dispatchEvent(menu);
  expect(menu.defaultPrevented).toBe(true);
  const middle = new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 1 });
  document.body.dispatchEvent(middle);
  expect(middle.defaultPrevented).toBe(true);
  document.body.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, key: "Enter", code: "Enter" }));
  expect(run).toHaveBeenCalledWith("open");
  stop();
  document.body.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, key: "Enter", code: "Enter" }));
  expect(run).toHaveBeenCalledTimes(1);
});
