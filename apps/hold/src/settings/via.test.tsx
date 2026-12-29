// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useRef, useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BastionAnswer, BastionView } from "../lib/snapshot";
import type { Route } from "./via";

const asked: string[] = [];
let create: (address: string) => Promise<BastionAnswer | null>;
vi.mock("../lib/ipc", () => ({
  intents: { bastionCreateFrom: (address: string) => (asked.push(address), create(address)) },
}));
const { BastionField, bastionAddress, bastionNamed } = await import("./via");

const PROD: BastionView = { id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "key", usedBy: [] };
const TEST: BastionView = { id: "b2", name: "Bastion test", address: "alice@192.0.2.80", auth: "agent", usedBy: [] };
const NEW: BastionView = { id: "b3", name: "192.0.2.8", address: "alice@192.0.2.8", auth: "agent", usedBy: [] };
const made = (id: string): BastionAnswer => ({ id, line: null, refusals: [], gone: false });
const refused = (text: string): BastionAnswer => ({ id: null, line: null, refusals: [{ field: "address", text }], gone: false });
const way = (more: Partial<Route> & { line?: string }): Route => ({
  host: "srv-interne.exemple.lan",
  bastion: null,
  jump: null,
  view: { jump: null, program: null, line: more.line ?? null },
  ...more,
});

const picked: (string | null)[] = [];
const pageKeys: string[] = [];
let waits: string | null;
let focusField: (() => void) | null;
interface Props {
  start?: string | null;
  route?: Route | null;
  bastions?: BastionView[];
  locked?: boolean;
}
/** The field over a choice and a waiting text it holds, as Connexions does. */
function Held({ start = null, route = null, bastions = [PROD, TEST], locked = false }: Props) {
  const [value, setValue] = useState(start);
  const [waiting, setWaiting] = useState<string | null>(null);
  const focusRef = useRef<(() => void) | null>(null);
  waits = waiting;
  focusField = () => focusRef.current?.();
  return (
    <div onKeyDown={(e) => !e.defaultPrevented && pageKeys.push(e.key)}>
      <BastionField
        value={value}
        route={route}
        bastions={bastions}
        locked={locked}
        waiting={waiting}
        onWaiting={setWaiting}
        focusRef={focusRef}
        onPick={(id) => (picked.push(id), setValue(id))}
      />
      <button type="button">ailleurs</button>
    </div>
  );
}
const field = () => screen.getByRole<HTMLInputElement>("combobox", { name: "Bastion" });
const hint = () => document.getElementById(field().getAttribute("aria-describedby") ?? "");
const said = () => [hint()?.textContent, hint()?.hasAttribute("data-refused")];
const options = () => screen.queryAllByRole("option").map((o) => o.textContent);
const active = () => document.getElementById(field().getAttribute("aria-activedescendant") ?? "")?.textContent;
const key = (k: string) => act(async () => void fireEvent.keyDown(field(), { key: k }));
const type = (value: string) => act(async () => void (field().focus(), fireEvent.change(field(), { target: { value } })));
const leave = () => act(async () => screen.getByRole("button", { name: "ailleurs" }).focus());

const NONE = "Vide : Hold se connecte directement au serveur.";
const UNKNOWN = "Aucun bastion de ce nom. Tapez utilisateur@serveur pour en créer un.";
const NOT_YET = "Ce bastion n’existe pas encore : Entrée le crée.";

beforeEach(() => {
  asked.length = picked.length = pageKeys.length = 0;
  create = () => Promise.resolve(made("b3"));
});
afterEach(cleanup);

test("an address offers a bastion: user@host, or a host with a dot", () => {
  for (const text of ["alice@192.0.2.8", "bastion.exemple.fr", "alice@[2001:db8::1]:2222", "alice@prod", "alice@corp.lan@host"])
    expect(bastionAddress(text)).toBe(text);
  expect(bastionAddress("  alice@192.0.2.8 ")).toBe("alice@192.0.2.8");
  for (const text of ["", "prod", "alice@", "@prod", "a b@c", "a@b@"]) expect(bastionAddress(text)).toBeNull();
});

