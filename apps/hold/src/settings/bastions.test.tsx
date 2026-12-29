// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  FormAnswer,
  BastionAnswer,
  BastionDelete,
  BastionTrialView,
  ConnectionsView,
  ConnectionView,
  RemoteQuestion,
  RouteView,
} from "../lib/snapshot";

const calls: [string, ...unknown[]][] = [];
const names = () => calls.map((c) => c[0]);
const last = (name: string) => calls.filter((c) => c[0] === name).at(-1);
const straight: RouteView = { jump: null, program: null, line: null };
/** What Rust answers, a promise where the test chooses when. */
const rust: {
  route: (form: Record<string, unknown>) => Promise<RouteView | null>;
  reached: (form: Record<string, unknown>) => RouteView | null;
  create: () => Promise<BastionAnswer>;
  createFrom: (address: string) => Promise<BastionAnswer>;
  connectionCreate: () => Promise<FormAnswer>;
  connectionApply: () => Promise<unknown>;
  apply: BastionAnswer;
  question: BastionDelete;
  hostKey: { key: string | null; help: string };
} = {} as never;
const sftp = (id: string, name: string, host: string, more = {}) => ({
  id,
  name,
  kind: "sftp",
  group: null,
  remember: true,
  host,
  port: 22,
  user: "deploy",
  start: "",
  auth: "agent",
  key: "",
  ...more,
});
const forms: Record<string, Record<string, unknown>> = {
  c1: sftp("c1", "srv-interne", "srv-interne.exemple.lan"),
  c2: sftp("c2", "srv-rapports", "srv-rapports.exemple.lan", { bastion: "b1" }),
  c4: { id: "c4", name: "nas", kind: "smb", group: null, remember: true, share: "\\\\nas", account: "windows", user: "", letter: null },
  c5: { id: "c5", name: "ftp", kind: "ftp", group: null, remember: true, host: "ftp.exemple.fr", user: "alice", start: "", tls: "explicit" },
  c6: { id: "c6", name: "photos", kind: "s3", group: null, remember: true, bucket: "photos", service: "amazon", access: "profile" },
};
const bastionForms: Record<string, Record<string, unknown>> = {
  b1: { id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "key", key: "C:\\Users\\Alice\\.ssh\\id_bastion", remember: true },
  b2: { id: "b2", name: "Bastion test", address: "alice@198.51.100.7:2222", auth: "password", key: "", remember: true },
};
const say = (name: string, value?: unknown) => Promise.resolve(value).then((v) => (void name, v));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.resolve(null) }));
vi.mock("../lib/ipc", () => ({
  settingsApply: (change: unknown) => (calls.push(["settings", change]), Promise.resolve()),
  intents: {
    connectionForm: (id: string) => say("form", forms[id] ?? null),
    connectionServerKept: () => Promise.resolve(null),
    connectionTestClear: () => (calls.push(["connectionTestClear"]), Promise.resolve()),
    connectionApply: (id: string, form: unknown) => (calls.push(["connectionApply", id, form]), rust.connectionApply()),
    connectionCreate: (form: unknown) => (calls.push(["connectionCreate", form]), rust.connectionCreate()),
    connectionDuplicate: () => Promise.resolve("c9"),
    connectionDeleteQuestion: () => Promise.resolve("Supprimer ?"),
    connectionDeleteForget: () => Promise.resolve(null),
    connectionDelete: (id: string) => (calls.push(["connectionDelete", id]), Promise.resolve()),
    connectionTest: (form: unknown) => (calls.push(["connectionTest", form]), Promise.resolve()),
    s3Profiles: () => Promise.resolve([]),
    connectionRoute: (form: Record<string, unknown>) => (calls.push(["route", form]), rust.route(form)),
    bastionRoute: (form: Record<string, unknown>) => Promise.resolve(rust.reached(form)),
    bastionForm: (id: string) => (
      calls.push(["bastionForm", id]),
      say("bastion", bastionForms[id] ? { ...bastionForms[id], hostKey: rust.hostKey } : null)
    ),
    bastionCreate: (form: unknown, password: unknown) => (calls.push(["create", form, password]), rust.create()),
    bastionCreateFrom: (address: string) => (calls.push(["createFrom", address]), rust.createFrom(address)),
    bastionApply: (id: string, form: unknown, password: unknown) => (calls.push(["apply", id, form, password]), Promise.resolve(rust.apply)),
    bastionDeleteQuestion: (id: string) => (calls.push(["deleteQuestion", id]), Promise.resolve(rust.question)),
    bastionDelete: (id: string) => (calls.push(["delete", id]), Promise.resolve()),
    bastionTest: (form: unknown, password: unknown) => (calls.push(["test", form, password]), Promise.resolve()),
    bastionTestAnswer: (attempt: number, secret: unknown) => (calls.push(["answer", attempt, secret]), Promise.resolve()),
    bastionTestClear: () => (calls.push(["clear"]), Promise.resolve()),
  },
}));

const { ConnectionsSection } = await import("./connections");
type LeaveGuard = import("./connections").LeaveGuard;

const conn = (id: string, name: string, kind: ConnectionView["kind"], via: string | null = null): ConnectionView => ({
  id,
  name,
  kind,
  group: null,
  address: `${name}.exemple.lan`,
  letter: null,
  inDrives: false,
  ftps: false,
  via,
});
const view: ConnectionsView = {
  list: [
    conn("c1", "srv-interne", "sftp"),
    conn("c2", "srv-rapports", "sftp", "Bastion prod"),
    conn("c4", "nas", "smb"),
    conn("c5", "ftp", "ftp"),
    conn("c6", "photos", "s3"),
  ],
  groups: [],
  sessions: [],
  trial: null,
  bastions: [
    { id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "key", usedBy: ["c2"] },
    { id: "b2", name: "Bastion test", address: "alice@198.51.100.7:2222", auth: "password", usedBy: [] },
  ],
  bastionsFolded: false,
  bastionTrial: null,
};
const busy = { button: "Test…", busy: true, line: null, failed: false };
const plain = (before: string) => ({ before, subject: "", after: "" });
const secretAsked: RemoteQuestion = {
  kind: "secret",
  attempt: 2,
  title: "Se connecter au bastion Bastion client",
  warn: false,
  text: { before: "Phrase de passe de ", subject: "id_client", after: " :" },
  keys: [],
  note: plain("Elle sert à ce test."),
  field: true,
  refusal: null,
  remember: null,
  busy: null,
  confirm: "Continuer",
  cancel: "Annuler",
  cancelDefault: false,
  danger: false,
};
const hostNew: RemoteQuestion = {
  ...secretAsked,
  kind: "hostNew",
  attempt: 1,
  title: "Première connexion au bastion Bastion client",
  field: false,
  confirm: "Faire confiance et continuer",
};
const asks = (question: RemoteQuestion): BastionTrialView => ({ trial: busy, question });
const reached: BastionTrialView = {
  trial: { button: "Tester", busy: false, line: plain("Bastion joint, connexion acceptée."), failed: false },
  question: null,
};

/**
 * Renders the section, on the page of its first connection, srv-interne.
 * @param more - What the snapshot has besides `view`.
 * @param tab - `bastions`: on that tab instead.
 * @returns What the test reads, and `now`, a later snapshot.
 */
