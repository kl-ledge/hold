// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { DialogView, KeyBinding } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { OpDialog } = await import("./OpDialog");

const keymap = fixture.keymap as KeyBinding[];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

/** The Copy window as `dialog_view` gives it, with `more` over it. */
function copy(more: Partial<DialogView> = {}): DialogView {
  return {
    kind: "copy",
    title: "Copier",
    text: "Copier « rapport.pdf » vers :",
    field: { value: "E:\\Sauvegarde\\", select: [0, 14] },
    secret: false,
    busy: null,
    onConflict: "ask",
    formats: [],
    format: null,
    refusal: null,
    button: "Copier",
    cancel: "Annuler",
    danger: false,
    note: null,
    names: [],
    shown: 7,
    ...more,
  };
}

test("Copier: its text, the other pane's folder all selected, « Si un fichier existe », three buttons", () => {
  render(<OpDialog dialog={copy()} keymap={keymap} />);
  const dialog = screen.getByRole("dialog", { name: "Copier" });
  expect(dialog.getAttribute("aria-modal")).toBe("true");
  expect(dialog.textContent).toContain("Copier « rapport.pdf » vers :");
  const field = screen.getByRole("textbox") as HTMLInputElement;
  expect(field.value).toBe("E:\\Sauvegarde\\");
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, 14]);
  const choice = screen.getByRole("combobox", { name: "Si un fichier existe :" }) as HTMLSelectElement;
  expect([...choice.options].map((o) => o.textContent)).toEqual(["demander", "remplacer", "ignorer", "garder les deux"]);
  expect(choice.value).toBe("ask");
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler", "File d'attente", "Copier"]);
  expect(screen.getByRole("button", { name: "Copier" }).className).toContain("is-primary");
});

test("several entries: the text the snapshot gives", () => {
  render(<OpDialog dialog={copy({ text: "Copier 3 éléments vers :" })} keymap={keymap} />);
  expect(screen.getByRole("dialog").textContent).toContain("Copier 3 éléments vers :");
});

test("Entrée copies with the folder typed and the choice made", () => {
  render(<OpDialog dialog={copy()} keymap={keymap} />);
  const field = screen.getByRole("textbox");
  fireEvent.change(field, { target: { value: "D:\\x\\" } });
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "keepBoth" } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledWith("dialog_submit", { text: "D:\\x\\", onConflict: "keepBoth", queued: false, shown: 7 });
});

test("F2 and « File d'attente » put it behind the queue", () => {
  render(<OpDialog dialog={copy()} keymap={keymap} />);
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "F2", code: "F2" });
  expect(invoke).toHaveBeenLastCalledWith("dialog_submit", { text: "E:\\Sauvegarde\\", onConflict: "ask", queued: true, shown: 7 });
  fireEvent.click(screen.getByRole("button", { name: "File d'attente" }));
  expect(invoke).toHaveBeenCalledTimes(2);
  expect(invoke).toHaveBeenLastCalledWith("dialog_submit", { text: "E:\\Sauvegarde\\", onConflict: "ask", queued: true, shown: 7 });
});

test("Échap and « Annuler » close it", () => {
  render(<OpDialog dialog={copy()} keymap={keymap} />);
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("dialog_cancel", { shown: 7 });
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(invoke).toHaveBeenCalledTimes(2);
});

test("a refusal shows under the field, in coral, and the window stays", () => {
  render(<OpDialog dialog={copy({ refusal: "Indiquez un dossier de destination." })} keymap={keymap} />);
  const refusal = screen.getByText("Indiquez un dossier de destination.");
  expect(refusal.className).toContain("hold-modal-refusal");
  expect(screen.getByRole("textbox")).toBeTruthy();
});

test("a new snapshot of the same window keeps what was typed", () => {
  const { rerender } = render(<OpDialog dialog={copy()} keymap={keymap} />);
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "D:\\x:y" } });
  rerender(<OpDialog dialog={copy({ refusal: 'Un nom ne peut pas contenir \\ / : * ? " < > |' })} keymap={keymap} />);
  expect((screen.getByRole("textbox") as HTMLInputElement).value).toBe("D:\\x:y");
});

test("Déplacer has no F2 queue of its own other than the Copy window's", () => {
  render(<OpDialog dialog={copy({ kind: "move", title: "Déplacer", text: "Déplacer 3 éléments vers :", button: "Déplacer" })} keymap={keymap} />);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler", "File d'attente", "Déplacer"]);
});

