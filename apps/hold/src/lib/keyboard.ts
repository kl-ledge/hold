/**
 * The keyboard: a key pressed anywhere in the window becomes an action of the key table the
 * snapshot carries (`keymap`), and the WebView never gets to do its own thing with it (F5,
 * Ctrl F, Ctrl P, Ctrl R, Ctrl + and −, the arrows scrolling the list, the native context
 * menu, the middle button's scroll). Ctrl wheel zoom is WebView2's `IsZoomControlEnabled`, off
 * in Rust (`window.rs`): no wheel listener here, which would take scrolling off the compositor.
 *
 * The matching mirrors `match_key` in `crates/hold-core/src/keymap.rs`, whose module
 * documentation gives the rules: digits and the keypad's + - * / by their physical key (`code`),
 * other keys by what they type (`key`, letters without case, Shift not counting for a sign), and
 * with AltGr a character of its own (`\`, `€`, `@`) is typed text, while a key that types its
 * plain letter is Ctrl Alt and the letter.
 *
 * A character typed in a pane (no key of the table) goes to the quick filter, or with `letters`
 * to the command line, which then takes the keyboard, or to the quick jump.
 *
 * The command line takes the keyboard with Ctrl / too. In the line, its own keys
 * (the table's keys of context `line` or `both`, and Entrée) stay there, the field's editing keys
 * are the field's (Ctrl C, X, V, Z and Y only while it holds text), and ↑ ↓ PgPréc PgSuiv, the
 * function keys and Ctrl or Alt keys give the keyboard back to the list, where they act.
 *
 * The quick jump (Ctrl Alt lettre, or a letter with `letters: "quickJump"`) and the quick filter
 * (Ctrl S), two modes of one badge: while it shows, the characters typed, Retour arrière, ↓ ↑,
 * Échap, Entrée and the quick filter's key (Ctrl S, which changes the mode) are its own; any
 * other key closes it and acts as it would.
 *
 * The viewer (F3) takes every key while it is open, wherever the focus is; the quick view (Ctrl Q)
 * takes its own once Tab or a click has given it the keyboard (`ViewKeys`).
 *
 * « Rechercher partout » (Ctrl F, lot 5): Ctrl F is Hold's, from the panes, the quick view and the
 * viewer. In its field, the keys of context `search` act (↑ ↓ PgPréc PgSuiv, Entrée, Ctrl Entrée,
 * Échap, Tab; Suppr only while the field is empty: it takes a past search off the list), Ctrl F
 * selects the text, the field's editing keys are its own and the WebView's are swallowed. It comes
 * before the viewer: Ctrl F gave the keyboard to the field over it.
 */

