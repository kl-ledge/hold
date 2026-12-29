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
    account: null,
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
    flat: null,
    id: 7,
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
    account: null,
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

/** The Compress window as `dialog_view` gives it, with `more` over it. */
const compress = (more: Partial<DialogView> = {}) =>
  copy({
    kind: "compress",
    title: "Compresser",
    text: "Compresser « photos » dans :",
    field: { value: "E:\\photos.zip", select: [3, 9] },
    onConflict: null,
    formats: [
      { format: "zip", label: "zip" },
      { format: "sevenZ", label: "7z" },
      { format: "tarGz", label: "tar.gz" },
      { format: "tarZst", label: "tar.zst" },
    ],
    format: "zip",
    button: "Compresser",
    ...more,
  });

const EXTENSIONS = { zip: "zip", sevenZ: "7z", tarGz: "tar.gz", tarZst: "tar.zst" };
type Asked = { text: string; format: keyof typeof EXTENSIONS };

/** `dialog_format` as Rust answers it: the known extension changed, or added. */
const named = ({ text, format }: Asked) => `${text.replace(/\.(zip|7z|tar\.gz|tar\.zst)$/, "")}.${EXTENSIONS[format]}`;

/** Rust answers at once. */
const answering = () => invoke.mockImplementation((name: string, args: Asked) => Promise.resolve(name === "dialog_format" ? named(args) : undefined));

/** Rust answers a `dialog_format` when told to: the pending ones, in order. */
function answeringLater() {
  const pending: (() => void)[] = [];
  invoke.mockImplementation((name: string, args: Asked) =>
    name === "dialog_format" ? new Promise((done) => pending.push(() => done(named(args)))) : Promise.resolve(),
  );
  return async () => {
    pending.shift()!();
    await settle();
  };
}

const fieldOf = () => screen.getByRole("textbox") as HTMLInputElement;
const formatOf = () => screen.getByRole("combobox", { name: "Format :" }) as HTMLSelectElement;
const choose = (format: string) => fireEvent.change(formatOf(), { target: { value: format } });
const typed = (value: string) => fireEvent.change(fieldOf(), { target: { value } });
const submits = () => invoke.mock.calls.filter(([name]) => name === "dialog_submit").map(([, args]) => (args as { text: string }).text);