async function shown(more: Partial<ConnectionsView> = {}, tab: "page" | "bastions" = "page") {
  const guard: { current: LeaveGuard | null } = { current: null };
  let current = { ...view, ...more };
  const openIn = vi.fn();
  const element = () => (
    <ConnectionsSection
      connections={current}
      offered={["smb", "sftp", "ftp", "s3"]}
      go={null}
      locked={false}
      openIn={openIn}
      guard={guard}
      back={{ current: null }}
    />
  );
  // (as in the window: Échap that nothing took closes it)
  const closed = vi.fn();
  const onKey = (e: globalThis.KeyboardEvent) => e.key === "Escape" && !e.defaultPrevented && closed();
  window.addEventListener("keydown", onKey);
  const { rerender } = render(element());
  await act(async () => {});
  if (tab === "page") await click(row("srv-interne"));
  else await toBastions();
  const now = async (next: Partial<ConnectionsView>) => {
    current = { ...current, ...next };
    rerender(element());
    await act(async () => {});
  };
  return { now, closed, guard, openIn };
}
const row = (name: string) => screen.getByText(name, { selector: ".hold-conn-name" }).closest<HTMLElement>(".hold-conn-row")!;
const rows = () => [...document.querySelectorAll<HTMLElement>(".hold-conn-row")];
/** « ‹ Connexions » or « ‹ Bastions ». */
const goBack = () => click(document.querySelector<HTMLElement>(".hold-conn-back")!);
const toBastions = () => click(screen.getByRole("tab", { name: /^Bastions/ }));
/** From a connection's page, another's. */
const other = async (name: string) => {
  await goBack();
  await click(row(name));
};
const click = (el: HTMLElement) => act(async () => void fireEvent.click(el));
const key = (k: string, el: Element = document.activeElement ?? document.body) => act(async () => void fireEvent.keyDown(el, { key: k }));
const type = (label: string, value: string, box: HTMLElement = document.body) =>
  act(async () => void fireEvent.change(within(box).getByLabelText(label), { target: { value } }));
const field = () => screen.getByRole<HTMLInputElement>("combobox", { name: "Bastion" });
const hint = () => field().closest(".hold-conn-cell")!.querySelector(".hold-conn-hint");
const options = () => screen.getAllByRole("option");
/** Opens the list of « Bastion » and takes its line `i`: 0 is no bastion. */
const pick = async (i: number) => {
  await click(field());
  await click(options()[i]!);
};
/** Types in « Bastion », the keyboard in it. */
const typeBastion = async (text: string) => {
  await act(async () => field().focus());
  await type("Bastion", text);
};
/** A click of the mouse: the field that had the keyboard is left first. */
const press = async (el: HTMLElement) => {
  await act(async () => el.focus());
  await click(el);
};
const button = (name: string, box: HTMLElement = document.body) => within(box).getByRole("button", { name });
/** Under the tabs of « Bastions ». */
const SENTENCE = "Un bastion est un serveur SSH par lequel Hold passe pour en atteindre d’autres.";
/** A bastion's block in the tab. */
const block = (name: string) => row(name).closest<HTMLElement>(".hold-bast-block")!;
/** A card of a page, by its title. */
const card = (name: string) => screen.getByRole("region", { name });
const adding = () => screen.getByRole("dialog", { name: "Ajouter un bastion" });
/** « Ajouter un bastion », from the bastions' tab. */
const openAdd = () => click(button("Ajouter un bastion"));
/** What a screen reader says of a field, by the ids it names. */
const accessible = (el: Element) => {
  const said = (attribute: string) =>
    (el.getAttribute(attribute) ?? "")
      .split(" ")
      .map((id) => document.getElementById(id)?.textContent ?? "")
      .filter(Boolean)
      .join(" ");
  return { name: said("aria-labelledby"), description: said("aria-describedby") };
};
const status = (box: HTMLElement = document.body) => within(box).getByRole("status").textContent;

beforeEach(() => {
  calls.length = 0;
  rust.route = () => Promise.resolve(straight);
  rust.reached = () => straight;
  rust.create = () => Promise.resolve({ id: "b3", line: null, refusals: [], gone: false });
  rust.createFrom = () => Promise.resolve({ id: "b3", line: null, refusals: [], gone: false });
  rust.connectionApply = () => Promise.resolve({ id: null, line: "Appliqué.", refusals: [], gone: false });
  rust.connectionCreate = () => Promise.resolve({ id: "c9", line: "Créé.", spans: null, refusals: [], gone: false } as unknown as FormAnswer);
  rust.apply = { id: null, line: "Appliqué.", refusals: [], gone: false };
  rust.question = { kind: "confirm", text: "Aucune connexion ne passe par lui." };
  rust.hostKey = { key: null, help: "Vous la vérifierez à la première ouverture." };
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

// ---- « Bastion » (its own rules: via.test.tsx) ----

test("the list by its keys: Échap closes it alone, Entrée picks and keeps the keyboard in the field", async () => {
  const { closed } = await shown();
  await act(async () => field().focus());
  await key("ArrowDown");
  await key("Escape");
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(document.activeElement).toBe(field());
  expect(closed).not.toHaveBeenCalled();
  await key("ArrowDown");
  await key("ArrowDown");
  await key("Enter");
  expect(document.activeElement).toBe(field());
  expect(field().value).toBe("Bastion prod");
  expect(hint()!.textContent).toBe("Hold passe par alice@bastion.exemple.fr, puis ouvre le serveur.");
});

test("a bastion chosen is sent as its id; « Aucun, connexion directe » takes the key out", async () => {
  await shown();
  await pick(1);
  await click(button("Appliquer"));
  expect(last("connectionApply")![2]).toMatchObject({ bastion: "b1" });
  await pick(0);
  await click(button("Appliquer"));
  expect(last("connectionApply")![2]).not.toHaveProperty("bastion");
});

test("another bastion: the password kept was for the way as saved, no dots and « Retenir… » off; back to it, both again", async () => {
  forms.c2 = sftp("c2", "srv-rapports", "srv-rapports.exemple.lan", {
    bastion: "b1",
    auth: "password",
    keeps: { password: true, passphrase: false },
  });
  try {
    await shown();
    await other("srv-rapports");
    const password = () => screen.getByLabelText<HTMLInputElement>("Mot de passe");
    const kept = () => [password().placeholder, screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }).getAttribute("aria-checked")];
    const [dots, none] = [
      ["••••••••••", "true"],
      ["", "false"],
    ];
    expect(kept()).toEqual(dots);
    await pick(2);
    expect(kept()).toEqual(none);
    await pick(1);
    expect(kept()).toEqual(dots);
    // no bastion is another way too
    await pick(0);
    expect(kept()).toEqual(none);
    // the address changed as well: back to one of the two is not back to the way as saved
    await type("Adresse", "sftp://alice@srv-rapports.exemple.lan/");
    await pick(1);
    expect(kept()).toEqual(none);
    await type("Adresse", "sftp://deploy@srv-rapports.exemple.lan/");
    expect(kept()).toEqual(dots);
    // a bastion just made is another one
    await typeBastion("alice@203.0.113.20");
    await key("Enter");
    expect(kept()).toEqual(none);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).toMatchObject({ bastion: "b3", remember: false });
  } finally {
    forms.c2 = sftp("c2", "srv-rapports", "srv-rapports.exemple.lan", { bastion: "b1" });
  }
});

test("the jump of ~/.ssh/config stays in the list once a bastion is chosen, and of a connection opened with one", async () => {
  rust.route = (form) => Promise.resolve({ ...straight, jump: form.bastion ? null : "rebond.exemple.fr" });
  await shown();
  expect(field().placeholder).toBe("Selon ~/.ssh/config · rebond.exemple.fr");
  expect(hint()!.textContent).toContain("Votre fichier ~/.ssh/config fait déjà passer « srv-interne.exemple.lan » par rebond.exemple.fr");
  // (a bastion of Hold's wins; the list still says what is there without it)
  await pick(1);
  expect(field().value).toBe("Bastion prod");
  await click(field());
  expect(options()[0]!.textContent).toBe("Selon ~/.ssh/configrebond.exemple.fr");
  await click(button("Annuler"));
  await click(row("srv-rapports"));
  expect(field().value).toBe("Bastion prod");
  await click(field());
  expect(options()[0]!.textContent).toBe("Selon ~/.ssh/configrebond.exemple.fr");
});

