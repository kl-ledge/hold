import { createContext, useContext } from "react";
import type { Action, KeyBinding } from "./snapshot";

/** The words of `docs/shortcuts.md` for the key names of the table. */
const NAMES: Record<string, string> = {
  Shift: "Maj",
  Enter: "Entrée",
  Backspace: "Retour arrière",
  Escape: "Échap",
  Delete: "Suppr",
  Insert: "Inser",
  Home: "Début",
  End: "Fin",
  PageUp: "PgPréc",
  PageDown: "PgSuiv",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  " ": "Espace",
};

/**
 * A combination of the table as `docs/shortcuts.md` writes it: `Ctrl+Shift+F3` is
 * « Ctrl Maj F3 », `Alt+Digit1` « Alt 1 », `Backspace` « Retour arrière ».
 * @param keys - A combination of the key table.
 * @returns Its words.
 */
export function keyWords(keys: string): string {
  const parts = keys.endsWith("++") ? [...keys.slice(0, -2).split("+").filter(Boolean), "+"] : keys.split("+");
  return parts.map((p) => NAMES[p] ?? p.replace(/^Digit([0-9])$/, "$1")).join(" ");
}

/**
 * Whether two actions are the same (`{ tabGo: 3 }` is compared by its number).
 * @param a - An action.
 * @param b - Another.
 * @returns `true` when they are the same.
 */
const same = (a: Action, b: Action) => (typeof a === "string" || typeof b === "string" ? a === b : JSON.stringify(a) === JSON.stringify(b));

/**
 * The first key of `action` in `keymap`, in words, or `null` when the action has no key.
 * @param keymap - The snapshot's key table, as the settings make it.
 * @param action - The action.
 * @returns « Ctrl T », or `null`.
 */
export function keyOf(keymap: readonly KeyBinding[], action: Action): string | null {
  const binding = keymap.find((b) => same(b.action, action));
  return binding ? keyWords(binding.keys) : null;
}

/**
 * A label with the action's key in brackets: « Nouvel onglet (Ctrl T) », or the label alone
 * when the action has no key.
 * @param label - The label.
 * @param key - The key in words, or `null`.
 * @returns The label.
 */
export const withKey = (label: string, key: string | null) => (key ? `${label} (${key})` : label);

/** The snapshot's key table, for the labels that name a key. */
export const KeymapContext = createContext<readonly KeyBinding[]>([]);

/**
 * The key of `action` in the snapshot's table, in words.
 * @param action - The action.
 * @returns « Ctrl T », or `null` when the action has no key.
 */
export function useKey(action: Action): string | null {
  return keyOf(useContext(KeymapContext), action);
}