test("Supprimer: no field, « Corbeille » in coral, Entrée sends it to the bin", () => {
  render(
    <OpDialog
      dialog={copy({
        kind: "recycle",
        title: "Supprimer",
        text: "Envoyer « rapport.pdf » à la corbeille ?",
        field: null,
        onConflict: null,
        button: "Corbeille",
      })}
      keymap={keymap}
    />,
  );
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.queryByRole("combobox")).toBeNull();
  const bin = screen.getByRole("button", { name: "Corbeille" });
  expect(document.activeElement).toBe(bin);
  expect(bin.className).toContain("is-primary");
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler", "Corbeille"]);
  fireEvent.keyDown(bin, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledWith("dialog_submit", { text: "", onConflict: "ask", queued: false, shown: 7 });
});

test("Supprimer définitivement: « ne s'annule pas », the red button", () => {
  render(
    <OpDialog
      dialog={copy({
        kind: "delete",
        title: "Supprimer définitivement",
        text: "Supprimer définitivement « rapport.pdf » ? Cette suppression ne s'annule pas.",
        field: null,
        onConflict: null,
        button: "Supprimer",
        danger: true,
      })}
      keymap={keymap}
    />,
  );
  expect(screen.getByRole("dialog", { name: "Supprimer définitivement" }).textContent).toContain("Cette suppression ne s'annule pas.");
  expect(screen.getByRole("button", { name: "Supprimer" }).className).toContain("is-danger");
});

test("what the bin does not take is named", () => {
  render(
    <OpDialog
      dialog={copy({
        kind: "recycle",
        title: "Supprimer",
        text: "Envoyer « a.txt » à la corbeille ?",
        field: null,
        onConflict: null,
        button: "Corbeille",
        note: "Ces éléments ne peuvent pas aller à la corbeille : ils seront supprimés définitivement.",
        names: ["gros.iso", "z.bin"],
      })}
      keymap={keymap}
    />,
  );
  const dialog = screen.getByRole("dialog");
  expect(dialog.textContent).toContain("Ces éléments ne peuvent pas aller à la corbeille : ils seront supprimés définitivement.");
  expect(screen.getByRole("list", { name: "Supprimés définitivement" }).textContent).toBe("gros.isoz.bin");
});

test("Nouveau dossier and Nouveau fichier texte: the name, the selection the snapshot gives", () => {
  const { unmount } = render(
    <OpDialog
      dialog={copy({
        kind: "newFolder",
        title: "Nouveau dossier",
        text: "Nom du dossier :",
        field: { value: "Nouveau dossier", select: [0, 15] },
        onConflict: null,
        button: "Créer",
      })}
      keymap={keymap}
    />,
  );
  let field = screen.getByRole("textbox") as HTMLInputElement;
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, 15]);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler", "Créer"]);
  // F2 is the Copy window's only
  fireEvent.keyDown(field, { key: "F2", code: "F2" });
  expect(invoke).not.toHaveBeenCalled();
  unmount();
  render(
    <OpDialog
      dialog={copy({
        kind: "newFile",
        title: "Nouveau fichier texte",
        text: "Nom du fichier :",
        field: { value: "nouveau.txt", select: [0, 7] },
        onConflict: null,
        button: "Créer",
      })}
      keymap={keymap}
    />,
  );
  field = screen.getByRole("textbox") as HTMLInputElement;
  expect(field.value).toBe("nouveau.txt");
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, 7]);
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledWith("dialog_submit", { text: "nouveau.txt", onConflict: "ask", queued: false, shown: 7 });
});

