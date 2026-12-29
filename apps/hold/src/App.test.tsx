// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import agentsFixture from "../../../crates/hold-core/tests/fixtures/agents.json";
import diskUsage from "../../../crates/hold-core/tests/fixtures/disk_usage.json";
import linkFixture from "../../../crates/hold-core/tests/fixtures/link.json";
import rows from "../../../crates/hold-core/tests/fixtures/rows.json";
import fixture from "../../../crates/hold-core/tests/fixtures/snapshot.json";
import { version } from "../package.json";
import type { Snapshot } from "./lib/snapshot";

const answers: Record<string, unknown> = { get_snapshot: fixture, rows };
/** The fixture in two panes: the right one a copy of the left, on another tab id. */
const split = (): unknown => {
  const right = structuredClone(fixture.panes[0]!);
  right.tab.id = 9;
  right.tabs = [{ id: 9, title: "berth", locked: false, kind: null }];
  right.activeTab = 0;
  return { ...fixture, split: true, panes: [fixture.panes[0], right], activePane: 0 };
};
const invoke = vi.fn(async (command: string, args?: unknown) => (args === null ? undefined : answers[command]));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));
// (the drag and drop listener, PR 15: views/DragDrop.test.tsx drives it)
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ listen: () => Promise.resolve(() => {}) }) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string, args: unknown) => invoke(command, args) }));
/** The listeners of Rust's events, to publish a snapshot by hand. */
const listeners: Record<string, (event: { payload: unknown }) => void> = {};
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, handler: (event: { payload: unknown }) => void) => {
    listeners[name] = handler;
    return Promise.resolve(() => {});
  },
}));
const { App } = await import("./App");

afterEach(cleanup);

test("the window's root renders its title bar", () => {
  const { container } = render(<App />);
  expect(container.querySelector("header")).not.toBeNull();
});

test("the window shows the snapshot: tabs, path, rows, alert and summary; the sidebar by default", async () => {
  const { container, getByText, getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  expect(getByRole("complementary", { name: "Barre latérale" })).toBeTruthy();
  expect(getByRole("button", { name: "Barre latérale" }).getAttribute("aria-pressed")).toBe("true");
  expect(container.querySelector("header")?.textContent).not.toContain("D:\\Projets");
  expect([...container.querySelectorAll('[role="tab"]')].map((t) => t.textContent)).toEqual(["moi", "berth"]);
  expect(getByRole("alert").textContent).toBe("Accès refusé : D:\\System Volume Information");
  await waitFor(() => expect(getByText("README")).toBeTruthy());
  expect(getByText("1 dossier · 2 fichiers, 24,3 Ko")).toBeTruthy();
  expect(getByText("Nom ↑")).toBeTruthy();
});

test("a key of the table goes to Rust as an action", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", cancelable: true }));
  expect(invoke).toHaveBeenCalledWith("act", { action: "down", pageRows: expect.any(Number), columns: 1 });
});

test("Alt F1 and Alt F2 open the drives popup of the only pane, on its drive; Échap closes it", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  for (const key of ["F1", "F2"]) {
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key, code: key, altKey: true, cancelable: true }));
    });
    const menu = getByRole("menu", { name: "Lecteurs, Volet gauche" });
    expect(document.activeElement?.textContent).toContain("Disque local");
    expect(getByRole("button", { name: "D:" }).getAttribute("aria-expanded")).toBe("true");
    act(() => {
      menu.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(queryByRole("menu")).toBeNull();
  }
  // told to Rust, which closes the quick view when it hides that pane
  expect(invoke.mock.calls.filter(([c]) => c === "act").map(([, args]) => (args as { action: string }).action)).toEqual([
    "drivesLeft",
    "drivesRight",
  ]);
});

test("two panes: named left and right, Alt F2 opens the right one's drives, « Deux volets » pressed", async () => {
  answers.get_snapshot = split();
  try {
    const { getByRole, getAllByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Volet droit" })).toBeTruthy());
    expect(getByRole("region", { name: "Volet gauche" }).classList.contains("is-active")).toBe(true);
    expect(getByRole("button", { name: "Deux volets" }).getAttribute("aria-pressed")).toBe("true");
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "F2", code: "F2", altKey: true, cancelable: true }));
    });
    expect(getByRole("menu", { name: "Lecteurs, Volet droit" })).toBeTruthy();
    expect(getAllByRole("menu")).toHaveLength(1);
    invoke.mockClear();
    act(() => {
      getByRole("button", { name: "Deux volets" }).click();
    });
    expect(invoke).toHaveBeenCalledWith("act", { action: "twoPanes", pageRows: expect.any(Number), columns: 1 });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Num+ opens « Marquer » on the active tab, Num- « Démarquer »; the state is not asked", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "+", code: "NumpadAdd", cancelable: true }));
  });
  const field = getByRole("textbox", { name: "Marquer" });
  expect(document.activeElement).toBe(field);
  act(() => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  });
  expect(queryByRole("dialog")).toBeNull();
  expect(invoke).toHaveBeenCalledWith("mark_mask", { tab: fixture.panes[0]!.tab.id, mask: "*.*", mark: true });
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "-", code: "NumpadSubtract", cancelable: true }));
  });
  expect(getByRole("dialog", { name: "Démarquer" })).toBeTruthy();
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
});

test("letting Shift go tells Rust the run of Shift ↑ ↓ is over", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  window.dispatchEvent(new KeyboardEvent("keyup", { key: "Shift", code: "ShiftLeft" }));
  expect(invoke).toHaveBeenCalledWith("end_mark_run", undefined);
});

test("with letters: commandLine, a letter typed in the list goes to the command line; Entrée runs it, empties it and gives the keyboard back", async () => {
  answers.get_snapshot = { ...fixture, letters: "commandLine" };
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
    expect(document.querySelector(".hold-cmdline-prompt")?.textContent).toBe("D:\\Projets\\berth>");
    invoke.mockClear();
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "n", code: "KeyN", cancelable: true }));
    });
    expect(field.value).toBe("n");
    expect(document.activeElement).toBe(field);
    expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
    act(() => {
      field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", bubbles: true, cancelable: true }));
    });
    expect(invoke).toHaveBeenCalledWith("run_command", { text: "n" });
    expect(field.value).toBe("");
    expect(document.activeElement).not.toBe(field);
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** The fixture with the command line shown or hidden (Paramètres › Ligne de commande). */
const withLine = (visible: boolean, more: object = {}) => {
  const snapshot = structuredClone(fixture);
  snapshot.settings.values.commandLine.visible = visible;
  return { ...snapshot, ...more };
};

test("a hidden command line is not drawn; its keys do nothing; with letters: commandLine, letters filter the pane", async () => {
  answers.get_snapshot = withLine(false, { letters: "commandLine" });
  answers.command_history = ["git status"];
  try {
    const { container, queryByRole } = render(<App />);
    await waitFor(() => expect(queryByRole("tab", { name: "berth" })).toBeTruthy());
    expect(queryByRole("textbox", { name: "Ligne de commande" })).toBeNull();
    expect(container.querySelector(".hold-window")?.classList.contains("no-cmdline")).toBe(true);
    invoke.mockClear();
    // Ctrl / (go to the line), Ctrl Entrée (insert the name), Ctrl E (its history): nothing, not even to Rust
    down({ key: "/", code: "Slash", ctrlKey: true });
    down({ key: "Enter", code: "Enter", ctrlKey: true });
    down({ key: "e", code: "KeyE", ctrlKey: true });
    await act(async () => {});
    expect(invoke).not.toHaveBeenCalled();
    expect(queryByRole("menu", { name: /commandes/i })).toBeNull();
    // a letter goes to the quick filter, as with letters: quickFilter
    down({ key: "r", code: "KeyR" });
    expect(queryByRole("status", { name: "Filtre" })).not.toBeNull();
    expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "r" });
  } finally {
    answers.get_snapshot = fixture;
    delete answers.command_history;
  }
});

test("the command line hidden then shown again, without a restart: what was typed is still there, letters go to it again", async () => {
  answers.get_snapshot = withLine(true, { letters: "commandLine" });
  try {
    const { queryByRole, getByRole } = render(<App />);
    await waitFor(() => expect(queryByRole("tab", { name: "berth" })).toBeTruthy());
    down({ key: "n", code: "KeyN" });
    expect((getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement).value).toBe("n");
    act(() => listeners["hold://snapshot"]!({ payload: withLine(false, { letters: "commandLine" }) }));
    expect(queryByRole("textbox", { name: "Ligne de commande" })).toBeNull();
    act(() => listeners["hold://snapshot"]!({ payload: withLine(true, { letters: "commandLine" }) }));
    const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
    expect(field.value).toBe("n");
    act(() => {
      (document.activeElement as HTMLElement | null)?.blur();
    });
    down({ key: "o", code: "KeyO" });
    expect(field.value).toBe("no");
    expect(queryByRole("status", { name: "Filtre" })).toBeNull();
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("« COMMANDES » open as the line is hidden does not come back with it; an answer while hidden opens nothing (review-qa C1)", async () => {
  answers.get_snapshot = withLine(true);
  answers.command_history = ["git status", "cd .."];
  try {
    const { getByRole, findByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    await act(async () => {
      down({ key: "e", code: "KeyE", ctrlKey: true });
      await Promise.resolve();
    });
    await findByRole("menu", { name: "Commandes" });
    act(() => listeners["hold://snapshot"]!({ payload: withLine(false) }));
    expect(queryByRole("menu", { name: "Commandes" })).toBeNull();
    act(() => listeners["hold://snapshot"]!({ payload: withLine(true) }));
    expect(queryByRole("menu", { name: "Commandes" })).toBeNull();
    // Ctrl E asked, the line hidden before Rust answers: the answer opens nothing, then or once the line is back
    let answer: (commands: string[]) => void = () => {};
    answers.command_history = new Promise<string[]>((resolve) => (answer = resolve));
    down({ key: "e", code: "KeyE", ctrlKey: true });
    act(() => listeners["hold://snapshot"]!({ payload: withLine(false) }));
    await act(async () => answer(["git status"]));
    act(() => listeners["hold://snapshot"]!({ payload: withLine(true) }));
    expect(queryByRole("menu", { name: "Commandes" })).toBeNull();
  } finally {
    answers.get_snapshot = fixture;
    delete answers.command_history;
  }
});

test("Ctrl Entrée from the list inserts the name under the cursor; Échap empties the line", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", ctrlKey: true, cancelable: true }));
  });
  expect(field.value).toBe("src ");
  expect(document.activeElement).toBe(field);
  act(() => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "p", code: "KeyP", ctrlKey: true, bubbles: true, cancelable: true }));
  });
  expect(field.value).toBe("src D:\\Projets\\berth ");
  act(() => {
    field.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", code: "Enter", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }),
    );
  });
  expect(field.value).toBe("src D:\\Projets\\berth D:\\Projets\\berth\\src ");
  act(() => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true }));
  });
  expect(field.value).toBe("");
  expect(document.activeElement).not.toBe(field);
});

