// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import rows from "../../../crates/hold-core/tests/fixtures/rows.json";
import fixture from "../../../crates/hold-core/tests/fixtures/snapshot.json";

const answers: Record<string, unknown> = { get_snapshot: fixture, rows };
/** The fixture in two panes: the right one a copy of the left, on another tab id. */
const split = (): unknown => {
  const right = structuredClone(fixture.panes[0]!);
  right.tab.id = 9;
  right.tabs = [{ id: 9, title: "berth", locked: false }];
  right.activeTab = 0;
  return { ...fixture, split: true, panes: [fixture.panes[0], right], activePane: 0 };
};
const invoke = vi.fn(async (command: string, args?: unknown) => (args === null ? undefined : answers[command]));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string, args: unknown) => invoke(command, args) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));
const { App } = await import("./App");

afterEach(cleanup);

test("the window's root renders its title bar", () => {
  const { container } = render(<App />);
  expect(container.querySelector("header")).not.toBeNull();
});

test("the window shows the snapshot: tabs, path, rows, alert and summary; no sidebar", async () => {
  const { container, getByText, getByRole, queryByRole } = render(<App />);
  await waitFor(() => expect(getByRole("tab", { name: "berth" })).toBeTruthy());
  expect(queryByRole("navigation", { name: "Lecteurs" })).toBeNull();
  expect(container.querySelector(".hold-titlebar-path")?.textContent).toBe("D:\\Projets\\berth");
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
  expect(invoke).not.toHaveBeenCalledWith("act", expect.anything());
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

test("a letter typed in the list goes to the command line; Entrée runs it, empties it and gives the keyboard back", async () => {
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
    const stars = getAllByRole("button", { name: "Favoris" });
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
