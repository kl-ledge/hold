// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { handleKey, installKeyboard, matchKey, type CommandLineKeys, type KeyPress, type ViewKeys } from "./keyboard";
import type { Action, KeyBinding, Letters } from "./snapshot";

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

test("AltGr's characters are typed text, and AltGr never makes Alt", () => {
  expect(matchKey(keymap, press("\\", "Backslash", { ctrl: true }))).toBe("driveRoot");
  // AZERTY: AltGr 8 types \ (Ctrl and Alt for Windows): not Ctrl \
  expect(matchKey(keymap, press("\\", "Digit8", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
  expect(matchKey(keymap, press("€", "KeyE", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
  expect(matchKey(keymap, press("@", "Digit0", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
  expect(matchKey(keymap, press("~", "Digit2", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
  // AltGr on a key that types its own letter: Ctrl Alt and the letter, never Ctrl A
  expect(matchKey(keymap, press("a", "KeyQ", { ctrl: true, alt: true, altGraph: true }))).toEqual({ quickJump: "A" });
  // a real left Ctrl Alt A that Chromium reports with AltGraph
  expect(matchKey(keymap, press("a", "KeyA", { ctrl: true, alt: true, altGraph: true }))).toEqual({ quickJump: "A" });
});

test("AltGr ← is not Alt ←: a key that types nothing keeps every modifier", () => {
  // Windows: AltGr is Ctrl and Alt, so AltGr ← is Ctrl Alt ←, which is not bound
  expect(matchKey(keymap, press("ArrowLeft", "ArrowLeft", { ctrl: true, alt: true, altGraph: true }))).toBeNull();
  // AltGr held, Alt kept: a named key never drops Alt, only a typed character does
  expect(matchKey(keymap, press("ArrowLeft", "ArrowLeft", { alt: true, altGraph: true }))).toBe("back");
});

test("letters follow the layout and named keys their name", () => {
  expect(matchKey(keymap, press("w", "KeyZ", { ctrl: true }))).toBe("tabClose");
  // the Z of the layout is Ctrl Z, undo (lot 3), wherever it is
  expect(matchKey(keymap, press("z", "KeyW", { ctrl: true }))).toBe("undo");
  expect(matchKey(keymap, press("q", "KeyA", { ctrl: true }))).toBe("quickView");
  expect(matchKey(keymap, press("g", "KeyG", { ctrl: true }))).toBeNull();
  expect(matchKey(keymap, press("W", "KeyZ", { ctrl: true, shift: true }))).toBe("tabCloseOthers");
  expect(matchKey(keymap, press("F3", "F3", { ctrl: true, shift: true }))).toBe("sortReverse");
  expect(matchKey(keymap, press("ArrowLeft", "ArrowLeft", { alt: true }))).toBe("back");
  expect(matchKey(keymap, press("Tab", "Tab", { ctrl: true, shift: true }))).toBe("tabPrev");
  expect(matchKey(keymap, press("F5", "F5"))).toBe("copyToOther");
  expect(matchKey(keymap, press("F9", "F9"))).toBeNull();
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

test("AZERTY: Alt & is Alt 1, AltGr 8 and € no action", () => {
  expect(keydown({ key: "&", code: "Digit1", altKey: true }).ran).toEqual([{ tabGo: 1 }]);
  expect(keydown({ key: "\\", code: "Digit8", ctrlKey: true, altKey: true }, document.body, true).ran).toEqual([]);
  expect(keydown({ key: "€", code: "KeyE", ctrlKey: true, altKey: true }, document.body, true).ran).toEqual([]);
});

test("the WebView's own keys are swallowed and do nothing", () => {
  // (F5, Ctrl P, Ctrl J and Ctrl F are Hold's now: Copier, the pane's path in the command line, the copies window,
  // « Rechercher partout »)
  expect(keydown({ key: "f", code: "KeyF", ctrlKey: true }).ran).toEqual(["searchEverywhere"]);
  for (const init of [
    { key: "F9", code: "F9" },
    { key: "+", code: "Equal", ctrlKey: true, shiftKey: true },
    { key: "F12", code: "F12" },
  ]) {
    const { event, ran } = keydown(init);
    expect(ran, init.key).toEqual([]);
    expect(event.defaultPrevented, init.key).toBe(true);
  }
  // (Ctrl - is « Taille de l'interface » now, lot 6: Hold's, not the WebView's zoom)
  const smaller = keydown({ key: "-", code: "Minus", ctrlKey: true });
  expect(smaller.ran).toEqual(["uiScaleDown"]);
  expect(smaller.event.defaultPrevented).toBe(true);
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
  expect(matchKey(keymap, press("-", "Minus", { ctrl: true }))).toBe("uiScaleDown");
  // Ctrl 0 by its place on the main keys only: the keypad does not serve (spec l. 398)
  expect(matchKey(keymap, press("à", "Digit0", { ctrl: true }))).toBe("uiScaleReset");
  expect(matchKey(keymap, press("0", "Numpad0", { ctrl: true }))).toBeNull();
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

/** The command line's side of the keyboard, every call noted. */
function lineKeys(letters: Letters = "commandLine") {
  const field = document.createElement("input");
  const line = {
    field,
    letters,
    type: vi.fn(),
    quickJump: vi.fn(),
    quickFilter: vi.fn(),
    jumping: false,
    jump: vi.fn(),
    submit: vi.fn(),
    leave: vi.fn(),
  } satisfies CommandLineKeys;
  return line;
}

/** Dispatches a keydown on `target` with the command line `line`; returns the event and the actions run. */
function keydownWith(line: CommandLineKeys, init: KeyboardEventInit, target: EventTarget = document.body, altGraph = false) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  if (altGraph) Object.defineProperty(event, "getModifierState", { value: (m: string) => m === "AltGraph" });
  Object.defineProperty(event, "target", { value: target });
  const ran: Action[] = [];
  handleKey(event, keymap, (action) => ran.push(action), line);
  return { event, ran };
}

test("with letters: commandLine, a letter typed in a pane goes to the command line, which takes the keyboard", () => {
  const line = lineKeys();
  for (const [key, code] of [
    ["n", "KeyN"],
    ["N", "KeyN"],
    ["é", "Digit2"],
    ["+", "Equal"],
    ["*", "Backslash"],
  ] as const) {
    const { event, ran } = keydownWith(line, { key, code, shiftKey: key === "N" });
    expect(ran, key).toEqual([]);
    expect(event.defaultPrevented, key).toBe(true);
    expect(line.type).toHaveBeenLastCalledWith(key);
  }
  // AltGr types a character too
  keydownWith(line, { key: "€", code: "KeyE", ctrlKey: true, altKey: true }, document.body, true);
  expect(line.type).toHaveBeenLastCalledWith("€");
  const backslash = keydownWith(line, { key: "\\", code: "Digit8", ctrlKey: true, altKey: true }, document.body, true);
  expect(backslash.ran).toEqual([]);
  expect(line.type).toHaveBeenLastCalledWith("\\");
  expect(line.quickJump).not.toHaveBeenCalled();
});

test("no key of the table goes to the line: Space marks, the keypad's + opens the mask", () => {
  const line = lineKeys();
  expect(keydownWith(line, { key: " ", code: "Space" }).ran).toEqual(["mark"]);
  expect(keydownWith(line, { key: "+", code: "NumpadAdd" }).ran).toEqual(["markMask"]);
  // Ctrl Alt and a letter is the quick jump's, not the line's
  expect(keydownWith(line, { key: "n", code: "KeyN", ctrlKey: true, altKey: true }).ran).toEqual([{ quickJump: "N" }]);
  expect(line.type).not.toHaveBeenCalled();
});

test("Ctrl Alt and a letter is the quick jump on QWERTY and AZERTY; AltGr's characters go to the line instead", () => {
  const line = lineKeys();
  // AZERTY: the A of the layout is where QWERTY has Q
  expect(keydownWith(line, { key: "a", code: "KeyQ", ctrlKey: true, altKey: true }).ran).toEqual([{ quickJump: "A" }]);
  expect(matchKey(keymap, press("e", "KeyE", { ctrl: true, alt: true }))).toEqual({ quickJump: "E" });
  // AltGr E types €: the line gets it, the quick jump does not open
  expect(keydownWith(line, { key: "€", code: "KeyE", ctrlKey: true, altKey: true }, document.body, true).ran).toEqual([]);
  expect(line.type).toHaveBeenLastCalledWith("€");
  expect(line.quickJump).not.toHaveBeenCalled();
  // AltGr on a key without an AltGr character: the quick jump, not Ctrl A
  expect(keydownWith(line, { key: "a", code: "KeyQ", ctrlKey: true, altKey: true }, document.body, true).ran).toEqual([{ quickJump: "A" }]);
  expect(matchKey(keymap, press("ArrowDown", "ArrowDown", { alt: true }))).toBe("history");
});

test("while the quick jump shows, letters, Retour arrière, ↓ ↑, Échap and Entrée are its keys", () => {
  const line = { ...lineKeys(), jumping: true };
  for (const [init, call] of [
    [{ key: "c", code: "KeyC" }, ["quickJump", "c"]],
    [{ key: "C", code: "KeyC", shiftKey: true }, ["quickJump", "C"]],
    [{ key: " ", code: "Space" }, ["quickJump", " "]],
    [{ key: "Backspace", code: "Backspace" }, ["jump", "erase"]],
    [{ key: "ArrowDown", code: "ArrowDown" }, ["jump", "next"]],
    [{ key: "ArrowUp", code: "ArrowUp" }, ["jump", "previous"]],
    [{ key: "Escape", code: "Escape" }, ["jump", "escape"]],
    [{ key: "s", code: "KeyS", ctrlKey: true }, ["jump", "mode"]],
    [{ key: "Enter", code: "Enter" }, ["jump", "open"]],
  ] as const) {
    line.quickJump.mockClear();
    line.jump.mockClear();
    const { event, ran } = keydownWith(line, init);
    expect(ran, init.key).toEqual([]);
    expect(event.defaultPrevented, init.key).toBe(true);
    expect(line[call[0]], init.key).toHaveBeenCalledWith(call[1]);
  }
  expect(line.type).not.toHaveBeenCalled();
  // Ctrl Alt and a letter goes on typing
  line.quickJump.mockClear();
  expect(keydownWith(line, { key: "d", code: "KeyD", ctrlKey: true, altKey: true }).ran).toEqual([]);
  expect(line.quickJump).toHaveBeenCalledWith("d");
});

test("any other key closes the quick jump and acts as it would", () => {
  for (const [init, action] of [
    [{ key: "End", code: "End" }, "last"],
    [{ key: "F5", code: "F5" }, "copyToOther"],
    [{ key: "ArrowLeft", code: "ArrowLeft", altKey: true }, "back"],
    [{ key: "ArrowDown", code: "ArrowDown", shiftKey: true }, "markDown"],
    [{ key: "Tab", code: "Tab" }, "otherPane"],
  ] as const) {
    const line = { ...lineKeys(), jumping: true };
    const { ran } = keydownWith(line, init);
    expect(line.jump, init.key).toHaveBeenCalledWith("close");
    expect(ran, init.key).toEqual([action]);
  }
});

test("Ctrl S is the quick filter: from the list it runs, in the badge it changes the mode", () => {
  expect(matchKey(keymap, press("s", "KeyS", { ctrl: true }))).toBe("quickFilter");
  const line = lineKeys();
  expect(keydownWith(line, { key: "s", code: "KeyS", ctrlKey: true }).ran).toEqual(["quickFilter"]);
  const jumping = { ...lineKeys(), jumping: true };
  expect(keydownWith(jumping, { key: "s", code: "KeyS", ctrlKey: true }).ran).toEqual([]);
  expect(jumping.jump).toHaveBeenCalledWith("mode");
  expect(jumping.jump).not.toHaveBeenCalledWith("close");
});

test("with letters: quickJump, a letter goes to the quick jump instead", () => {
  const line = lineKeys("quickJump");
  const { event } = keydownWith(line, { key: "b", code: "KeyB" });
  expect(event.defaultPrevented).toBe(true);
  expect(line.quickJump).toHaveBeenCalledWith("b");
  expect(line.type).not.toHaveBeenCalled();
});

test("with letters: quickFilter, a character typed in a pane filters it", () => {
  const line = lineKeys("quickFilter");
  for (const [key, code] of [
    ["b", "KeyB"],
    ["é", "Digit2"],
    ["*", "Backslash"],
  ] as const) {
    const { event, ran } = keydownWith(line, { key, code });
    expect(ran, key).toEqual([]);
    expect(event.defaultPrevented, key).toBe(true);
    expect(line.quickFilter).toHaveBeenLastCalledWith(key);
  }
  // Space still marks
  expect(keydownWith(line, { key: " ", code: "Space" }).ran).toEqual(["mark"]);
  expect(line.quickFilter).toHaveBeenCalledTimes(3);
  expect(line.type).not.toHaveBeenCalled();
  expect(line.quickJump).not.toHaveBeenCalled();
});

test("Ctrl / goes to the command line, from the list, the badge and the line", () => {
  for (const [code, shiftKey] of [
    ["Slash", false],
    ["Period", true],
    ["NumpadDivide", false],
  ] as const) {
    expect(keydownWith(lineKeys(), { key: "/", code, ctrlKey: true, shiftKey }).ran, code).toEqual(["commandLine"]);
  }
  expect(keydownWith(lineKeys(), { key: "/", code: "NumpadDivide" }).ran).toEqual(["restoreMarks"]);
  const jumping = { ...lineKeys(), jumping: true };
  expect(keydownWith(jumping, { key: "/", code: "Slash", ctrlKey: true }).ran).toEqual(["commandLine"]);
  expect(jumping.jump).toHaveBeenCalledWith("close");
  // in the line, it stays there
  const line = lineKeys();
  expect(keydownWith(line, { key: "/", code: "Slash", ctrlKey: true }, line.field).ran).toEqual(["commandLine"]);
  expect(line.leave).not.toHaveBeenCalled();
});

test("in the line, ↑ ↓ PgPréc PgSuiv, the function keys and Ctrl or Alt keys go back to the list and act there", () => {
  for (const [init, action] of [
    [{ key: "ArrowDown", code: "ArrowDown" }, "down"],
    [{ key: "ArrowUp", code: "ArrowUp" }, "up"],
    [{ key: "PageDown", code: "PageDown" }, "pageDown"],
    [{ key: "PageDown", code: "PageDown", ctrlKey: true }, "enterArchive"],
    [{ key: "PageUp", code: "PageUp" }, "pageUp"],
    [{ key: "F5", code: "F5" }, "copyToOther"],
    [{ key: "F11", code: "F11", ctrlKey: true }, "twoPanes"],
    [{ key: "t", code: "KeyT", ctrlKey: true }, "tabNew"],
    [{ key: "ArrowLeft", code: "ArrowLeft", altKey: true }, "back"],
    [{ key: "1", code: "Digit1", altKey: true }, { tabGo: 1 }],
    [{ key: "A", code: "KeyQ", ctrlKey: true, shiftKey: true }, "unmarkAll"],
    [{ key: "n", code: "KeyN", ctrlKey: true, altKey: true }, { quickJump: "N" }],
  ] as const) {
    const line = lineKeys();
    const { event, ran } = keydownWith(line, init, line.field);
    expect(line.leave, init.key).toHaveBeenCalledTimes(1);
    expect(ran, init.key).toEqual([action]);
    expect(event.defaultPrevented, init.key).toBe(true);
  }
  // AltGr on a key without an AltGr character is Ctrl Alt and the letter: the quick jump
  const jump = lineKeys();
  const altGrA = keydownWith(jump, { key: "a", code: "KeyQ", ctrlKey: true, altKey: true }, jump.field, true);
  expect(jump.leave).toHaveBeenCalledTimes(1);
  expect(altGrA.ran).toEqual([{ quickJump: "A" }]);
  // AltGr's characters stay in the line, as typed
  const typed = lineKeys();
  for (const [key, code] of [
    ["\\", "Digit8"],
    ["€", "KeyE"],
    ["@", "Digit0"],
  ] as const) {
    const { event, ran } = keydownWith(typed, { key, code, ctrlKey: true, altKey: true }, typed.field, true);
    expect(ran, key).toEqual([]);
    expect(event.defaultPrevented, key).toBe(false);
  }
  expect(typed.leave).not.toHaveBeenCalled();
  // a key that is no action still leaves: the keyboard is the list's again
  const line = lineKeys();
  const { ran } = keydownWith(line, { key: "F9", code: "F9" }, line.field);
  expect(line.leave).toHaveBeenCalled();
  expect(ran).toEqual([]);
});

test("in the line, its own keys stay there", () => {
  const line = lineKeys();
  for (const [init, action] of [
    [{ key: "Tab", code: "Tab" }, "complete"],
    [{ key: "Escape", code: "Escape" }, "clearLine"],
    [{ key: "Enter", code: "Enter", ctrlKey: true }, "insertName"],
    [{ key: "Enter", code: "Enter", ctrlKey: true, shiftKey: true }, "insertPath"],
    [{ key: "p", code: "KeyP", ctrlKey: true }, "insertPanePath"],
    [{ key: "e", code: "KeyE", ctrlKey: true }, "commandHistory"],
    [{ key: "ArrowDown", code: "ArrowDown", ctrlKey: true }, "commandHistory"],
  ] as const) {
    const { event, ran } = keydownWith(line, init, line.field);
    expect(ran, init.key).toEqual([action]);
    expect(event.defaultPrevented, init.key).toBe(true);
  }
  expect(line.leave).not.toHaveBeenCalled();
  const enter = keydownWith(line, { key: "Enter", code: "Enter" }, line.field);
  expect(enter.ran).toEqual([]);
  expect(enter.event.defaultPrevented).toBe(true);
  expect(line.submit).toHaveBeenCalledTimes(1);
  // editing keys are the field's (the line holds text: Ctrl V pastes in it)
  line.field.value = "dir";
  for (const init of [
    { key: "a", code: "KeyA" },
    { key: " ", code: "Space" },
    { key: "Backspace", code: "Backspace" },
    { key: "Home", code: "Home" },
    { key: "End", code: "End" },
    { key: "ArrowLeft", code: "ArrowLeft" },
    { key: "ArrowLeft", code: "ArrowLeft", ctrlKey: true },
    { key: "v", code: "KeyV", ctrlKey: true },
    { key: "a", code: "KeyA", ctrlKey: true },
  ]) {
    const { event, ran } = keydownWith(line, init, line.field);
    expect(ran, init.key).toEqual([]);
    expect(event.defaultPrevented, `${init.key} ${String(init.ctrlKey)}`).toBe(false);
  }
  expect(line.leave).not.toHaveBeenCalled();
});

test("from the list, Ctrl Entrée inserts the name and Tab still changes pane", () => {
  const line = lineKeys();
  expect(keydownWith(line, { key: "Enter", code: "Enter", ctrlKey: true }).ran).toEqual(["insertName"]);
  expect(keydownWith(line, { key: "Tab", code: "Tab" }).ran).toEqual(["otherPane"]);
  // (Échap stops a search in a results tab; Rust does nothing with it elsewhere)
  expect(keydownWith(line, { key: "Escape", code: "Escape" }).ran).toEqual(["searchStop"]);
  expect(matchKey(keymap, press("Tab", "Tab"), "line")).toBe("complete");
  expect(matchKey(keymap, press("Tab", "Tab"))).toBe("otherPane");
});

test("Ctrl C, X, V, Z and Y act on the line's text when it has some, and go to the list when it is empty", () => {
  const keys = [
    ["c", "clipCopy"],
    ["x", "clipCut"],
    ["v", "clipPaste"],
    ["z", "undo"],
    ["y", "redo"],
  ] as const;
  for (const [key, action] of keys) {
    const typed = lineKeys();
    typed.field.value = "notepad";
    const kept = keydownWith(typed, { key, code: `Key${key.toUpperCase()}`, ctrlKey: true }, typed.field);
    expect(kept.ran, key).toEqual([]);
    expect(kept.event.defaultPrevented, key).toBe(false);
    expect(typed.leave, key).not.toHaveBeenCalled();
    const empty = lineKeys();
    const left = keydownWith(empty, { key, code: `Key${key.toUpperCase()}`, ctrlKey: true }, empty.field);
    expect(left.ran, key).toEqual([action]);
    expect(left.event.defaultPrevented, key).toBe(true);
    expect(empty.leave, key).toHaveBeenCalledTimes(1);
  }
  // Ctrl A still selects the line's text, empty or not
  const empty = lineKeys();
  expect(keydownWith(empty, { key: "a", code: "KeyA", ctrlKey: true }, empty.field).ran).toEqual([]);
  // from the list, they act there
  expect(keydownWith(lineKeys(), { key: "c", code: "KeyC", ctrlKey: true }).ran).toEqual(["clipCopy"]);
  expect(keydownWith(lineKeys(), { key: "z", code: "KeyZ", ctrlKey: true }).ran).toEqual(["undo"]);
});

test("Shift F10 and the Menu key open the context menu; F2 renames in the list and is « File d'attente » in the Copy window", () => {
  expect(keydown({ key: "F10", code: "F10", shiftKey: true }).ran).toEqual(["contextMenu"]);
  expect(keydown({ key: "ContextMenu", code: "ContextMenu" }).ran).toEqual(["contextMenu"]);
  expect(matchKey(keymap, press("F2", "F2"))).toBe("renameInPlace");
  expect(matchKey(keymap, press("F2", "F2"), "copyDialog")).toBe("queue");
  expect(matchKey(keymap, press("F5", "F5"), "copyDialog")).toBeNull();
});

test("the viewer and the quick view have their own keys, and + is typed with Shift", () => {
  expect(matchKey(keymap, press("F3", "F3"))).toBe("view");
  expect(matchKey(keymap, press("F3", "F3"), "viewer")).toBe("viewerClose");
  expect(matchKey(keymap, press("ArrowDown", "ArrowDown"), "viewer")).toBe("viewerNext");
  expect(matchKey(keymap, press("F4", "F4"), "viewer")).toBe("edit");
  expect(matchKey(keymap, press("q", "KeyA", { ctrl: true }), "viewer")).toBe("quickView");
  for (const key of ["F5", "F8", "Delete", "Tab"]) expect(matchKey(keymap, press(key, key), "viewer"), key).toBeNull();
  expect(matchKey(keymap, press("Enter", "Enter", { ctrl: true }), "viewer")).toBeNull();
  expect(matchKey(keymap, press("+", "NumpadAdd"), "viewer")).toBe("zoomIn");
  expect(matchKey(keymap, press("+", "Equal", { shift: true }), "viewer")).toBe("zoomIn");
  expect(matchKey(keymap, press("-", "Digit6"), "viewer")).toBe("zoomOut");
  expect(matchKey(keymap, press("à", "Digit0"), "viewer")).toBe("zoomReset");
  expect(matchKey(keymap, press("Tab", "Tab"), "preview")).toBe("focusPreview");
  expect(matchKey(keymap, press(" ", "Space"), "preview")).toBe("scrollPageDown");
  // the main keyboard's + still types in the command line from the list
  expect(matchKey(keymap, press("+", "Equal", { shift: true }))).toBeNull();
});

/** A key pressed on `target` with the views' keys, as `installKeyboard` hands it over. */
function keydownIn(views: Partial<ViewKeys>, init: KeyboardEventInit, target: HTMLElement = document.body) {
  const ran: unknown[] = [];
  const line = lineKeys();
  const all: ViewKeys = { viewer: false, covered: false, quick: false, tab: vi.fn(), scroll: vi.fn(), selectAll: vi.fn(), ...views };
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  const on = (e: Event) => handleKey(e as KeyboardEvent, keymap, (a) => ran.push(a), line, all);
  document.body.append(target === document.body ? "" : target);
  target.addEventListener("keydown", on, { once: true });
  target.dispatchEvent(event);
  if (target !== document.body) target.remove();
  return { ran, event, line, views: all };
}

test("while the measure has the keyboard (Tab, decision 70), only its keys go to Rust, and nothing else acts or is typed (decision 71)", () => {
  const usage = { usage: true };
  for (const [init, action] of [
    [{ key: "ArrowDown", code: "ArrowDown" }, "down"],
    [{ key: "Tab", code: "Tab" }, "otherPane"],
    [{ key: "Escape", code: "Escape" }, "searchStop"],
    [{ key: "Enter", code: "Enter" }, "open"],
    // (Space and F8 go to Rust, which acts on them only in the list of doublons, decision 202)
    [{ key: " ", code: "Space" }, "mark"],
    [{ key: "F8", code: "F8" }, "delete"],
  ] as const) {
    const { ran, event } = keydownIn(usage, init);
    expect(ran, init.key).toEqual([action]);
    expect(event.defaultPrevented, init.key).toBe(true);
  }
  // (nor do the keys the window handles itself: Maj F10, Ctrl S, Alt F1)
  for (const init of [
    { key: "a", code: "KeyA" },
    { key: "é", code: "Digit2" },
    { key: "F10", code: "F10", shiftKey: true },
    { key: "s", code: "KeyS", ctrlKey: true },
    { key: "F1", code: "F1", altKey: true },
  ]) {
    const { ran, event, line } = keydownIn(usage, init);
    expect(ran, init.key).toEqual([]);
    expect(event.defaultPrevented, init.key).toBe(true);
    expect(line.type, init.key).not.toHaveBeenCalled();
  }
  // (without Tab, the list keeps its letters: they go to the command line)
  expect(keydownIn({ usage: false }, { key: "a", code: "KeyA" }).line.type).toHaveBeenCalledWith("a");
});

test("in the measure, Ctrl PgPréc opens what is under its cursor, Retour arrière goes up, Ctrl ↑ opens a new tab", () => {
  const openUsage = vi.fn();
  const usage = { usage: true, openUsage };
  expect(keydownIn(usage, { key: "PageUp", code: "PageUp", ctrlKey: true }).ran).toEqual([]);
  expect(openUsage).toHaveBeenCalledTimes(1);
  expect(keydownIn(usage, { key: "PageUp", code: "PageUp", ctrlKey: true, repeat: true }).event.defaultPrevented).toBe(true);
  expect(openUsage).toHaveBeenCalledTimes(1);
  expect(keydownIn(usage, { key: "Backspace", code: "Backspace" }).ran).toEqual(["parent"]);
  expect(keydownIn(usage, { key: "ArrowUp", code: "ArrowUp", ctrlKey: true }).ran).toEqual(["tabOpenUnderCursor"]);
  // (in the list, it is « dossier parent » as before)
  expect(keydownIn({ usage: false, openUsage }, { key: "PageUp", code: "PageUp", ctrlKey: true }).ran).toEqual(["parent"]);
  expect(openUsage).toHaveBeenCalledTimes(1);
});

test("while the viewer is open only its keys act, and nothing reaches the panes or the command line", () => {
  const viewer = { viewer: true };
  for (const [init, action] of [
    [{ key: "ArrowDown", code: "ArrowDown" }, "viewerNext"],
    [{ key: "ArrowLeft", code: "ArrowLeft" }, "viewerPrevious"],
    [{ key: "Enter", code: "Enter" }, "viewerOpen"],
    [{ key: "Escape", code: "Escape" }, "viewerClose"],
    [{ key: "F3", code: "F3" }, "viewerClose"],
    [{ key: "q", code: "KeyA", ctrlKey: true }, "quickView"],
    [{ key: "F4", code: "F4" }, "edit"],
    [{ key: " ", code: "Space" }, "scrollPageDown"],
    [{ key: "+", code: "Equal", shiftKey: true }, "zoomIn"],
  ] as const) {
    const { ran, event } = keydownIn(viewer, init);
    expect(ran, init.key).toEqual([action]);
    expect(event.defaultPrevented, init.key).toBe(true);
  }
  for (const init of [
    { key: "a", code: "KeyA" },
    { key: "F5", code: "F5" },
    { key: "Delete", code: "Delete" },
    { key: "a", code: "KeyQ", ctrlKey: true },
    { key: "e", code: "KeyE", ctrlKey: true, altKey: true },
    { key: "Backspace", code: "Backspace" },
  ]) {
    const { ran, event, line } = keydownIn(viewer, init);
    expect(ran, init.key).toEqual([]);
    expect(event.defaultPrevented, init.key).toBe(true);
    expect(line.type, init.key).not.toHaveBeenCalled();
    expect(line.quickJump, init.key).not.toHaveBeenCalled();
  }
});

test("a key held in the viewer goes from file to file, but opens and closes once", () => {
  const viewer = { viewer: true };
  expect(keydownIn(viewer, { key: "ArrowDown", code: "ArrowDown", repeat: true }).ran).toEqual(["viewerNext"]);
  expect(keydownIn(viewer, { key: "PageDown", code: "PageDown", repeat: true }).ran).toEqual(["scrollPageDown"]);
  for (const key of ["Enter", "F3", "F4", "Escape"]) expect(keydownIn(viewer, { key, code: key, repeat: true }).ran, key).toEqual([]);
});

test("in the viewer Tab stays among its buttons, Ctrl C is the text's, a button keeps Entrée and Espace", () => {
  const viewer = { viewer: true };
  const back = keydownIn(viewer, { key: "Tab", code: "Tab", shiftKey: true });
  expect(back.views.tab).toHaveBeenCalledWith(true);
  expect(back.event.defaultPrevented).toBe(true);
  const copy = keydownIn(viewer, { key: "c", code: "KeyC", ctrlKey: true });
  expect([copy.ran, copy.event.defaultPrevented]).toEqual([[], false]);
  for (const key of ["Enter", " "]) {
    const pressed = keydownIn(viewer, { key, code: key }, document.createElement("button"));
    expect([pressed.ran, pressed.event.defaultPrevented], key).toEqual([[], false]);
  }
  expect(keydownIn(viewer, { key: "ArrowDown", code: "ArrowDown" }, document.createElement("button")).ran).toEqual(["viewerNext"]);
});

test("a window has the keys: none reaches the panes nor the viewer behind it", () => {
  for (const viewer of [true, false]) {
    for (const key of ["Escape", "Enter", "F8", "x", "ArrowDown"]) {
      const { ran, event, line } = keydownIn({ viewer, covered: true }, { key, code: key });
      expect([ran, event.defaultPrevented], key).toEqual([[], true]);
      expect(line.type).not.toHaveBeenCalled();
    }
    // (Tab goes into the window)
    expect(keydownIn({ viewer, covered: true }, { key: "Tab", code: "Tab" }).event.defaultPrevented).toBe(false);
  }
  // from the viewer behind (F5 would reload the WebView)
  const behind = document.createElement("div");
  behind.setAttribute("role", "dialog");
  behind.setAttribute("aria-modal", "true");
  behind.className = "hold-viewer";
  expect(keydownIn({ viewer: true, covered: true }, { key: "F5", code: "F5" }, behind).event.defaultPrevented).toBe(true);
  const over = document.createElement("div");
  over.setAttribute("role", "dialog");
  over.setAttribute("aria-modal", "true");
  expect(keydownIn({ viewer: true, covered: true }, { key: "Escape", code: "Escape" }, over).event.defaultPrevented).toBe(false);
});

test("the quick view with the keyboard: arrows and pages scroll it, Tab and Échap leave it, the other keys are the list's", () => {
  const quick = { quick: true };
  const down = keydownIn(quick, { key: "ArrowDown", code: "ArrowDown" });
  expect(down.ran).toEqual([]);
  expect(down.views.scroll).toHaveBeenCalledWith(0, 40);
  expect(down.event.defaultPrevented).toBe(true);
  expect(keydownIn(quick, { key: "End", code: "End" }).ran).toEqual(["scrollBottom"]);
  expect(keydownIn(quick, { key: " ", code: "Space" }).ran).toEqual(["scrollPageDown"]);
  expect(keydownIn(quick, { key: "Tab", code: "Tab" }).ran).toEqual(["focusPreview"]);
  expect(keydownIn(quick, { key: "Escape", code: "Escape" }).ran).toEqual(["focusPreview"]);
  expect(keydownIn(quick, { key: "q", code: "KeyA", ctrlKey: true }).ran).toEqual(["quickView"]);
  expect(keydownIn(quick, { key: "ArrowDown", code: "ArrowDown", altKey: true }).ran).toEqual(["history"]);
  // from the list, they are the list's
  expect(keydownIn({}, { key: "ArrowDown", code: "ArrowDown" }).ran).toEqual(["down"]);
});

test("a video or a sound: Espace, ← → and M go to the player first, in the quick view and in the viewer (decision 185)", () => {
  for (const where of [{ quick: true }, { viewer: true }]) {
    const media = { ...where, media: true };
    expect(keydownIn(media, { key: " ", code: "Space" }).ran, JSON.stringify(where)).toEqual(["mediaPlay"]);
    expect(keydownIn(media, { key: "ArrowLeft", code: "ArrowLeft" }).ran).toEqual(["mediaBack"]);
    expect(keydownIn(media, { key: "ArrowRight", code: "ArrowRight" }).ran).toEqual(["mediaForward"]);
    expect(keydownIn(media, { key: "m", code: "KeyM" }).ran).toEqual(["mediaMute"]);
    expect(keydownIn(media, { key: "ArrowRight", code: "ArrowRight" }).event.defaultPrevented).toBe(true);
    // held down, ← → go on; Espace does not play and pause by itself
    expect(keydownIn(media, { key: "ArrowRight", code: "ArrowRight", repeat: true }).ran).toEqual(["mediaForward"]);
    expect(keydownIn(media, { key: " ", code: "Space", repeat: true }).ran).toEqual([]);
  }
  // in the viewer ↑ ↓ still change the file; the others keep their sense
  expect(keydownIn({ viewer: true, media: true }, { key: "ArrowDown", code: "ArrowDown" }).ran).toEqual(["viewerNext"]);
  expect(keydownIn({ viewer: true, media: true }, { key: "ArrowUp", code: "ArrowUp" }).ran).toEqual(["viewerPrevious"]);
  expect(keydownIn({ viewer: true, media: true }, { key: "Escape", code: "Escape" }).ran).toEqual(["viewerClose"]);
  expect(keydownIn({ quick: true, media: true }, { key: "Tab", code: "Tab" }).ran).toEqual(["focusPreview"]);
  // from the list, the player has no key: Espace marks, ← → are the list's
  expect(keydownIn({ media: true }, { key: " ", code: "Space" }).ran).not.toContain("mediaPlay");
});

test("in the viewer, after a click on the player's bar or « Muet », Espace still plays; Entrée presses the button", () => {
  const button = () => {
    const b = document.createElement("button");
    b.className = "l8-seek";
    return b;
  };
  const space = keydownIn({ viewer: true, media: true }, { key: " ", code: "Space" }, button());
  expect(space.ran).toEqual(["mediaPlay"]);
  expect(space.event.defaultPrevented).toBe(true);
  const enter = keydownIn({ viewer: true, media: true }, { key: "Enter", code: "Enter" }, button());
  expect([enter.ran, enter.event.defaultPrevented]).toEqual([[], false]);
  // without a player, Espace is the focused button's, as before
  expect(keydownIn({ viewer: true, media: false }, { key: " ", code: "Space" }, button()).event.defaultPrevented).toBe(false);
});

test("without a video or a sound (SHOW_MEDIA off, or any other content), no key changes", () => {
  const quick = { quick: true, media: false };
  expect(keydownIn(quick, { key: " ", code: "Space" }).ran).toEqual(["scrollPageDown"]);
  expect(keydownIn(quick, { key: "ArrowLeft", code: "ArrowLeft" }).views.scroll).toHaveBeenCalledWith(-40, 0);
  expect(keydownIn(quick, { key: "m", code: "KeyM" }).ran).toEqual([]);
  const viewer = { viewer: true, media: false };
  expect(keydownIn(viewer, { key: "ArrowLeft", code: "ArrowLeft" }).ran).toEqual(["viewerPrevious"]);
  expect(keydownIn(viewer, { key: "ArrowRight", code: "ArrowRight" }).ran).toEqual(["viewerNext"]);
  expect(keydownIn(viewer, { key: " ", code: "Space" }).ran).toEqual(["scrollPageDown"]);
  expect(keydownIn(viewer, { key: "m", code: "KeyM" }).ran).toEqual([]);
});

test("the text's keys stay in the quick view: Ctrl C, Ctrl X, Shift arrows and Ctrl A touch no file", () => {
  const text = document.createElement("div");
  text.className = "hold-view-text";
  text.innerHTML = "<div>du texte</div>";
  document.body.append(text);
  const ctrl = (key: string) => ({ key, code: `Key${key.toUpperCase()}`, ctrlKey: true });
  const shiftDown = { key: "ArrowDown", code: "ArrowDown", shiftKey: true };
  const pressed = (init: KeyboardEventInit) => {
    const selectAll = vi.fn();
    const { ran, event } = keydownIn({ quick: true, selectAll }, init);
    return { ran, native: !event.defaultPrevented, selectAll: selectAll.mock.calls.length };
  };
  const nothing = { ran: [], native: false, selectAll: 0 };
  document.getSelection()!.removeAllRanges();
  // nothing selected, or an image, a PDF, the details
  for (const init of [ctrl("c"), ctrl("x"), shiftDown, { key: "Insert", code: "Insert", ctrlKey: true }]) expect(pressed(init)).toEqual(nothing);
  expect(pressed(ctrl("a"))).toEqual({ ...nothing, selectAll: 1 });
  // a caret in the text: Shift and an arrow select from it, Ctrl C has nothing
  document.getSelection()!.collapse(text.firstChild!.firstChild, 2);
  expect(pressed(shiftDown)).toEqual({ ...nothing, native: true });
  expect(pressed(ctrl("c"))).toEqual(nothing);
  document.getSelection()!.selectAllChildren(text);
  expect(pressed(ctrl("c"))).toEqual({ ...nothing, native: true });
  expect(pressed(ctrl("x"))).toEqual(nothing);
  // the other keys, and the keyboard in the list: the files
  expect(pressed({ key: "F8", code: "F8" }).ran).toEqual(["delete"]);
  expect(keydownIn({}, ctrl("c")).ran).toEqual(["clipCopy"]);
  expect(keydownIn({}, shiftDown).ran).toEqual(["markDown"]);
  document.getSelection()!.removeAllRanges();
  text.remove();
});

test("F4 and Ctrl Q held down act once, wherever the keyboard is; the cursor's keys repeat", () => {
  const line = lineKeys();
  const jumping = { ...lineKeys(), jumping: true };
  const held = [
    { key: "F4", code: "F4", repeat: true },
    { key: "q", code: "KeyA", ctrlKey: true, repeat: true },
  ];
  for (const init of held) {
    for (const views of [{}, { quick: true }, { viewer: true }]) {
      const { ran, event } = keydownIn(views, init);
      expect(ran, init.key).toEqual([]);
      expect(event.defaultPrevented, init.key).toBe(true);
    }
    expect(keydownWith(line, init, line.field).ran, init.key).toEqual([]);
    expect(keydownWith(jumping, init).ran, init.key).toEqual([]);
  }
  expect(keydownIn({}, { key: "ArrowDown", code: "ArrowDown", repeat: true }).ran).toEqual(["down"]);
});

test("Ctrl Alt T and Ctrl , held down act once: one terminal, one Paramètres", () => {
  const held = [
    { key: "t", code: "KeyT", ctrlKey: true, altKey: true },
    { key: ",", code: "Comma", ctrlKey: true },
  ];
  for (const init of held) {
    expect(keydownIn({}, init).ran, init.code).toHaveLength(1);
    const { ran, event } = keydownIn({}, { ...init, repeat: true });
    expect(ran, init.code).toEqual([]);
    expect(event.defaultPrevented, init.code).toBe(true);
  }
});

test("a key held as the viewer closes does nothing in the list until it is let go", () => {
  const ran: unknown[] = [];
  let viewer = true;
  let covered = false;
  const views = (): ViewKeys => ({ viewer, covered, quick: false, tab: () => {}, scroll: () => {}, selectAll: () => {} });
  const stop = installKeyboard(window, () => ({ keymap, run: (a) => ran.push(a), views: views() }));
  const send = (type: string, key: string, repeat = false) => {
    const event = new KeyboardEvent(type, { key, code: key, repeat, bubbles: true, cancelable: true });
    window.dispatchEvent(event);
    return event;
  };
  try {
    send("keydown", "F3");
    viewer = false;
    expect(send("keydown", "F3", true).defaultPrevented).toBe(true);
    expect(ran).toEqual(["viewerClose"]);
    // another key, held from the list, repeats there
    send("keydown", "ArrowDown", true);
    expect(ran).toEqual(["viewerClose", "down"]);
    send("keyup", "F3");
    send("keydown", "F3");
    expect(ran).toEqual(["viewerClose", "down", "view"]);
    // nor the Entrée that answered a window
    covered = true;
    send("keydown", "Enter");
    covered = false;
    expect(send("keydown", "Enter", true).defaultPrevented).toBe(true);
    send("keyup", "Enter");
    expect(ran).toHaveLength(3);
  } finally {
    stop();
  }
});
