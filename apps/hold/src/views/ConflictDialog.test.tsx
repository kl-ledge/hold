// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { QuestionView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { ConflictDialog } = await import("./ConflictDialog");
const { RoomDialog, StreamsDialog } = await import("./OpDialog");

type Conflict = Extract<QuestionView, { kind: "conflict" }>;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
  vi.useFakeTimers();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

/** The conflict as `question_view` gives it, with `more` over it. */
function conflict(more: Partial<Conflict> = {}): Conflict {
  return {
    kind: "conflict",
    op: 7,
    at: 0,
    text: "« rapport.pdf » existe déjà dans E:\\Sauvegarde.",
    newLine: "Nouveau : 1,2 Mo · 20/12/2026 15:33 · plus récent",
    existingLine: "Existant : 1,1 Mo · 18/12/2026 09:41",
    canReplace: true,
    replaceTip: null,
    freeName: "rapport (2).pdf",
    forRest: "Faire de même pour les 11 autres conflits",
    refusal: null,
    ...more,
  };
}

/** The window's first frame, then `ms`. */
const drawnFor = (ms: number) => {
  vi.advanceTimersToNextFrame();
  vi.advanceTimersByTime(ms);
};

test("« Ce nom existe déjà »: the text, two lines in Geist Mono, the buttons, the box", () => {
  render(<ConflictDialog question={conflict()} />);
  const dialog = screen.getByRole("dialog", { name: "Ce nom existe déjà" });
  expect(dialog.textContent).toContain("« rapport.pdf » existe déjà dans E:\\Sauvegarde.");
  const lines = dialog.querySelectorAll(".hold-conflict-line");
  expect([...lines].map((l) => l.textContent)).toEqual(["Nouveau : 1,2 Mo · 20/12/2026 15:33 · plus récent", "Existant : 1,1 Mo · 18/12/2026 09:41"]);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual([
    "Annuler la copie",
    "Remplacer",
    "Ignorer",
    "Garder les deux",
    "Renommer…",
  ]);
  expect(screen.getByRole("checkbox", { name: "Faire de même pour les 11 autres conflits" })).toBeTruthy();
});

