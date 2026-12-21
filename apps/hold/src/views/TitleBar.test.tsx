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
  render(<TitleBar path="D:\Projets\berth" split={false} onSplit={() => {}} />);
  expect(screen.getByText("Fichiers")).toBeTruthy();
  expect(screen.getByText("D:\\Projets\\berth")).toBeTruthy();
});

test("the three buttons minimise, maximise and close the window", () => {
  render(<TitleBar path="" split={false} onSplit={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: "Réduire" }));
  fireEvent.click(screen.getByRole("button", { name: "Agrandir" }));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(calls).toEqual(["minimize", "toggleMaximize", "close"]);
});

test("the bar drags the window, its buttons do not", () => {
  const { container } = render(<TitleBar path="C:\" split={false} onSplit={() => {}} />);
  const grip = container.querySelector("[data-tauri-drag-region]");
  expect(grip?.textContent).toContain("Fichiers");
  for (const button of screen.getAllByRole("button")) {
    expect(button.closest("[data-tauri-drag-region]")).toBeNull();
  }
});

test("« Deux volets » sits before Réduire, pressed with two panes, and toggles them", () => {
  const onSplit = vi.fn();
  const { rerender } = render(<TitleBar path="" split={false} onSplit={onSplit} />);
  const button = screen.getByRole("button", { name: "Deux volets" });
  expect(button.getAttribute("title")).toBe("Deux volets");
  expect(button.getAttribute("aria-pressed")).toBe("false");
  const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
  expect(names).toEqual(["Deux volets", "Réduire", "Agrandir", "Fermer"]);
  fireEvent.click(button);
  expect(onSplit).toHaveBeenCalledTimes(1);
  expect(calls).toEqual([]);
  rerender(<TitleBar path="" split onSplit={onSplit} />);
  expect(screen.getByRole("button", { name: "Deux volets" }).getAttribute("aria-pressed")).toBe("true");
});
