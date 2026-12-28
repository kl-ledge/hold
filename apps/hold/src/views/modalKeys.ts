import { keepRunOffPanes } from "../lib/secondPress";

/** Keys a button of a dialog keeps: the focus moves, Space and Entrée press it. */
const BUTTON_KEYS = new Set(["Tab", " ", "Enter", "Shift", "Control", "Alt"]);

/**
 * The keys every operation window shares, on a `keydown` inside it: Échap runs `escape`; Entrée
 * presses the button that has the focus, or runs `enter` from a field or a list; on a button,
 * any other key (F5, Ctrl R, Alt…) is swallowed, so that the WebView never acts on it (in a
 * field, the window's keyboard does that already).
 * @param event - The `keydown`.
 * @param escape - Échap.
 * @param enter - Entrée outside a button, or `undefined` when nothing runs then.
 * @returns `true` when the key was handled here.
 */
export function modalKey(event: React.KeyboardEvent, escape: () => void, enter?: () => void): boolean {
  const target = event.target;
  const onButton = target instanceof HTMLButtonElement;
  if (event.key === "Escape") {
    event.preventDefault();
    escape();
    return true;
  }
  if (event.key === "Enter" && !event.ctrlKey && !event.altKey && !event.shiftKey) {
    event.preventDefault();
    if (onButton) target.click();
    else enter?.();
    return true;
  }
  if (onButton && !BUTTON_KEYS.has(event.key)) event.preventDefault();
  return false;
}

/** What takes the focus for itself under a click. */
const TAKES_FOCUS = "button, input, select, textarea, label, a, [tabindex]";

/**
 * A press of the mouse in a window over the panes, on its backdrop or on a text: the focus stays on what has it in the
 * window, where the keys are then still its own. Nothing for a press on a button, a field or a list.
 * @param event - The `mousedown`.
 */
export function keepFocus(event: React.MouseEvent): void {
  if (!(event.target instanceof Element && event.target.closest(TAKES_FOCUS))) event.preventDefault();
}

/**
 * A click in a window over the panes that an answer closes: the presses that follow it in a hurry never reach the panes
 * behind (a double click there opens a file, or runs a program). The next window hears them.
 * @param event - The `click`.
 */
export function keepRun(event: React.MouseEvent): void {
  keepRunOffPanes(event, ".hold-modal-backdrop");
}

/**
 * Puts the keyboard in `field` with `select` selected (UTF-16 units, as the snapshot gives them).
 * @param field - The field, once drawn.
 * @param select - The selection.
 */
export function focusField(field: HTMLInputElement | null, select: readonly [number, number]): void {
  if (!field) return;
  field.focus();
  field.setSelectionRange(select[0], select[1]);
}

/**
 * Tab and Maj Tab inside `box`, from its last button to its first and back: the keyboard never leaves it for what is
 * behind. Nothing for another key.
 * @param box - What keeps the keyboard.
 * @param event - The `keydown`.
 * @param stop - A selector: what takes the keyboard there.
 * @returns `true` when the key was Tab, handled here.
 */
export function tabWithin(box: HTMLElement, event: { key: string; shiftKey: boolean; preventDefault: () => void }, stop = "button, input"): boolean {
  if (event.key !== "Tab") return false;
  event.preventDefault();
  const stops = [...box.querySelectorAll<HTMLElement>(stop)].filter((el) => !el.hasAttribute("disabled"));
  const on = document.activeElement;
  const at = stops.findIndex((el) => el === on);
  if (at >= 0) {
    stops[(at + (event.shiftKey ? stops.length - 1 : 1)) % stops.length]?.focus();
    return true;
  }
  // (from a line of a list: its own first button, or the one before it)
  const after = stops.findIndex((el) => on !== null && !!(on.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING));
  const next = event.shiftKey ? (after < 0 ? stops.length : after) - 1 : after;
  stops[(next + stops.length) % stops.length]?.focus();
  return true;
}