test("a bastion gone from the list: « Bastion introuvable » and Rust's line, in refusal", async () => {
  const line = "Le bastion de srv-rapports n'existe plus : choisissez-en un autre dans la connexion.";
  rust.route = (form) => Promise.resolve({ ...straight, line: form.bastion === "b1" ? line : null });
  await shown({ bastions: [] });
  await other("srv-rapports");
  expect(field().value).toBe("Bastion introuvable");
  expect(field().getAttribute("aria-invalid")).toBe("true");
  expect(hint()!.textContent).toBe(line);
  expect(hint()!.hasAttribute("data-refused")).toBe(true);
  expect(accessible(field()).description).toBe(line);
});

test("why the way does not do is Rust's line, under the field, in refusal", async () => {
  rust.route = () => Promise.resolve({ ...straight, line: "Le ProxyJump de srv-interne dans ~/.ssh/config n'est pas lisible." });
  await shown();
  expect(hint()!.textContent).toBe("Le ProxyJump de srv-interne dans ~/.ssh/config n'est pas lisible.");
  expect(hint()!.hasAttribute("data-refused")).toBe(true);
});

test("a route that fails forgets the one before, and never leaves the field blank", async () => {
  vi.useFakeTimers();
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  rust.route = () => Promise.resolve({ ...straight, jump: "rebond.exemple.fr" });
  await shown();
  expect(field().placeholder).toContain("rebond.exemple.fr");
  rust.route = () => Promise.reject(new Error("gone"));
  await type("Adresse", "sftp://deploy@autre");
  await act(async () => void vi.advanceTimersByTime(300));
  expect(field().placeholder).toBe("Aucun, connexion directe");
  expect(hint()!.textContent).toBe("Vide : Hold se connecte directement au serveur.");
  cleanup();
  await shown({ bastions: [] });
  await other("srv-rapports");
  expect(field().value).toBe("Bastion introuvable");
  log.mockRestore();
});

test("« Bastion » is described by its sentence", async () => {
  await shown();
  expect(accessible(field()).description).toBe("Vide : Hold se connecte directement au serveur.");
});

test("the route is asked as the form opens, then 300 ms after the address changed; a late answer is ignored", async () => {
  vi.useFakeTimers();
  const answers: ((r: RouteView) => void)[] = [];
  rust.route = () => new Promise((resolve) => answers.push(resolve));
  await shown();
  expect(calls.filter((c) => c[0] === "route").map((c) => c[1])).toEqual([forms.c1]);
  await type("Adresse", "sftp://deploy@labo");
  await act(async () => void vi.advanceTimersByTime(200));
  await type("Adresse", "sftp://deploy@labo2");
  await act(async () => void vi.advanceTimersByTime(299));
  expect(answers).toHaveLength(1);
  await act(async () => void vi.advanceTimersByTime(1));
  expect(answers).toHaveLength(2);
  expect(last("route")![1]).toMatchObject({ host: "labo2" });
  await act(async () => answers[1]!({ ...straight, jump: "nouveau.exemple.fr" }));
  await act(async () => answers[0]!({ ...straight, jump: "ancien.exemple.fr" }));
  expect(field().placeholder).toBe("Selon ~/.ssh/config · nouveau.exemple.fr");
  // (Nom says nothing of the way)
  await type("Nom", "labo");
  await act(async () => void vi.advanceTimersByTime(1000));
  expect(answers).toHaveLength(2);
});

test("a connection or a bastion a program reaches says which; a line that does not read is said in its place", async () => {
  rust.route = (form) => Promise.resolve(form.bastion ? straight : { ...straight, program: "connect.exe" });
  const by = "Passe par connect.exe, selon ~/.ssh/config.";
  await shown();
  expect(field().placeholder).toBe("Aucun bastion");
  expect(accessible(field()).description).toBe(by);

  vi.useFakeTimers();
  const unread = "Le ProxyCommand de tube dans ~/.ssh/config n'est pas lisible.";
  rust.reached = ({ address }) =>
    address === "b-prod" ? { ...straight, program: "connect.exe" } : address === "tube" ? { ...straight, line: unread } : straight;
  await goBack();
  await toBastions();
  await openAdd();
  const box = within(screen.getByRole("dialog"));
  const address = box.getByRole("textbox", { name: "Adresse" });
  const typed = async (value: string) => {
    await act(async () => void fireEvent.change(address, { target: { value } }));
    await act(async () => void vi.advanceTimersByTime(300));
    return accessible(address).description;
  };
  expect(await typed("b-prod")).toBe(by);
  expect(await typed("tube")).toBe(unread);
  expect(address.getAttribute("aria-invalid")).toBe("true");
  expect(await typed("alice@bastion.exemple.fr")).toContain("Un nom de ~/.ssh/config marche aussi.");
});

test("no « Bastion » for SMB", async () => {
  await shown();
  expect(field()).toBeTruthy();
  for (const name of ["nas"]) {
    await other(name);
    expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", name);
    expect(screen.queryByRole("combobox", { name: "Bastion" })).toBeNull();
  }
});

test("S3: the bastion chosen is sent, no word of the terminal, and the secret key stays kept", async () => {
  const before = forms.c6!;
  forms.c6 = { ...before, access: "keys", accessKeyId: "EXEMPLE", keeps: { secretKey: true, password: false, passphrase: false } };
  try {
    await shown();
    await other("photos");
    const kept = () => [
      screen.getByLabelText<HTMLInputElement>("Clé secrète").placeholder,
      screen.getByRole("checkbox", { name: /Retenir la clé secrète/ }).getAttribute("aria-checked"),
    ];
    const dots = kept();
    expect(dots).toEqual(["••••••••••", "true"]);
    await pick(1);
    expect(hint()!.textContent).toBe("Hold passe par alice@bastion.exemple.fr, puis ouvre le serveur.");
    expect(kept()).toEqual(dots);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).toMatchObject({ kind: "s3", bastion: "b1", remember: true });
  } finally {
    forms.c6 = before;
  }
});

test("FTP: a bastion or the PC's proxy, passive alone with either, and the password kept for the way as saved", async () => {
  const before = forms.c5!;
  forms.c5 = { ...before, passive: false, keeps: { password: true, passphrase: false, secretKey: false } };
  try {
    await shown();
    await other("ftp");
    const mode = (name: string) => screen.getByRole<HTMLButtonElement>("radio", { name });
    const state = () => [mode("Passif").getAttribute("aria-checked"), mode("Actif").disabled];
    const retained = () => screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }).getAttribute("aria-checked");
    expect([state(), retained()]).toEqual([["false", false], "true"]);
    await pick(1);
    expect([state(), retained()]).toEqual([["true", true], "false"]);
    expect(screen.queryByRole("radio", { name: "Celui du PC" })).toBeNull();
    await pick(0);
    expect([state(), retained()]).toEqual([["true", false], "true"]);
    await click(mode("Celui du PC"));
    // (by the proxy: not directly)
    expect([field().placeholder, hint()]).toEqual(["Aucun bastion", null]);
    expect([state(), retained()]).toEqual([["true", true], "true"]);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).toMatchObject({ proxy: true, passive: true });
    expect(last("connectionApply")![2]).not.toHaveProperty("bastion");
    await click(screen.getAllByRole("radio", { name: "Aucun" }).at(-1)!);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).not.toHaveProperty("proxy");
    await pick(1);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).toMatchObject({ kind: "ftp", bastion: "b1", passive: true, remember: false });
  } finally {
    forms.c5 = before;
  }
});

