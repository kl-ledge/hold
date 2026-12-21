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

const installs: string[] = [];
vi.mock("../lib/ipc", () => ({
  intents: { installUpdate: () => (installs.push("install"), Promise.resolve()) },
}));

const { TitleBar } = await import("./TitleBar");

beforeEach(() => {
  calls.length = 0;
  installs.length = 0;
});

const idle = { state: "idle" } as const;
afterEach(cleanup);

test("the bar shows « Fichiers » and the active tab's path", () => {
  render(<TitleBar path="D:\Projets\berth" update={idle} />);
  expect(screen.getByText("Fichiers")).toBeTruthy();
  expect(screen.getByText("D:\\Projets\\berth")).toBeTruthy();
});

test("the three buttons minimise, maximise and close the window", () => {
  render(<TitleBar path="" update={idle} />);
  fireEvent.click(screen.getByRole("button", { name: "Réduire" }));
  fireEvent.click(screen.getByRole("button", { name: "Agrandir" }));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(calls).toEqual(["minimize", "toggleMaximize", "close"]);
});

test("the bar drags the window, its buttons do not", () => {
  const { container } = render(<TitleBar path="C:\" update={{ state: "ready", version: "0.2.0" }} />);
  const grip = container.querySelector("[data-tauri-drag-region]");
  expect(grip?.textContent).toContain("Fichiers");
  for (const button of screen.getAllByRole("button")) {
    expect(button.closest("[data-tauri-drag-region]")).toBeNull();
  }
});

test("a ready update shows the mockup's pill, and a click installs it", () => {
  render(<TitleBar path="" update={{ state: "ready", version: "0.2.0" }} />);
  const pill = screen.getByRole("button", { name: "Mise à jour prête · 0.2.0" });
  expect(pill.getAttribute("title")).toBe("Installer Hold 0.2.0 : Hold se ferme, s'installe et se rouvre");
  fireEvent.click(pill);
  expect(installs).toEqual(["install"]);
});

test("while it installs, the pill says so and no longer acts", () => {
  render(<TitleBar path="" update={{ state: "installing", version: "0.2.0" }} />);
  expect(screen.getByText("Installation de 0.2.0…")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Mise à jour/ })).toBeNull();
});

test("no pill otherwise", () => {
  for (const update of [
    idle,
    { state: "checking" },
    { state: "upToDate" },
    { state: "downloading", version: "0.2.0" },
    { state: "failed" },
  ] as const) {
    const { container, unmount } = render(<TitleBar path="" update={update} />);
    expect(container.querySelector(".hold-update")).toBeNull();
    unmount();
  }
});
