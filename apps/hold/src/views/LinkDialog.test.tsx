// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import link from "../../../../crates/hold-core/tests/fixtures/link.json";
import type { LinkView } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { LinkDialog } = await import("./LinkDialog");

/** The window as Rust writes it (link.json): the junction and the hard link greyed, a shortcut's name taken. */
const RUST = link.link as LinkView;
/** The same, nothing refused: the button can be pressed. */
const view = (over: Partial<LinkView> = {}): LinkView => ({
  ...RUST,
  lines: RUST.lines.map((line) => ({ ...line, refusal: "" })),
  summary: "2 raccourcis dans E:\\Sauvegarde. Ctrl Z les retire.",
  canCreate: true,
  ...over,
});

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

/** The calls of one command, their arguments. */
const calls = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).map(([, args]) => args as Record<string, unknown>);
const radio = (name: string) => screen.getByRole("radio", { name: new RegExp(`^${name.replace(/[().]/g, "\\$&")}`) }) as HTMLInputElement;
const create = () => screen.getByRole("button", { name: /^Créer/ });

test("the window as Rust writes it: title, « Dans » as a text, the four kinds, the greyed ones saying why, the names", () => {
  render(<LinkDialog view={RUST} />);
  const dialog = screen.getByRole("dialog", { name: "Créer un lien vers 2 éléments" });
  expect(dialog.getAttribute("aria-modal")).toBe("true");
  // « Dans »: shown, never a field (decision 86)
  expect(dialog.querySelector(".hold-link-path")!.textContent).toBe("E:\\Sauvegarde");
  expect(screen.queryAllByRole("textbox")).toHaveLength(0);
  // the four kinds, in Rust's order; the shortcut chosen and focused
  expect(screen.getAllByRole("radio").map((r) => r.closest("label")!.querySelector("b")!.textContent)).toEqual([
    "Raccourci (.lnk)",
    "Lien symbolique",
    "Jonction",
    "Lien physique",
  ]);
  expect(radio("Raccourci").checked).toBe(true);
  expect(document.activeElement).toBe(radio("Raccourci"));
  expect(radio("Lien symbolique").disabled).toBe(false);
  expect(radio("Jonction").disabled).toBe(true);
  expect(radio("Lien physique").disabled).toBe(true);
  expect(radio("Jonction").closest("label")!.className).toBe("hold-link-kind is-off");
  expect(radio("Jonction").closest("label")!.querySelector(".hold-link-why")!.textContent).toBe("« budget-2027.xlsx » est un fichier.");
  expect(radio("Lien symbolique").closest("label")!.querySelector(".hold-link-why")).toBeNull();
  // the names: a refused one says why, the foot says nothing will be made, the button is greyed
  const rows = screen.getAllByRole("row");
  expect(rows.map((r) => r.textContent)).toEqual([
    "OriginalLien",
    "Photos→Photos - Raccourci.lnk",
    "budget-2027.xlsx→budget-2027 - Raccourci.lnkCe nom existe déjà dans le dossier.",
  ]);
  expect(rows[1]!.className).toBe("hold-mrename-line");
  expect(rows[2]!.className).toBe("hold-mrename-line is-refused");
  expect(screen.getByRole("status").textContent).toBe("1 nom déjà pris : rien ne sera créé tant qu’il en reste.");
  expect(screen.getByRole("status").className).toBe("hold-mrename-sum is-refused");
  expect(create().textContent).toBe("Créer 2 raccourcis");
  expect(create().getAttribute("aria-disabled")).toBe("true");
});

test("a greyed button and Entrée create nothing while Rust says nothing can be made", () => {
  render(<LinkDialog view={RUST} />);
  fireEvent.click(create());
  fireEvent.keyDown(radio("Raccourci"), { key: "Enter" });
  expect(calls("link_confirm")).toEqual([]);
});

test("« Créer », and Entrée on a kind, make the links; « Annuler » and Échap close", () => {
  render(<LinkDialog view={view()} />);
  expect(create().getAttribute("aria-disabled")).toBeNull();
  expect(screen.getByRole("status").className).toBe("hold-mrename-sum");
  fireEvent.click(create());
  fireEvent.keyDown(radio("Raccourci"), { key: "Enter" });
  expect(calls("link_confirm")).toEqual([{ id: 1 }, { id: 1 }]);
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  fireEvent.keyDown(radio("Raccourci"), { key: "Escape" });
  expect(calls("link_cancel")).toEqual([{ id: 1 }, { id: 1 }]);
});

test("a kind chosen goes to Rust; the one checked already, and a greyed one, send nothing", () => {
  render(<LinkDialog view={view()} />);
  fireEvent.click(radio("Lien symbolique"));
  expect(calls("link_set_kind")).toEqual([{ id: 1, kind: "symbolic" }]);
  fireEvent.click(radio("Jonction"));
  fireEvent.click(radio("Raccourci"));
  expect(calls("link_set_kind")).toEqual([{ id: 1, kind: "symbolic" }]);
});

test("the kind Rust says is chosen is the one checked", () => {
  render(<LinkDialog view={view({ kind: "symbolic", button: "Créer 2 liens symboliques" })} />);
  expect(radio("Lien symbolique").checked).toBe(true);
  expect(radio("Raccourci").checked).toBe(false);
  expect(create().textContent).toBe("Créer 2 liens symboliques");
});

test("while Windows has not answered, the three kinds are greyed without a reason", () => {
  const waiting = RUST.kinds.map((kind) => ({ ...kind, refusal: kind.kind === "shortcut" ? null : "" }));
  const { container } = render(<LinkDialog view={view({ kinds: waiting, canCreate: false })} />);
  expect(screen.getAllByRole("radio").map((r) => (r as HTMLInputElement).disabled)).toEqual([false, true, true, true]);
  expect(container.querySelectorAll(".hold-link-why")).toHaveLength(0);
  expect(container.querySelectorAll(".hold-link-kind.is-off")).toHaveLength(3);
});

test("Tab stays in the window: from « Créer » back to the first kind that can be chosen", () => {
  render(<LinkDialog view={view()} />);
  create().focus();
  fireEvent.keyDown(create(), { key: "Tab" });
  expect(document.activeElement).toBe(radio("Raccourci"));
});
