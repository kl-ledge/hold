// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Indicator } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ minimize: () => Promise.resolve(), toggleMaximize: () => Promise.resolve(), close: () => Promise.resolve() }),
}));

const { CopiesIndicator } = await import("./CopiesIndicator");
const { TitleBar } = await import("./TitleBar");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const indicator: Indicator = {
  percent: 62,
  percentText: "62 %",
  time: "0:41",
  more: "+2",
  label: "Copies en cours : 62 %, 2 en attente",
};

test("the icon, the percent, the mini bar, the time and « +2 »; its label and tip", () => {
  render(<CopiesIndicator indicator={indicator} />);
  const button = screen.getByRole("button", { name: "Copies en cours : 62 %, 2 en attente" });
  expect(button.title).toBe("Copies en cours : 62 %, 2 en attente");
  expect(button.querySelector("svg")).toBeTruthy();
  expect(button.querySelector(".hold-chip-percent")?.textContent).toBe("62 %");
  expect((button.querySelector(".hold-chip-bar > span") as HTMLElement).style.width).toBe("62%");
  expect(button.querySelector(".hold-chip-time")?.textContent).toBe("0:41");
  expect(button.querySelector(".hold-chip-more")?.textContent).toBe("+2");
});

test("paused, « en pause » instead of the time; nothing waiting, no « +N »; time unknown, none", () => {
  const { rerender, container } = render(<CopiesIndicator indicator={{ ...indicator, time: "en pause", more: null }} />);
  expect(container.querySelector(".hold-chip-time")?.textContent).toBe("en pause");
  expect(container.querySelector(".hold-chip-more")).toBeNull();
  rerender(<CopiesIndicator indicator={{ ...indicator, time: null }} />);
  expect(container.querySelector(".hold-chip-time")).toBeNull();
});

test("a click opens the copies window again", () => {
  render(<CopiesIndicator indicator={indicator} />);
  fireEvent.click(screen.getByRole("button"));
  expect(invoke).toHaveBeenCalledWith("ops_window", { window: "open" });
});

test("in the title bar: after « Mise à jour prête », before « Deux volets »", () => {
  render(<TitleBar path="D:\Projets\berth" update={{ state: "ready", version: "0.2.0" }} split={false} onSplit={() => {}} indicator={indicator} />);
  const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent);
  const at = names.indexOf("Copies en cours : 62 %, 2 en attente");
  expect(names[at - 1]).toBe("Mise à jour prête · 0.2.0");
  expect(names[at + 1]).toBe("Deux volets");
});

test("no indicator, no button", () => {
  render(<TitleBar path="" update={{ state: "idle" }} split={false} onSplit={() => {}} indicator={null} />);
  expect(screen.queryByRole("button", { name: /Copies en cours/ })).toBeNull();
});
