// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { QuickJump } from "./QuickJump";

afterEach(cleanup);

test("the badge: « Saut rapide », then the text typed and a caret", () => {
  render(<QuickJump text="éc" />);
  const badge = screen.getByRole("status", { name: "Saut rapide" });
  expect(badge.querySelector(".hold-jump-label")?.textContent).toBe("Saut rapide");
  expect(badge.querySelector(".hold-jump-text")?.textContent).toBe("éc");
  expect(badge.querySelector(".hold-jump-caret")).not.toBeNull();
});
