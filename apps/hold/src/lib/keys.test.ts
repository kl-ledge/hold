import { expect, test } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { keyOf, keyWords, withKey } from "./keys";
import type { KeyBinding } from "./snapshot";

const keymap = fixture.keymap as KeyBinding[];

test("a combination reads as docs/shortcuts.md writes it", () => {
  expect(keyWords("Ctrl+Shift+F3")).toBe("Ctrl Maj F3");
  expect(keyWords("Alt+Digit1")).toBe("Alt 1");
  expect(keyWords("Backspace")).toBe("Retour arrière");
  expect(keyWords("Alt+ArrowLeft")).toBe("Alt ←");
  expect(keyWords("Ctrl+\\")).toBe("Ctrl \\");
  expect(keyWords("Ctrl++")).toBe("Ctrl +");
});

test("an action's first key, or none", () => {
  expect(keyOf(keymap, "tabNew")).toBe("Ctrl T");
  expect(keyOf(keymap, "parent")).toBe("Retour arrière");
  expect(keyOf(keymap, { tabGo: 3 })).toBe("Alt 3");
  expect(keyOf(keymap, "tabLock")).toBeNull();
  expect(keyOf([{ keys: "Ctrl+N", action: "tabNew" }], "tabNew")).toBe("Ctrl N");
  expect(withKey("Nouvel onglet", "Ctrl N")).toBe("Nouvel onglet (Ctrl N)");
  expect(withKey("Nouvel onglet", null)).toBe("Nouvel onglet");
});