test("the focus is on « Ignorer », and Entrée takes the button that has it", () => {
  const { rerender } = render(<ConflictDialog question={conflict()} />);
  const skip = screen.getByRole("button", { name: "Ignorer" });
  expect(document.activeElement).toBe(skip);
  fireEvent.keyDown(skip, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledWith("answer_conflict", { op: 7, at: 0, choice: "skip", all: false });
  rerender(<ConflictDialog question={conflict({ at: 1 })} />);
  const keep = screen.getByRole("button", { name: "Garder les deux" });
  keep.focus();
  fireEvent.keyDown(keep, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenLastCalledWith("answer_conflict", { op: 7, at: 1, choice: "keepBoth", all: false });
});

test("the box applies the answer to the rest", () => {
  render(<ConflictDialog question={conflict()} />);
  fireEvent.click(screen.getByRole("checkbox"));
  drawnFor(500);
  fireEvent.click(screen.getByRole("button", { name: "Remplacer" }));
  expect(invoke).toHaveBeenCalledWith("answer_conflict", { op: 7, at: 0, choice: "replace", all: true });
});

test("« Remplacer » does nothing for its first 500 ms, nor for a second click, whoever copies", () => {
  for (const agent of [null, { name: "claude-code", does: "copie a.txt" }]) {
    invoke.mockClear();
    const { rerender, unmount } = render(<ConflictDialog question={conflict()} agent={agent} />);
    const click = (detail: number) => fireEvent.click(screen.getByRole("button", { name: "Remplacer" }), { detail });
    drawnFor(499);
    click(1);
    vi.advanceTimersByTime(1);
    click(2);
    // the next conflict, drawn in the same window
    rerender(<ConflictDialog question={conflict({ at: 1 })} agent={agent} />);
    click(1);
    expect(invoke).not.toHaveBeenCalled();
    drawnFor(500);
    click(1);
    expect(invoke.mock.calls).toEqual([["answer_conflict", { op: 7, at: 1, choice: "replace", all: false }]]);
    // (the others wait for nothing: they lose nothing)
    rerender(<ConflictDialog question={conflict({ at: 2 })} agent={agent} />);
    fireEvent.click(screen.getByRole("button", { name: "Ignorer" }), { detail: 1 });
    expect(invoke).toHaveBeenLastCalledWith("answer_conflict", { op: 7, at: 2, choice: "skip", all: false });
    unmount();
  }
});

/** Entrée on what has the keyboard. */
const enter = (repeat = false) => fireEvent.keyDown(document.activeElement!, { key: "Enter", code: "Enter", repeat });

test("Maj Tab then Entrée on each of the person's conflicts replaces each, however fast", () => {
  const { rerender } = render(<ConflictDialog key={0} question={conflict()} />);
  for (const at of [0, 1]) {
    rerender(<ConflictDialog key={at} question={conflict({ at })} />);
    // (Maj Tab, from « Ignorer »)
    screen.getByRole("button", { name: "Remplacer" }).focus();
    enter();
  }
  expect(invoke.mock.calls).toEqual([0, 1].map((at) => ["answer_conflict", { op: 7, at, choice: "replace", all: false }]));
});

test("a second answer before the next conflict is drawn goes nowhere, on no button", () => {
  const { rerender } = render(<ConflictDialog question={conflict()} />);
  screen.getByRole("button", { name: "Remplacer" }).focus();
  enter();
  // Maj Tab lands on « Annuler la copie »: the drawing is already answered
  screen.getByRole("button", { name: "Annuler la copie" }).focus();
  enter();
  fireEvent.keyDown(document.activeElement!, { key: "Escape", code: "Escape" });
  expect(invoke.mock.calls).toEqual([["answer_conflict", { op: 7, at: 0, choice: "replace", all: false }]]);
  // drawn again, it can be answered
  rerender(<ConflictDialog question={conflict({ at: 1 })} />);
  fireEvent.keyDown(document.activeElement!, { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("answer_conflict", { op: 7, at: 1, choice: "cancel", all: false });
});

test("a key held down answers nothing; an agent's conflict makes the keyboard wait too", () => {
  const { unmount } = render(<ConflictDialog question={conflict()} />);
  enter(true);
  screen.getByRole("button", { name: "Remplacer" }).focus();
  enter(true);
  expect(invoke).not.toHaveBeenCalled();
  unmount();
  render(<ConflictDialog question={conflict()} agent={{ name: "claude-code", does: "copie a.txt" }} />);
  screen.getByRole("button", { name: "Remplacer" }).focus();
  enter();
  expect(invoke).not.toHaveBeenCalled();
  drawnFor(500);
  enter();
  expect(invoke).toHaveBeenCalledOnce();
});

test("the last conflict has no box", () => {
  render(<ConflictDialog question={conflict({ forRest: null })} />);
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("Échap and « Annuler la copie » cancel the copy", () => {
  const { rerender } = render(<ConflictDialog question={conflict()} />);
  fireEvent.keyDown(screen.getByRole("button", { name: "Ignorer" }), { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("answer_conflict", { op: 7, at: 0, choice: "cancel", all: false });
  rerender(<ConflictDialog question={conflict({ op: 8 })} />);
  fireEvent.click(screen.getByRole("button", { name: "Annuler la copie" }));
  expect(invoke).toHaveBeenCalledTimes(2);
});

test("a file against a folder: « Remplacer » greyed, with its tip", () => {
  render(<ConflictDialog question={conflict({ canReplace: false, replaceTip: "Un dossier et un fichier ne se remplacent pas" })} />);
  const replace = screen.getByRole("button", { name: "Remplacer" }) as HTMLButtonElement;
  expect(replace.getAttribute("aria-disabled")).toBe("true");
  expect(replace.title).toBe("Un dossier et un fichier ne se remplacent pas");
  drawnFor(500);
  fireEvent.click(replace);
  expect(invoke).not.toHaveBeenCalled();
});

test("« Renommer… » makes a field « Nouveau nom : » filled with the free name; Entrée renames", () => {
  render(<ConflictDialog question={conflict()} />);
  fireEvent.click(screen.getByRole("button", { name: "Renommer…" }));
  const field = screen.getByRole("textbox", { name: "Nouveau nom :" }) as HTMLInputElement;
  expect(field.value).toBe("rapport (2).pdf");
  expect(document.activeElement).toBe(field);
  expect(screen.getByRole("dialog").textContent).toContain("Nouveau nom :");
  fireEvent.change(field, { target: { value: "neuf.pdf" } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledWith("answer_conflict", { op: 7, at: 0, choice: { rename: "neuf.pdf" }, all: false });
});

test("a name refused shows under the field", () => {
  const { rerender } = render(<ConflictDialog question={conflict()} />);
  fireEvent.click(screen.getByRole("button", { name: "Renommer…" }));
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "a:b" } });
  rerender(<ConflictDialog question={conflict({ refusal: 'Un nom ne peut pas contenir \\ / : * ? " < > |' })} />);
  expect((screen.getByRole("textbox") as HTMLInputElement).value).toBe("a:b");
  expect(screen.getByText('Un nom ne peut pas contenir \\ / : * ? " < > |').className).toContain("hold-modal-refusal");
});

test("« Pas assez de place »: its text and three buttons", () => {
  render(<RoomDialog question={{ kind: "room", op: 4, text: "Il faut 12,4 Go sur E: ; 3,1 Go sont libres." }} />);
  const dialog = screen.getByRole("dialog", { name: "Pas assez de place" });
  expect(dialog.textContent).toContain("Il faut 12,4 Go sur E: ; 3,1 Go sont libres.");
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler la copie", "Copier quand même", "Réessayer"]);
  fireEvent.click(screen.getByRole("button", { name: "Copier quand même" }));
  expect(invoke).toHaveBeenLastCalledWith("answer_room", { op: 4, choice: "anyway" });
  fireEvent.click(screen.getByRole("button", { name: "Réessayer" }));
  expect(invoke).toHaveBeenLastCalledWith("answer_room", { op: 4, choice: "retry" });
  fireEvent.keyDown(screen.getByRole("button", { name: "Réessayer" }), { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("answer_room", { op: 4, choice: null });
});

test("« Données annexes perdues »: « Annuler » has the focus, and a click meant for the panes moves nothing", () => {
  const text = "E: ne peut pas garder les données annexes de 3 fichiers.";
  render(<StreamsDialog question={{ kind: "streams", op: 4, text }} />);
  expect(screen.getByRole("dialog", { name: "Données annexes perdues" }).textContent).toContain(text);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Déplacer quand même", "Annuler"]);
  const cancel = screen.getByRole("button", { name: "Annuler" });
  expect(document.activeElement).toBe(cancel);
  fireEvent.keyDown(cancel, { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("answer_streams", { op: 4, anyway: false });
  invoke.mockClear();
  // Entrée held down since the last window
  expect(fireEvent.keyDown(cancel, { key: "Enter", code: "Enter", repeat: true })).toBe(false);
  fireEvent.keyUp(cancel, { key: "Enter", code: "Enter" });
  vi.advanceTimersByTime(1);
  const anyway = screen.getByRole("button", { name: "Déplacer quand même" });
  fireEvent.click(anyway, { detail: 1 });
  drawnFor(500);
  fireEvent.click(anyway, { detail: 2 });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(anyway, { detail: 1 });
  expect(invoke).toHaveBeenLastCalledWith("answer_streams", { op: 4, anyway: true });
  fireEvent.click(cancel);
  expect(invoke).toHaveBeenLastCalledWith("answer_streams", { op: 4, anyway: false });
});

const asker = { name: "claude-code", does: "copie 12 fichiers vers E:\\Sauvegarde" };

test("an agent's conflict says who waits, and Échap puts it off instead of cancelling the copy", () => {
  render(<ConflictDialog question={conflict()} agent={asker} />);
  const dialog = screen.getByRole("dialog", { name: "Ce nom existe déjà" });
  expect(dialog.querySelector(".hold-modal-text")!.textContent).toBe("claude-code copie 12 fichiers vers E:\\Sauvegarde et attend votre réponse.");
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual([
    "Plus tard",
    "Annuler la copie",
    "Remplacer",
    "Ignorer",
    "Garder les deux",
    "Renommer…",
  ]);
  const skip = screen.getByRole("button", { name: "Ignorer" });
  expect(document.activeElement).toBe(skip);
  fireEvent.keyDown(skip, { key: "Enter", repeat: true });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.keyDown(skip, { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Plus tard" }));
  expect(invoke.mock.calls).toEqual([["agent_later"], ["agent_later"]]);
  fireEvent.click(screen.getByRole("button", { name: "Annuler la copie" }));
  expect(invoke).toHaveBeenLastCalledWith("answer_conflict", { op: 7, at: 0, choice: "cancel", all: false });
});

test("an agent's « Pas assez de place » is put off the same way", () => {
  render(<RoomDialog question={{ kind: "room", op: 7, text: "Il faut 12,4 Go sur E: ; 3,1 Go sont libres." }} agent={asker} />);
  expect(screen.getByRole("dialog").textContent).toContain("claude-code copie 12 fichiers vers E:\\Sauvegarde et attend votre réponse.");
  fireEvent.keyDown(screen.getByRole("button", { name: "Réessayer" }), { key: "Escape" });
  expect(invoke.mock.calls).toEqual([["agent_later"]]);
});
