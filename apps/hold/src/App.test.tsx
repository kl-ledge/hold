// @vitest-environment jsdom
import { render } from "@testing-library/react";
import { expect, test, vi } from "vitest";

vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));
const { App } = await import("./App");

test("the window's root renders its title bar", () => {
  const { container } = render(<App />);
  expect(container.querySelector("header")).not.toBeNull();
});