test("a text is a bastion by its whole name or address, the user's case kept; an empty one is none", () => {
  const list = [PROD, TEST, { ...TEST, id: "b4", name: "Autre" }];
  expect(bastionNamed(" bastion PROD ", list, null)).toBe("b1");
  expect(bastionNamed("alice@BASTION.exemple.fr", list, null)).toBe("b1");
  expect(bastionNamed(" ", list, null)).toBeNull();
  expect(bastionNamed("Bastion", list, null)).toBeUndefined();
  // two at the same address: the one chosen stays
  expect(bastionNamed("alice@192.0.2.80", list, "b4")).toBe("b4");
  expect(bastionNamed("alice@192.0.2.80", list, null)).toBe("b2");
});

test("empty: the direct connection; the jump of ~/.ssh/config takes its place, in the field and in the list", async () => {
  render(<Held />);
  expect(field().value).toBe("");
  expect(field().placeholder).toBe("Aucun, connexion directe");
  expect(said()).toEqual([NONE, false]);
  expect(screen.queryByRole("button", { name: "Retirer le bastion" })).toBeNull();
  await key("ArrowDown");
  expect(options()).toEqual(["Aucun, connexion directe", "Bastion prodalice@bastion.exemple.fr", "Bastion testalice@192.0.2.80"]);
  expect(screen.getByText("Pour un nouveau bastion, tapez utilisateur@serveur.")).toBeTruthy();
  cleanup();
  render(<Held route={way({ jump: "rebond.exemple.fr" })} />);
  expect(field().placeholder).toBe("Selon ~/.ssh/config · rebond.exemple.fr");
  expect(said()).toEqual([
    "Votre fichier ~/.ssh/config fait déjà passer « srv-interne.exemple.lan » par rebond.exemple.fr (ProxyJump). Hold fait pareil, sans rien régler ici.",
    false,
  ]);
  await key("ArrowDown");
  expect(options()[0]).toBe("Selon ~/.ssh/configrebond.exemple.fr");
});

test("↓ opens on the choice; Entrée with nothing typed changes nothing; ↑ ↓ and Entrée pick, « Aucun » too", async () => {
  render(<Held start="b2" />);
  expect(field().value).toBe("Bastion test");
  expect(said()).toEqual(["Hold passe par alice@192.0.2.80, puis ouvre le serveur.", false]);
  await key("ArrowDown");
  expect(active()).toContain("Bastion test");
  await key("Enter");
  expect(picked).toEqual([]);
  expect(screen.queryByRole("listbox")).toBeNull();
  await key("ArrowDown");
  await key("ArrowUp");
  await key("Enter");
  expect(picked).toEqual(["b1"]);
  await key("ArrowDown");
  await key("ArrowUp");
  await key("Enter");
  expect(picked).toEqual(["b1", null]);
  expect(field().value).toBe("");
});

test("a click selects the name, so typing replaces it", async () => {
  render(<Held start="b1" />);
  await act(async () => void fireEvent.click(field()));
  expect([field().selectionStart, field().selectionEnd]).toEqual([0, "Bastion prod".length]);
});

test("typing filters by name or address, the first one active; nothing found says how to make one", async () => {
  render(<Held />);
  await type("EXEM");
  expect(options()).toEqual(["Bastion prodalice@bastion.exemple.fr"]);
  expect(waits).toBe("EXEM");
  await type("bastion");
  expect(options()).toHaveLength(2);
  expect(active()).toContain("Bastion prod");
  await type("zzz");
  expect(options()).toEqual([]);
  expect(screen.getByRole("combobox").closest(".hold-combo")!.textContent).toContain(UNKNOWN);
  await type("test");
  await key("Enter");
  expect(picked).toEqual(["b2"]);
  expect(waits).toBeNull();
});

test("the cross takes the bastion out", async () => {
  render(<Held start="b1" />);
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Retirer le bastion" })));
  expect(picked).toEqual([null]);
  expect(document.activeElement).toBe(field());
  expect(said()).toEqual([NONE, false]);
});

test("an unknown address: « Créer » is active before a longer one; a known one, its own bastion", async () => {
  render(<Held />);
  await type("alice@192.0.2.8");
  expect(options()).toEqual(["Bastion testalice@192.0.2.80", "Créer le bastion alice@192.0.2.8"]);
  expect(active()).toBe("Créer le bastion alice@192.0.2.8");
  await type("alice@192.0.2.80");
  expect(options()).toEqual(["Bastion testalice@192.0.2.80"]);
  expect(active()).toContain("Bastion test");
});

