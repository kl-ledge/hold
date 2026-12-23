// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Advanced, AdvancedWindow } from "../lib/snapshot";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const openFolder = vi.fn();
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: (...args: unknown[]) => openFolder(...args) }));

const { AdvancedSearch, fieldsOf, ruleOf, refusals, numberOf, countOf, INDEXED, SIZE_INVALID, DATE_INVALID, COUNT_INVALID } =
  await import("./AdvancedSearch");

/** What « Effacer » puts back: the active pane's folder (Rust's `home`). */
const HOME = "D:\\Projets";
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
  dateError: null,
  places: [
    { kind: "indexed", text: "Tous les lecteurs indexés", note: null },
    { kind: "drive", text: "C:\\", note: "Système" },
    { kind: "otherPane", text: "E:\\x", note: "Autre volet" },
  ],
  names: ["facture", "*.pdf"],
  home: HOME,
  ...more,
});

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
  openFolder.mockReset();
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
  expect(field(/^Dans$/).value).toBe(HOME);
  expect(field(/Contenu/).value).toBe("");
  for (const name of [/casse/, /Mots entiers/, /Expression régulière/, /Dans les archives/, /Fichiers cachés/]) expect(box(name).checked).toBe(false);
  expect(box(/Sous-dossiers/).checked).toBe(true);
  expect(box(/Dossiers aussi/).checked).toBe(true);
  expect((screen.getByLabelText(/Taille/, { selector: "select" }) as HTMLSelectElement).value).toBe("any");
  expect((screen.getByLabelText(/Modifié/, { selector: "select" }) as HTMLSelectElement).value).toBe("any");
  for (const name of ["Derniers noms cherchés", "Où chercher", "Parcourir…", "Effacer", "Annuler", "Rechercher"])
    expect(screen.getByRole("button", { name })).toBeTruthy();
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
  // (from a results tab, Rust's home is the folder before the search, not the rule's places)
  render(<AdvancedSearch window={win({ rule: { ...filled, places: { kind: "indexed" } }, filled: true })} />);
  expect(field(/Contenu/).value).toBe("facture");
  expect((screen.getByLabelText("Depuis le") as HTMLInputElement).value).toBe("2026-12-01");
  alt("KeyE");
  expect(field(/Rechercher/).value).toBe("");
  expect(field(/^Dans$/).value).toBe(HOME);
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

test("« Dans »'s list: ↓ opens it, its notes in gray, Entrée takes a line and leaves the window open", () => {
  render(<AdvancedSearch window={win()} />);
  const dans = field(/^Dans$/);
  dans.focus();
  fireEvent.keyDown(dans, { key: "ArrowDown", code: "ArrowDown" });
  const list = screen.getByRole("listbox", { name: "Où chercher" });
  expect([...list.querySelectorAll('[role="option"]')].map((o) => o.textContent)).toEqual([
    "Tous les lecteurs indexés",
    "C:\\Système",
    "E:\\xAutre volet",
  ]);
  fireEvent.keyDown(dans, { key: "ArrowDown", code: "ArrowDown" });
  fireEvent.keyDown(dans, { key: "ArrowDown", code: "ArrowDown" });
  fireEvent.keyDown(dans, { key: "Enter", code: "Enter" });
  expect(dans.value).toBe("E:\\x");
  expect(screen.queryByRole("listbox")).toBeNull();
  // (the list's Entrée is not the window's)
  expect(invoke).not.toHaveBeenCalled();
  // Échap closes the list, not the window
  fireEvent.keyDown(dans, { key: "ArrowDown", code: "ArrowDown" });
  fireEvent.keyDown(dans, { key: "Escape", code: "Escape" });
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(invoke).not.toHaveBeenCalled();
});

test("« Rechercher »'s list: the last names, a click takes one", () => {
  render(<AdvancedSearch window={win()} />);
  fireEvent.click(screen.getByRole("button", { name: "Derniers noms cherchés" }));
  fireEvent.click(screen.getByRole("option", { name: "*.pdf" }));
  expect(field(/Rechercher/).value).toBe("*.pdf");
});

test("« Parcourir… » (Alt P) asks Windows for a folder from the field's first one; Annuler changes nothing", async () => {
  openFolder.mockResolvedValueOnce("D:\\Archives").mockResolvedValueOnce(null);
  render(<AdvancedSearch window={win()} />);
  fireEvent.click(screen.getByRole("button", { name: "Parcourir…" }));
  expect(openFolder).toHaveBeenCalledWith({ directory: true, defaultPath: "D:\\Projets" });
  await vi.waitFor(() => expect(field(/^Dans$/).value).toBe("D:\\Archives"));
  alt("KeyP");
  await vi.waitFor(() => expect(openFolder).toHaveBeenCalledTimes(2));
  await Promise.resolve();
  expect(field(/^Dans$/).value).toBe("D:\\Archives");
});