/** What sends the form or opens it: « Appliquer », « Tester » and « Ouvrir dans le volet ». */
const SENDS = ["connectionApply", "connectionCreate", "connectionTest"];
const nothingSent = () => expect(names().filter((n) => SENDS.includes(n))).toEqual([]);

test("a text that is no bastion: « Appliquer », « Tester » and « Ouvrir dans le volet » send nothing and give the field the keyboard", async () => {
  const { openIn } = await shown();
  await other("srv-rapports");
  for (const [text, refusal] of [
    ["alice@192.0.2.8", "Ce bastion n’existe pas encore : Entrée le crée."],
    ["prod", "Aucun bastion de ce nom. Tapez utilisateur@serveur pour en créer un."],
  ] as const)
    for (const name of ["Appliquer", "Tester", "Ouvrir dans le volet"]) {
      await typeBastion(text);
      await press(button(name));
      nothingSent();
      expect(openIn).not.toHaveBeenCalled();
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(document.activeElement).toBe(field());
      expect(field().value).toBe(text);
      expect(hint()!.textContent).toBe(refusal);
      expect(hint()!.hasAttribute("data-refused")).toBe(true);
    }
  expect(names()).not.toContain("createFrom");
  // Échap: the former choice, nothing to apply, and all goes again
  await key("Escape");
  expect(field().value).toBe("Bastion prod");
  expect(button("Appliquer")).toHaveProperty("disabled", true);
  await press(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ bastion: "b1" });
  await press(button("Ouvrir dans le volet"));
  expect(openIn).toHaveBeenCalledWith("c2");
});

test("a text that is no bastion holds « Créer » back too, and makes the new connection one to abandon", async () => {
  await shown();
  await goBack();
  await click(button("Nouvelle connexion"));
  await click(screen.getByRole("radio", { name: /SFTP/ }));
  await typeBastion("prod");
  await press(button("Créer"));
  nothingSent();
  expect(document.activeElement).toBe(field());
  await goBack();
  expect(screen.getByRole("dialog", { name: "Abandonner la nouvelle connexion ?" })).toBeTruthy();
  await click(button("Rester"));
  await typeBastion("bastion TEST");
  await press(button("Créer"));
  expect(last("connectionCreate")![1]).toMatchObject({ bastion: "b2" });
});

test("the click that leaves the field on an exact bastion sends that one, never the former", async () => {
  await shown();
  await other("srv-rapports");
  await typeBastion("alice@198.51.100.7:2222");
  await press(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ bastion: "b2" });
  await typeBastion("bastion prod");
  await press(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ bastion: "b1" });
  await typeBastion("");
  await press(button("Appliquer"));
  expect(last("connectionApply")![2]).not.toHaveProperty("bastion");
  // left and clicked before anything is drawn again: nothing goes, then the bastion shown does
  calls.length = 0;
  await typeBastion("Bastion test");
  await act(async () => {
    button("Tester").focus();
    fireEvent.click(button("Tester"));
  });
  nothingSent();
  await press(button("Tester"));
  expect(calls.filter((c) => c[0] === "connectionTest").map((c) => (c[1] as { bastion: string }).bastion)).toEqual(["b2"]);
  // and a click that does not take the keyboard from the field
  calls.length = 0;
  await typeBastion("Bastion prod");
  await click(button("Tester"));
  nothingSent();
  expect(field().value).toBe("Bastion prod");
  await click(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ bastion: "b1" });
});

test("while a bastion is being made nothing is sent, even once the list has it", async () => {
  let answer: () => void = () => {};
  rust.createFrom = () => new Promise((resolve) => (answer = () => resolve({ id: "b3", line: null, refusals: [], gone: false })));
  const { now, openIn } = await shown();
  await other("srv-rapports");
  await typeBastion("alice@203.0.113.20");
  await key("Enter");
  const all = async () => {
    for (const name of ["Appliquer", "Tester", "Ouvrir dans le volet"]) await press(button(name));
  };
  await all();
  await now({ bastions: [...view.bastions, { id: "b3", name: "203.0.113.20", address: "alice@203.0.113.20", auth: "agent", usedBy: [] }] });
  await all();
  nothingSent();
  expect(openIn).not.toHaveBeenCalled();
  await act(async () => answer());
  expect(field().value).toBe("203.0.113.20");
  await press(button("Appliquer"));
  expect(last("connectionApply")![2]).toMatchObject({ bastion: "b3" });
  expect(calls.filter((c) => c[0] === "createFrom")).toEqual([["createFrom", "alice@203.0.113.20"]]);
});

test("a text that is no bastion makes the page changed: leaving asks, and « Appliquer » there stays on the page", async () => {
  await shown();
  await typeBastion("prod");
  await press(document.querySelector<HTMLElement>(".hold-conn-back")!);
  const ask = () => screen.queryByRole("dialog", { name: "Les changements de srv-interne ne sont pas appliqués." });
  await click(button("Appliquer", ask()!));
  nothingSent();
  expect(ask()).toBeNull();
  expect(document.activeElement).toBe(field());
  expect(field().value).toBe("prod");
  await goBack();
  await click(button("Abandonner"));
  await click(row("srv-interne"));
  expect(field().value).toBe("");
  expect(button("Appliquer")).toHaveProperty("disabled", true);
});

test("« Appliquer » in the question: what is typed before the answer keeps the page, its changes and the way out for later", async () => {
  let answer: () => Promise<void> = async () => {};
  rust.connectionApply = () =>
    new Promise((resolve) => {
      answer = () => act(async () => resolve({ id: null, line: "Appliqué.", refusals: [], gone: false }));
    });
  const { openIn } = await shown();
  const back = () => document.querySelector<HTMLElement>(".hold-conn-back")!;
  const applyBy = async (way: () => HTMLElement, name: string) => {
    await type("Nom", name);
    await press(way());
    await click(button("Appliquer", screen.getByRole("dialog")));
  };
  let n = 0;
  const typedIn: [() => Promise<unknown>, () => unknown, unknown][] = [
    [() => typeBastion("prod"), () => field().value, "prod"],
    // (from none to « Bastion prod », then to « Bastion test »: another choice each time)
    [() => pick(field().value ? 2 : 1), () => field().value.startsWith("Bastion "), true],
    [() => type("Adresse", `sftp://bob@autre${n}`), () => screen.getByLabelText<HTMLInputElement>("Adresse").value === `sftp://bob@autre${n}`, true],
  ];
  for (const way of [() => button("Ouvrir dans le volet"), back])
    for (const [change, now, expected] of typedIn) {
      await applyBy(way, `srv-${(n += 1)}`);
      await change();
      await answer();
      expect(openIn).not.toHaveBeenCalled();
      expect(now()).toBe(expected);
      expect(button("Appliquer")).toHaveProperty("disabled", false);
      if (expected === "prod") await key("Escape", field());
    }
  // nothing typed meanwhile: the way out goes on
  await applyBy(() => button("Ouvrir dans le volet"), "srv");
  await answer();
  expect(openIn).toHaveBeenCalledWith("c1");
  await applyBy(back, "srv-interne");
  await answer();
  expect(rows().length).toBeGreaterThan(0);
});

test("a password typed before the answer of « Appliquer » keeps the page too", async () => {
  let answer: () => void = () => {};
  rust.connectionApply = () => new Promise((resolve) => (answer = () => resolve({ id: null, line: "Appliqué.", refusals: [], gone: false })));
  await shown();
  await click(screen.getByRole("radio", { name: "Mot de passe" }));
  await goBack();
  await click(button("Appliquer", screen.getByRole("dialog")));
  await type("Mot de passe", "s3cret-tapé");
  await act(async () => answer());
  expect(screen.getByLabelText("Mot de passe")).toHaveProperty("value", "s3cret-tapé");
});