test("Entrée creates once, even hit twice, then chooses it; not « introuvable » before the list has it", async () => {
  let answer: (a: BastionAnswer) => void = () => {};
  create = () => new Promise((resolve) => (answer = resolve));
  const { rerender } = render(<Held />);
  await type(" alice@192.0.2.8 ");
  await key("Enter");
  await key("Enter");
  // (nothing moves until the answer: the text still waits)
  await key("Escape");
  await type("autre");
  await leave();
  expect(field().value).toBe(" alice@192.0.2.8 ");
  expect(waits).toBe(" alice@192.0.2.8 ");
  expect(picked).toEqual([]);
  await act(async () => answer(made("b3")));
  expect(asked).toEqual(["alice@192.0.2.8"]);
  expect(picked).toEqual(["b3"]);
  expect(waits).toBeNull();
  const sentence = "Hold passe par alice@192.0.2.8, puis ouvre le serveur. Nouveau bastion, avec l’agent SSH : il se règle dans l’onglet Bastions.";
  expect(field().value).toBe("alice@192.0.2.8");
  expect(said()).toEqual([sentence, false]);
  rerender(<Held bastions={[PROD, TEST, NEW]} />);
  expect(field().value).toBe("192.0.2.8");
  expect(said()).toEqual([sentence, false]);
  // (once in the list, gone from it is gone)
  rerender(<Held />);
  expect(field().value).toBe("Bastion introuvable");
});

test("a creation refused is said under the field, nothing chosen; typing takes the refusal away", async () => {
  create = () => Promise.resolve(refused("Le port est un nombre de 1 à 65535."));
  render(<Held start="b1" />);
  await type("alice@192.0.2.8:0");
  await key("Enter");
  expect(said()).toEqual(["Le port est un nombre de 1 à 65535.", true]);
  expect(field().getAttribute("aria-invalid")).toBe("true");
  expect(picked).toEqual([]);
  expect(waits).toBe("alice@192.0.2.8:0");
  await type("alice@192.0.2.8:2");
  expect(said()[1]).toBe(false);
  // and one that fails leaves the text, to try again
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  create = () => Promise.reject(new Error("closed"));
  await key("Enter");
  expect(said()).toEqual([NOT_YET, true]);
  create = () => Promise.resolve(made("b3"));
  await key("Enter");
  expect(picked).toEqual(["b3"]);
  log.mockRestore();
});

test("left on an exact name or address, it is chosen; emptied, none is", async () => {
  render(<Held />);
  await type("alice@BASTION.exemple.fr");
  await leave();
  expect(picked).toEqual(["b1"]);
  await type("bastion TEST");
  await leave();
  expect(picked).toEqual(["b1", "b2"]);
  expect(field().value).toBe("Bastion test");
  await type("");
  expect(waits).toBe("");
  await leave();
  expect(picked).toEqual(["b1", "b2", null]);
  expect(waits).toBeNull();
});

test("left on another text, it stays, refused; Échap gives the choice back, the list open or not", async () => {
  render(<Held start="b1" />);
  await type("alice@192.0.2.8");
  // (while it is typed, it is not refused, and the sentence is not the former choice's)
  expect(said()).toEqual(["Pour un nouveau bastion, tapez utilisateur@serveur.", false]);
  await leave();
  expect(field().value).toBe("alice@192.0.2.8");
  expect(said()).toEqual([NOT_YET, true]);
  expect(asked).toEqual([]);
  await key("Escape");
  expect([field().value, waits]).toEqual(["Bastion prod", null]);
  expect(said()).toEqual(["Hold passe par alice@bastion.exemple.fr, puis ouvre le serveur.", false]);
  await type("prod-2");
  await leave();
  expect(said()).toEqual([UNKNOWN, true]);
  // closed, Entrée takes no bastion that only looks like it
  await type("prod");
  await leave();
  await key("Enter");
  expect(said()).toEqual([UNKNOWN, true]);
  await type("prod");
  await key("Escape");
  expect(field().value).toBe("Bastion prod");
  expect(picked).toEqual([]);
  expect(pageKeys).not.toContain("Escape");
  await key("Escape");
  expect(pageKeys).toContain("Escape");
});

test("back on an address left there, Entrée creates it, the list closed", async () => {
  render(<Held />);
  await type("alice@192.0.2.8");
  await leave();
  await act(async () => focusField!());
  expect(document.activeElement).toBe(field());
  expect(screen.queryByRole("listbox")).toBeNull();
  await key("Enter");
  expect(asked).toEqual(["alice@192.0.2.8"]);
  expect(picked).toEqual(["b3"]);
});