test("↓ in the line gives the keyboard back to the list and moves the cursor", async () => {
  answers.get_snapshot = { ...fixture, letters: "commandLine" };
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "x", code: "KeyX", cancelable: true }));
    });
    invoke.mockClear();
    act(() => {
      field.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", bubbles: true, cancelable: true }));
    });
    expect(document.activeElement).not.toBe(field);
    expect(field.value).toBe("x");
    expect(invoke).toHaveBeenCalledWith("act", { action: "down", pageRows: expect.any(Number), columns: 1 });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Tab completes from Rust's names, Tab again gives the next one", async () => {
  answers.complete = ["type Cargo.toml", "type README.md"];
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
    fireEvent.change(field, { target: { value: "type " } });
    field.focus();
    const tab = () =>
      act(async () => {
        field.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", code: "Tab", bubbles: true, cancelable: true }));
        await Promise.resolve();
      });
    await tab();
    await waitFor(() => expect(field.value).toBe("type Cargo.toml"));
    expect(invoke).toHaveBeenCalledWith("complete", { text: "type " });
    await tab();
    expect(field.value).toBe("type README.md");
    await tab();
    expect(field.value).toBe("type Cargo.toml");
  } finally {
    delete answers.complete;
  }
});

test("Ctrl E opens « COMMANDES »; a command picked goes back into the line", async () => {
  answers.command_history = ["git status", "cd .."];
  try {
    const { getByRole, findByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "e", code: "KeyE", ctrlKey: true, cancelable: true }));
      await Promise.resolve();
    });
    const menu = await findByRole("menu", { name: "Commandes" });
    act(() => {
      fireEvent.keyDown(menu, { key: "ArrowDown" });
      fireEvent.keyDown(menu, { key: "Enter" });
    });
    expect(queryByRole("menu", { name: "Commandes" })).toBeNull();
    const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
    expect(field.value).toBe("cd ..");
    expect(document.activeElement).toBe(field);
  } finally {
    delete answers.command_history;
  }
});

test("the function key bar: Quitter quits; functionBar: false hides it", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  act(() => {
    getByRole("button", { name: "Alt F4 Quitter" }).click();
  });
  expect(invoke).toHaveBeenCalledWith("act", { action: "quit", pageRows: expect.any(Number), columns: 1 });
  cleanup();
  answers.get_snapshot = { ...fixture, functionBar: false };
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    expect(queryByRole("group", { name: "Touches de fonction" })).toBeNull();
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Ctrl D opens the favourites on the active pane and closes them; the star on its own pane", async () => {
  const two = split() as typeof fixture & { activePane: number };
  answers.get_snapshot = { ...two, activePane: 1 };
  try {
    const { getByRole, getAllByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Volet droit" })).toBeTruthy());
    invoke.mockClear();
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "d", code: "KeyD", ctrlKey: true, cancelable: true }));
    });
    const menu = getByRole("menu", { name: "Favoris, Volet droit" });
    expect(document.activeElement?.textContent).toContain("Retirer des favoris");
    act(() => {
      menu.dispatchEvent(new KeyboardEvent("keydown", { key: "d", code: "KeyD", ctrlKey: true, bubbles: true, cancelable: true }));
    });
    expect(queryByRole("menu")).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
    // (the panes' stars: the sidebar's title « Favoris » is a button too)
    const stars = getAllByRole("button", { name: "Favoris" }).filter((b) => !b.closest(".hold-side"));
    act(() => {
      stars[0]!.click();
    });
    expect(getByRole("menu", { name: "Favoris, Volet gauche" })).toBeTruthy();
    expect(getAllByRole("menu")).toHaveLength(1);
    act(() => {
      stars[0]!.click();
    });
    expect(queryByRole("menu")).toBeNull();
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** A keydown on the window, as the list gets it. */
const down = (init: KeyboardEventInit) =>
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { cancelable: true, ...init }));
  });
const jumpText = () => document.querySelector(".hold-jump-text")?.textContent ?? null;
/** The arguments of the last call of `command` (the rows' pages come in between). */
const lastOf = (command: string) => invoke.mock.calls.filter(([c]) => c === command).at(-1)?.[1];

test("Ctrl Alt E opens the quick jump on the active pane: letters ask Rust, ↓ ↑ the next and previous, Retour arrière erases, Échap closes", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
  invoke.mockClear();
  down({ key: "e", code: "KeyE", ctrlKey: true, altKey: true });
  const pane = getByRole("region", { name: "Volet gauche" });
  expect(pane.querySelector('[role="status"][aria-label="Saut rapide"]')).not.toBeNull();
  expect(jumpText()).toBe("e");
  expect(lastOf("quick_jump")).toEqual({ tab: 2, text: "e", from: "first" });
  down({ key: "c", code: "KeyC" });
  expect(jumpText()).toBe("ec");
  expect(lastOf("quick_jump")).toEqual({ tab: 2, text: "ec", from: "first" });
  down({ key: "ArrowDown", code: "ArrowDown" });
  expect(lastOf("quick_jump")).toEqual({ tab: 2, text: "ec", from: "next" });
  down({ key: "ArrowUp", code: "ArrowUp" });
  expect(lastOf("quick_jump")).toEqual({ tab: 2, text: "ec", from: "previous" });
  down({ key: "Backspace", code: "Backspace" });
  expect(jumpText()).toBe("e");
  expect(lastOf("quick_jump")).toEqual({ tab: 2, text: "e", from: "first" });
  expect(field.value).toBe("");
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
  down({ key: "Escape", code: "Escape" });
  expect(queryByRole("status", { name: "Saut rapide" })).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
});

test("with letters: quickJump a letter opens it; Entrée closes it and opens, another key closes it and acts", async () => {
  answers.get_snapshot = { ...fixture, letters: "quickJump" };
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    invoke.mockClear();
    down({ key: "r", code: "KeyR" });
    expect(jumpText()).toBe("r");
    expect(lastOf("quick_jump")).toEqual({ tab: 2, text: "r", from: "first" });
    down({ key: "Enter", code: "Enter" });
    expect(queryByRole("status", { name: "Saut rapide" })).toBeNull();
    expect(lastOf("act")).toEqual({ action: "open", pageRows: expect.any(Number), columns: 1 });
    expect(invoke.mock.calls.filter(([c]) => c === "act")).toHaveLength(1);
    down({ key: "s", code: "KeyS" });
    expect(jumpText()).toBe("s");
    down({ key: "End", code: "End" });
    expect(queryByRole("status", { name: "Saut rapide" })).toBeNull();
    expect(lastOf("act")).toEqual({ action: "last", pageRows: expect.any(Number), columns: 1 });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Ctrl S opens the badge as « Filtre »: letters filter in Rust, ↓ ↑ move, Retour arrière widens, Ctrl S changes mode, Échap takes the filter away", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  down({ key: "s", code: "KeyS", ctrlKey: true });
  const pane = getByRole("region", { name: "Volet gauche" });
  expect(pane.querySelector('[role="status"][aria-label="Filtre"]')).not.toBeNull();
  expect(jumpText()).toBe("");
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
  down({ key: "r", code: "KeyR" });
  down({ key: "a", code: "KeyA" });
  expect(jumpText()).toBe("ra");
  expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "ra" });
  expect(lastOf("quick_jump")).toBeUndefined();
  down({ key: "ArrowDown", code: "ArrowDown" });
  expect(lastOf("act")).toEqual({ action: "down", pageRows: expect.any(Number), columns: 1 });
  down({ key: "ArrowUp", code: "ArrowUp" });
  expect(lastOf("act")).toEqual({ action: "up", pageRows: expect.any(Number), columns: 1 });
  down({ key: "Backspace", code: "Backspace" });
  expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "r" });
  // Ctrl S: the quick jump, the text kept; the filter goes, then the cursor jumps
  down({ key: "s", code: "KeyS", ctrlKey: true });
  expect(queryByRole("status", { name: "Saut rapide" })).not.toBeNull();
  expect(jumpText()).toBe("r");
  expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "" });
  await waitFor(() => expect(lastOf("quick_jump")).toEqual({ tab: 2, text: "r", from: "first" }));
  down({ key: "s", code: "KeyS", ctrlKey: true });
  expect(queryByRole("status", { name: "Filtre" })).not.toBeNull();
  expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "r" });
  invoke.mockClear();
  down({ key: "Escape", code: "Escape" });
  expect(queryByRole("status", { name: "Filtre" })).toBeNull();
  expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "" });
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
});

test("Ctrl S reopens the tab's filter; another key closes the badge and keeps it; Entrée opens, then takes it away", async () => {
  const filtered = structuredClone(fixture) as unknown as { panes: { tab: { filter: string | null } }[] };
  filtered.panes[0]!.tab.filter = "rap";
  answers.get_snapshot = filtered;
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    invoke.mockClear();
    down({ key: "s", code: "KeyS", ctrlKey: true });
    expect(jumpText()).toBe("rap");
    down({ key: "End", code: "End" });
    expect(queryByRole("status", { name: "Filtre" })).toBeNull();
    expect(lastOf("act")).toEqual({ action: "last", pageRows: expect.any(Number), columns: 1 });
    expect(lastOf("quick_filter")).toBeUndefined();
    down({ key: "s", code: "KeyS", ctrlKey: true });
    invoke.mockClear();
    down({ key: "Enter", code: "Enter" });
    expect(queryByRole("status", { name: "Filtre" })).toBeNull();
    expect(lastOf("act")).toEqual({ action: "open", pageRows: expect.any(Number), columns: 1 });
    // (at once: a key pressed next goes after it)
    expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "" });
    const order = invoke.mock.calls.map(([c]) => c).filter((c) => c === "act" || c === "quick_filter");
    expect(order).toEqual(["act", "quick_filter"]);
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** `panes` with the active tab's filter `filter`. */
function withFilter<P extends { tab: { filter: string | null } }>(panes: readonly P[], filter: string): P[] {
  return panes.map((p, n) => (n === 0 ? { ...p, tab: { ...p.tab, filter } } : p));
}