import type { Action, KeyBinding, KeyContext, Letters } from "./snapshot";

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
 * Whether `key` is a plain letter, A to Z in either case: what a key types with AltGr when AltGr
 * has no character of its own there.
 * @param key - A `KeyboardEvent.key`.
 * @returns `true` for `a` or `A`, not for `é`, `€` or `\`.
 */
const isPlainLetter = (key: string) => /^[a-z]$/i.test(key);

/**
 * Whether `press` is AltGr typing a character of its own (`\` and `@` on AZERTY, `€`): typed
 * text, for the command line, whatever Ctrl and Alt Windows reports with it.
 * @param press - The key pressed.
 * @returns `true` for AltGr and a character other than a plain letter.
 */
const isAltGrCharacter = (press: KeyPress) => press.altGraph && charCount(press.key) === 1 && !isPlainLetter(press.key);

/**
 * Whether the combination `keys` matches `press`.
 * @param keys - `Ctrl+Shift+F3`, `Alt+Digit1`, `Ctrl+\\`.
 * @param press - The key pressed.
 * @returns `true` when it matches.
 */
function matches(keys: string, press: KeyPress): boolean {
  let parts = keys.split("+");
  let token: string;
  // `+` and `Ctrl++` bind the + key
  if (keys === "+" || keys.endsWith("++")) {
    parts = parts.slice(0, -2);
    token = "+";
  } else {
    token = parts.pop() ?? "";
  }
  const has = (m: string) => parts.includes(m);
  // a sign may need Shift to be typed (`+` on AZERTY and QWERTY): it is not in the combination
  const sign = charCount(token) === 1 && !/[\p{L}\p{N}]/u.test(token);
  const shift = has("Shift") === press.shift || (sign && press.shift);
  if (has("Ctrl") !== press.ctrl || has("Alt") !== press.alt || !shift) return false;
  const digit = /^Digit([0-9])$/.exec(token);
  // (with Ctrl, the main keys only: the keypad does not serve there, spec l. 398)
  if (digit) {
    return press.code === token || (!press.ctrl && press.code === `Numpad${digit[1]}` && press.key === digit[1]);
  }
  if (KEYPAD_KEYS.includes(token)) return press.code === token;
  if (token === "Space") return press.key === " ";
  if (charCount(token) === 1) return press.key.toUpperCase() === token.toUpperCase();
  return press.key === token;
}

/**
 * What `press` does with `keymap` where the keyboard is, by the rules of `match_key_in` in Rust:
 * a key of the other context only is not seen (Tab completes in the line, changes pane in the list).
 * AltGr and a character of its own is no key: it is typed. AltGr on a key that types its plain
 * letter (no AltGr character there, or a real Ctrl Alt that Chromium reports as AltGraph) is Ctrl
 * Alt and the letter, the quick jump.
 * @param keymap - The key table of the snapshot.
 * @param press - The key pressed.
 * @param where - In the list (the default), in the command line, in the Copy and Move windows
 * (only their own keys there: F2 « File d'attente »), in the quick view or in the viewer (only
 * theirs).
 * @returns The action, or `null` when the key is not bound there.
 */
export function matchKey(keymap: readonly KeyBinding[], press: KeyPress, where: Exclude<KeyContext, "both"> = "list"): Action | null {
  if (isAltGrCharacter(press)) return null;
  const seen = (context: KeyBinding["context"]) => context === where || (context === "both" && (where === "list" || where === "line"));
  return keymap.find((b) => seen(b.context) && matches(b.keys, press))?.action ?? null;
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
 * Whether a key pressed with Ctrl is one of a text field's editing keys. A letter with Shift is
 * not (Ctrl Maj A unmarks all), but Ctrl Maj Z (redo) and Shift with a move by word (selecting) are.
 * @param press - The key pressed.
 * @returns `true` for Ctrl A, C, V, X, Z, Y and the moves by word.
 */
function isFieldCtrlKey(press: KeyPress): boolean {
  if (charCount(press.key) !== 1) return FIELD_CTRL_KEYS.has(press.key);
  const letter = press.key.toLowerCase();
  return FIELD_CTRL_KEYS.has(letter) && (!press.shift || letter === "z");
}

/** The modifier keys themselves, pressed alone. */
const MODIFIER_KEYS = new Set(["Control", "Alt", "AltGraph", "Shift", "Meta"]);

/** The keys that, pressed in the command line, give the keyboard back to the list whatever the modifiers. */
const LIST_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown"]);

/**
 * Whether a key pressed in a text field is one of the WebView's own (F5, Ctrl P, Ctrl F…),
 * which the field must not let through either; editing keys are the field's.
 * @param press - The key pressed.
 * @returns `true` when the WebView would act on it.
 */
function webViewKeyInField(press: KeyPress): boolean {
  if (/^F[0-9]+$/.test(press.key)) return true;
  if (press.ctrl && !press.altGraph) return !isFieldCtrlKey(press);
  // Alt alone and Alt + a key: the WebView's menu keys; AltGr types characters
  return press.alt && !press.altGraph && press.key !== "Alt";
}

/**
 * Whether `press` types a character: one character without Ctrl or Alt, or one of AltGr's own.
 * @param press - The key pressed.
 * @returns `true` for a letter, a digit, a sign.
 */
function typesCharacter(press: KeyPress): boolean {
  if (charCount(press.key) !== 1) return false;
  return isAltGrCharacter(press) || (!press.ctrl && !press.alt);
}

/** Ctrl and these letters: the text's in a line that holds some, the list's in an empty one (copy, cut, paste, undo, redo). */
const CLIPBOARD_LETTERS = new Set(["c", "x", "v", "z", "y"]);

/**
 * Whether a key pressed in the command line gives the keyboard back to the list: ↑ ↓ PgPréc
 * PgSuiv, the function keys, and Ctrl or Alt keys but the field's editing keys and AltGr's
 * characters. Ctrl C, X, V, Z and Y are the field's while it holds text, the list's when it is
 * empty (files copied, pasted, an operation undone).
 * @param press - The key pressed.
 * @param text - The line's text.
 * @returns `true` when the list takes it.
 */
function leavesLine(press: KeyPress, text: string): boolean {
  if (LIST_KEYS.has(press.key) || /^F[0-9]+$/.test(press.key)) return true;
  if (MODIFIER_KEYS.has(press.key)) return false;
  if (isAltGrCharacter(press)) return false;
  if (press.ctrl && !press.alt && isFieldCtrlKey(press)) {
    return text === "" && !press.shift && CLIPBOARD_LETTERS.has(press.key.toLowerCase());
  }
  return press.ctrl || press.alt;
}

/**
 * A key of the badge while it shows: a letter erased, the next or previous name, Échap, closed by
 * another key or a click, closed and the entry opened, the other mode (the quick filter's key).
 */
export type JumpKey = "erase" | "next" | "previous" | "escape" | "close" | "open" | "mode";

/** The command line, as the keyboard sees it. */
export interface CommandLineKeys {
  /** Its field: a key pressed there is the line's. */
  field: HTMLInputElement | null;
  /** Where characters typed in a pane go. */
  letters: Letters;
  /** Types `text` at the end of the line, which takes the keyboard. */
  type: (text: string) => void;
  /** A letter for the quick jump (`letters: "quickJump"`, or typed while it shows): it opens with it, or adds it. */
  quickJump: (letter: string) => void;
  /** A character typed in a pane (`letters: "quickFilter"`): the quick filter opens with it, after the text of the tab's filter. */
  quickFilter: (letter: string) => void;
  /** The quick jump's badge shows: its keys come first. */
  jumping: boolean;
  /** A key of the quick jump while it shows. */
  jump: (key: JumpKey) => void;
  /** Entrée: runs the line. */
  submit: () => void;
  /** Gives the keyboard back to the list. */
  leave: () => void;
}

/** The quick view and the viewer, as the keyboard sees them. */
export interface ViewKeys {
  /** The viewer is open. */
  viewer: boolean;
  /** A window that waits for an answer is over everything (Copier, a conflict, « Quitter ? »): it alone has the keys. */
  covered: boolean;
  /** The quick view has the keyboard. */
  quick: boolean;
  /** The viewer, or else the quick view, plays a video or a sound: the player's keys come first (decision 185). */
  media?: boolean;
  /** The measure (Ctrl Maj U) has the keyboard, by Tab (decision 70): Rust takes the keys of the table, a character goes nowhere (decision 71). */
  usage?: boolean;
  /** Ctrl PgPréc in the measure: what is under its cursor, in the pane beside it (Retour arrière, the same action elsewhere, goes up there). */
  openUsage?: () => void;
  /** Tab in the viewer: the next of its buttons, or the previous one. */
  tab: (back: boolean) => void;
  /** An arrow in the quick view: its content moves by so many pixels. */
  scroll: (dx: number, dy: number) => void;
  /** Ctrl A in the quick view: its text selected, when it shows one. */
  selectAll: () => void;
}

/** « Rechercher partout », as the keyboard sees it. */
export interface SearchKeys {
  /** Its field, while drawn: a key pressed there is the search's. */
  field: HTMLInputElement | null;
}

/**
 * A key pressed in the field of « Rechercher partout ».
 * @param event - The `keydown`.
 * @param press - Its press.
 * @param keymap - The key table.
 * @param run - Runs an action.
 * @param field - The field.
 */
function searchKey(
  event: KeyboardEvent,
  press: KeyPress,
  keymap: readonly KeyBinding[],
  run: (action: Action) => void,
  field: HTMLInputElement,
): void {
  const own = matchKey(keymap, press, "search");
  // (with text, Suppr deletes a character)
  if (own !== null && !(own === "searchForget" && field.value !== "")) {
    event.preventDefault();
    run(own);
    return;
  }
  if (matchKey(keymap, press) === "searchEverywhere") {
    event.preventDefault();
    field.select();
    return;
  }
  // (Maj Tab would take the cursor out of the field)
  if (webViewKeyInField(press) || press.key === "Tab") event.preventDefault();
}

/** What an arrow scrolls the quick view by, in pixels. */
const ARROW_SCROLL = 40;
/** The arrows' directions, across and down. */
const ARROWS: Readonly<Record<string, readonly [number, number]>> = {
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
};

/** The viewer's actions a key held down repeats; the others open or close something, once. */
const REPEATED: readonly unknown[] = [
  "viewerPrevious",
  "viewerNext",
  "zoomIn",
  "zoomOut",
  "scrollPageUp",
  "scrollPageDown",
  "mediaBack",
  "mediaForward",
] satisfies Action[];

/** The keys of the measure once Tab has given it the keyboard (decisions 70 and 71: `disk_usage_key` in Rust); Space and F8 act only in its list of doublons (decision 202). */
const USAGE_KEYS: readonly unknown[] = [
  "otherPane",
  "up",
  "down",
  "pageUp",
  "pageDown",
  "first",
  "last",
  "open",
  "parent",
  "tabOpenUnderCursor",
  "searchStop",
  "diskUsage",
  "mark",
  "delete",
] satisfies Action[];

/** The actions a key held down never repeats, wherever the keyboard is: an editor or a terminal per repeat, the quick view or the sidebar on and off, Paramètres opened again. */
const ONCE: readonly unknown[] = ["edit", "quickView", "diskUsage", "openTerminal", "settings", "showAgents", "toggleSidebar"] satisfies Action[];

/**
 * Whether `press` is Ctrl C or Ctrl Inser, the WebView's copy of the text selected.
 * @param press - The key pressed.
 * @returns `true` for them, without another modifier.
 */
function isCopy(press: KeyPress): boolean {
  return press.ctrl && !press.alt && !press.shift && (press.key.toLowerCase() === "c" || press.key === "Insert");
}

/**
 * Whether the selection, or its caret, is in the text a preview shows.
 * @returns `false` too without a selection.
 */
function inText(): boolean {
  const node = document.getSelection()?.anchorNode;
  return !!(node instanceof Element ? node : node?.parentElement)?.closest(".hold-view-text");
}

/**
 * A key while the viewer is open: its own ones act, Tab goes round its buttons, Entrée and
 * Espace press the button that has the focus, Ctrl C copies its text, and no other key goes
 * anywhere, the panes and the command line least of all.
 * @param event - The `keydown`.
 * @param press - Its press.
 * @param keymap - The key table.
 * @param run - Runs an action.
 * @param views - The viewer.
 */
function viewerKey(event: KeyboardEvent, press: KeyPress, keymap: readonly KeyBinding[], run: (action: Action) => void, views: ViewKeys): void {
  const target = event.target instanceof Element ? event.target : null;
  if (isCopy(press)) return;
  // (a player's keys first, before the focused button's: Espace plays even after a click on the bar or « Muet », decision 185)
  const media = views.media ? matchKey(keymap, press, "media") : null;
  if (media === null && (press.key === "Enter" || press.key === " ") && target?.closest("button") && !event.repeat) return;
  event.preventDefault();
  if (press.key === "Tab" && !press.ctrl && !press.alt) {
    views.tab(press.shift);
    return;
  }
  const action = media ?? matchKey(keymap, press, "viewer");
  if (action !== null && (!event.repeat || REPEATED.includes(action))) run(action);
}

/**
 * A key while the quick view has the keyboard: the arrows, its keys of the table (Tab and Échap
 * leave it) and a text's own keys (Ctrl C, X and A, Shift and the arrows) are its own, whatever
 * it shows: meant for the text, they must touch no file.
 * @param event - The `keydown`.
 * @param press - Its press.
 * @param keymap - The key table.
 * @param run - Runs an action.
 * @param views - The quick view.
 * @returns `true` when it took the key; the others are the list's.
 */
function quickViewKey(event: KeyboardEvent, press: KeyPress, keymap: readonly KeyBinding[], run: (action: Action) => void, views: ViewKeys): boolean {
  const player = views.media ? matchKey(keymap, press, "media") : null;
  if (player !== null) {
    event.preventDefault();
    if (!event.repeat || REPEATED.includes(player)) run(player);
    return true;
  }
  const letter = press.ctrl && !press.alt && !press.shift ? press.key.toLowerCase() : "";
  if (isCopy(press) || letter === "x") {
    // (the WebView copies what is selected)
    if (letter === "x" || !inText() || document.getSelection()?.isCollapsed !== false) event.preventDefault();
    return true;
  }
  if (letter === "a") {
    event.preventDefault();
    views.selectAll();
    return true;
  }
  const arrow = press.ctrl || press.alt ? undefined : ARROWS[press.key];
  if (arrow && press.shift) {
    // (the WebView moves the end of the selection)
    if (!inText()) event.preventDefault();
    return true;
  }
  if (arrow) {
    event.preventDefault();
    views.scroll(arrow[0] * ARROW_SCROLL, arrow[1] * ARROW_SCROLL);
    return true;
  }
  const own = matchKey(keymap, press, "preview");
  if (own === null) return false;
  event.preventDefault();
  run(own);
  return true;
}

/** The quick jump's own keys, without a modifier. */
const JUMP_KEYS: Readonly<Record<string, JumpKey>> = {
  Backspace: "erase",
  ArrowDown: "next",
  ArrowUp: "previous",
  Escape: "escape",
  Enter: "open",
};

/**
 * Whether `press` is a key of the badge while it shows, which it then takes: a character typed
 * (Ctrl Alt and a letter too), Retour arrière, ↓ ↑, Échap, Entrée, the quick filter's key.
 * @param press - The key pressed.
 * @param action - What the key table makes of it.
 * @param line - The command line, the quick jump's side of it.
 * @returns `true` when the quick jump took the key.
 */
function jumpKey(press: KeyPress, action: Action | null, line: CommandLineKeys): boolean {
  const own = JUMP_KEYS[press.key];
  if (own && !press.ctrl && !press.alt && !press.shift) {
    line.jump(own);
    return true;
  }
  if (action === "quickFilter") {
    line.jump("mode");
    return true;
  }
  if (typesCharacter(press) || (action !== null && typeof action === "object" && "quickJump" in action)) {
    line.quickJump(press.key);
    return true;
  }
  return false;
}

/**
 * Whether `target` is a text field: its keys are its own (Backspace deletes, it does not go up).
 * @param target - Where the key was pressed.
 * @returns `true` for an input or a text area.
 */
function isField(target: EventTarget | null): target is HTMLInputElement | HTMLTextAreaElement {
  return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
}

/**
 * Whether `target` is in a window that waits for an answer, over the panes and the viewer.
 * @param target - Where the key was pressed.
 * @returns `false` for the viewer and for what lets the panes work (the copies, the agents).
 */
function inWindow(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest('[aria-modal="true"]:not(.hold-viewer)') !== null;
}

/**
 * What a `keydown` does: in the command line, its own keys run, Entrée runs the line, and the
 * list's keys give the keyboard back to the list and act there; in another text field, the
 * field's editing keys work and the WebView's are swallowed; in a menu or a dialog, it handles
 * its keys; anywhere else every key is swallowed but Tab (the focus moves), a key of the table
 * runs its action, and a character goes to the command line (or the quick jump). While the quick
 * jump shows, its keys go to it first. While a window waits for an answer, a key pressed out of it does nothing. The viewer, open, takes every key; the quick view its own
 * while it has the keyboard; the measure, once Tab has given it the keyboard, sends the keys of the table to Rust and types nothing. A key held down opens the editor or the quick view once. The field
 * of « Rechercher partout » takes its keys before all of them.
 * @param event - The `keydown`.
 * @param keymap - The key table of the snapshot.
 * @param act - Runs an action.
 * @param line - The command line, when there is one.
 * @param views - The quick view and the viewer, when there are some.
 * @param search - « Rechercher partout », when there is one.
 */
export function handleKey(
  event: KeyboardEvent,
  keymap: readonly KeyBinding[],
  act: (action: Action) => void,
  line?: CommandLineKeys,
  views?: ViewKeys,
  search?: SearchKeys,
): void {
  if (event.isComposing) return;
  if (views?.covered && !inWindow(event.target)) {
    // (from nowhere, Tab goes into it)
    if (event.key !== "Tab") event.preventDefault();
    return;
  }
  const run = (action: Action) => {
    if (!event.repeat || !ONCE.includes(action)) act(action);
  };
  const press = pressOf(event);
  if (search?.field && event.target === search.field) {
    searchKey(event, press, keymap, run, search.field);
    return;
  }
  if (views?.viewer && !views.covered) {
    viewerKey(event, press, keymap, run, views);
    return;
  }
  if (line?.field && event.target === line.field) {
    const own = matchKey(keymap, press, "line");
    if (own !== null) {
      event.preventDefault();
      run(own);
    } else if (press.key === "Enter" && !press.ctrl && !press.alt && !press.shift) {
      event.preventDefault();
      line.submit();
    } else if (leavesLine(press, line.field.value)) {
      event.preventDefault();
      line.leave();
      const action = matchKey(keymap, press);
      if (action !== null) run(action);
    } else if (webViewKeyInField(press)) {
      event.preventDefault();
    }
    return;
  }
  if (isField(event.target)) {
    if (webViewKeyInField(press)) event.preventDefault();
    // (Ctrl F from any field of the window: the path's, a rename)
    if (matchKey(keymap, press) === "searchEverywhere" && !event.target.closest('[role="dialog"]')) run("searchEverywhere");
    return;
  }
  if (event.target instanceof Element && event.target.closest('[role="menu"], [role="dialog"], [role="alertdialog"]')) return;
  if (views?.quick && !line?.jumping && quickViewKey(event, press, keymap, run, views)) return;
  const action = matchKey(keymap, press);
  if (views?.usage) {
    // (only the measure's keys act, as Rust's `disk_usage_key` takes them; every other key, a
    // file's key the window would handle itself (Maj F10, Ctrl S…) included, does nothing, and
    // nothing is typed in the command line)
    if (action === null && press.key === "Tab" && !press.ctrl && !press.alt) return;
    event.preventDefault();
    if (press.key === "PageUp" && press.ctrl && !press.alt && !press.shift) {
      if (!event.repeat) views.openUsage?.();
      return;
    }
    if (action !== null && USAGE_KEYS.includes(action)) run(action);
    return;
  }
  if (line?.jumping) {
    if (MODIFIER_KEYS.has(press.key)) return;
    if (jumpKey(press, action, line)) {
      event.preventDefault();
      return;
    }
    line.jump("close");
  }
  if (action === null && press.key === "Tab" && !press.ctrl && !press.alt) return;
  event.preventDefault();
  if (action !== null) run(action);
  else if (line && typesCharacter(press)) {
    if (line.letters === "quickFilter") line.quickFilter(press.key);
    else if (line.letters === "quickJump") line.quickJump(press.key);
    else line.type(press.key);
  }
}

/**
 * Listens to the window's keys, and swallows the native context menu and the middle button's
 * scroll. Shift let go is told to `released`: it ends a run of Shift ↑ ↓. A key pressed in the
 * viewer or in a window, and still held once it has closed, does nothing more: F3 would open the viewer
 * again, Entrée the folder under the cursor.
 * @param target - The window.
 * @param current - The key table, the action runner, what to do when Shift is let go, the command line and the views, of the moment.
 * @returns A function that stops listening.
 */
export function installKeyboard(
  target: Window,
  current: () => {
    keymap: readonly KeyBinding[];
    run: (action: Action) => void;
    released?: () => void;
    line?: CommandLineKeys;
    views?: ViewKeys;
    search?: SearchKeys;
  },
): () => void {
  // the keys pressed in the viewer or a window, until they are let go
  const held = new Set<string>();
  const onKey = (event: KeyboardEvent) => {
    const { keymap, run, line, views, search } = current();
    if (!event.repeat) held.delete(event.code);
    if (views && (views.viewer || views.covered)) held.add(event.code);
    else if (held.has(event.code)) {
      event.preventDefault();
      return;
    }
    handleKey(event, keymap, run, line, views, search);
  };
  const onKeyUp = (event: KeyboardEvent) => {
    held.delete(event.code);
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

/**
 * The digit 1 to 9 of a key, by its place, as the rest of Hold reads them: AZERTY's top row
 * gives & é " without Shift; the keypad's, with Verr Num.
 * @param event - The key.
 * @returns The digit, or `null`.
 */
export function digitOf(event: { code: string; key: string }): number | null {
  const d = /^(Digit|Numpad)([1-9])$/.exec(event.code);
  if (d === null || (d[1] === "Numpad" && event.key !== d[2])) return null;
  return Number(d[2]);
}