test("the text typed back to the choice waits no more", async () => {
  render(<Held start="b1" />);
  await type("Bastion pro");
  expect(waits).toBe("Bastion pro");
  await type("Bastion prod");
  expect(waits).toBeNull();
});

test("the keyboard given back: the text is refused at once", async () => {
  render(<Held />);
  await type("prod-2");
  await act(async () => focusField!());
  expect(document.activeElement).toBe(field());
  expect(said()).toEqual([UNKNOWN, true]);
});

test("a bastion that is no longer there: « Bastion introuvable », refused, with Rust's line; the cross takes it out", async () => {
  const line = "Le bastion de srv-rapports n'existe plus : choisissez-en un autre dans la connexion.";
  const { rerender } = render(<Held start="b9" />);
  expect(field().value).toBe("Bastion introuvable");
  expect(field().getAttribute("aria-invalid")).toBe("true");
  rerender(<Held start="b9" route={way({ bastion: "b9", line })} />);
  expect(said()).toEqual([line, true]);
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Retirer le bastion" })));
  expect(picked).toEqual([null]);
  // (what was said of the bastion is not said of the direct connection)
  expect(said()).toEqual([NONE, false]);
});

test("an answer that comes once the field is gone chooses nothing", async () => {
  let answer: (a: BastionAnswer) => void = () => {};
  create = () => new Promise((resolve) => (answer = resolve));
  const { unmount } = render(<Held />);
  await type("alice@192.0.2.8");
  await key("Enter");
  unmount();
  await act(async () => answer(made("b3")));
  expect(picked).toEqual([]);
});

test("settings.json does not read: nothing opens nor changes", async () => {
  render(<Held start="b1" locked />);
  expect(field().disabled).toBe(true);
  expect(screen.queryByRole("button", { name: "Retirer le bastion" })).toBeNull();
});

test("a line that comes under a still mouse as the text changes is not active: Entrée takes the one the text says", async () => {
  render(<Held />);
  await type("alice@192.0.2.8");
  const other = screen.getAllByRole("option")[0]!;
  await act(async () => void (fireEvent.mouseOver(other), fireEvent.mouseEnter(other)));
  expect(active()).toBe("Créer le bastion alice@192.0.2.8");
  // (moved on it, it is)
  await act(async () => void fireEvent.mouseMove(other));
  expect(active()).toContain("Bastion test");
});

test("an address is compared as Rust writes it: port 22 and the brackets of an IPv6 host are the same bastion", () => {
  const at = (id: string, address: string): BastionView => ({ ...PROD, id, name: id, address });
  const list = [at("v4", "alice@hote"), at("v6", "alice@[2001:db8::1]"), at("sans", "autre"), at("deux", "alice@corp.lan@hote")];
  const named = (text: string) => bastionNamed(text, list, null);
  for (const text of ["alice@hote", "alice@hote:22", "alice@HOTE:022"]) expect(named(text)).toBe("v4");
  for (const text of ["alice@2001:db8::1", "alice@[2001:DB8::1]", "alice@[2001:db8::1]:22"]) expect(named(text)).toBe("v6");
  // (no user is another one than alice)
  expect(named("autre:22")).toBe("sans");
  expect(named("alice@corp.lan@hote:22")).toBe("deux");
  for (const text of ["alice@hote:2222", "alice@[2001:db8::1]:2222", "alice@2001:db8::1:22", "hote", "alice@autre", "@autre", "alice@hote:"])
    expect(named(text)).toBeUndefined();
  // the user is compared as written, a name whatever the case
  expect(named("Alice@hote")).toBeUndefined();
  expect(named("SANS")).toBe("sans");
});

test("a known address written another way is its own line, active; another user's case is a bastion to make", async () => {
  render(<Held />);
  await type("alice@192.0.2.80:22");
  expect(options()).toEqual(["Bastion testalice@192.0.2.80"]);
  expect(active()).toContain("Bastion test");
  await key("Enter");
  expect(picked).toEqual(["b2"]);
  expect(asked).toEqual([]);
  await type("Alice@192.0.2.80");
  expect(active()).toBe("Créer le bastion Alice@192.0.2.80");
});

test("an Entrée held since a button does not make the bastion", async () => {
  render(<Held />);
  await type("alice@192.0.2.8");
  await leave();
  await act(async () => focusField!());
  await act(async () => void fireEvent.keyDown(field(), { key: "Enter", repeat: true }));
  expect(asked).toEqual([]);
  await key("Enter");
  expect(asked).toEqual(["alice@192.0.2.8"]);
});
