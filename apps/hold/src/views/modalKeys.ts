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
