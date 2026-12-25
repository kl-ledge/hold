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
  opsWindow: () => Promise.resolve(),
}));

const { TitleBar } = await import("./TitleBar");

beforeEach(() => {
  calls.length = 0;
  installs.length = 0;
});

const idle = { state: "idle" } as const;
afterEach(cleanup);

test("the bar shows « Fichiers », then the search, then the buttons, and no path", () => {
  const { container } = render(<TitleBar update={idle} split={false} onSplit={() => {}} />);
  expect(screen.getByText("Fichiers")).toBeTruthy();
  const parts = [...container.querySelector(".hold-titlebar")!.children];
  expect(parts).toHaveLength(3);
  expect(parts[0]!.textContent).toBe("Fichiers");
  expect(parts[1]!.contains(screen.getByRole("searchbox", { name: "Rechercher" }))).toBe(true);
  expect(parts[2]!.contains(screen.getByRole("button", { name: "Fermer" }))).toBe(true);
});

test("the three buttons minimise, maximise and close the window", () => {
  render(<TitleBar update={idle} split={false} onSplit={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: "Réduire" }));
  fireEvent.click(screen.getByRole("button", { name: "Agrandir" }));
  fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
  expect(calls).toEqual(["minimize", "toggleMaximize", "close"]);
});

test("the bar drags the window, its buttons do not", () => {
  const { container } = render(<TitleBar update={{ state: "ready", version: "0.2.0" }} split={false} onSplit={() => {}} />);
  const grip = container.querySelector("[data-tauri-drag-region]");
  expect(grip?.textContent).toContain("Fichiers");
  for (const button of screen.getAllByRole("button")) {
    expect(button.closest("[data-tauri-drag-region]")).toBeNull();
  }
});

test("« Deux volets » then the gear sit before Réduire; « Deux volets » is pressed with two panes, and toggles them", () => {
  const onSplit = vi.fn();
  const { rerender } = render(<TitleBar update={idle} split={false} onSplit={onSplit} />);
  const button = screen.getByRole("button", { name: "Deux volets" });
  expect(button.getAttribute("title")).toBe("Deux volets");
  expect(button.getAttribute("aria-pressed")).toBe("false");
  const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
  expect(names).toEqual(["Deux volets", "Paramètres", "Réduire", "Agrandir", "Fermer"]);
  fireEvent.click(button);
  expect(onSplit).toHaveBeenCalledTimes(1);
  expect(calls).toEqual([]);
  rerender(<TitleBar update={idle} split onSplit={onSplit} />);
  expect(screen.getByRole("button", { name: "Deux volets" }).getAttribute("aria-pressed")).toBe("true");
});

test("a ready update shows the mockup's pill, and a click installs it", () => {
  render(<TitleBar update={{ state: "ready", version: "0.2.0" }} split={false} onSplit={() => {}} />);
  const pill = screen.getByRole("button", { name: "Mise à jour prête · 0.2.0" });
  expect(pill.getAttribute("title")).toBe("Installer Hold 0.2.0 : Hold se ferme, s'installe et se rouvre");
  fireEvent.click(pill);
  expect(installs).toEqual(["install"]);
});

test("while it installs, the pill says so and no longer acts", () => {
  render(<TitleBar update={{ state: "installing", version: "0.2.0" }} split={false} onSplit={() => {}} />);
  expect(document.querySelector(".hold-update-installing")!.textContent).toBe("Installation de 0.2.0…");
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
    const { container, unmount } = render(<TitleBar update={update} split={false} onSplit={() => {}} />);
    expect(container.querySelector(".hold-update")).toBeNull();
    unmount();
  }
});

test("the gear opens Paramètres", () => {
  let opened = 0;
  render(<TitleBar update={idle} split={false} onSplit={() => {}} onSettings={() => (opened += 1)} />);
  fireEvent.click(screen.getByRole("button", { name: "Paramètres" }));
  expect(opened).toBe(1);
});

test("a right click on the bar's background opens its menu: « Paramètres » opens the window; Escape closes it", () => {
  let opened = 0;
  const { container } = render(<TitleBar update={idle} split={false} onSplit={() => {}} onSettings={() => (opened += 1)} />);
  const grip = container.querySelector(".hold-titlebar-grip")!;
  fireEvent.contextMenu(grip, { clientX: 300 });
  const menu = screen.getByRole("menu", { name: "Barre de titre" });
  expect((menu as HTMLElement).style.left).toBe("300px");
  fireEvent.click(screen.getByRole("menuitem", { name: "Paramètres" }));
  expect(opened).toBe(1);
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.contextMenu(grip, { clientX: 300 });
  fireEvent.keyDown(screen.getByRole("menuitem", { name: "Paramètres" }), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(opened).toBe(1);
});

test("the bar's menu keeps the focus: Tab and the arrows stay on its choice, the menu stays reachable by Escape", () => {
  const { container } = render(<TitleBar update={idle} split={false} onSplit={() => {}} onSettings={() => {}} />);
  fireEvent.contextMenu(container.querySelector(".hold-titlebar-grip")!, { clientX: 300 });
  const item = screen.getByRole("menuitem", { name: "Paramètres" });
  expect(document.activeElement).toBe(item);
  for (const key of ["Tab", "ArrowDown", "ArrowUp"]) {
    // (fireEvent answers false when the handler prevented the browser's default: Tab does not leave the menu)
    expect(fireEvent.keyDown(item, { key, shiftKey: false })).toBe(false);
    expect(document.activeElement).toBe(item);
  }
  expect(fireEvent.keyDown(item, { key: "Tab", shiftKey: true })).toBe(false);
  expect(screen.getByRole("menu", { name: "Barre de titre" })).toBeTruthy();
});

test("a right click on a button of the bar does not open the bar's menu", () => {
  render(<TitleBar update={idle} split={false} onSplit={() => {}} />);
  for (const name of ["Deux volets", "Paramètres", "Réduire", "Fermer"]) {
    fireEvent.contextMenu(screen.getByRole("button", { name }));
    expect(screen.queryByRole("menu")).toBeNull();
  }
});
