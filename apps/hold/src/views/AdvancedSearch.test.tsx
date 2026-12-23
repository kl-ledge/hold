// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Advanced, AdvancedWindow } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { AdvancedSearch, fieldsOf, ruleOf, INDEXED } = await import("./AdvancedSearch");

/** The window as Alt F7 opens it from `D:\Projets`: the defaults. */
const DEFAULTS: Advanced = {
  text: "",
  places: { kind: "folders", paths: ["D:\\Projets"] },
  content: null,
  size: null,
  modified: null,
  subfolders: true,
  inArchives: false,
  hidden: false,
  folders: true,
};
const win = (more: Partial<AdvancedWindow> = {}): AdvancedWindow => ({
  rule: DEFAULTS,
  filled: false,
  content: false,
  placeError: null,
  contentError: null,
  ...more,
});

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});
afterEach(cleanup);

const field = (name: RegExp) => screen.getByLabelText(name) as HTMLInputElement;
const box = (name: RegExp) => screen.getByRole("checkbox", { name }) as HTMLInputElement;
const alt = (code: string) => fireEvent.keyDown(document.activeElement!, { key: code.slice(3).toLowerCase(), code, altKey: true });
const sent = () => invoke.mock.calls.filter(([c]) => c === "advanced_start").map(([, args]) => (args as { rule: Advanced }).rule);

test("the window shows the spec's fields, the cursor in Rechercher, the pane's folder in Dans", () => {
  render(<AdvancedSearch window={win()} />);
  expect(screen.getByRole("dialog", { name: "Recherche avancée" })).toBeTruthy();
  expect(document.activeElement).toBe(field(/Rechercher/));
  expect(field(/^Dans$/).value).toBe("D:\\Projets");
  expect(field(/Contenu/).value).toBe("");
  for (const name of [/casse/, /Mots entiers/, /Expression régulière/, /Dans les archives/, /Fichiers cachés/]) expect(box(name).checked).toBe(false);
  expect(box(/Sous-dossiers/).checked).toBe(true);
  expect(box(/Dossiers aussi/).checked).toBe(true);
  expect((screen.getByLabelText(/Taille/, { selector: "select" }) as HTMLSelectElement).value).toBe("any");
  expect((screen.getByLabelText(/Modifié/, { selector: "select" }) as HTMLSelectElement).value).toBe("any");
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Effacer", "Annuler", "Rechercher"]);
});

test("Alt + the underlined letter goes to each field and ticks a box", () => {
  render(<AdvancedSearch window={win()} />);
  const goes: [string, RegExp][] = [
    ["KeyD", /^Dans$/],
    ["KeyC", /Contenu/],
    ["KeyR", /Rechercher/],
  ];
  for (const [code, name] of goes) {
    alt(code);
    expect(document.activeElement, code).toBe(field(name));
  }
  alt("KeyT");
  expect(document.activeElement).toBe(screen.getByLabelText(/Taille/, { selector: "select" }));
  alt("KeyI");
  expect(document.activeElement).toBe(screen.getByLabelText(/Modifié/, { selector: "select" }));
  alt("KeyA");
  expect(box(/casse/).checked).toBe(true);
  alt("KeyS");
  expect(box(/Sous-dossiers/).checked).toBe(false);
  alt("KeyU");
  expect(box(/Dossiers aussi/).checked).toBe(false);
  expect(document.activeElement).toBe(box(/Dossiers aussi/));
});

test("Alt Maj F7 puts the cursor in Contenu", () => {
  render(<AdvancedSearch window={win({ content: true })} />);
  expect(document.activeElement).toBe(field(/Contenu/));
});