test("picking the bastion already chosen changes nothing: the test and what it said stay", async () => {
  await shown();
  await other("srv-rapports");
  await type("Nom", "srv-rapports 2");
  await click(button("Appliquer"));
  expect(status()).toBe("Appliqué.");
  calls.length = 0;
  await pick(1);
  expect(names()).not.toContain("connectionTestClear");
  expect(status()).toBe("Appliqué.");
});

test("« Annuler » drops the text, which holds back no other page: another connection, nor one without the field", async () => {
  await shown();
  await typeBastion("prod");
  await press(button("Annuler"));
  await click(row("srv-rapports"));
  expect(field().value).toBe("Bastion prod");
  await press(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ bastion: "b1" });
  await typeBastion("prod");
  await press(button("Annuler"));
  await click(row("nas"));
  expect(button("Appliquer")).toHaveProperty("disabled", true);
  await click(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ kind: "smb" });
});

test("a form that comes back as another kind has no field: its text holds nothing back", async () => {
  // (settings.json changed by hand while « Créer » was asked: the new connection's page reads its form again)
  let answer: () => void = () => {};
  rust.connectionCreate = () =>
    new Promise((resolve) => (answer = () => resolve({ id: "c4", line: "Créé.", refusals: [], gone: false } as unknown as FormAnswer)));
  await shown();
  await goBack();
  await click(button("Nouvelle connexion"));
  await click(screen.getByRole("radio", { name: /SFTP/ }));
  await type("Adresse", "sftp://deploy@srv.exemple.lan");
  await press(button("Créer"));
  await typeBastion("prod");
  await act(async () => answer());
  expect(screen.queryByRole("combobox", { name: "Bastion" })).toBeNull();
  await click(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ kind: "smb" });
});

test("typed while « Créer » is answered, the text stays on the page of the connection created", async () => {
  forms.c9 = sftp("c9", "srv", "srv.exemple.lan");
  let answer: () => void = () => {};
  rust.connectionCreate = () =>
    new Promise((resolve) => (answer = () => resolve({ id: "c9", line: "Créé.", refusals: [], gone: false } as unknown as FormAnswer)));
  try {
    await shown();
    await goBack();
    await click(button("Nouvelle connexion"));
    await click(screen.getByRole("radio", { name: /SFTP/ }));
    await type("Adresse", "sftp://deploy@srv.exemple.lan");
    await press(button("Créer"));
    await typeBastion("prod");
    await act(async () => answer());
    expect(field().value).toBe("prod");
    await press(button("Appliquer"));
    expect(names()).not.toContain("connectionApply");
    expect(document.activeElement).toBe(field());
  } finally {
    delete forms.c9;
  }
});

test("a bastion made from the field: the draft stays, it is chosen; « Annuler » leaves it in the list", async () => {
  const { now } = await shown();
  await type("Nom", "srv-interne 2");
  await type("Adresse", "sftp://deploy@autre.exemple.lan");
  await typeBastion("alice@203.0.113.20");
  await key("Enter");
  expect(last("createFrom")).toEqual(["createFrom", "alice@203.0.113.20"]);
  // (the snapshot does not have it yet)
  expect(field().getAttribute("aria-invalid")).toBeNull();
  const three = [...view.bastions, { id: "b3", name: "203.0.113.20", address: "alice@203.0.113.20", auth: "agent" as const, usedBy: [] }];
  await now({ bastions: three });
  expect(field().value).toBe("203.0.113.20");
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-interne 2");
  expect(screen.getByLabelText("Adresse")).toHaveProperty("value", "sftp://deploy@autre.exemple.lan");
  await click(button("Annuler"));
  expect(names()).not.toContain("delete");
  expect(screen.getByRole("tab", { name: "Bastions · 3" })).toBeTruthy();
  await click(row("srv-interne"));
  expect(field().value).toBe("");
});

test("a bastion made whose answer comes on another connection's page is not chosen there", async () => {
  let answer: () => void = () => {};
  rust.createFrom = () => new Promise((resolve) => (answer = () => resolve({ id: "b3", line: null, refusals: [], gone: false })));
  await shown();
  await typeBastion("alice@203.0.113.20");
  await key("Enter");
  await click(button("Annuler"));
  await click(row("srv-rapports"));
  await act(async () => answer());
  expect(field().value).toBe("Bastion prod");
  expect(button("Appliquer")).toHaveProperty("disabled", true);
  await click(button("Tester"));
  expect(last("connectionTest")![1]).toMatchObject({ bastion: "b1" });
});

test("the list says the bastion of a connection, and its kind", async () => {
  await shown();
  await goBack();
  const meta = (name: string) => [".hold-conn-kind", ".hold-conn-via"].map((c) => row(name).querySelector(c)?.textContent);
  expect(meta("srv-interne")).toEqual(["SFTP", undefined]);
  expect(meta("srv-rapports")).toEqual(["SFTP", "Bastion prod"]);
});

// ---- « Ajouter un bastion » ----

