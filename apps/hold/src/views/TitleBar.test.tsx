// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const calls: string[] = [];
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    minimize: () => (calls.push("minimize"), Promise.resolve()),
    toggleMaximize: () => (calls.push("toggleMaximize"), Promise.resolve()),
    close: () => (calls.push("close"), Promise.resolve()),
  }),
}));

const { TitleBar } = await import("./TitleBar");

beforeEach(() => {
  calls.length = 0;
});
afterEach(cleanup);

test("the bar shows « Fichiers » and the active tab's path", () => {
  render(<TitleBar path="D:\Projets\berth" />);
  expect(screen.getByText("Fichiers")).toBeTruthy();
  expect(screen.getByText("D:\\Projets\\berth")).toBeTruthy();
});

test("the three buttons minimise, maximise and close the window", () => {
  render(<TitleBar path="" />);
  fireEvent.click(screen.getByRole("button", { name: "Réduire" }));
  fireEvent.click(screen.getByRole("button", { name: "Agrandir" }));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(calls).toEqual(["minimize", "toggleMaximize", "close"]);
});

test("the bar drags the window, its buttons do not", () => {
  const { container } = render(<TitleBar path="C:\" />);
  const grip = container.querySelector("[data-tauri-drag-region]");
  expect(grip?.textContent).toContain("Fichiers");
  for (const button of screen.getAllByRole("button")) {
    expect(button.closest("[data-tauri-drag-region]")).toBeNull();
  }
});