test("Compresser: the name selected without its extension, the formats after the field, two buttons", () => {
  render(<OpDialog dialog={compress()} keymap={keymap} />);
  expect(screen.getByRole("dialog", { name: "Compresser" }).textContent).toContain("Compresser « photos » dans :");
  const field = fieldOf();
  expect(document.activeElement).toBe(field);
  expect(field.value.slice(field.selectionStart!, field.selectionEnd!)).toBe("photos");
  const choice = formatOf();
  expect([...choice.options].map((o) => o.textContent)).toEqual(["zip", "7z", "tar.gz", "tar.zst"]);
  expect(choice.value).toBe("zip");
  // Tab goes from the field to the choice
  expect(field.compareDocumentPosition(choice) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(screen.getAllByRole("combobox")).toHaveLength(1);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler", "Compresser"]);
});

test("Compresser: another format changes the extension of the name just typed, and Entrée there starts", async () => {
  answering();
  const { rerender } = render(<OpDialog dialog={compress()} keymap={keymap} />);
  typed("E:\\vacances v1.2.zip");
  formatOf().focus();
  choose("sevenZ");
  expect(invoke).toHaveBeenLastCalledWith("dialog_format", { shown: 7, text: "E:\\vacances v1.2.zip", format: "sevenZ" });
  // the snapshot may come before the answer: neither takes the keyboard from the choice
  rerender(<OpDialog dialog={compress({ format: "sevenZ", field: { value: "E:\\vacances v1.2.7z", select: [3, 16] } })} keymap={keymap} />);
  expect(document.activeElement).toBe(formatOf());
  await settle();
  expect(fieldOf().value).toBe("E:\\vacances v1.2.7z");
  expect(formatOf().value).toBe("sevenZ");
  expect(document.activeElement).toBe(formatOf());
  fireEvent.keyDown(formatOf(), { key: "Enter", code: "Enter" });
  await settle();
  expect(submits()).toEqual(["E:\\vacances v1.2.7z"]);
  fireEvent.keyDown(formatOf(), { key: "Escape", code: "Escape" });
  expect(invoke).toHaveBeenLastCalledWith("dialog_cancel", { shown: 7 });
});

test("Compresser: what is typed before the answer stays, and takes the extension too", async () => {
  const answer = answeringLater();
  render(<OpDialog dialog={compress()} keymap={keymap} />);
  choose("tarGz");
  typed("E:\\photos d'été.zip");
  fieldOf().setSelectionRange(9, 9);
  await answer();
  expect(fieldOf().value).toBe("E:\\photos d'été.zip");
  await answer();
  expect(fieldOf().value).toBe("E:\\photos d'été.tar.gz");
  expect([fieldOf().selectionStart, fieldOf().selectionEnd]).toEqual([9, 9]);
  expect(formatOf().value).toBe("tarGz");
});

test("Compresser: arrows gone through quickly leave the last format", async () => {
  const answer = answeringLater();
  render(<OpDialog dialog={compress()} keymap={keymap} />);
  choose("sevenZ");
  choose("tarGz");
  choose("tarZst");
  // (the one passed over is not even asked)
  await answer();
  await answer();
  expect(invoke.mock.calls.map(([, args]) => (args as Asked).format)).toEqual(["sevenZ", "tarZst"]);
  expect(fieldOf().value).toBe("E:\\photos.tar.zst");
  expect(formatOf().value).toBe("tarZst");
});

test("Compresser: Entrée before the answer starts in the format chosen, under the name of that moment", async () => {
  const answer = answeringLater();
  render(<OpDialog dialog={compress()} keymap={keymap} />);
  choose("sevenZ");
  fireEvent.keyDown(formatOf(), { key: "Enter", code: "Enter" });
  expect(submits()).toEqual([]);
  await answer();
  await answer();
  expect(submits()).toEqual(["E:\\photos.7z"]);
});

test("Compresser: a name typed after Entrée, while the choice is unanswered, drops what it asked", async () => {
  const answer = answeringLater();
  render(<OpDialog dialog={compress()} keymap={keymap} />);
  choose("sevenZ");
  fireEvent.keyDown(formatOf(), { key: "Enter", code: "Enter" });
  typed("E:\\été.zip");
  for (let i = 0; i < 3; i++) await answer();
  const names = invoke.mock.calls.map(([name]) => name as string);
  expect(names.slice(-2)).toEqual(["dialog_submit", "dialog_edited"]);
});

test("Compresser: the extension typed is the format shown", async () => {
  answering();
  render(<OpDialog dialog={compress()} keymap={keymap} />);
  typed("E:\\photos.TAR.GZ");
  await settle();
  expect(formatOf().value).toBe("tarGz");
  for (const [alias, format] of [
    ["E:\\photos.tzst", "tarZst"],
    ["E:\\photos.TGZ", "tarGz"],
  ] as const) {
    typed(alias);
    expect(formatOf().value).toBe(format);
    await settle();
    expect(fieldOf().value).toBe(alias);
  }
  invoke.mockClear();
  // no name yet before it: nothing is added to what is being typed
  for (const text of [".7z", "E:\\.7z", "E:\\photos", ""]) {
    typed(text);
    await settle();
    expect(fieldOf().value, text).toBe(text);
  }
  expect(formatOf().value).toBe("tarGz");
  expect(invoke).not.toHaveBeenCalled();
});

test("Compresser: an extension typed is told to Rust, whose answer writes nothing in the field", async () => {
  for (const [first, then] of [
    ["E:\\old.7z", "E:\\old.7z."],
    ["E:\\x.7z", "E:\\x.7"],
  ] as const) {
    const answer = answeringLater();
    const { unmount } = render(<OpDialog dialog={compress()} keymap={keymap} />);
    typed(first);
    expect(formatOf().value).toBe("sevenZ");
    expect(invoke.mock.calls).toEqual([["dialog_format", { shown: 7, text: first, format: "sevenZ" }]]);
    typed(then);
    await answer();
    expect(fieldOf().value).toBe(then);
    expect(invoke).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(fieldOf(), { key: "Enter", code: "Enter" });
    expect(submits()).toEqual([then]);
    invoke.mockReset();
    unmount();
  }
});

test("Compresser: the extension edited after a choice, before its answer, is left as typed", async () => {
  // (the last text, the format then shown and told)
  for (const [first, then, shown] of [
    ["E:\\photos.zip", "E:\\photos.zi", "sevenZ"],
    ["E:\\photos.zip", "E:\\photos.tar.gz", "tarGz"],
    ["E:\\photos", "E:\\photos.", "sevenZ"],
  ] as const) {
    const answer = answeringLater();
    const field = { value: first, select: [3, 9] as [number, number] };
    const { unmount } = render(<OpDialog dialog={compress({ field })} keymap={keymap} />);
    choose("sevenZ");
    typed(then);
    await answer();
    await answer();
    expect(fieldOf().value).toBe(then);
    expect(formatOf().value).toBe(shown);
    expect(invoke).toHaveBeenLastCalledWith("dialog_format", { shown: 7, text: then, format: shown });
    fireEvent.keyDown(fieldOf(), { key: "Enter", code: "Enter" });
    expect(submits()).toEqual([then]);
    invoke.mockReset();
    unmount();
  }
});

test("Extraire: which archives get a folder is said under the field, before the choice", () => {
  const note = "Une archive qui a plusieurs éléments à sa racine reçoit un dossier à son nom.";
  const dialog = copy({ kind: "unpack", title: "Extraire", text: "Extraire « a.zip » vers :", button: "Extraire", note, refusal: "Non." });
  render(<OpDialog dialog={dialog} keymap={keymap} />);
  const line = screen.getByText(note);
  const after = (a: Element, b: Element) => expect(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  after(fieldOf(), line);
  after(screen.getByText("Non."), line);
  after(line, screen.getByRole("combobox", { name: "Si un fichier existe :" }));
  expect(screen.queryByRole("list")).toBeNull();
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Annuler", "Extraire"]);
});

test("from a flat view: where each file goes, as typed, and « Garder les sous-dossiers »", () => {
  const flat = {
    keep: false,
    help: "Recrée « 2025\\Énergie »…",
    files: [
      { name: "a.pdf", folder: "2025\\Énergie" },
      { name: "a.pdf", folder: "" },
    ],
    more: "et 3 autres fichiers",
    twins: "Deux fichiers s'appellent « a.pdf ».",
    undo: "Ctrl Z les défait.",
  };
  render(<OpDialog dialog={copy({ title: "Copier 5 fichiers", text: "Vers", flat })} keymap={keymap} />);
  const places = () => screen.getAllByRole("listitem").map((l) => l.textContent);
  expect(places()).toEqual(["a.pdf → E:\\Sauvegarde\\", "a.pdf → E:\\Sauvegarde\\", "et 3 autres fichiers"]);
  const says = (text: string) => screen.getByRole("dialog").textContent?.includes(text);
  expect(says("Deux fichiers")).toBe(true);
  // the question is only for « demander »
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "skip" } });
  expect([says("Deux fichiers"), says("Ctrl Z les défait.")]).toEqual([false, true]);
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "ask" } });
  fireEvent.click(screen.getByRole("checkbox", { name: "Garder les sous-dossiers" }));
  expect(invoke).toHaveBeenCalledWith("dialog_keep", { shown: 7, keep: true });
  expect(says("Deux fichiers")).toBe(false);
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "D:\\x" } });
  expect(places()).toEqual(["a.pdf → D:\\x\\2025\\Énergie\\", "a.pdf → D:\\x\\", "et 3 autres fichiers"]);
});