test("« Ajouter un bastion » sends its fields, and « Annuler » gives the keyboard back", async () => {
  await shown({}, "bastions");
  button("Ajouter un bastion").focus();
  await openAdd();
  expect(screen.getByText("Il restera dans la liste, pour vos autres connexions.")).toBeTruthy();
  expect(document.activeElement).toBe(within(adding()).getByLabelText("Nom"));
  await click(button("Annuler", adding()));
  expect(document.activeElement).toBe(button("Ajouter un bastion"));
  await openAdd();
  await type("Nom", "Bastion client", adding());
  await type("Adresse", "alice@203.0.113.20", adding());
  await click(button("Ajouter", adding()));
  expect(last("create")).toEqual(["create", { name: "Bastion client", address: "alice@203.0.113.20", auth: "agent", key: "", remember: true }, null]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a refusal stays under its field, the window open and the keyboard on it", async () => {
  rust.create = () =>
    Promise.resolve({
      id: null,
      line: null,
      refusals: [
        { field: "name", text: "Un bastion porte déjà ce nom." },
        { field: "address", text: "Indiquez son adresse." },
      ],
      gone: false,
    });
  await shown({}, "bastions");
  await openAdd();
  await type("Nom", "Bastion prod", adding());
  await key("Enter");
  const under = (label: string) => within(adding()).getByLabelText(label).closest(".hold-conn-cell")!.querySelector("[data-refused]")?.textContent;
  expect(under("Nom")).toBe("Un bastion porte déjà ce nom.");
  expect(under("Adresse")).toBe("Indiquez son adresse.");
  expect(document.activeElement).toBe(within(adding()).getByLabelText("Nom"));
  await type("Nom", "Bastion client", adding());
  expect(under("Nom")).toBeUndefined();
  expect(under("Adresse")).toBe("Indiquez son adresse.");
});

test("« Ajouter » is off while it is sending, and sends once", async () => {
  let answer: (a: BastionAnswer) => void = () => {};
  rust.create = () => new Promise((resolve) => (answer = resolve));
  await shown({}, "bastions");
  await openAdd();
  await click(button("Ajouter", adding()));
  expect(button("Ajouter", adding()).getAttribute("aria-disabled")).toBe("true");
  await click(button("Ajouter", adding()));
  // (nor does Échap close it: the bastion may be there already)
  await key("Escape", button("Ajouter", adding()));
  expect(calls.filter((c) => c[0] === "create")).toHaveLength(1);
  await act(async () => answer({ id: "b3", line: null, refusals: [], gone: false }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the test's question is over the window: Échap closes it alone and lets the test go", async () => {
  const { now, closed } = await shown({}, "bastions");
  button("Ajouter un bastion").focus();
  await openAdd();
  await click(button("Tester", adding()));
  await now({ bastionTrial: asks(hostNew) });
  const question = screen.getByRole("dialog", { name: hostNew.title });
  expect(document.activeElement).toBe(button("Faire confiance et continuer", question));
  // Tab stays inside
  await key("Tab");
  expect(document.activeElement).toBe(button("Annuler", question));
  calls.length = 0;
  await key("Escape");
  expect(names()).toEqual(["clear"]);
  expect(screen.queryByRole("dialog", { name: hostNew.title })).toBeNull();
  expect(adding().contains(document.activeElement)).toBe(true);
  expect(status(adding())).toBe("Test annulé.");
  await key("Escape");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(closed).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(button("Ajouter un bastion"));
});

test("the key trusted, then the secret: it leaves the view as it is sent", async () => {
  const { now } = await shown({}, "bastions");
  await openAdd();
  await type("Adresse", "alice@203.0.113.20", adding());
  await click(button("Tester", adding()));
  expect(last("test")).toEqual(["test", { name: "", address: "alice@203.0.113.20", auth: "agent", key: "", remember: true }, null]);
  await now({ bastionTrial: asks(hostNew) });
  await key("Enter");
  expect(last("answer")).toEqual(["answer", 1, null]);
  // (between two questions, the keyboard is in the window under)
  await now({ bastionTrial: { trial: busy, question: null } });
  expect(document.activeElement).toBe(button("Test…", adding()));
  await now({ bastionTrial: asks(secretAsked) });
  const typed = () => document.querySelector<HTMLInputElement>(".hold-modal-field")!;
  await act(async () => void fireEvent.change(typed(), { target: { value: "s3cret-tapé" } }));
  await key("Enter", typed());
  expect(last("answer")).toEqual(["answer", 2, "s3cret-tapé"]);
  expect(typed().value).toBe("");
  await now({ bastionTrial: reached });
  expect(status(adding())).toBe("Bastion joint, connexion acceptée.");
});

test("the test is let go for the address, the sign-in, the key and the secret; not for Nom nor « Retenir »", async () => {
  const { now } = await shown({}, "bastions");
  await openAdd();
  await click(screen.getAllByRole("radio", { name: "Clé" }).at(-1)!);
  await click(button("Tester", adding()));
  await now({ bastionTrial: reached });
  calls.length = 0;
  await type("Nom", "Bastion client", adding());
  await click(within(adding()).getByRole("checkbox", { name: "Retenir la phrase de passe dans le Gestionnaire d’identification de Windows" }));
  expect(names()).toEqual([]);
  expect(status(adding())).toBe("Bastion joint, connexion acceptée.");
  await type("Adresse", "alice@203.0.113.21", adding());
  expect(names()).toEqual(["clear"]);
  expect(status(adding())).toBe("");
  await type("Clé", "C:\\Users\\Alice\\.ssh\\id_client", adding());
  await click(within(adding()).getByRole("radio", { name: "Mot de passe" }));
  await act(async () => void fireEvent.change(adding().querySelector("input[type=password]")!, { target: { value: "x" } }));
  expect(names()).toEqual(["clear", "clear", "clear", "clear"]);
  await click(button("Annuler", adding()));
  expect(names()).toEqual(["clear", "clear", "clear", "clear", "clear"]);
});

test("« Ajouter » lets the test go after its answer, which may keep its secret", async () => {
  await shown({}, "bastions");
  await openAdd();
  await click(button("Tester", adding()));
  calls.length = 0;
  await click(button("Ajouter", adding()));
  expect(names().filter((n) => n === "create" || n === "clear")).toEqual(["create", "clear"]);
});

test("Tab stays in the window, and what is typed in it is not the connection's", async () => {
  await shown({}, "bastions");
  await openAdd();
  button("Ajouter", adding()).focus();
  await key("Tab");
  expect(document.activeElement).toBe(within(adding()).getByLabelText("Nom"));
  await act(async () => void fireEvent.keyDown(document.activeElement!, { key: "Tab", shiftKey: true }));
  expect(document.activeElement).toBe(button("Ajouter", adding()));
});

// ---- the section ----

test("no bastion: the sentence and « Ajouter un bastion », which opens the page of the new one", async () => {
  const { now } = await shown({ bastions: [], bastionsFolded: true }, "bastions");
  expect(screen.getByRole("tabpanel").textContent).toBe(SENTENCE);
  expect(rows()).toHaveLength(0);
  await openAdd();
  bastionForms.b3 = { ...bastionForms.b2!, id: "b3", name: "Bastion client" };
  await click(button("Ajouter", adding()));
  // (shown before the snapshot has it)
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion client");
  await now({ bastions: [{ id: "b3", name: "Bastion client", address: "alice@203.0.113.20", auth: "agent", usedBy: [] }] });
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion client");
  await goBack();
  expect(document.activeElement).toBe(row("Bastion client"));
  delete bastionForms.b3;
});

test("the bastions by their keys: ↑ ↓ from a row to the next without opening, Entrée opens", async () => {
  await shown({}, "bastions");
  expect(rows().map((r) => r.tabIndex)).toEqual([0, -1]);
  rows()[0]!.focus();
  await key("ArrowDown");
  expect(document.activeElement).toBe(rows()[1]);
  expect(names()).not.toContain("bastionForm");
  await key("Enter");
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion test");
  // Échap goes back to the tab, on its row
  await key("Escape");
  expect(document.activeElement).toBe(row("Bastion test"));
  await key("ArrowUp");
  expect(document.activeElement).toBe(rows()[0]);
});

// ---- a bastion's page ----

test("a bastion's page: its cards, the host's key, and the connections that go through it", async () => {
  rust.hostKey = { key: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o", help: "Lue dans C:\\Users\\Alice\\.ssh\\known_hosts." };
  await shown({}, "bastions");
  await click(row("Bastion test"));
  expect(card("Connexions qui passent par lui").textContent).toContain("Aucune pour l’instant.");
  await goBack();
  await click(row("Bastion prod"));
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Bastion prod");
  expect(within(card("Serveur")).getByLabelText("Nom")).toHaveProperty("value", "Bastion prod");
  expect(within(card("Serveur")).getByLabelText("Adresse")).toBeTruthy();
  expect(within(card("Identification")).getByRole("radiogroup")).toBeTruthy();
  expect(within(card("Identification")).getByLabelText("Empreinte de l’hôte")).toBeTruthy();
  expect(screen.getByLabelText("Adresse")).toHaveProperty("value", "alice@bastion.exemple.fr");
  expect(screen.getByText("Utilisateur, hôte et port (22 par défaut). Un nom de ~/.ssh/config marche aussi.")).toBeTruthy();
  expect(screen.getByLabelText("Empreinte de l’hôte")).toHaveProperty("value", rust.hostKey.key);
  expect(screen.getByText(rust.hostKey.help)).toBeTruthy();
  expect(status()).toBe("Pas encore testé.");
  expect(button("Appliquer")).toHaveProperty("disabled", true);
  // (another address: the key shown was not its own)
  await type("Adresse", "alice@203.0.113.9");
  expect(screen.getByLabelText("Empreinte de l’hôte")).toHaveProperty("value", "Pas encore vérifiée");
  // « Annuler »: the tab, no question; what was typed is gone, and its test
  await click(button("Annuler"));
  expect(names().at(-1)).toBe("clear");
  expect(names()).not.toContain("apply");
  expect(document.activeElement).toBe(row("Bastion prod"));
  await click(row("Bastion prod"));
  expect(screen.getByLabelText("Adresse")).toHaveProperty("value", "alice@bastion.exemple.fr");
  await click(row("srv-rapports"));
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-rapports");
});

test("a bastion changed and left asks: Appliquer, Abandonner, Rester", async () => {
  await shown({}, "bastions");
  await click(row("Bastion test"));
  await type("Nom", "Bastion essai");
  await goBack();
  const ask = screen.getByRole("dialog", { name: "Les changements de Bastion test ne sont pas appliqués." });
  await click(button("Rester", ask));
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion essai");
  await key("Escape", screen.getByLabelText("Nom"));
  await click(button("Rester"));
  await goBack();
  await click(button("Appliquer", screen.getByRole("dialog")));
  expect(last("apply")).toEqual([
    "apply",
    "b2",
    { id: "b2", name: "Bastion essai", address: "alice@198.51.100.7:2222", auth: "password", key: "", remember: true },
    null,
  ]);
  expect(document.activeElement).toBe(row("Bastion test"));
});

test("« Appliquer »: Rust's line, the secret typed gone from the view, the key read again", async () => {
  await shown({}, "bastions");
  await click(row("Bastion test"));
  const password = () => document.querySelector<HTMLInputElement>("input[type=password]")!;
  await act(async () => void fireEvent.change(password(), { target: { value: "s3cret-tapé" } }));
  calls.length = 0;
  await click(button("Appliquer"));
  expect(last("apply")![3]).toBe("s3cret-tapé");
  expect(password().value).toBe("");
  expect(status()).toBe("Appliqué.");
  expect(names()).toEqual(["apply", "clear", "bastionForm"]);
  expect(button("Appliquer")).toHaveProperty("disabled", true);
});

test("« Appliquer » shows the bastion as Rust wrote it, with nothing left to apply", async () => {
  await shown({}, "bastions");
  await click(row("Bastion test"));
  await type("Adresse", " alice@203.0.113.9:22");
  const before = bastionForms.b2!;
  bastionForms.b2 = { ...before, address: "alice@203.0.113.9" };
  await click(button("Appliquer"));
  bastionForms.b2 = before;
  expect(screen.getByLabelText("Adresse")).toHaveProperty("value", "alice@203.0.113.9");
  expect(button("Appliquer")).toHaveProperty("disabled", true);
});

test("a test of the bastion at right that ends reads its key again; the question is over the form", async () => {
  const { now, closed } = await shown({}, "bastions");
  await click(row("Bastion test"));
  await click(button("Tester"));
  expect(last("test")![1]).toMatchObject({ id: "b2" });
  await now({ bastionTrial: asks(hostNew) });
  await click(button("Faire confiance et continuer"));
  calls.length = 0;
  await now({ bastionTrial: reached });
  expect(names()).toEqual(["bastionForm"]);
  expect(status()).toBe("Bastion joint, connexion acceptée.");
  await click(button("Tester"));
  await now({ bastionTrial: asks(secretAsked) });
  await key("Escape");
  expect(status()).toBe("Test annulé.");
  expect(closed).not.toHaveBeenCalled();
});

test("« Rester » above the test's question gives it the keyboard, even one that came meanwhile", async () => {
  const { guard, now, closed } = await shown({}, "bastions");
  await click(row("Bastion test"));
  await type("Nom", "Bastion essai");
  await click(button("Tester"));
  const left = vi.fn();
  await act(async () => void guard.current!(left));
  const ask = () => screen.queryByRole("dialog", { name: "Les changements de Bastion test ne sont pas appliqués." });
  const rester = () => screen.getByRole("button", { name: "Rester" });
  expect(document.activeElement).toBe(rester());
  await now({ bastionTrial: asks(hostNew) });
  const question = () => screen.getByRole("dialog", { name: hostNew.title });
  // (above it, and nothing under it takes the keyboard; Tab stays inside)
  const above = (a: Element, b: Element) => Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_PRECEDING);
  expect(above(ask()!, question())).toBe(true);
  expect(document.activeElement).toBe(rester());
  await act(async () => button("Annuler", question()).focus());
  expect(document.activeElement).toBe(rester());
  await key("Tab");
  expect(document.activeElement).toBe(button("Appliquer", ask()!));
  await key("Escape");
  expect(ask()).toBeNull();
  expect(document.activeElement).toBe(button("Faire confiance et continuer", question()));
  // and one already there keeps its own place
  await act(async () => button("Annuler", question()).focus());
  await act(async () => void guard.current!(left));
  await click(rester());
  expect(document.activeElement).toBe(button("Annuler", question()));
  // « Abandonner » goes on
  await act(async () => void guard.current!(left));
  await click(button("Abandonner", ask()!));
  expect(left).toHaveBeenCalledOnce();
  expect(closed).not.toHaveBeenCalled();
});

test("a bastion left for another row lets its test go", async () => {
  const { now } = await shown({}, "bastions");
  await click(row("Bastion test"));
  await click(button("Tester"));
  await now({ bastionTrial: reached });
  calls.length = 0;
  await goBack();
  await click(row("Bastion prod"));
  expect(names()).toContain("clear");
  expect(status()).toBe("Pas encore testé.");
});

test("« Appliquer » refused: the first field refused has the keyboard and its refusal", async () => {
  rust.apply = {
    id: null,
    line: null,
    refusals: [
      { field: "name", text: "Donnez-lui un nom." },
      { field: "address", text: "Indiquez son adresse." },
    ],
    gone: false,
  };
  await shown({}, "bastions");
  await click(row("Bastion test"));
  await type("Nom", "");
  await click(button("Appliquer"));
  const input = (label: string) => screen.getByLabelText(label);
  expect(document.activeElement).toBe(input("Nom"));
  for (const [label, text] of [
    ["Nom", "Donnez-lui un nom."],
    ["Adresse", "Indiquez son adresse."],
  ] as const) {
    expect(input(label).getAttribute("aria-invalid")).toBe("true");
    expect(accessible(input(label)).description).toBe(text);
  }
  await type("Nom", "Bastion test");
  rust.apply = { ...rust.apply, refusals: rust.apply.refusals.slice(1) };
  await type("Nom", "Bastion essai");
  await click(button("Appliquer"));
  expect(document.activeElement).toBe(input("Adresse"));
});

test("« Appliquer » answered late: a password typed meanwhile stays, and a bastion left is not come back to", async () => {
  await shown({}, "bastions");
  await click(row("Bastion test"));
  const password = () => document.querySelector<HTMLInputElement>("input[type=password]")!;
  let answer: () => void = () => {};
  const late = (gone: boolean) => {
    rust.apply = new Promise((resolve) => (answer = () => resolve({ id: null, line: "Appliqué.", refusals: [], gone }))) as never;
  };
  late(false);
  await act(async () => void fireEvent.change(password(), { target: { value: "un" } }));
  await click(button("Appliquer"));
  await act(async () => void fireEvent.change(password(), { target: { value: "deux" } }));
  await act(async () => answer());
  expect(password().value).toBe("deux");
  late(true);
  await click(button("Appliquer"));
  await goBack();
  await click(button("Abandonner"));
  await click(row("Bastion prod"));
  await act(async () => answer());
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion prod");
});

test("the tab folds no more: the setting is another Hold's to write", async () => {
  await shown({ bastionsFolded: true }, "bastions");
  expect(rows()).toHaveLength(2);
  await click(row("Bastion prod"));
  await goBack();
  await click(screen.getByRole("tab", { name: /^Connexions/ }));
  await toBastions();
  expect(names()).not.toContain("settings");
});

test("a bastion used by one connection: the sentence is singular", async () => {
  rust.question = { kind: "used", names: ["srv-rapports"] };
  await shown({}, "bastions");
  await click(row("Bastion prod"));
  await click(button("Supprimer…"));
  expect(screen.getByRole("alertdialog").textContent).toContain(
    "Cette connexion passe par lui : srv-rapports. Choisissez-lui un autre bastion, ou aucun, avant de le supprimer.",
  );
});

test("a bastion used is not deleted: the names of its connections, and « Fermer »", async () => {
  rust.question = { kind: "used", names: ["srv-rapports", "labo"] };
  await shown({}, "bastions");
  await click(row("Bastion prod"));
  await click(button("Supprimer…"));
  const box = screen.getByRole("alertdialog", { name: "« Bastion prod » est utilisé" });
  expect(box.textContent).toContain(
    "Ces connexions passent par lui : srv-rapports, labo. Choisissez-leur un autre bastion, ou aucun, avant de le supprimer.",
  );
  expect(within(box).getAllByRole("button")).toHaveLength(1);
  await click(button("Fermer", box));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(names()).not.toContain("delete");
});

test("a bastion free is deleted once confirmed", async () => {
  await shown({}, "bastions");
  await click(row("Bastion test"));
  await click(button("Supprimer…"));
  const box = () => screen.getByRole("alertdialog", { name: "Supprimer « Bastion test » ?" });
  expect(box().textContent).toContain("Aucune connexion ne passe par lui.");
  expect(document.activeElement).toBe(button("Annuler", box()));
  await key("Escape");
  expect(names()).not.toContain("delete");
  await click(button("Supprimer…"));
  await click(button("Supprimer", box()));
  expect(last("delete")).toEqual(["delete", "b2"]);
  // (its row goes with the next snapshot: the keyboard is not on it)
  expect(document.activeElement).toBe(button("Ajouter un bastion"));
});

// ---- the tab « Bastions » ----

test("two tabs with their counts; ← → go from one to the other, the keyboard on the tab", async () => {
  await shown({}, "bastions");
  const tab = (name: string) => screen.getByRole("tab", { name });
  expect(screen.getAllByRole("tab").map((t) => t.textContent)).toEqual(["Connexions · 5", "Bastions · 2"]);
  expect(screen.queryByRole("searchbox", { name: "Filtrer" })).toBeNull();
  tab("Bastions · 2").focus();
  await key("ArrowLeft");
  expect(document.activeElement).toBe(tab("Connexions · 5"));
  expect(screen.getByRole("searchbox", { name: "Filtrer" })).toBeTruthy();
  await key("ArrowRight");
  expect(document.activeElement).toBe(tab("Bastions · 2"));
  expect(screen.getByRole("tabpanel").textContent).toContain(SENTENCE);
});

test("each bastion's block: name, address, sign-in, and the connections it leads to", async () => {
  const twins = [...view.list, { ...conn("c7", "srv-rapports", "sftp", "Bastion prod"), address: "bob@192.0.2.4" }];
  await shown(
    {
      list: twins,
      bastions: [
        { ...view.bastions[0]!, usedBy: ["c2", "c7"] },
        view.bastions[1]!,
        { id: "b3", name: "Bastion labo", address: "alice@203.0.113.3", auth: "agent", usedBy: [] },
      ],
    },
    "bastions",
  );
  const head = (name: string) => [".hold-conn-name", ".hold-conn-addr", ".hold-bast-auth"].map((c) => row(name).querySelector(c)!.textContent);
  expect(head("Bastion prod")).toEqual(["Bastion prod", "alice@bastion.exemple.fr", "Clé"]);
  expect(head("Bastion test")[2]).toBe("Mot de passe");
  expect(head("Bastion labo")[2]).toBe("Agent SSH");
  const prod = block("Bastion prod");
  expect(prod.textContent).toContain("Mène à");
  const leads = within(prod).getAllByRole("button", { name: "srv-rapports" });
  expect(leads.map((b) => b.title)).toEqual(["srv-rapports.exemple.lan", "bob@192.0.2.4"]);
  expect(block("Bastion test").textContent).toContain("Aucune connexion ne passe par lui.");
  expect(block("Bastion test").textContent).not.toContain("Mène à");
});

test.each(["‹ Bastions", "Annuler", "Échap"])("a connection opened from a block goes back to the tab by %s, on its bastion", async (way) => {
  await shown({}, "bastions");
  await click(within(block("Bastion prod")).getByRole("button", { name: "srv-rapports" }));
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-rapports");
  expect(document.querySelector(".hold-conn-back")!.textContent).toBe("Bastions");
  if (way === "Annuler") await click(button("Annuler"));
  else if (way === "Échap") await key("Escape");
  else await goBack();
  expect(screen.getByRole("tab", { name: "Bastions · 2" }).getAttribute("aria-selected")).toBe("true");
  expect(document.activeElement).toBe(row("Bastion prod"));
  // and one opened from the list still goes back to it
  await click(screen.getByRole("tab", { name: /^Connexions/ }));
  await click(row("srv-rapports"));
  expect(document.querySelector(".hold-conn-back")!.textContent).toBe("Connexions");
  await goBack();
  expect(document.activeElement).toBe(row("srv-rapports"));
});

test("a connection opened from a bastion's page goes back to the tab, on that bastion; changed, it asks first", async () => {
  await shown({ bastions: [view.bastions[1]!, view.bastions[0]!] }, "bastions");
  await click(row("Bastion prod"));
  await click(row("srv-rapports"));
  await type("Nom", "srv-rapports 2");
  await goBack();
  await click(button("Abandonner"));
  expect(document.activeElement).toBe(row("Bastion prod"));
});

test("a connection opened from a block and deleted goes back to that bastion", async () => {
  await shown({}, "bastions");
  await click(within(block("Bastion prod")).getByRole("button", { name: "srv-rapports" }));
  await click(button("Supprimer…"));
  await click(button("Supprimer", screen.getByRole("alertdialog")));
  expect(document.activeElement).toBe(row("Bastion prod"));
});

test("« Dupliquer » keeps the way back to the bastions", async () => {
  forms.c9 = sftp("c9", "srv-rapports (2)", "srv-rapports.exemple.lan", { bastion: "b1" });
  try {
    await shown({}, "bastions");
    await click(within(block("Bastion prod")).getByRole("button", { name: "srv-rapports" }));
    await click(button("Dupliquer"));
    expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-rapports (2)");
    await goBack();
    expect(document.activeElement).toBe(row("Bastion prod"));
  } finally {
    delete forms.c9;
  }
});

test.each([
  ["a name", () => type("Nom", "Bastion essai encore"), () => screen.getByLabelText<HTMLInputElement>("Nom").value, "Bastion essai encore"],
  [
    "a password",
    () => act(async () => void fireEvent.change(document.querySelector("input[type=password]")!, { target: { value: "s3cret-tapé" } })),
    () => document.querySelector<HTMLInputElement>("input[type=password]")!.value,
    "s3cret-tapé",
  ],
])("« Appliquer » in the question: %s typed before the answer keeps the bastion's page", async (_, change, now, expected) => {
  let answer: () => void = () => {};
  rust.apply = new Promise((resolve) => (answer = () => resolve({ id: null, line: "Appliqué.", refusals: [], gone: false }))) as never;
  await shown({}, "bastions");
  await click(row("Bastion test"));
  await type("Nom", "Bastion essai");
  await goBack();
  await click(button("Appliquer", screen.getByRole("dialog")));
  await change();
  await act(async () => answer());
  expect(now()).toBe(expected);
  expect(button("Appliquer")).toHaveProperty("disabled", false);
});

test("a password applied by the question of « Dupliquer » does not hold the copy back", async () => {
  forms.c9 = sftp("c9", "srv-interne (2)", "srv-interne.exemple.lan");
  try {
    await shown();
    await click(screen.getByRole("radio", { name: "Mot de passe" }));
    await type("Mot de passe", "s3cret-tapé");
    await click(button("Dupliquer"));
    await click(button("Appliquer", screen.getByRole("dialog")));
    expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-interne (2)");
  } finally {
    delete forms.c9;
  }
});