test("a letter typed in a pane filters it; Ctrl / closes the badge, keeps the filter and goes to the command line", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  down({ key: "r", code: "KeyR" });
  expect(queryByRole("status", { name: "Filtre" })).not.toBeNull();
  expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "r" });
  down({ key: "a", code: "KeyA" });
  expect(jumpText()).toBe("ra");
  expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "ra" });
  down({ key: "ArrowRight", code: "ArrowRight" });
  expect(lastOf("act")).toMatchObject({ action: "right" });
  down({ key: "b", code: "KeyB" });
  invoke.mockClear();
  down({ key: "/", code: "Slash", ctrlKey: true });
  expect(queryByRole("status", { name: "Filtre" })).toBeNull();
  expect(document.activeElement).toBe(document.querySelector(".hold-cmdline input"));
  expect(lastOf("quick_filter")).toBeUndefined();
});

test("a letter typed on a filtered tab adds to its filter", async () => {
  const filtered = structuredClone(fixture) as unknown as { panes: { tab: { filter: string | null } }[] };
  filtered.panes[0]!.tab.filter = "ra";
  answers.get_snapshot = filtered;
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    invoke.mockClear();
    down({ key: "p", code: "KeyP" });
    // (no snapshot in between)
    down({ key: "p", code: "KeyP" });
    expect(invoke.mock.calls.filter(([c]) => c === "quick_filter").map(([, a]) => a)).toEqual([
      { tab: 2, text: "rap" },
      { tab: 2, text: "rapp" },
    ]);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Échap, then a letter before Rust answers: the filter starts again with that letter", async () => {
  const filtered = structuredClone(fixture) as unknown as { panes: { tab: { filter: string | null } }[] };
  filtered.panes[0]!.tab.filter = "ra";
  answers.get_snapshot = filtered;
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    down({ key: "s", code: "KeyS", ctrlKey: true });
    down({ key: "Escape", code: "Escape" });
    down({ key: "b", code: "KeyB" });
    expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "b" });
    // once Rust has answered, its filter counts again
    act(() => listeners["hold://snapshot"]!({ payload: { ...structuredClone(filtered), panes: withFilter(filtered.panes, "b") } }));
    act(() => listeners["hold://snapshot"]!({ payload: { ...structuredClone(filtered), panes: withFilter(filtered.panes, "xy") } }));
    down({ key: "End", code: "End" });
    down({ key: "z", code: "KeyZ" });
    expect(lastOf("quick_filter")).toEqual({ tab: 2, text: "xyz" });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("a folder change or a click closes the quick jump", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  down({ key: "s", code: "KeyS", ctrlKey: true, altKey: true });
  expect(jumpText()).toBe("s");
  // the same folder, its cursor moved: still open
  const moved = structuredClone(fixture);
  moved.panes[0]!.tab.cursor = 2;
  act(() => listeners["hold://snapshot"]!({ payload: moved }));
  expect(jumpText()).toBe("s");
  const elsewhere = structuredClone(fixture);
  elsewhere.panes[0]!.tab.path = "D:\\Projets";
  act(() => listeners["hold://snapshot"]!({ payload: elsewhere }));
  expect(queryByRole("status", { name: "Saut rapide" })).toBeNull();
  down({ key: "s", code: "KeyS", ctrlKey: true, altKey: true });
  expect(jumpText()).toBe("s");
  fireEvent.mouseDown(document.body);
  expect(queryByRole("status", { name: "Saut rapide" })).toBeNull();
});

test("Alt ↓ opens « HISTORIQUE » under the path line of the active pane; a folder chosen goes there; Alt ↓ closes", async () => {
  const back = structuredClone(fixture);
  back.panes[0]!.tab.history.push({ name: "Projets", path: "D:\\Projets", step: -1 });
  answers.get_snapshot = back;
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    invoke.mockClear();
    down({ key: "ArrowDown", code: "ArrowDown", altKey: true });
    const menu = getByRole("menu", { name: "Historique, Volet gauche" });
    expect(document.activeElement?.textContent).toContain("berth");
    expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
    act(() => {
      menu.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", altKey: true, bubbles: true, cancelable: true }));
    });
    expect(queryByRole("menu")).toBeNull();
    down({ key: "ArrowDown", code: "ArrowDown", altKey: true });
    act(() => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", bubbles: true, cancelable: true }));
    });
    act(() => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", bubbles: true, cancelable: true }));
    });
    expect(invoke).toHaveBeenCalledWith("history_go", { tab: 2, step: -1 });
    expect(queryByRole("menu")).toBeNull();
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Maj F10 opens Windows' menu for the selection, under the cursor's row; Alt Entrée goes to Rust", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "F10", code: "F10", shiftKey: true, cancelable: true }));
  });
  const tab = fixture.panes[0]!.tab;
  expect(invoke).toHaveBeenCalledWith("context_menu", {
    tab: tab.id,
    generation: tab.generation,
    at: "selection",
    x: expect.any(Number),
    y: expect.any(Number),
  });
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
  invoke.mockClear();
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", altKey: true, cancelable: true }));
  });
  expect(invoke).toHaveBeenCalledWith("act", { action: "properties", pageRows: expect.any(Number), columns: 1 });
});

/** The quick view's part of a snapshot. */
const quickView = {
  token: 5,
  name: "README.md",
  folder: "D:\\Projets\\berth",
  content: { kind: "info", line: null },
  facts: [["Type", "Fichier MD"]],
  icon: "t:md:72",
};
const viewer = { preview: { ...quickView, token: 6 }, position: "2 / 2", canPrevious: true, canNext: false, openLabel: "Ouvrir" };