test("Des copies sont en cours: « Continuer les copies » has the focus", () => {
  render(
    <OpDialog
      dialog={copy({
        kind: "quit",
        title: "Des copies sont en cours",
        text: "Quitter arrête 2 opérations. Ce qui est déjà copié reste.",
        field: null,
        onConflict: null,
        button: "Quitter quand même",
        cancel: "Continuer les copies",
      })}
      keymap={keymap}
    />,
  );
  const stay = screen.getByRole("button", { name: "Continuer les copies" });
  expect(document.activeElement).toBe(stay);
  fireEvent.keyDown(stay, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledWith("dialog_cancel", { shown: 7 });
  expect(screen.getByRole("button", { name: "Quitter quand même" }).className).not.toContain("is-primary");
});

test("a key of the WebView pressed on a button does nothing", () => {
  render(<OpDialog dialog={copy({ kind: "recycle", field: null, onConflict: null, button: "Corbeille" })} keymap={keymap} />);
  const event = new KeyboardEvent("keydown", { key: "F5", code: "F5", bubbles: true, cancelable: true });
  screen.getByRole("button", { name: "Corbeille" }).dispatchEvent(event);
  expect(event.defaultPrevented).toBe(true);
  expect(invoke).not.toHaveBeenCalled();
});

/** The password window as `password_view` gives it, with `more` over it. */
const password = (more: Partial<DialogView> = {}) =>
  copy({
    kind: "password",
    title: "Mot de passe",
    text: "Mot de passe de « a.7z » :",
    field: { value: "", select: [0, 0] },
    secret: true,
    onConflict: null,
    button: "Valider",
    ...more,
  });

test("Mot de passe: a masked field with the keyboard, sent with its own command, then cleared", () => {
  const { container, rerender } = render(<OpDialog dialog={password()} keymap={keymap} />);
  const field = screen.getByLabelText("Mot de passe de « a.7z » :") as HTMLInputElement;
  expect(field.type).toBe("password");
  expect(field.autocomplete).toBe("off");
  expect(document.activeElement).toBe(field);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler", "Valider"]);
  fireEvent.change(field, { target: { value: "sésame" } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke.mock.calls).toEqual([["password_submit", { shown: 7, password: "sésame" }]]);
  expect(field.value).toBe("");
  expect(container.innerHTML).not.toContain("sésame");
  // a wrong one: the window stays, its field ready
  rerender(<OpDialog dialog={password({ refusal: "Mot de passe incorrect." })} keymap={keymap} />);
  expect(screen.getByText("Mot de passe incorrect.").className).toContain("hold-modal-refusal");
  fireEvent.change(field, { target: { value: "sésame 2" } });
  fireEvent.click(screen.getByRole("button", { name: "Valider" }));
  expect(invoke).toHaveBeenLastCalledWith("password_submit", { shown: 7, password: "sésame 2" });
  expect(document.activeElement).toBe(field);
});

test("Mot de passe: Échap gives up, and F2 queues nothing", () => {
  render(<OpDialog dialog={password()} keymap={keymap} />);
  const field = screen.getByLabelText("Mot de passe de « a.7z » :");
  fireEvent.keyDown(field, { key: "F2", code: "F2" });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.keyDown(field, { key: "Escape", code: "Escape" });
  expect(invoke.mock.calls).toEqual([["dialog_cancel", { shown: 7 }]]);
});

test("Mot de passe: while it is tried the window says so, and takes nothing but Échap", () => {
  const { rerender } = render(<OpDialog dialog={password()} keymap={keymap} />);
  const field = screen.getByLabelText("Mot de passe de « a.7z » :") as HTMLInputElement;
  fireEvent.change(field, { target: { value: "sésame" } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  rerender(<OpDialog dialog={password({ busy: "Vérification…" })} keymap={keymap} />);
  expect(screen.getByRole("status").textContent).toBe("Vérification…");
  const button = screen.getByRole("button", { name: "Valider" });
  expect(button.getAttribute("aria-disabled")).toBe("true");
  expect(field.readOnly).toBe(true);
  fireEvent.click(button);
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledTimes(1);
  // (the keyboard stays there: Échap is heard)
  expect(document.activeElement).toBe(field);
  fireEvent.keyDown(field, { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("dialog_cancel", { shown: 7 });
  rerender(<OpDialog dialog={password({ refusal: "Mot de passe incorrect." })} keymap={keymap} />);
  expect(field.readOnly).toBe(false);
  expect(screen.queryByRole("status")).toBeNull();
});

test("Copier: looking at the destination says so after 300 ms only", () => {
  vi.useFakeTimers();
  try {
    const { rerender } = render(<OpDialog dialog={copy()} keymap={keymap} />);
    rerender(<OpDialog dialog={copy({ busy: "Vérification…" })} keymap={keymap} />);
    act(() => vi.advanceTimersByTime(299));
    expect(screen.queryByRole("status")).toBeNull();
    act(() => vi.advanceTimersByTime(1));
    expect(screen.getByRole("status").textContent).toBe("Vérification…");
    rerender(<OpDialog dialog={copy({ refusal: "Non." })} keymap={keymap} />);
    expect(screen.queryByRole("status")).toBeNull();
    // the next look waits its own 300 ms
    rerender(<OpDialog dialog={copy({ busy: "Vérification…" })} keymap={keymap} />);
    expect(screen.queryByRole("status")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("another destination proposed takes the place of the old proposal, all selected", () => {
  const { rerender } = render(<OpDialog dialog={copy()} keymap={keymap} />);
  const field = screen.getByRole("textbox") as HTMLInputElement;
  screen.getByRole("button", { name: "Copier" }).focus();
  const moved = copy({ shown: 9, field: { value: "E:\\", select: [0, 3] }, refusal: "Cette archive est en lecture seule." });
  rerender(<OpDialog dialog={moved} keymap={keymap} />);
  expect(field.value).toBe("E:\\");
  expect(document.activeElement).toBe(field);
  expect([field.selectionStart, field.selectionEnd]).toEqual([0, 3]);
  expect(screen.getByText("Cette archive est en lecture seule.")).toBeTruthy();
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenCalledWith("dialog_submit", { text: "E:\\", onConflict: "ask", queued: false, shown: 9 });
});

test("another destination proposed leaves what is being typed, and the caret", () => {
  const { rerender } = render(<OpDialog dialog={copy()} keymap={keymap} />);
  const field = screen.getByRole("textbox") as HTMLInputElement;
  fireEvent.change(field, { target: { value: "D:\\tapé\\" } });
  field.setSelectionRange(3, 3);
  const moved = copy({ shown: 9, field: { value: "E:\\", select: [0, 3] }, refusal: "Cette archive est en lecture seule." });
  rerender(<OpDialog dialog={moved} keymap={keymap} />);
  expect(field.value).toBe("D:\\tapé\\");
  expect([field.selectionStart, field.selectionEnd]).toEqual([3, 3]);
  expect(screen.getByText("Cette archive est en lecture seule.")).toBeTruthy();
});

/** Lets the pending calls go on. */
const settle = () => act(async () => void (await new Promise((done) => setTimeout(done, 0))));

test("what is typed or chosen after Entrée drops what it asked, until the next one", async () => {
  render(<OpDialog dialog={copy()} keymap={keymap} />);
  const field = screen.getByRole("textbox");
  const change = (value: string) => fireEvent.change(field, { target: { value } });
  change("D:\\u");
  await settle();
  expect(invoke).not.toHaveBeenCalled(); // (nothing asked yet)
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  await settle();
  // (also before the window is drawn « Vérification… »)
  change("D:\\un");
  change("D:\\une");
  await settle();
  expect(invoke.mock.calls.slice(1)).toEqual([["dialog_edited", { shown: 7 }]]);
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  expect(invoke).toHaveBeenLastCalledWith("dialog_submit", { text: "D:\\une", onConflict: "ask", queued: false, shown: 7 });
  await settle();
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "skip" } });
  await settle();
  expect(invoke.mock.calls.slice(3)).toEqual([["dialog_edited", { shown: 7 }]]);
});

test("Entrée, a change, Entrée: each reaches Rust after the one before", async () => {
  const answers: (() => void)[] = [];
  invoke.mockImplementation(() => new Promise<void>((done) => answers.push(done)));
  render(<OpDialog dialog={copy()} keymap={keymap} />);
  const field = screen.getByRole("textbox");
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  fireEvent.change(field, { target: { value: "D:\\autre" } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  const names = () => invoke.mock.calls.map(([name]) => name as string);
  await settle();
  expect(names()).toEqual(["dialog_submit"]);
  answers[0]!();
  await settle();
  expect(names()).toEqual(["dialog_submit", "dialog_edited"]);
  answers[1]!();
  await settle();
  expect(names()).toEqual(["dialog_submit", "dialog_edited", "dialog_submit"]);
  expect(invoke.mock.calls[2]![1]).toMatchObject({ text: "D:\\autre" });
});

test("behind a question it never takes the keyboard, and has it back after", () => {
  const { rerender } = render(<OpDialog dialog={copy()} keymap={keymap} behind />);
  const field = screen.getByRole("textbox") as HTMLInputElement;
  expect(document.activeElement).toBe(document.body);
  const moved = copy({ shown: 9, field: { value: "E:\\", select: [0, 3] } });
  rerender(<OpDialog dialog={moved} keymap={keymap} behind />);
  expect(field.value).toBe("E:\\");
  expect(document.activeElement).toBe(document.body);
  rerender(<OpDialog dialog={moved} keymap={keymap} behind={false} />);
  expect(document.activeElement).toBe(field);
});

test("« Compresser » and « Extraire » drop it too", async () => {
  for (const kind of ["compress", "unpack"] as const) {
    const { unmount } = render(<OpDialog dialog={copy({ kind })} keymap={keymap} />);
    const field = screen.getByRole("textbox");
    fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
    fireEvent.change(field, { target: { value: "D:\\une" } });
    await settle();
    expect(invoke.mock.calls.slice(1), kind).toEqual([["dialog_edited", { shown: 7 }]]);
    invoke.mockClear();
    unmount();
  }
});