test("a size or a date it cannot send is refused under its line, the window open; « 1,5 » Go is a size", () => {
  render(<AdvancedSearch window={win()} />);
  fireEvent.change(screen.getByLabelText(/Taille/, { selector: "select" }), { target: { value: "over" } });
  fireEvent.change(screen.getByLabelText("Taille", { selector: "input" }), { target: { value: "beaucoup" } });
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  expect(screen.getByText(SIZE_INVALID)).toBeTruthy();
  expect(sent()).toEqual([]);
  fireEvent.change(screen.getByLabelText("Taille", { selector: "input" }), { target: { value: "1,5" } });
  expect(screen.queryByText(SIZE_INVALID)).toBeNull();
  fireEvent.change(screen.getByLabelText(/Unité/, { selector: "select" }), { target: { value: "Go" } });
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  expect(sent()[0]!.size).toEqual({ kind: "over", bytes: 1.5 * 1024 ** 3 });
});

test("Rust's dateError is written under « Modifié »", () => {
  render(<AdvancedSearch window={win({ dateError: COUNT_INVALID })} />);
  expect(screen.getByText(COUNT_INVALID)).toBeTruthy();
});

test("refusals and numberOf: the spec's texts", () => {
  const f = fieldsOf(DEFAULTS);
  expect(refusals(f)).toEqual({ size: null, date: null });
  expect(refusals({ ...f, size: "over", sizeCount: "" }).size).toBe(SIZE_INVALID);
  expect(refusals({ ...f, date: "since", since: "" }).date).toBe(DATE_INVALID);
  expect(refusals({ ...f, date: "last", lastCount: "0" }).date).toBe(COUNT_INVALID);
  expect(refusals({ ...f, date: "last", lastCount: "6" }).date).toBeNull();
  expect([numberOf("1,5"), numberOf("2.25"), numberOf(" 100 "), numberOf("1,"), numberOf("-1")]).toEqual([1.5, 2.25, 100, null, null]);
});

test("Tab and Maj Tab stay in the window", () => {
  render(<AdvancedSearch window={win()} />);
  const search = screen.getByRole("button", { name: "Rechercher" });
  search.focus();
  fireEvent.keyDown(search, { key: "Tab", code: "Tab" });
  expect(document.activeElement).toBe(field(/Rechercher/));
  fireEvent.keyDown(field(/Rechercher/), { key: "Tab", code: "Tab", shiftKey: true });
  expect(document.activeElement).toBe(search);
});

test("a refusal puts the cursor in the number at fault; Effacer clears the lines", () => {
  render(<AdvancedSearch window={win()} />);
  fireEvent.change(screen.getByLabelText(/Taille/, { selector: "select" }), { target: { value: "over" } });
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  expect(document.activeElement).toBe(screen.getByLabelText("Taille", { selector: "input" }));
  fireEvent.change(screen.getByLabelText(/Taille/, { selector: "select" }), { target: { value: "any" } });
  fireEvent.change(screen.getByLabelText(/Modifié/, { selector: "select" }), { target: { value: "since" } });
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  expect(screen.getByText(DATE_INVALID)).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByLabelText("Depuis le"));
  fireEvent.change(screen.getByLabelText(/Modifié/, { selector: "select" }), { target: { value: "last" } });
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  expect(document.activeElement).toBe(screen.getByLabelText("Nombre"));
  expect(screen.getByText(COUNT_INVALID)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Effacer" }));
  expect(screen.queryByText(COUNT_INVALID)).toBeNull();
  expect(sent()).toEqual([]);
});

test("numbers past what Rust holds are refused: a size past 2^53 bytes, « Ces derniers » before 1970", () => {
  const f = fieldsOf(DEFAULTS);
  const now = Date.UTC(2026, 11, 23);
  expect(refusals({ ...f, size: "over", sizeCount: "8388607", sizeUnit: "Go" }).size).toBeNull();
  expect(refusals({ ...f, size: "over", sizeCount: "99999999999", sizeUnit: "Go" }).size).toBe(SIZE_INVALID);
  expect(refusals({ ...f, date: "last", lastCount: "20000", lastUnit: "days" }, now).date).toBeNull();
  expect(refusals({ ...f, date: "last", lastCount: "30000", lastUnit: "days" }, now).date).toBe(COUNT_INVALID);
  expect(refusals({ ...f, date: "last", lastCount: "600", lastUnit: "months" }, now).date).toBeNull();
  expect(refusals({ ...f, date: "last", lastCount: "1000", lastUnit: "months" }, now).date).toBe(COUNT_INVALID);
  expect([countOf("4294967296", "days", now), countOf("99999999999999999999", "months", now), countOf("1", "months", now)]).toEqual([null, null, 1]);
});

test("« 1,5 » Go comes back as typed", () => {
  const f = fieldsOf({ ...DEFAULTS, size: { kind: "over", bytes: 1.5 * 1024 ** 3 } });
  expect([f.sizeCount, f.sizeUnit]).toEqual(["1,5", "Go"]);
  expect(fieldsOf({ ...DEFAULTS, size: { kind: "over", bytes: 1000 } }).sizeCount).toBe("1000");
});