test("the quick view takes the place of the inactive pane, or the right of the only one", async () => {
  answers.get_snapshot = { ...(split() as object), preview: quickView };
  try {
    const { container, getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Aperçu rapide" })).toBeTruthy());
    const names = () => [...container.querySelectorAll(".hold-bench > section")].map((s) => s.getAttribute("aria-label"));
    expect(names()).toEqual(["Volet gauche", "Aperçu rapide"]);
    act(() => listeners["hold://snapshot"]!({ payload: { ...(split() as object), activePane: 1, preview: quickView } }));
    expect(names()).toEqual(["Aperçu rapide", "Volet droit"]);
    act(() => listeners["hold://snapshot"]!({ payload: { ...fixture, preview: quickView } }));
    expect(names()).toEqual(["Volet gauche", "Aperçu rapide"]);
    expect(getByRole("region", { name: "Volet gauche" }).classList.contains("is-active")).toBe(true);
    act(() => listeners["hold://snapshot"]!({ payload: split() }));
    expect(names()).toEqual(["Volet gauche", "Volet droit"]);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("the measure (Ctrl Maj U) takes the same place; with the keyboard (Tab), a letter is typed nowhere", async () => {
  const measured = (keys: boolean, more: object = {}) => ({
    ...withLine(true, { letters: "commandLine" }),
    ...more,
    diskUsage: { ...diskUsage.stopped, keys },
  });
  answers.get_snapshot = { ...(split() as object), diskUsage: diskUsage.stopped };
  try {
    const { container, getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Utilisation du disque" })).toBeTruthy());
    const names = () => [...container.querySelectorAll(".hold-bench > section")].map((s) => s.getAttribute("aria-label"));
    expect(names()).toEqual(["Volet gauche", "Utilisation du disque"]);
    act(() => listeners["hold://snapshot"]!({ payload: measured(true) }));
    expect(names()).toEqual(["Volet gauche", "Utilisation du disque"]);
    down({ key: "n", code: "KeyN" });
    expect((getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement).value).toBe("");
    act(() => listeners["hold://snapshot"]!({ payload: measured(false) }));
    down({ key: "n", code: "KeyN" });
    expect((getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement).value).toBe("n");
    act(() => listeners["hold://snapshot"]!({ payload: split() }));
    expect(names()).toEqual(["Volet gauche", "Volet droit"]);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("a click in the measure gives it the keyboard, a click in the list gives it back (decision 127)", async () => {
  answers.get_snapshot = { ...(split() as object), diskUsage: { ...diskUsage.stopped, keys: false } };
  try {
    const { container, getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Utilisation du disque" })).toBeTruthy());
    const acts = () => invoke.mock.calls.filter(([c]) => c === "act").map(([, a]) => (a as { action: string }).action);
    invoke.mockClear();
    // (in the list of the pane that has the keyboard: nothing to give)
    fireEvent.pointerDown(container.querySelector(".hold-pane:not(.l8-usage) .hold-row")!);
    fireEvent.pointerDown(container.querySelector(".l8-urow")!);
    await waitFor(() => expect(acts()).toEqual(["otherPane"]));
    act(() => listeners["hold://snapshot"]!({ payload: { ...(split() as object), diskUsage: { ...diskUsage.stopped, keys: true } } }));
    fireEvent.pointerDown(container.querySelector(".l8-cell")!);
    fireEvent.pointerDown(container.querySelector(".hold-pane:not(.l8-usage) .hold-row")!);
    await waitFor(() => expect(acts()).toEqual(["otherPane", "otherPane"]));
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Tab gives the keyboard to the quick view and Tab or Échap gives it back; the state is not asked", async () => {
  answers.get_snapshot = { ...fixture, preview: quickView };
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Aperçu rapide" })).toBeTruthy());
    const pane = getByRole("region", { name: "Aperçu rapide" });
    const press = (key: string) =>
      act(() => {
        document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, code: key, bubbles: true, cancelable: true }));
      });
    invoke.mockClear();
    for (const back of ["Tab", "Escape"]) {
      press("Tab");
      expect(document.activeElement).toBe(pane);
      press("ArrowDown");
      press(back);
      expect(document.activeElement).toBe(document.body);
    }
    expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
    press("ArrowDown");
    expect(lastOf("act")).toMatchObject({ action: "down" });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("the viewer: its keys go to Rust, no other does, and the panes are not touched", async () => {
  answers.get_snapshot = { ...fixture, viewer };
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("dialog", { name: "Aperçu de README.md" })).toBeTruthy());
    const field = getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement;
    invoke.mockClear();
    down({ key: "n", code: "KeyN" });
    down({ key: "F8", code: "F8" });
    down({ key: "e", code: "KeyE", ctrlKey: true, altKey: true });
    down({ key: "PageDown", code: "PageDown" });
    down({ key: "+", code: "NumpadAdd" });
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keyup", { key: "Shift", code: "ShiftLeft" }));
    });
    expect(invoke).not.toHaveBeenCalled();
    expect(field.value).toBe("");
    down({ key: "ArrowDown", code: "ArrowDown" });
    expect(lastOf("act")).toMatchObject({ action: "viewerNext" });
    down({ key: "Escape", code: "Escape" });
    expect(lastOf("act")).toMatchObject({ action: "viewerClose" });
    act(() => listeners["hold://snapshot"]!({ payload: fixture }));
    expect(document.querySelector(".hold-viewer")).toBeNull();
    down({ key: "ArrowDown", code: "ArrowDown" });
    expect(lastOf("act")).toMatchObject({ action: "down" });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("an alert of the active tab shows in the viewer", async () => {
  answers.get_snapshot = { ...fixture, viewer };
  try {
    const { findByRole } = render(<App />);
    const card = await findByRole("dialog", { name: "Aperçu de README.md" });
    expect(card.querySelector('[role="alert"]')?.textContent).toBe("Accès refusé : D:\\System Volume Information");
    // the pane's own line, behind, is not announced too, nor once the viewer closes
    const live = () => document.querySelectorAll('[role="alert"]').length;
    expect(live()).toBe(1);
    act(() => listeners["hold://snapshot"]!({ payload: fixture }));
    expect(document.querySelector(".hold-viewer")).toBeNull();
    expect(document.querySelector(".hold-pane .hold-alert")).not.toBeNull();
    expect(live()).toBe(0);
    // another alert is
    const other = structuredClone(fixture);
    other.panes[0]!.tab.alert!.subject = "D:\\Autre";
    act(() => listeners["hold://snapshot"]!({ payload: other }));
    expect(live()).toBe(1);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("the inactive pane's alert is still announced while the viewer is open", async () => {
  const two = split() as typeof fixture;
  two.panes[1]!.tab.alert!.subject = "D:\\Autre";
  answers.get_snapshot = { ...two, viewer };
  try {
    const { container, findByRole } = render(<App />);
    await findByRole("dialog", { name: "Aperçu de README.md" });
    const said = (name: string) => container.querySelector(`[aria-label="${name}"] [role="alert"]`)?.textContent;
    expect(said("Volet gauche")).toBeUndefined();
    expect(said("Volet droit")).toBe("Accès refusé : D:\\Autre");
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("the pane the quick view hid comes back at the scroll it had; a list read again starts at the cursor", async () => {
  answers.get_snapshot = split();
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Volet droit" })).toBeTruthy());
    const list = () => getByRole("region", { name: "Volet droit" }).querySelector('[role="listbox"]')!;
    const hide = () => act(() => listeners["hold://snapshot"]!({ payload: { ...(split() as object), preview: quickView } }));
    list().scrollTop = 300;
    hide();
    expect(queryByRole("region", { name: "Volet droit" })).toBeNull();
    act(() => listeners["hold://snapshot"]!({ payload: split() }));
    expect(list().scrollTop).toBe(300);
    hide();
    const again = split() as typeof fixture;
    again.panes[1]!.tab.generation++;
    act(() => listeners["hold://snapshot"]!({ payload: again }));
    expect(list().scrollTop).toBe(0);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("what is typed for one password window is not in the next one", async () => {
  const asked = (shown: number, archive: string) => ({
    ...fixture,
    dialog: {
      kind: "password",
      title: "Mot de passe",
      text: `Mot de passe de « ${archive} » :`,
      field: { value: "", select: [0, 0] },
      secret: true,
      account: null,
      busy: null,
      onConflict: null,
      formats: [],
      format: null,
      refusal: null,
      button: "Valider",
      cancel: "Annuler",
      danger: false,
      note: null,
      names: [],
      flat: null,
      id: shown,
      shown,
    },
  });
  answers.get_snapshot = asked(4, "a.7z");
  try {
    const { findByLabelText, getByLabelText } = render(<App />);
    const field = (await findByLabelText("Mot de passe de « a.7z » :")) as HTMLInputElement;
    fireEvent.change(field, { target: { value: "sésame" } });
    // the same window told again keeps it
    act(() => listeners["hold://snapshot"]!({ payload: asked(4, "a.7z") }));
    expect(field.value).toBe("sésame");
    act(() => listeners["hold://snapshot"]!({ payload: asked(5, "b.7z") }));
    const next = getByLabelText("Mot de passe de « b.7z » :") as HTMLInputElement;
    expect(next.value).toBe("");
    expect(document.activeElement).toBe(next);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("a second window of the same kind starts from its own field; one that says something else keeps what is typed", async () => {
  const window = (id: number, shown: number, value: string) => ({
    ...fixture,
    dialog: {
      kind: "newFolder",
      title: "Nouveau dossier",
      text: "Nom du dossier :",
      field: { value, select: [0, value.length] },
      secret: false,
      account: null,
      busy: null,
      onConflict: null,
      formats: [],
      format: null,
      refusal: null,
      button: "Créer",
      cancel: "Annuler",
      danger: false,
      note: null,
      names: [],
      flat: null,
      id,
      shown,
    },
  });
  answers.get_snapshot = window(4, 4, "un");
  try {
    const { findByLabelText, getByLabelText } = render(<App />);
    const field = () => getByLabelText("Nom du dossier :") as HTMLInputElement;
    await findByLabelText("Nom du dossier :");
    fireEvent.change(field(), { target: { value: "tapé" } });
    act(() => listeners["hold://snapshot"]!({ payload: window(4, 5, "deux") }));
    expect(field().value).toBe("tapé");
    // (closed and opened again between two snapshots)
    act(() => listeners["hold://snapshot"]!({ payload: window(6, 6, "trois") }));
    expect(field().value).toBe("trois");
    expect(document.activeElement).toBe(field());
  } finally {
    answers.get_snapshot = fixture;
  }
});

// ---- « Rechercher partout » (Ctrl F, lot 5) ----

/** The search open on « facture », two results, the second chosen. */
const searching = (more: object = {}) => ({
  ...fixture,
  search: {
    open: true,
    text: "facture",
    rows: [
      { name: "facture-118.pdf", highlight: [[0, 7]], folder: "D:\\Factures", isDir: false, icon: "t:pdf:16", size: null, modified: null },
      { name: "Factures", highlight: [[0, 7]], folder: "D:\\", isDir: true, icon: "t:.folder:16", size: "Dossier", modified: null },
    ],
    first: 0,
    total: 2,
    chosen: 1,
    countLine: "2 résultats",
    indexLine: "Index à jour · 3 lecteurs",
    building: null,
    notice: null,
    excludedLine: null,
    emptyLine: null,
    history: [],
    footer: [
      ["Entrée", "ouvrir"],
      ["Ctrl Entrée", "dans l'autre volet"],
    ],
    contentToo: null,
    scope: { everywhere: false, label: "berth", path: "D:\\Projets\\berth" },
    ...more,
  },
  indexTip: "Index à jour · 3 lecteurs",
});
const searchbox = () => document.querySelector<HTMLInputElement>('[role="searchbox"]')!;
const ctrlF = { key: "f", code: "KeyF", ctrlKey: true };
/** A keydown where the keyboard is. */
const pressHere = (init: KeyboardEventInit) =>
  act(() => {
    (document.activeElement ?? window).dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
  });

test("ctrl_f_focuses_and_selects_from_pane_preview_viewer", async () => {
  // from the pane
  const { getByRole, unmount } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  invoke.mockClear();
  down(ctrlF);
  expect(document.activeElement).toBe(searchbox());
  expect(lastOf("act")).toMatchObject({ action: "searchEverywhere" });
  // again, with a text: it is selected, Rust is not asked again
  act(() => listeners["hold://snapshot"]!({ payload: searching() }));
  searchbox().setSelectionRange(7, 7);
  invoke.mockClear();
  pressHere(ctrlF);
  expect([searchbox().selectionStart, searchbox().selectionEnd]).toEqual([0, 7]);
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
  unmount();

  // from the quick view that has the keyboard
  answers.get_snapshot = { ...fixture, preview: quickView };
  try {
    const quick = render(<App />);
    await waitFor(() => expect(quick.getByRole("region", { name: "Aperçu rapide" })).toBeTruthy());
    pressHere({ key: "Tab", code: "Tab" });
    expect(document.activeElement).toBe(quick.getByRole("region", { name: "Aperçu rapide" }));
    invoke.mockClear();
    pressHere(ctrlF);
    expect(document.activeElement).toBe(searchbox());
    expect(lastOf("act")).toMatchObject({ action: "searchEverywhere" });
    quick.unmount();

    // from the viewer: then the field's keys are its own, not the viewer's
    answers.get_snapshot = { ...fixture, viewer };
    const view = render(<App />);
    await waitFor(() => expect(view.getByRole("dialog", { name: "Aperçu de README.md" })).toBeTruthy());
    invoke.mockClear();
    pressHere(ctrlF);
    expect(document.activeElement).toBe(searchbox());
    expect(lastOf("act")).toMatchObject({ action: "searchEverywhere" });
    act(() => listeners["hold://snapshot"]!({ payload: { ...searching(), viewer } }));
    invoke.mockClear();
    pressHere({ key: "ArrowDown", code: "ArrowDown" });
    expect(lastOf("act")).toMatchObject({ action: "searchDown" });
    expect(invoke).not.toHaveBeenCalledWith("act", expect.objectContaining({ action: "viewerNext" }));
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Ctrl F from the command line and the path's field too", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  const line = getByRole("textbox", { name: "Ligne de commande" });
  act(() => line.focus());
  pressHere(ctrlF);
  expect(document.activeElement).toBe(searchbox());
});

test("in the field: the list's keys go to Rust, Suppr only while empty", async () => {
  answers.get_snapshot = searching();
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("listbox", { name: "Résultats de la recherche" })).toBeTruthy());
    act(() => searchbox().focus());
    invoke.mockClear();
    const keys: [KeyboardEventInit, string][] = [
      [{ key: "ArrowDown", code: "ArrowDown" }, "searchDown"],
      [{ key: "ArrowUp", code: "ArrowUp" }, "searchUp"],
      [{ key: "PageDown", code: "PageDown" }, "searchPageDown"],
      [{ key: "PageUp", code: "PageUp" }, "searchPageUp"],
      [{ key: "Enter", code: "Enter" }, "searchOpen"],
      [{ key: "Enter", code: "Enter", ctrlKey: true }, "searchOpenOther"],
      [{ key: "Escape", code: "Escape" }, "searchClose"],
    ];
    for (const [init, action] of keys) {
      pressHere(init);
      expect(lastOf("act")).toMatchObject({ action });
    }
    // Suppr deletes a character of the text
    invoke.mockClear();
    pressHere({ key: "Delete", code: "Delete" });
    expect(invoke).not.toHaveBeenCalled();
    // F5 does not copy from the field
    pressHere({ key: "F5", code: "F5" });
    expect(invoke).not.toHaveBeenCalled();
    // the field empty: Suppr takes the chosen past search off the list
    const empty = searching({ text: "", rows: [], total: 0, chosen: 0, countLine: null, history: [{ text: "facture", date: "hier 18:05" }] });
    act(() => listeners["hold://snapshot"]!({ payload: empty }));
    expect(searchbox().value).toBe("");
    pressHere({ key: "Delete", code: "Delete" });
    expect(lastOf("act")).toMatchObject({ action: "searchForget" });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("a question of the copies over the search keeps its keys: the field lets go", async () => {
  answers.get_snapshot = searching();
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("listbox", { name: "Résultats de la recherche" })).toBeTruthy());
    act(() => searchbox().focus());
    invoke.mockClear();
    const asked = searching();
    act(() =>
      listeners["hold://snapshot"]!({
        payload: { ...asked, ops: { ...asked.ops, question: { kind: "room", op: 1, text: "Pas assez de place sur E:" } } },
      }),
    );
    expect(document.activeElement).not.toBe(searchbox());
    expect(invoke).toHaveBeenCalledWith("search_leave", undefined);
    invoke.mockClear();
    pressHere({ key: "Enter", code: "Enter" });
    pressHere({ key: "ArrowDown", code: "ArrowDown" });
    expect(invoke).not.toHaveBeenCalledWith("act", expect.objectContaining({ action: "searchOpen" }));
    expect(invoke).not.toHaveBeenCalledWith("act", expect.objectContaining({ action: "searchDown" }));
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("« Remplacer sur ovh-perso » is drawn by the main window, and its answer goes to Hold", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  const question = {
    kind: "replaceConfirm",
    op: 9,
    title: "Remplacer sur ovh-perso",
    text: "Sur ovh-perso, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé.",
    files: ["index.php · 18,6 Ko · du 22/12/2026 à 18:40"],
    more: null,
    replace: "Remplacer",
    keepBoth: true,
    ask: null,
  } as const;
  act(() => push({ ...fixture, ops: { ...fixture.ops, question } } as unknown as Snapshot));
  expect(getByRole("alertdialog", { name: "Remplacer sur ovh-perso" })).toBeTruthy();
  expect(document.activeElement!.textContent).toBe("Annuler");
  invoke.mockClear();
  fireEvent.click(getByRole("button", { name: "Garder les deux" }));
  expect(sent("answer_replace_confirm")).toEqual([["answer_replace_confirm", { op: 9, choice: "keepBoth", dontAsk: false }]]);
  act(() => push({ ...fixture, ops: { ...fixture.ops, question: null } } as unknown as Snapshot));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("« Abandonner… » asked from Paramètres, then Paramètres closed: the question is shown here, either answer closes it", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  const question = {
    kind: "unsentAbandon",
    id: "u1",
    title: "Abandonner la modification ?",
    text: "La copie de rapport.txt sera supprimée sans être renvoyée.",
    mono: "rapport.txt",
    confirm: "Abandonner",
  } as const;
  // Paramètres asked it and was closed without an answer: only the snapshot remains, with its question
  act(() => push({ ...fixture, ops: { ...fixture.ops, question } } as unknown as Snapshot));
  const dialog = getByRole("alertdialog", { name: "Abandonner la modification ?" });
  expect(dialog.querySelector(".hold-modal-address")!.textContent).toBe("rapport.txt");
  expect(document.activeElement!.textContent).toBe("Annuler");
  invoke.mockClear();
  fireEvent.keyDown(document.activeElement!, { key: "Escape", code: "Escape" });
  expect(sent("answer_unsent_abandon")).toEqual([["answer_unsent_abandon", { id: "u1", confirmed: false }]]);
  // the confirm answers too, once
  cleanup();
  render(<App />);
  await waitFor(() => expect(screen.getByRole("tab", { name: "berth" })).toBeTruthy());
  act(() => push({ ...fixture, ops: { ...fixture.ops, question } } as unknown as Snapshot));
  invoke.mockClear();
  fireEvent.click(screen.getByRole("button", { name: "Abandonner" }));
  fireEvent.click(screen.getByRole("button", { name: "Abandonner" }));
  expect(sent("answer_unsent_abandon")).toEqual([["answer_unsent_abandon", { id: "u1", confirmed: true }]]);
  // answered in Paramètres instead: the next snapshot has no question, and the window here closes
  act(() => push({ ...fixture, ops: { ...fixture.ops, question: null } } as unknown as Snapshot));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("typing in the field sends the text; the title bar's path is cut while it is open", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  down(ctrlF);
  fireEvent.change(searchbox(), { target: { value: "fac" } });
  expect(lastOf("search_text")).toEqual({ text: "fac" });
  // a letter in the field is not the command line's
  expect((getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement).value).toBe("");
  act(() => listeners["hold://snapshot"]!({ payload: searching({ text: "fac" }) }));
  expect(document.querySelector(".hold-search")!.classList.contains("is-open")).toBe(true);
  expect(getByRole("listbox", { name: "Résultats de la recherche" })).toBeTruthy();
});

test("Tab in the field changes its scope and keeps the cursor there; Maj Tab does not leave it", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  down(ctrlF);
  act(() => listeners["hold://snapshot"]!({ payload: searching() }));
  invoke.mockClear();
  pressHere({ key: "Tab", code: "Tab" });
  expect(lastOf("act")).toMatchObject({ action: "searchScope" });
  expect(document.activeElement).toBe(searchbox());
  const event = new KeyboardEvent("keydown", { key: "Tab", code: "Tab", shiftKey: true, bubbles: true, cancelable: true });
  act(() => void searchbox().dispatchEvent(event));
  expect(event.defaultPrevented).toBe(true);
  expect(invoke).not.toHaveBeenCalledWith("search_leave", undefined);
});

/** Ctrl Maj J, pressed where the keyboard is. */
const pressAgentsKey = () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "J", code: "KeyJ", ctrlKey: true, shiftKey: true });

test("no agent, no indicator, and Ctrl Maj J opens nothing", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  expect(document.querySelector(".hold-agents-chip")).toBeNull();
  pressAgentsKey();
  expect(queryByRole("dialog", { name: "Agents" })).toBeNull();
});

test("the panel opens and closes by keyboard, and by its indicator; a press in a pane closes it", async () => {
  const agents = agentsFixture.conflict.agents as Snapshot["agents"];
  answers.get_snapshot = { ...fixture, agents };
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("button", { name: agents!.label })).toBeTruthy());
    const panel = () => queryByRole("dialog", { name: "Agents" });
    pressAgentsKey();
    expect(panel()!.contains(document.activeElement)).toBe(true);
    pressAgentsKey();
    expect(panel()).toBeNull();
    pressAgentsKey();
    invoke.mockClear();
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown", code: "ArrowDown" });
    expect(invoke).not.toHaveBeenCalled();
    fireEvent.keyDown(document.activeElement!, { key: "Escape", code: "Escape" });
    expect(panel()).toBeNull();
    // the keyboard is the pane's again
    expect(document.activeElement).toBe(document.body);
    fireEvent.keyDown(document.body, { key: "ArrowDown", code: "ArrowDown" });
    expect(invoke).toHaveBeenCalledWith("act", expect.objectContaining({ action: "down" }));
    const chip = getByRole("button", { name: agents!.label });
    fireEvent.click(chip);
    expect(panel()).toBeTruthy();
    fireEvent.click(chip);
    expect(panel()).toBeNull();
    fireEvent.click(chip);
    fireEvent.mouseDown(getByRole("listbox"));
    expect(panel()).toBeNull();
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** The snapshot with the agents' part `name` of their fixture. */
const withAgents = (name: "delete" | "conflict"): Snapshot => ({ ...fixture, ...agentsFixture[name] }) as unknown as Snapshot;
/** The same conflict, the person's own. */
const ownConflict = (): Snapshot => {
  const view = structuredClone(withAgents("conflict"));
  delete view.ops.askedBy;
  delete view.ops.askedFor;
  return view;
};

/** Rust publishes `snapshot`. */
const push = (snapshot: Snapshot) => listeners["hold://snapshot"]!({ payload: snapshot });

/** The second click of a double click on « Répondre » lands on what the first brought, under the pointer. */
test("a double click on « Répondre » deletes nothing, drawn again or not", async () => {
  try {
    const deletion = withAgents("delete");
    answers.get_snapshot = { ...deletion, ops: { ...deletion.ops, question: null }, agents: { ...deletion.agents!, approval: null } };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: deletion.agents!.label }));
    const calls = (name: string) => invoke.mock.calls.filter(([command]) => command === name).map(([, args]) => args as unknown);
    const answer = screen.getAllByRole("button", { name: "Répondre" })[0]!;
    invoke.mockClear();
    fireEvent.click(answer, { detail: 1 });
    expect(calls("agent_answer")).toHaveLength(1);
    const red = () => screen.getByRole("button", { name: "Supprimer définitivement" });
    act(() => push(deletion));
    fireEvent.click(red(), { detail: 2 });
    fireEvent.click(red(), { detail: 1 });
    // the person's own conflict takes its place, then goes: the same question is drawn anew
    act(() => push(ownConflict()));
    fireEvent.click(screen.getByRole("button", { name: "Remplacer" }), { detail: 1 });
    act(() => push(deletion));
    fireEvent.click(red(), { detail: 1 });
    expect(calls("agent_approve")).toEqual([]);
    expect(calls("answer_conflict")).toEqual([]);
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** The click on a sentence takes the focus out of the buttons: what is typed then is still the window's. */
test("behind a window no key reaches the panes, wherever the focus is", async () => {
  const deletion = withAgents("delete");
  const room = { kind: "room", op: 4, text: "Il faut 12,4 Go." } as const;
  const streams = { kind: "streams", op: 4, text: "E: ne peut pas garder les données annexes de 3 fichiers." } as const;
  const windows: [string, Snapshot][] = [
    ["alertdialog", deletion],
    ["dialog", ownConflict()],
    ["dialog", { ...deletion, agents: null, ops: { ...ownConflict().ops, question: room } }],
    ["dialog", { ...deletion, agents: null, ops: { ...ownConflict().ops, question: streams } }],
  ];
  try {
    for (const [role, shown] of windows) {
      answers.get_snapshot = shown;
      const app = render(<App />);
      const box = await app.findByRole(role);
      const text = box.querySelector(".hold-modal-text")!;
      // the focus stays where it was
      const had = document.activeElement;
      expect(box.contains(had)).toBe(true);
      expect(fireEvent.mouseDown(text)).toBe(false);
      (had as HTMLElement).blur();
      expect(document.activeElement).toBe(document.body);
      invoke.mockClear();
      for (const key of ["Enter", "Escape", "F8", "Delete", "ArrowDown", "x"]) {
        expect(fireEvent.keyDown(document.body, { key, code: key })).toBe(false);
      }
      expect(invoke).not.toHaveBeenCalled();
      // (Tab goes back into the window)
      expect(fireEvent.keyDown(document.body, { key: "Tab", code: "Tab" })).toBe(true);
      app.unmount();
    }
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("an agent's deletion and its conflict come on screen with its name", async () => {
  try {
    answers.get_snapshot = { ...fixture, ...(agentsFixture.delete as unknown as Pick<Snapshot, "agents" | "ops">) };
    const first = render(<App />);
    await waitFor(() => expect(first.getByRole("alertdialog", { name: "Supprimer définitivement 102 éléments ?" })).toBeTruthy());
    // nothing goes to the panes from there
    invoke.mockClear();
    fireEvent.keyDown(document.activeElement!, { key: "F8", code: "F8" });
    expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
    first.unmount();
    answers.get_snapshot = { ...fixture, ...(agentsFixture.sync as unknown as Pick<Snapshot, "agents" | "ops">) };
    const sync = render(<App />);
    await waitFor(() => expect(sync.getByRole("alertdialog", { name: "Synchroniser Photos → Sauvegarde ?" })).toBeTruthy());
    sync.unmount();
    answers.get_snapshot = { ...fixture, ...(agentsFixture.conflict as unknown as Pick<Snapshot, "agents" | "ops">) };
    const second = render(<App />);
    await waitFor(() => expect(second.getByRole("dialog", { name: "Ce nom existe déjà" }).textContent).toContain("Claude Code copie 12 fichiers"));
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** One name for one agent: the copy's questions say the logo's name, not the one the agent gave (pilot-lead, 2026-12-25). */
test("the copy's questions name the agent as its logo does; an agent the panel does not know, as it gave its name", async () => {
  const conflict = withAgents("conflict");
  try {
    answers.get_snapshot = conflict;
    const first = render(<App />);
    const asker = async (name: string) => {
      await waitFor(() => expect(screen.getByRole("dialog", { name })).toBeTruthy());
      return screen.getByRole("dialog", { name }).querySelector(".hold-agents-asker")!.textContent;
    };
    expect(await asker("Ce nom existe déjà")).toBe("Claude Code");
    first.unmount();
    const room = structuredClone(conflict);
    room.ops.question = { kind: "room", op: 11, text: "Il faut 12,4 Go sur E: ; 3,1 Go sont libres." };
    answers.get_snapshot = room;
    const second = render(<App />);
    expect(await asker("Pas assez de place")).toBe("Claude Code");
    second.unmount();
    const unknown = structuredClone(room);
    unknown.ops.askedBy = "mon-script";
    answers.get_snapshot = unknown;
    render(<App />);
    expect(await asker("Pas assez de place")).toBe("mon-script");
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** One press of the mouse on `on`, the `detail`th in a row at that place, as the WebView sends it. */
const mousePress = (on: Element, detail: number, more: object = {}) => {
  const where = { clientX: 300, clientY: 200, detail, ...more };
  fireEvent.mouseDown(on, where);
  fireEvent.mouseUp(on, where);
  fireEvent.click(on, where);
  if (detail === 2) fireEvent.dblClick(on, where);
};
const sent = (name: string) => invoke.mock.calls.filter(([command]) => command === name);
const row = () => screen.getAllByRole("option")[0]!;

/** After the click that closed something: the rest of the double click, then of a hurry, then a click that is meant. */
const nothingReachesTheRow = (what: string) => {
  for (const detail of [2, 3, 4]) {
    vi.advanceTimersByTime(200);
    mousePress(row(), detail);
    // (Windows may count again from one)
    fireEvent.dblClick(row(), { clientX: 300, clientY: 200, detail });
  }
  expect(sent("open_row"), what).toEqual([]);
  expect(sent("cursor_to"), what).toEqual([]);
  // slower than 500 ms, still a double click where Windows is set so
  vi.advanceTimersByTime(700);
  mousePress(row(), 2);
  expect(sent("open_row"), what).toEqual([]);
  vi.advanceTimersByTime(501);
  mousePress(row(), 1);
  expect(sent("cursor_to"), what).toHaveLength(1);
  mousePress(row(), 2);
  expect(sent("open_row"), what).toHaveLength(1);
};

test("a double click on what closes the « Agents » panel opens no row behind it", async () => {
  const agents = structuredClone(agentsFixture.conflict.agents) as unknown as NonNullable<Snapshot["agents"]>;
  Object.assign(agents.agents[0]!.ops[0]!, { canShow: true });
  answers.get_snapshot = { ...fixture, agents };
  try {
    for (const name of ["Montrer", "Réduire dans la barre de titre"]) {
      const app = render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: agents.label }));
      await screen.findAllByRole("option");
      vi.useFakeTimers();
      invoke.mockClear();
      mousePress(screen.getAllByRole("button", { name })[0]!, 1);
      expect(screen.queryByRole("dialog", { name: "Agents" })).toBeNull();
      nothingReachesTheRow(name);
      vi.useRealTimers();
      app.unmount();
    }
  } finally {
    vi.useRealTimers();
    answers.get_snapshot = fixture;
  }
});

test("a hurry on « Annuler », then on « Montrer » that takes its place, opens no row; nor when the panel gets shorter", async () => {
  const agents = structuredClone(agentsFixture.conflict.agents) as unknown as NonNullable<Snapshot["agents"]>;
  Object.assign(agents.agents[0]!.ops[0]!, { state: "done", canShow: true, canUndo: true });
  answers.get_snapshot = { ...fixture, agents };
  try {
    for (const shorter of [false, true]) {
      const app = render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: agents.label }));
      await screen.findAllByRole("option");
      vi.useFakeTimers();
      invoke.mockClear();
      mousePress(screen.getAllByRole("button", { name: "Annuler" })[0]!, 1);
      vi.advanceTimersByTime(200);
      if (!shorter) mousePress(screen.getAllByRole("button", { name: "Montrer" })[0]!, 2);
      nothingReachesTheRow(shorter ? "shorter" : "Montrer");
      vi.useRealTimers();
      app.unmount();
    }
  } finally {
    vi.useRealTimers();
    answers.get_snapshot = fixture;
  }
});

/** A button that answers: what the test is called, its name, what shows it. */
type Answer = [string, string, () => Snapshot];

const agentRoom = (): Snapshot => {
  const conflict = withAgents("conflict");
  return { ...conflict, ops: { ...conflict.ops, question: { kind: "room", op: 4, text: "Il faut 12,4 Go." } } };
};

test.each<Answer>([
  ...["Plus tard", "Refuser", "Supprimer définitivement"].map((name) => [`${name} (deletion)`, name, () => withAgents("delete")] as Answer),
  ...["Plus tard", "Annuler la copie", "Remplacer", "Ignorer", "Garder les deux"].map(
    (name) => [`${name} (conflict)`, name, () => withAgents("conflict")] as Answer,
  ),
  ...["Plus tard", "Annuler la copie", "Copier quand même", "Réessayer"].map((name) => [`${name} (room)`, name, agentRoom] as Answer),
])("a double click on an answer to an agent opens no row behind its window: %s", async (_, name, view) => {
  const shown = view();
  answers.get_snapshot = shown;
  try {
    render(<App />);
    const button = await screen.findByRole("button", { name });
    await screen.findAllByRole("option");
    vi.useFakeTimers();
    // (past the 500 ms of the red button, drawn on the real clock)
    vi.advanceTimersByTime(600_000);
    invoke.mockClear();
    mousePress(button, 1);
    expect(invoke).toHaveBeenCalledTimes(1);
    act(() => push({ ...shown, ops: { ...shown.ops, question: null }, agents: { ...shown.agents!, approval: null } }));
    nothingReachesTheRow(name);
  } finally {
    vi.useRealTimers();
    answers.get_snapshot = fixture;
  }
});

test("after a click in a window, the next one's buttons are still heard", async () => {
  try {
    const conflict = ownConflict();
    answers.get_snapshot = conflict;
    render(<App />);
    const skip = () => screen.getByRole("button", { name: "Ignorer" });
    await screen.findByRole("button", { name: "Ignorer" });
    invoke.mockClear();
    mousePress(skip(), 1);
    const question = conflict.ops.question as Extract<Snapshot["ops"]["question"], { kind: "conflict" }>;
    act(() => push({ ...conflict, ops: { ...conflict.ops, question: { ...question, at: question.at + 1 } } }));
    mousePress(skip(), 2);
    expect(sent("answer_conflict")).toHaveLength(2);
  } finally {
    answers.get_snapshot = fixture;
  }
});

// ---- the sidebar (PR 4) ----

/** The fixture with the sidebar's settings changed. */
const withBar = (settings: Partial<Snapshot["sidebar"]["settings"]>) => ({
  ...fixture,
  sidebar: { ...fixture.sidebar, settings: { ...fixture.sidebar.settings, ...settings } },
});
/** A window under 800 px for `test`. */
async function narrow(test: () => Promise<void>) {
  const before = window.matchMedia;
  window.matchMedia = (query: string) =>
    ({ matches: query.includes("800px"), media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList;
  try {
    await test();
  } finally {
    window.matchMedia = before;
  }
}

test("the sidebar hidden: not drawn, its button not pressed; the button and Ctrl Maj B ask Rust", async () => {
  answers.get_snapshot = withBar({ visible: false });
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    expect(queryByRole("complementary", { name: "Barre latérale" })).toBeNull();
    const button = getByRole("button", { name: "Barre latérale" });
    expect(button.getAttribute("aria-pressed")).toBe("false");
    invoke.mockClear();
    fireEvent.click(button);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "B", code: "KeyB", ctrlKey: true, shiftKey: true, cancelable: true }));
    expect(sent("act").map(([, args]) => (args as { action: string }).action)).toEqual(["toggleSidebar", "toggleSidebar"]);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("the sidebar at the right: after the panes, its button drawn so", async () => {
  answers.get_snapshot = withBar({ side: "right" });
  try {
    const { container, getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("complementary", { name: "Barre latérale" })).toBeTruthy());
    expect(container.querySelector(".hold-main")?.classList.contains("is-right")).toBe(true);
    expect(getByRole("button", { name: "Barre latérale" }).querySelector("path")?.getAttribute("d")).toBe("M15 4v16");
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("under 800 px: the bar leaves the panes, its setting unchanged; the button opens it over them, Échap closes it", async () => {
  await narrow(async () => {
    const { container, getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    expect(queryByRole("complementary", { name: "Barre latérale" })).toBeNull();
    const button = getByRole("button", { name: "Barre latérale" });
    expect(button.getAttribute("aria-pressed")).toBe("false");
    invoke.mockClear();
    fireEvent.click(button);
    expect(getByRole("complementary", { name: "Barre latérale" })).toBeTruthy();
    expect(container.querySelector(".hold-main")?.classList.contains("is-over")).toBe(true);
    expect(button.getAttribute("aria-pressed")).toBe("true");
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", cancelable: true }));
    });
    expect(queryByRole("complementary", { name: "Barre latérale" })).toBeNull();
    // (Rust's setting is not touched, and Échap went no further)
    expect(sent("act")).toEqual([]);
  });
});

test("under 800 px: the bar over the panes closes after a choice, and after a press in a pane", async () => {
  await narrow(async () => {
    const { container, getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    const button = getByRole("button", { name: "Barre latérale" });
    fireEvent.click(button);
    fireEvent.click(getByRole("button", { name: "Disque local (D:), 612,0\u00a0Go libres" }));
    expect(sent("navigate").at(-1)?.[1]).toEqual({ tab: 2, path: "D:\\" });
    expect(queryByRole("complementary", { name: "Barre latérale" })).toBeNull();
    fireEvent.click(button);
    expect(getByRole("complementary", { name: "Barre latérale" })).toBeTruthy();
    fireEvent.mouseDown(container.querySelector(".hold-pane")!);
    expect(queryByRole("complementary", { name: "Barre latérale" })).toBeNull();
  });
});

test("under 800 px with the bar hidden: the button shows it (Rust's setting) and opens it over the panes", async () => {
  answers.get_snapshot = withBar({ visible: false });
  try {
    await narrow(async () => {
      const { getByRole } = render(<App />);
      await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
      invoke.mockClear();
      fireEvent.click(getByRole("button", { name: "Barre latérale" }));
      expect(sent("act").map(([, args]) => (args as { action: string }).action)).toEqual(["toggleSidebar"]);
      act(() => push(withBar({ visible: true }) as unknown as Snapshot));
      expect(getByRole("complementary", { name: "Barre latérale" })).toBeTruthy();
    });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("« Masquer la barre latérale » asks Rust as the button does; « Tous les réglages… » opens Paramètres", async () => {
  const { getByRole } = render(<App />);
  await waitFor(() => expect(getByRole("complementary", { name: "Barre latérale" })).toBeTruthy());
  invoke.mockClear();
  fireEvent.click(getByRole("button", { name: "Régler la section Lecteurs" }));
  fireEvent.click(getByRole("menuitem", { name: "Masquer la barre latérale" }));
  fireEvent.click(getByRole("button", { name: "Régler la section Lecteurs" }));
  fireEvent.click(getByRole("menuitem", { name: "Tous les réglages…" }));
  expect(sent("act").map(([, args]) => (args as { action: string }).action)).toEqual(["toggleSidebar", "settings"]);
});

test("Ctrl M's window: drawn from the snapshot, it keeps the keys from the panes; Échap cancels it", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  const mask = { name: "[N]", ext: "[E]", find: "", replace: "", caseSensitive: false, regex: false, casing: "same", start: 1, step: 1, digits: 1 };
  const multiRename = {
    id: 3,
    version: 1,
    mask,
    title: "Renommer 2 fichiers",
    count: 2,
    refused: 0,
    summary: "2 fichiers changeront de nom. Ctrl Z défait le tout.",
    button: "Renommer 2 fichiers",
    canRename: true,
  };
  act(() => listeners["hold://snapshot"]!({ payload: { ...fixture, multiRename } }));
  const dialog = await waitFor(() => getByRole("dialog", { name: "Renommer 2 fichiers" }));
  invoke.mockClear();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", cancelable: true }));
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "F5", code: "F5", cancelable: true }));
  expect(invoke.mock.calls.filter(([command]) => command === "act")).toEqual([]);
  fireEvent.keyDown(dialog.querySelector("input")!, { key: "Escape" });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("multi_rename_cancel", { id: 3 }));
  act(() => listeners["hold://snapshot"]!({ payload: fixture }));
  await waitFor(() => expect(queryByRole("dialog")).toBeNull());
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", cancelable: true }));
  expect(invoke).toHaveBeenCalledWith("act", { action: "down", pageRows: expect.any(Number), columns: 1 });
});

/** A side button of the mouse pressed and let go on `on` (or let go on `upOn`); the events, to read whether the page let them through. */
function sideButton(button: 3 | 4, on: Element, upOn: Element = on) {
  const events = [
    new MouseEvent("mousedown", { button, bubbles: true, cancelable: true }),
    new MouseEvent("mouseup", { button, bubbles: true, cancelable: true }),
    new MouseEvent("auxclick", { button, bubbles: true, cancelable: true }),
  ];
  act(() => {
    on.dispatchEvent(events[0]!);
    upOn.dispatchEvent(events[1]!);
    upOn.dispatchEvent(events[2]!);
  });
  return events;
}

test("the mouse's side buttons: back and forward in the pane under the pointer, which becomes active; the WebView does nothing with them", async () => {
  answers.get_snapshot = split();
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("region", { name: "Volet droit" })).toBeTruthy());
    const left = getByRole("region", { name: "Volet gauche" });
    const right = getByRole("region", { name: "Volet droit" });
    invoke.mockClear();
    // in the active pane: its history, nothing else
    const events = sideButton(4, left.querySelector(".hold-list")!);
    expect(events.map((e) => e.defaultPrevented)).toEqual([true, true, true]);
    expect(invoke.mock.calls.map(([c, args]) => [c, (args as { action?: string } | undefined)?.action])).toEqual([["act", "forward"]]);
    invoke.mockClear();
    // in the other pane: it becomes active first (in Rust's order), then goes back
    sideButton(3, right.querySelector(".hold-list")!);
    expect(invoke.mock.calls.map(([c]) => c)).toEqual(["tab_select", "act"]);
    expect(invoke).toHaveBeenNthCalledWith(1, "tab_select", { tab: 9 });
    expect(lastOf("act")).toMatchObject({ action: "back" });
    invoke.mockClear();
    // pressed in one pane, let go in the other: nothing; out of the panes: nothing, and still stopped
    sideButton(3, left.querySelector(".hold-list")!, right.querySelector(".hold-list")!);
    const out = sideButton(3, document.querySelector("header")!);
    expect(out.map((e) => e.defaultPrevented)).toEqual([true, true, true]);
    expect(invoke).not.toHaveBeenCalled();
    // (control: the left button is not theirs)
    const plain = new MouseEvent("mouseup", { button: 0, bubbles: true, cancelable: true });
    left.dispatchEvent(plain);
    expect(plain.defaultPrevented).toBe(false);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("the mouse's side buttons do nothing under the viewer, nor under a window over the panes", async () => {
  answers.get_snapshot = { ...(split() as object), viewer };
  try {
    const { getByRole } = render(<App />);
    await waitFor(() => expect(getByRole("dialog", { name: "Aperçu de README.md" })).toBeTruthy());
    invoke.mockClear();
    const events = sideButton(3, getByRole("region", { name: "Volet droit" }).querySelector(".hold-list")!);
    expect(events.map((e) => e.defaultPrevented)).toEqual([true, true, true]);
    expect(invoke).not.toHaveBeenCalled();
    cleanup();
    // a window over the panes: a question of the copies
    answers.get_snapshot = ownConflict();
    const app = render(<App />);
    await app.findByRole("dialog");
    invoke.mockClear();
    sideButton(4, app.getByRole("region", { name: "Volet gauche" }).querySelector(".hold-list")!);
    expect(invoke).not.toHaveBeenCalled();
    // (control: the window gone, the same press goes forward)
    act(() => listeners["hold://snapshot"]!({ payload: fixture }));
    await waitFor(() => expect(app.queryByRole("dialog")).toBeNull());
    sideButton(4, app.getByRole("region", { name: "Volet gauche" }).querySelector(".hold-list")!);
    expect(lastOf("act")).toMatchObject({ action: "forward" });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("Ctrl Maj F5's window: drawn from the snapshot, it keeps the keys from the panes; Échap cancels it", async () => {
  const { getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  act(() => listeners["hold://snapshot"]!({ payload: { ...fixture, link: linkFixture.link } }));
  const dialog = await waitFor(() => getByRole("dialog", { name: "Créer un lien vers 2 éléments" }));
  invoke.mockClear();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", cancelable: true }));
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "F5", code: "F5", cancelable: true }));
  expect(invoke.mock.calls.filter(([command]) => command === "act")).toEqual([]);
  fireEvent.keyDown(dialog.querySelector("input")!, { key: "Escape" });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("link_cancel", { id: 1 }));
  act(() => listeners["hold://snapshot"]!({ payload: fixture }));
  await waitFor(() => expect(queryByRole("dialog")).toBeNull());
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", cancelable: true }));
  expect(invoke).toHaveBeenCalledWith("act", { action: "down", pageRows: expect.any(Number), columns: 1 });
});

test("an action chosen in the palette (Ctrl K) runs once the palette is gone, not before", async () => {
  const palette = { lines: [{ action: "refresh", label: "Actualiser", category: "Affichage", keys: "Ctrl R", off: "" }], recent: [], programs: [] };
  render(<App />);
  await waitFor(() => expect(listeners["hold://snapshot"]).toBeDefined());
  act(() => listeners["hold://snapshot"]!({ payload: { ...fixture, palette } }));
  invoke.mockClear();
  fireEvent.click(await screen.findByRole("option", { name: /Actualiser/ }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("palette_close", { ran: "refresh" }));
  expect(invoke.mock.calls.some(([command]) => command === "act")).toBe(false);
  act(() => listeners["hold://snapshot"]!({ payload: fixture }));
  await waitFor(() => expect(invoke.mock.calls.filter(([command]) => command === "act")).toHaveLength(1));
  expect(invoke.mock.calls.find(([command]) => command === "act")![1]).toMatchObject({ action: "refresh" });
});

test("the toolbar of the shortcuts: under the title bar, its function runs; shortcutBar: false hides it", async () => {
  const { getByRole, unmount } = render(<App />);
  await waitFor(() => expect(getByRole("toolbar", { name: "Raccourcis" })).toBeTruthy());
  const bar = getByRole("toolbar", { name: "Raccourcis" });
  expect(bar.previousElementSibling!.classList).toContain("hold-titlebar");
  expect(bar.nextElementSibling!.classList).toContain("hold-main");
  invoke.mockClear();
  act(() => getByRole("button", { name: "Calculer la taille des dossiers" }).click());
  expect(invoke).toHaveBeenCalledWith("act", { action: "folderSizes", pageRows: expect.any(Number), columns: 1 });
  unmount();
  answers.get_snapshot = { ...fixture, shortcuts: { ...fixture.shortcuts, shown: false, items: [] } };
  try {
    const { getByRole, queryByRole } = render(<App />);
    await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
    expect(queryByRole("toolbar", { name: "Raccourcis" })).toBeNull();
  } finally {
    answers.get_snapshot = fixture;
  }
});

/** « Quoi de neuf » open at start (of a version this Hold has no clip of). */
const withNews = (more: object = {}) =>
  ({
    ...fixture,
    whatsNew: { ...fixture.whatsNew, open: { from: null, notes: [{ ...fixture.whatsNew.latest, version: "0.0.1" }] } },
    ...more,
  }) as unknown as Snapshot;
const news = () => screen.queryByRole("dialog", { name: "Quoi de neuf dans Hold 0.0.1", hidden: true });

test("« Quoi de neuf » closed: no page", async () => {
  render(<App />);
  await waitFor(() => expect(screen.getByRole("tab", { name: "berth" })).toBeTruthy());
  expect(document.querySelector(".hold-news")).toBeNull();
});

test("« Quoi de neuf » open: the keys stay in it; closed, they go to the pane again", async () => {
  answers.get_snapshot = withNews({ letters: "commandLine" });
  try {
    render(<App />);
    await waitFor(() => expect(news()).not.toBeNull());
    await waitFor(() => expect(screen.getByRole("tab", { name: "berth" })).toBeTruthy());
    const page = news()!;
    expect(document.activeElement).toBe(page);
    expect(page.hasAttribute("inert")).toBe(false);
    invoke.mockClear();
    for (const from of [page, document.body]) {
      for (const key of ["ArrowDown", "F5", "F8", "n"]) fireEvent.keyDown(from, { key, code: key });
      fireEvent.keyDown(from, { key: "k", code: "KeyK", ctrlKey: true });
    }
    expect(sent("act")).toEqual([]);
    expect((screen.getByRole("textbox", { name: "Ligne de commande" }) as HTMLInputElement).value).toBe("");
    fireEvent.click(screen.getByRole("checkbox", { name: "Ne plus afficher pour cette version" }));
    fireEvent.keyDown(page, { key: "Escape", code: "Escape" });
    expect(sent("whats_new_close")).toEqual([["whats_new_close", { keep: false }]]);
    act(() => push(fixture as unknown as Snapshot));
    expect(document.querySelector(".hold-news")).toBeNull();
    expect(document.activeElement).toBe(document.body);
    down({ key: "ArrowDown", code: "ArrowDown" });
    expect(lastOf("act")).toMatchObject({ action: "down" });
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("a window or a question is in front of « Quoi de neuf », which has the keyboard again after", async () => {
  const asked = withAgents("delete");
  const session = {
    id: "c1",
    name: "vps-prod",
    state: { kind: "connecting", step: null },
    title: null,
    target: null,
    line: null,
    note: null,
    button: null,
    keep: null,
    oldSettings: false,
  };
  const question = {
    kind: "leave",
    attempt: 1,
    title: "Se déconnecter de vps-prod ?",
    warn: false,
    text: { before: "Une copie est en cours.", subject: "", after: "" },
    keys: [],
    note: null,
    field: false,
    refusal: null,
    remember: null,
    busy: null,
    confirm: "Se déconnecter",
    cancel: "Annuler",
    cancelDefault: true,
    danger: false,
  };
  const dialog = {
    id: 1,
    shown: 1,
    kind: "newFolder",
    account: null,
    title: "Nouveau dossier",
    text: "Nom du dossier :",
    field: { value: "", select: [0, 0] },
    secret: false,
    refusal: null,
    busy: null,
    note: null,
    names: [],
    format: null,
    formats: [],
    onConflict: null,
    flat: null,
    button: "Créer",
    cancel: "Annuler",
    danger: false,
  };
  const inFront: [string, object][] = [
    ["an operation's window", { dialog }],
    ["« Créer un lien »", { link: linkFixture.link }],
    ["a conflict", { ops: ownConflict().ops }],
    ["a deletion an agent asks for", { ops: asked.ops, agents: asked.agents }],
    ["a server's question", { connections: { ...fixture.connections, sessions: [{ ...session, question }] } }],
  ];
  answers.get_snapshot = withNews();
  try {
    render(<App />);
    await waitFor(() => expect(news()).not.toBeNull());
    for (const [what, more] of inFront) {
      act(() => push(withNews(more)));
      expect(news()!.hasAttribute("inert"), what).toBe(true);
      const over = document.querySelector('[aria-modal="true"]:not(.hold-news)')!;
      // (drawn after the page, so over it)
      expect(news()!.compareDocumentPosition(over) & Node.DOCUMENT_POSITION_FOLLOWING, what).toBeTruthy();
      act(() => push(withNews()));
      expect(news()!.hasAttribute("inert"), what).toBe(false);
      expect(document.activeElement, what).toBe(news());
    }
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("a window open at start: « Quoi de neuf » is drawn once it closes, and stays drawn under the next one", async () => {
  answers.get_snapshot = withNews({ link: linkFixture.link });
  try {
    render(<App />);
    const window = await screen.findByRole("dialog", { name: "Créer un lien vers 2 éléments" });
    expect(news()).toBeNull();
    // (another one follows it at once: still not)
    act(() => push(withNews({ ops: ownConflict().ops })));
    expect(window.isConnected).toBe(false);
    expect(news()).toBeNull();
    act(() => push(withNews()));
    const page = news()!;
    expect(document.activeElement).toBe(page);
    act(() => push(withNews({ link: linkFixture.link })));
    expect(news()).toBe(page);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("the mask dialog open: « Quoi de neuf » waits for it too, and Num+ opens none over the page", async () => {
  render(<App />);
  await waitFor(() => expect(screen.getByRole("tab", { name: "berth" })).toBeTruthy());
  down({ key: "+", code: "NumpadAdd" });
  act(() => push(withNews()));
  expect(news()).toBeNull();
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Marquer" }), { key: "Escape" });
  expect(document.activeElement).toBe(news());
  fireEvent.keyDown(news()!, { key: "+", code: "NumpadAdd" });
  down({ key: "+", code: "NumpadAdd" });
  expect(screen.queryByRole("dialog", { name: "Marquer" })).toBeNull();
});

test("the key that quits does so from « Quoi de neuf », which stays open; not from under a window", async () => {
  // (Quitter on another key than Alt F4: the table says which)
  const keymap = fixture.keymap.map((b) => (b.action === "quit" ? { ...b, keys: "Ctrl+Shift+Q" } : b));
  answers.get_snapshot = withNews({ keymap });
  try {
    render(<App />);
    await waitFor(() => expect(news()).not.toBeNull());
    const q = { key: "Q", code: "KeyQ", ctrlKey: true, shiftKey: true };
    for (const from of [news()!, document.body]) {
      invoke.mockClear();
      fireEvent.keyDown(from, { key: "F4", code: "F4", altKey: true });
      expect(sent("act")).toEqual([]);
      expect(fireEvent.keyDown(from, q)).toBe(false);
      fireEvent.keyDown(from, { ...q, repeat: true });
      expect(sent("act")).toEqual([["act", { action: "quit", pageRows: expect.any(Number) as number, columns: 1 }]]);
    }
    expect(sent("whats_new_close")).toEqual([]);
    expect(news()).not.toBeNull();
    act(() => push(withNews({ keymap, link: linkFixture.link })));
    invoke.mockClear();
    fireEvent.keyDown(document.body, q);
    expect(sent("act")).toEqual([]);
  } finally {
    answers.get_snapshot = fixture;
  }
});

test("« Quoi de neuf » says the installed version", async () => {
  const { latest } = fixture.whatsNew;
  const notes = ["0.0.3", "0.0.2"].map((v) => ({ ...latest, version: v }));
  answers.get_snapshot = withNews({ whatsNew: { latest, open: { from: "0.0.1", notes } } });
  try {
    render(<App />);
    expect(await screen.findByText(new RegExp(`^Vous passez de la 0\\.0\\.1 à la ${version.replaceAll(".", "\\.")} · 2 nouveautés`))).toBeTruthy();
  } finally {
    answers.get_snapshot = fixture;
  }
});