test("Rechercher and Entrée send the rule as filled; Échap and Annuler close", () => {
  render(<AdvancedSearch window={win()} />);
  fireEvent.change(field(/Rechercher/), { target: { value: "*.pdf" } });
  fireEvent.change(field(/Contenu/), { target: { value: "facture" } });
  fireEvent.change(screen.getByLabelText(/Taille/, { selector: "select" }), { target: { value: "over" } });
  fireEvent.change(screen.getByLabelText("Taille", { selector: "input" }), { target: { value: "100" } });
  fireEvent.change(screen.getByLabelText(/Modifié/, { selector: "select" }), { target: { value: "last" } });
  fireEvent.change(screen.getByLabelText("Nombre"), { target: { value: "6" } });
  fireEvent.change(screen.getByLabelText("Jours ou mois"), { target: { value: "months" } });
  fireEvent.keyDown(field(/Contenu/), { key: "Enter", code: "Enter" });
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  const rule: Advanced = {
    ...DEFAULTS,
    text: "*.pdf",
    content: { text: "facture", case: false, wholeWords: false, regex: false },
    size: { kind: "over", bytes: 102400 },
    modified: { kind: "last", count: 6, unit: "months" },
  };
  expect(sent()).toEqual([rule, rule]);
  fireEvent.keyDown(field(/Contenu/), { key: "Escape", code: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  expect(invoke.mock.calls.filter(([c]) => c === "advanced_stop")).toHaveLength(2);
});

test("« Tous les lecteurs indexés » with a content: Rust's line under Dans, and the window stays", () => {
  const refused = "Choisissez où chercher : le contenu, la taille et la date se lisent dossier par dossier.";
  render(<AdvancedSearch window={win({ rule: { ...DEFAULTS, places: { kind: "indexed" } }, placeError: refused })} />);
  expect(field(/^Dans$/).value).toBe(INDEXED);
  expect(field(/^Dans$/).getAttribute("aria-invalid")).toBe("true");
  expect(screen.getByText(refused)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  expect(sent()[0]!.places).toEqual({ kind: "indexed" });
});

test("a refused regular expression is written under Contenu", () => {
  const refused = "Expression régulière invalide : vérifiez les parenthèses, crochets et barres obliques inverses.";
  render(<AdvancedSearch window={win({ contentError: refused })} />);
  expect(screen.getByText(refused)).toBeTruthy();
  expect(field(/Contenu/).getAttribute("aria-invalid")).toBe("true");
});

test("« Effacer » empties everything, Alt E too", () => {
  const filled: Advanced = {
    ...DEFAULTS,
    text: "*.pdf",
    content: { text: "facture", case: true, wholeWords: true, regex: false },
    size: { kind: "under", bytes: 512000 },
    modified: { kind: "since", ms: new Date(2026, 11, 1).getTime() },
    inArchives: true,
    subfolders: false,
  };
  render(<AdvancedSearch window={win({ rule: filled, filled: true })} />);
  expect(field(/Contenu/).value).toBe("facture");
  expect((screen.getByLabelText("Depuis le") as HTMLInputElement).value).toBe("2026-12-01");
  alt("KeyE");
  expect(field(/Rechercher/).value).toBe("");
  expect(field(/^Dans$/).value).toBe("");
  expect(field(/Contenu/).value).toBe("");
  expect(box(/casse/).checked).toBe(false);
  expect(box(/Dans les archives/).checked).toBe(false);
  expect(box(/Sous-dossiers/).checked).toBe(true);
  expect((screen.getByLabelText(/Taille/, { selector: "select" }) as HTMLSelectElement).value).toBe("any");
  expect(document.activeElement).toBe(field(/Rechercher/));
});

test("fieldsOf and ruleOf: a rule comes back as it went, places split on « ; », a size in its largest unit", () => {
  const rule: Advanced = {
    ...DEFAULTS,
    places: { kind: "folders", paths: ["D:\\Projets", "E:\\Archives"] },
    size: { kind: "over", bytes: 10 * 1024 * 1024 },
    modified: { kind: "since", ms: new Date(2026, 11, 1).getTime() },
  };
  const f = fieldsOf(rule);
  expect(f.places).toBe("D:\\Projets ; E:\\Archives");
  expect([f.sizeCount, f.sizeUnit]).toEqual(["10", "Mo"]);
  expect(ruleOf(f)).toEqual(rule);
  expect(ruleOf({ ...f, places: " ; D:\\a;;E:\\b ; " }).places).toEqual({ kind: "folders", paths: ["D:\\a", "E:\\b"] });
  // (a size without its number is no rule)
  expect(ruleOf({ ...f, sizeCount: "" }).size).toBeNull();
});
