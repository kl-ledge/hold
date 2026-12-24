// @vitest-environment jsdom
import { renderHook } from "@testing-library/react";
import { expect, test } from "vitest";
import { accentTints, useRootAccent } from "./accent";
import type { AccentWorn } from "./snapshot";

test("an accent's tints: Hold's own, Berth's, or none for coral", () => {
  expect(accentTints({ kind: "hold", name: "sage" })).toEqual({ name: "Sauge", light: "#4f7d4a", dark: "#8cc084" });
  expect(accentTints({ kind: "hold", name: "coral" })).toBeNull();
  expect(accentTints({ kind: "berth", light: "#2f63c8", dark: "#7aa2f7", windows: false })).toEqual({ light: "#2f63c8", dark: "#7aa2f7" });
  expect(accentTints({ kind: "berthWindowsUnread" })).toBeNull();
});

test("the worn accent goes on the root, and leaves it for coral", () => {
  const root = document.documentElement;
  const { rerender } = renderHook((accent: AccentWorn) => useRootAccent(accent), { initialProps: { kind: "hold", name: "blue" } as AccentWorn });
  expect(root.dataset.accent).toBe("worn");
  expect(root.style.getPropertyValue("--hold-accent-light")).toBe("#2f63c8");
  expect(root.style.getPropertyValue("--hold-accent-dark")).toBe("#7aa2f7");
  rerender({ kind: "hold", name: "coral" });
  expect(root.dataset.accent).toBeUndefined();
  expect(root.style.getPropertyValue("--hold-accent-light")).toBe("");
});
