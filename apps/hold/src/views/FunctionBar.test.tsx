// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { FunctionKey } from "../lib/snapshot";
import { FunctionBar } from "./FunctionBar";

const keys = fixture.functionKeys as FunctionKey[];

afterEach(cleanup);

test("seven buttons, their keys read from the key table, then their labels", () => {
  render(<FunctionBar keys={keys} act={() => {}} />);
  const buttons = screen.getAllByRole("button");
  expect(buttons.map((b) => b.textContent)).toEqual([
    "F3 Voir",
    "F4 Modifier",
    "F5 Copier",
    "F6 Déplacer",
    "F7 Nouveau dossier",
    "F8 Supprimer",
    "Alt F4 Quitter",
  ]);
  expect(screen.getByRole("group", { name: "Touches de fonction" })).toBeTruthy();
});

test("F5 to F8 work (lot 3): each click is its key's action", () => {
  const act = vi.fn();
  render(<FunctionBar keys={keys} act={act} />);
  for (const [name, action] of [
    ["F5 Copier", "copyToOther"],
    ["F6 Déplacer", "moveToOther"],
    ["F7 Nouveau dossier", "newFolder"],
    ["F8 Supprimer", "delete"],
  ] as const) {
    const button = screen.getByRole("button", { name });
    expect(button.getAttribute("aria-disabled"), name).toBeNull();
    fireEvent.click(button);
    expect(act, name).toHaveBeenLastCalledWith(action);
  }
});

test("F3 and F4 work (lot 4), a greyed key does nothing; Quitter quits", () => {
  const act = vi.fn();
  const bar = render(<FunctionBar keys={keys.map((k) => ({ ...k, enabled: k.action !== "view" }))} act={act} />);
  const greyed = screen.getByRole("button", { name: "F3 Voir" });
  expect(greyed.getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(greyed);
  expect(act).not.toHaveBeenCalled();
  bar.rerender(<FunctionBar keys={keys} act={act} />);
  for (const [name, action] of [
    ["F3 Voir", "view"],
    ["F4 Modifier", "edit"],
  ] as const) {
    const button = screen.getByRole("button", { name });
    expect(button.getAttribute("aria-disabled"), name).toBeNull();
    fireEvent.click(button);
    expect(act, name).toHaveBeenLastCalledWith(action);
  }
  const quit = screen.getByRole("button", { name: "Alt F4 Quitter" });
  expect(quit.getAttribute("aria-disabled")).toBeNull();
  fireEvent.click(quit);
  expect(act).toHaveBeenCalledWith("quit");
});

test("an action without a key shows its label alone; a changed key shows", () => {
  const changed = keys.map((k) => (k.action === "view" ? { ...k, key: null } : k.action === "quit" ? { ...k, key: "Ctrl Q" } : k));
  render(<FunctionBar keys={changed} act={() => {}} />);
  expect(screen.getAllByRole("button")[0]!.textContent).toBe("Voir");
  expect(screen.getAllByRole("button")[6]!.textContent).toBe("Ctrl Q Quitter");
});

test("a click does not take the keyboard from the list", () => {
  render(<FunctionBar keys={keys} act={() => {}} />);
  const quit = screen.getByRole("button", { name: "Alt F4 Quitter" });
  const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
  quit.dispatchEvent(down);
  expect(down.defaultPrevented).toBe(true);
});

test("under 1080 px a label is short (F7 Dossier) and the tooltip gives it whole; the name is always whole", () => {
  const before = window.matchMedia;
  const width = (px: number) => {
    window.matchMedia = (query: string) =>
      ({
        matches: query === "(width < 1080px)" && px < 1080,
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList;
  };
  try {
    width(720);
    render(<FunctionBar keys={keys} act={() => {}} />);
    const f7 = screen.getByRole("button", { name: "F7 Nouveau dossier" });
    expect(f7.getAttribute("title")).toBe("F7 Nouveau dossier");
    expect(f7.querySelector(".hold-fkey-label")?.getAttribute("data-short")).toBe("Dossier");
    expect(screen.getByRole("button", { name: "F5 Copier" }).querySelector(".hold-fkey-label")?.hasAttribute("data-short")).toBe(false);
    cleanup();
    width(1280);
    render(<FunctionBar keys={keys} act={() => {}} />);
    expect(screen.getByRole("button", { name: "F7 Nouveau dossier" }).hasAttribute("title")).toBe(false);
  } finally {
    window.matchMedia = before;
  }
});