test("the list: aria-activedescendant on the line, a key typed closes it, the chevron puts the cursor in the field", () => {
  render(<AdvancedSearch window={win()} />);
  const dans = field(/^Dans$/);
  expect(dans.getAttribute("aria-controls")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Où chercher" }));
  expect(document.activeElement).toBe(dans);
  expect(dans.getAttribute("aria-controls")).toBe("hold-adv-places-list");
  expect(dans.getAttribute("aria-activedescendant")).toBe("hold-adv-places-option-0");
  fireEvent.keyDown(dans, { key: "ArrowDown", code: "ArrowDown" });
  expect(dans.getAttribute("aria-activedescendant")).toBe("hold-adv-places-option-1");
  expect(document.getElementById("hold-adv-places-option-1")?.getAttribute("aria-selected")).toBe("true");
  fireEvent.change(dans, { target: { value: "D:\\Autre" } });
  expect(screen.queryByRole("listbox")).toBeNull();
  fireEvent.keyDown(dans, { key: "Enter", code: "Enter" });
  expect(sent()[0]!.places).toEqual({ kind: "folders", paths: ["D:\\Autre"] });
});

test("the active line is kept in sight", () => {
  const seen = vi.fn();
  Element.prototype.scrollIntoView = seen;
  render(<AdvancedSearch window={win()} />);
  const search = field(/Rechercher/);
  fireEvent.keyDown(search, { key: "ArrowDown", code: "ArrowDown" });
  fireEvent.keyDown(search, { key: "ArrowDown", code: "ArrowDown" });
  expect(seen).toHaveBeenLastCalledWith({ block: "nearest" });
  expect(seen.mock.contexts.at(-1)).toBe(document.getElementById("hold-adv-text-option-1"));
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

test("a decimal size comes back as typed when the window opens again: 1,1 Go, 2,3 Mo", () => {
  for (const [typed, unit] of [
    ["1,1", "Go"],
    ["2,3", "Mo"],
    ["0,5", "Go"],
  ] as const) {
    const bytes = ruleOf({ ...fieldsOf(DEFAULTS), size: "over", sizeCount: typed, sizeUnit: unit }).size!.bytes;
    const f = fieldsOf({ ...DEFAULTS, size: { kind: "over", bytes } });
    expect(ruleOf(f).size!.bytes, typed).toBe(bytes);
  }
  expect(fieldsOf({ ...DEFAULTS, size: { kind: "over", bytes: Math.round(1.1 * 1024 ** 3) } }).sizeCount).toBe("1,1");
  expect(fieldsOf({ ...DEFAULTS, size: { kind: "over", bytes: Math.round(2.3 * 1024 ** 2) } }).sizeCount).toBe("2,3");
  expect(fieldsOf({ ...DEFAULTS, size: { kind: "over", bytes: 512 * 1024 ** 2 } }).sizeCount).toBe("512");
});

test("« Effacer » silences Rust's lines until the next « Rechercher »", () => {
  const view = render(
    <AdvancedSearch window={win({ placeError: "Choisissez où chercher.", contentError: "Expression refusée.", dateError: COUNT_INVALID })} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Effacer" }));
  for (const line of ["Choisissez où chercher.", "Expression refusée.", COUNT_INVALID]) expect(screen.queryByText(line)).toBeNull();
  expect(field(/^Dans$/).getAttribute("aria-invalid")).toBe("false");
  fireEvent.click(screen.getByRole("button", { name: "Rechercher" }));
  view.rerender(<AdvancedSearch window={win({ placeError: "Choisissez où chercher." })} />);
  expect(screen.getByText("Choisissez où chercher.")).toBeTruthy();
});

test("« Depuis » takes the year as typed (0050 is not 1950); a day that is none is refused", () => {
  const f = { ...fieldsOf(DEFAULTS), date: "since" as const };
  const day = new Date(2000, 0, 1);
  day.setFullYear(50, 0, 1);
  expect(ruleOf({ ...f, since: "0050-01-01" }).modified).toEqual({ kind: "since", ms: day.getTime() });
  expect(fieldsOf({ ...DEFAULTS, modified: { kind: "since", ms: day.getTime() } }).since).toBe("0050-01-01");
  for (const since of ["0000-01-01", "2026-02-30", "2026-13-01", ""]) {
    expect(refusals({ ...f, since }).date, since).toBe(DATE_INVALID);
    expect(ruleOf({ ...f, since }).modified, since).toBeNull();
  }
  expect(refusals({ ...f, since: "2026-12-01" }).date).toBeNull();
});

test("a size that rounds to 0 byte, or « Moins de 0 », is refused; « Plus de 0 » is a size", () => {
  const f = fieldsOf(DEFAULTS);
  expect(refusals({ ...f, size: "over", sizeCount: "0,0001", sizeUnit: "o" }).size).toBe(SIZE_INVALID);
  expect(refusals({ ...f, size: "under", sizeCount: "0", sizeUnit: "Ko" }).size).toBe(SIZE_INVALID);
  expect(refusals({ ...f, size: "over", sizeCount: "0", sizeUnit: "o" }).size).toBeNull();
  expect(ruleOf({ ...f, size: "over", sizeCount: "0", sizeUnit: "o" }).size).toEqual({ kind: "over", bytes: 0 });
});
