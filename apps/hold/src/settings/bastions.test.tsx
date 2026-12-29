// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BastionAnswer, BastionDelete, BastionTrialView, ConnectionsView, ConnectionView, RemoteQuestion, RouteView } from "../lib/snapshot";

const calls: [string, ...unknown[]][] = [];
const names = () => calls.map((c) => c[0]);
const last = (name: string) => calls.filter((c) => c[0] === name).at(-1);
const straight: RouteView = { jump: null, program: null, line: null };
/** What Rust answers, a promise where the test chooses when. */
const rust: {
  route: (form: Record<string, unknown>) => Promise<RouteView | null>;
  reached: (form: Record<string, unknown>) => RouteView | null;
  create: () => Promise<BastionAnswer>;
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
    connectionApply: (id: string, form: unknown) => (
      calls.push(["connectionApply", id, form]),
      Promise.resolve({ id: null, line: "Appliqué.", refusals: [], gone: false })
    ),
    s3Profiles: () => Promise.resolve([]),
    connectionRoute: (form: Record<string, unknown>) => (calls.push(["route", form]), rust.route(form)),
    bastionRoute: (form: Record<string, unknown>) => Promise.resolve(rust.reached(form)),
    bastionForm: (id: string) => (
      calls.push(["bastionForm", id]),
      say("bastion", bastionForms[id] ? { ...bastionForms[id], hostKey: rust.hostKey } : null)
    ),
    bastionCreate: (form: unknown, password: unknown) => (calls.push(["create", form, password]), rust.create()),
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
    { id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", usedBy: ["c2"] },
    { id: "b2", name: "Bastion test", address: "alice@198.51.100.7:2222", usedBy: [] },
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
 * Renders the section on its first connection, srv-interne.
 * @param more - What the snapshot has besides `view`.
 * @returns What the test reads, and `now`, a later snapshot.
 */
async function shown(more: Partial<ConnectionsView> = {}) {
  const guard: { current: LeaveGuard | null } = { current: null };
  let current = { ...view, ...more };
  const element = () => (
    <ConnectionsSection
      connections={current}
      offered={["smb", "sftp", "ftp", "s3"]}
      go={null}
      locked={false}
      openIn={null}
      guard={guard}
      close={vi.fn()}
    />
  );
  // (as in the window: Échap that nothing took closes it)
  const closed = vi.fn();
  const onKey = (e: globalThis.KeyboardEvent) => e.key === "Escape" && !e.defaultPrevented && closed();
  window.addEventListener("keydown", onKey);
  const { rerender } = render(element());
  await act(async () => {});
  const now = async (next: Partial<ConnectionsView>) => {
    current = { ...current, ...next };
    rerender(element());
    await act(async () => {});
  };
  return { now, closed, guard };
}
const click = (el: HTMLElement) => act(async () => void fireEvent.click(el));
const key = (k: string, el: Element = document.activeElement ?? document.body) => act(async () => void fireEvent.keyDown(el, { key: k }));
const type = (label: string, value: string, box: HTMLElement = document.body) =>
  act(async () => void fireEvent.change(within(box).getByLabelText(label), { target: { value } }));
const field = () => screen.getByRole("button", { name: /^Passer par/ });
const hint = () => field().closest(".hold-conn-cell")!.querySelector(".hold-conn-hint");
const entries = () => [...screen.getByRole("menu", { name: "Passer par" }).querySelectorAll<HTMLElement>("[role^=menuitem]")];
const button = (name: string, box: HTMLElement = document.body) => within(box).getByRole("button", { name });
const adding = () => screen.getByRole("dialog", { name: "Ajouter un bastion" });
const fold = () => document.querySelector<HTMLButtonElement>(".hold-bast-fold")!;
const bastions = () => screen.queryByRole("listbox", { name: "Bastions" });
const openAdd = async () => {
  await click(field());
  await click(screen.getByRole("menuitem", { name: "Ajouter un bastion…" }));
};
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
  rust.apply = { id: null, line: "Appliqué.", refusals: [], gone: false };
  rust.question = { kind: "confirm", text: "Aucune connexion ne passe par lui." };
  rust.hostKey = { key: null, help: "Vous la vérifierez à la première ouverture." };
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

// ---- « Passer par » ----

test("the menu: « Aucun bastion », the bastions in their order, a line, « Ajouter » and « Gérer »", async () => {
  await shown();
  expect(field().textContent).toBe("Aucun bastion");
  expect(hint()!.textContent).toBe("Pour un serveur qui ne se joint pas directement.");
  await click(field());
  expect(entries().map((e) => e.textContent)).toEqual([
    "✓Aucun bastion",
    "Bastion prodalice@bastion.exemple.fr",
    "Bastion testalice@198.51.100.7:2222",
    "+Ajouter un bastion…",
    "Gérer les bastions…",
  ]);
  expect(screen.getByRole("separator").nextElementSibling!.textContent).toBe("+Ajouter un bastion…");
  expect(entries().map((e) => e.getAttribute("aria-checked"))).toEqual(["true", "false", "false", null, null]);
});

test("the menu by its keys: ↓ opens it on the chosen entry, ↑ ↓ go round, Entrée picks, Échap closes it alone", async () => {
  const { closed } = await shown();
  field().focus();
  await key("ArrowDown");
  expect(document.activeElement).toBe(entries()[0]);
  await key("ArrowUp");
  expect(document.activeElement).toBe(entries()[4]);
  await key("ArrowDown");
  await key("ArrowDown");
  await key("Escape");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(field());
  expect(closed).not.toHaveBeenCalled();
  await key("Enter");
  await key("ArrowDown");
  await key("Enter");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(field());
  expect(field().textContent).toBe("Bastion prodalice@bastion.exemple.fr");
  expect(hint()!.textContent).toBe("Hold ouvre d’abord le bastion, puis le serveur à travers lui. Le terminal (Ctrl Alt T) aussi.");
});

test("a bastion chosen is sent as its id; « Aucun bastion » takes the key out", async () => {
  await shown();
  await click(field());
  await click(entries()[1]!);
  await click(button("Appliquer"));
  expect(last("connectionApply")![2]).toMatchObject({ bastion: "b1" });
  await click(field());
  await click(entries()[0]!);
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
    await click(screen.getByText("srv-rapports"));
    const password = () => screen.getByLabelText<HTMLInputElement>("Mot de passe");
    const kept = () => [password().placeholder, screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }).getAttribute("aria-checked")];
    const pick = async (i: number) => {
      await click(field());
      await click(entries()[i]!);
    };
    const [dots, none] = [
      ["••••••••••", "true"],
      ["", "false"],
    ];
    expect(kept()).toEqual(dots);
    await pick(2);
    expect(kept()).toEqual(none);
    await pick(1);
    expect(kept()).toEqual(dots);
    // « Aucun bastion » is another way too
    await pick(0);
    expect(kept()).toEqual(none);
    // the address changed as well: back to one of the two is not back to the way as saved
    await type("Adresse", "sftp://alice@srv-rapports.exemple.lan/");
    await pick(1);
    expect(kept()).toEqual(none);
    await type("Adresse", "sftp://deploy@srv-rapports.exemple.lan/");
    expect(kept()).toEqual(dots);
    // a bastion just added is another one
    await openAdd();
    await click(button("Ajouter", adding()));
    expect(kept()).toEqual(none);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).toMatchObject({ bastion: "b3", remember: false });
  } finally {
    forms.c2 = sftp("c2", "srv-rapports", "srv-rapports.exemple.lan", { bastion: "b1" });
  }
});

test("the jump of ~/.ssh/config: « Selon ~/.ssh/config » in place of « Aucun bastion », and its sentence", async () => {
  rust.route = (form) => Promise.resolve({ ...straight, jump: form.bastion ? null : "rebond.exemple.fr" });
  await shown();
  expect(field().textContent).toBe("Selon ~/.ssh/configrebond.exemple.fr");
  expect(hint()!.textContent).toBe(
    "Votre fichier ~/.ssh/config fait déjà passer « srv-interne.exemple.lan » par rebond.exemple.fr (ProxyJump). Hold fait pareil, sans rien régler ici.",
  );
  await click(field());
  expect(entries()[0]!.textContent).toBe("✓Selon ~/.ssh/configrebond.exemple.fr");
  await click(entries()[1]!);
  // (a bastion of Hold's wins; the menu still says what is there without it)
  expect(field().textContent).toContain("Bastion prod");
  await click(field());
  expect(entries()[0]!.textContent).toBe("Selon ~/.ssh/configrebond.exemple.fr");
});

test("the jump is in the menu of a connection opened with a bastion chosen", async () => {
  rust.route = (form) => Promise.resolve({ ...straight, jump: form.bastion ? null : "rebond.exemple.fr" });
  await shown();
  await click(screen.getByText("srv-rapports"));
  expect(field().textContent).toContain("Bastion prod");
  await click(field());
  expect(entries()[0]!.textContent).toBe("Selon ~/.ssh/configrebond.exemple.fr");
});

test("a bastion gone from the list: « Bastion introuvable » and Rust's line, in refusal", async () => {
  const line = "Le bastion de srv-rapports n'existe plus : choisissez-en un autre dans la connexion.";
  rust.route = (form) => Promise.resolve({ ...straight, line: form.bastion === "b1" ? line : null });
  await shown({ bastions: [] });
  await click(screen.getByText("srv-rapports"));
  expect(field().textContent).toBe("Bastion introuvable");
  expect(field().hasAttribute("data-refused")).toBe(true);
  expect(hint()!.textContent).toBe(line);
  expect(hint()!.hasAttribute("data-refused")).toBe(true);
  expect(accessible(field())).toEqual({ name: "Passer par Bastion introuvable", description: line });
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
  expect(field().textContent).toContain("rebond.exemple.fr");
  rust.route = () => Promise.reject(new Error("gone"));
  await type("Adresse", "sftp://deploy@autre");
  await act(async () => void vi.advanceTimersByTime(300));
  expect(field().textContent).toBe("Aucun bastion");
  expect(hint()!.textContent).toBe("Pour un serveur qui ne se joint pas directement.");
  cleanup();
  await shown({ bastions: [] });
  await click(screen.getByText("srv-rapports"));
  expect(field().textContent).toBe("Bastion introuvable");
  log.mockRestore();
});

test("« Passer par » is named with its value, its sentence as its description", async () => {
  await shown();
  expect(accessible(field())).toEqual({ name: "Passer par Aucun bastion", description: "Pour un serveur qui ne se joint pas directement." });
  await click(screen.getByText("srv-rapports"));
  expect(accessible(field()).name).toBe("Passer par Bastion prod alice@bastion.exemple.fr");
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
  expect(field().textContent).toBe("Selon ~/.ssh/confignouveau.exemple.fr");
  // (Nom says nothing of the way)
  await type("Nom", "labo");
  await act(async () => void vi.advanceTimersByTime(1000));
  expect(answers).toHaveLength(2);
});

test("a connection or a bastion a program reaches says which; a line that does not read is said in its place", async () => {
  rust.route = (form) => Promise.resolve(form.bastion ? straight : { ...straight, program: "connect.exe" });
  const by = "Passe par connect.exe, selon ~/.ssh/config.";
  await shown();
  expect(accessible(field())).toEqual({ name: "Passer par Aucun bastion", description: by });

  vi.useFakeTimers();
  const unread = "Le ProxyCommand de tube dans ~/.ssh/config n'est pas lisible.";
  rust.reached = ({ address }) =>
    address === "b-prod" ? { ...straight, program: "connect.exe" } : address === "tube" ? { ...straight, line: unread } : straight;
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

test("no « Passer par » for SMB", async () => {
  await shown();
  expect(field()).toBeTruthy();
  for (const name of ["nas"]) {
    await click(screen.getByText(name));
    expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", name);
    expect(screen.queryByRole("button", { name: /^Passer par/ })).toBeNull();
  }
});

test("S3: the bastion chosen is sent, no word of the terminal, and the secret key stays kept", async () => {
  const before = forms.c6!;
  forms.c6 = { ...before, access: "keys", accessKeyId: "EXEMPLE", keeps: { secretKey: true, password: false, passphrase: false } };
  try {
    await shown();
    await click(screen.getByText("photos"));
    const kept = () => [
      screen.getByLabelText<HTMLInputElement>("Clé secrète").placeholder,
      screen.getByRole("checkbox", { name: /Retenir la clé secrète/ }).getAttribute("aria-checked"),
    ];
    const dots = kept();
    expect(dots).toEqual(["••••••••••", "true"]);
    await click(field());
    await click(entries()[1]!);
    expect(hint()!.textContent).toBe("Hold ouvre d’abord le bastion, puis le serveur à travers lui.");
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
    await click(screen.getByText("ftp"));
    const mode = (name: string) => screen.getByRole<HTMLButtonElement>("radio", { name });
    const state = () => [mode("Passif").getAttribute("aria-checked"), mode("Actif").disabled];
    const retained = () => screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }).getAttribute("aria-checked");
    expect([state(), retained()]).toEqual([["false", false], "true"]);
    await click(field());
    await click(entries()[1]!);
    expect([state(), retained()]).toEqual([["true", true], "false"]);
    expect(screen.queryByRole("radio", { name: "Celui du PC" })).toBeNull();
    await click(field());
    await click(entries()[0]!);
    expect([state(), retained()]).toEqual([["true", false], "true"]);
    await click(mode("Celui du PC"));
    expect([state(), retained()]).toEqual([["true", true], "true"]);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).toMatchObject({ proxy: true, passive: true });
    expect(last("connectionApply")![2]).not.toHaveProperty("bastion");
    await click(screen.getAllByRole("radio", { name: "Aucun" }).at(-1)!);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).not.toHaveProperty("proxy");
    await click(field());
    await click(entries()[1]!);
    await click(button("Appliquer"));
    expect(last("connectionApply")![2]).toMatchObject({ kind: "ftp", bastion: "b1", passive: true, remember: false });
  } finally {
    forms.c5 = before;
  }
});

test("the list says « SFTP · par Bastion prod »", async () => {
  await shown();
  const kind = (name: string) => screen.getByText(name).nextElementSibling!.textContent;
  expect(kind("srv-interne")).toBe("SFTP");
  expect(kind("srv-rapports")).toBe("SFTP · par Bastion prod");
});

// ---- « Ajouter un bastion » ----

test("added from the field: the connection's draft stays, the bastion is chosen; « Annuler » leaves it in the list", async () => {
  const { now } = await shown();
  await type("Nom", "srv-interne 2");
  await type("Adresse", "sftp://deploy@autre.exemple.lan");
  await openAdd();
  expect(screen.getByText("Il restera dans la liste, pour vos autres connexions.")).toBeTruthy();
  expect(document.activeElement).toBe(within(adding()).getByLabelText("Nom"));
  await type("Nom", "Bastion client", adding());
  await type("Adresse", "alice@203.0.113.20", adding());
  await click(button("Ajouter", adding()));
  expect(last("create")).toEqual(["create", { name: "Bastion client", address: "alice@203.0.113.20", auth: "agent", key: "", remember: true }, null]);
  const three = [...view.bastions, { id: "b3", name: "Bastion client", address: "alice@203.0.113.20", usedBy: [] }];
  await now({ bastions: three });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(field());
  expect(field().textContent).toBe("Bastion clientalice@203.0.113.20");
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-interne 2");
  expect(screen.getByLabelText("Adresse")).toHaveProperty("value", "sftp://deploy@autre.exemple.lan");
  await click(button("Annuler"));
  expect(field().textContent).toBe("Aucun bastion");
  expect(names()).not.toContain("delete");
  expect(within(bastions()!).getAllByRole("option")).toHaveLength(3);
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
  await shown();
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
  await shown();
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
  const { now, closed } = await shown();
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
  expect(document.activeElement).toBe(field());
});

test("the key trusted, then the secret: it leaves the view as it is sent", async () => {
  const { now } = await shown();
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
  const { now } = await shown();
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
  await shown();
  await openAdd();
  await click(button("Tester", adding()));
  calls.length = 0;
  await click(button("Ajouter", adding()));
  expect(names().filter((n) => n === "create" || n === "clear")).toEqual(["create", "clear"]);
});

test("Tab stays in the window, and what is typed in it is not the connection's", async () => {
  await shown();
  await openAdd();
  button("Ajouter", adding()).focus();
  await key("Tab");
  expect(document.activeElement).toBe(within(adding()).getByLabelText("Nom"));
  await act(async () => void fireEvent.keyDown(document.activeElement!, { key: "Tab", shiftKey: true }));
  expect(document.activeElement).toBe(button("Ajouter", adding()));
});

// ---- the section ----

test("the title folds and unfolds, by a click, Entrée and Espace being a button's", async () => {
  const { now } = await shown();
  expect(fold().tagName).toBe("BUTTON");
  expect(fold().getAttribute("aria-expanded")).toBe("true");
  expect(fold().textContent).toBe("Bastions");
  expect(within(bastions()!).getAllByRole("option")).toHaveLength(2);
  await click(fold());
  expect(last("settings")).toEqual(["settings", { key: "bastionsFolded", value: true }]);
  await now({ bastionsFolded: true });
  expect(fold().getAttribute("aria-expanded")).toBe("false");
  expect(fold().textContent).toBe("Bastions2");
  expect(bastions()).toBeNull();
  expect(button("Ajouter…")).toBeTruthy();
  await click(fold());
  expect(last("settings")).toEqual(["settings", { key: "bastionsFolded", value: false }]);
});

test("« Gérer les bastions… » unfolds the section and opens the bastion chosen, else the first", async () => {
  await shown({ bastionsFolded: true });
  await click(field());
  await click(screen.getByRole("menuitem", { name: "Gérer les bastions…" }));
  expect(last("settings")).toEqual(["settings", { key: "bastionsFolded", value: false }]);
  expect(last("bastionForm")).toEqual(["bastionForm", "b1"]);
  await click(screen.getByText("srv-interne"));
  await click(field());
  await click(entries()[2]!);
  await click(field());
  await click(screen.getByRole("menuitem", { name: "Gérer les bastions…" }));
  // (the connection changed is asked about first)
  await click(button("Abandonner"));
  expect(last("bastionForm")).toEqual(["bastionForm", "b2"]);
});

test("no bastion: « Aucun bastion » and « Ajouter… », which opens the new one at right", async () => {
  const { now } = await shown({ bastions: [], bastionsFolded: true });
  expect(fold().textContent).toBe("Bastions0");
  await now({ bastionsFolded: false });
  expect(document.querySelector(".hold-bast .hold-conn-none")!.textContent).toBe("Aucun bastion");
  await click(button("Ajouter…"));
  bastionForms.b3 = { ...bastionForms.b2!, id: "b3", name: "Bastion client" };
  await click(button("Ajouter", adding()));
  // (shown before the snapshot has it)
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion client");
  await now({ bastions: [{ id: "b3", name: "Bastion client", address: "alice@203.0.113.20", usedBy: [] }] });
  expect(within(bastions()!).getByRole("option").getAttribute("aria-selected")).toBe("true");
  delete bastionForms.b3;
});

test("the list by its keys: ↑ ↓ from a row to the next, Entrée opens it", async () => {
  await shown();
  const rows = () => within(bastions()!).getAllByRole("option");
  rows()[0]!.focus();
  await key("Enter");
  expect(rows()[0]!.getAttribute("aria-selected")).toBe("true");
  await key("ArrowDown");
  expect(document.activeElement).toBe(rows()[1]);
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion test");
  await key("ArrowUp");
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion prod");
  // and back to a connection, by its own list
  screen.getByText("srv-interne").closest<HTMLElement>("[role=option]")!.focus();
  await key("Enter");
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-interne");
});

// ---- a bastion at right ----

test("a bastion's form: its fields, the host's key, « Utilisé par » and its links", async () => {
  rust.hostKey = { key: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o", help: "Lue dans C:\\Users\\Alice\\.ssh\\known_hosts." };
  await shown();
  await click(screen.getByText("Bastion test"));
  expect(document.querySelector(".hold-bast-used")!.textContent).toBe("Aucune connexion");
  await click(within(bastions()!).getByText("Bastion prod"));
  expect(screen.getByLabelText("Adresse")).toHaveProperty("value", "alice@bastion.exemple.fr");
  expect(screen.getByText("Utilisateur, hôte et port (22 par défaut). Un nom de ~/.ssh/config marche aussi.")).toBeTruthy();
  expect(screen.getByLabelText("Empreinte de l’hôte")).toHaveProperty("value", rust.hostKey.key);
  expect(screen.getByText(rust.hostKey.help)).toBeTruthy();
  expect(status()).toBe("Pas encore testé.");
  expect(button("Appliquer")).toHaveProperty("disabled", true);
  // (another address: the key shown was not its own)
  await type("Adresse", "alice@203.0.113.9");
  expect(screen.getByLabelText("Empreinte de l’hôte")).toHaveProperty("value", "Pas encore vérifiée");
  await click(button("Annuler"));
  expect(names().at(-1)).toBe("clear");
  await click(button("srv-rapports"));
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-rapports");
});

test("a bastion changed and left asks: Appliquer, Abandonner, Rester", async () => {
  await shown();
  await click(screen.getByText("Bastion test"));
  await type("Nom", "Bastion essai");
  await click(screen.getByText("srv-interne"));
  const ask = screen.getByRole("dialog", { name: "Les changements de Bastion test ne sont pas appliqués." });
  await click(button("Rester", ask));
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "Bastion essai");
  await key("Escape", screen.getByLabelText("Nom"));
  await click(button("Rester"));
  await click(screen.getByText("srv-interne"));
  await click(button("Appliquer", screen.getByRole("dialog")));
  expect(last("apply")).toEqual([
    "apply",
    "b2",
    { id: "b2", name: "Bastion essai", address: "alice@198.51.100.7:2222", auth: "password", key: "", remember: true },
    null,
  ]);
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-interne");
});

test("« Appliquer »: Rust's line, the secret typed gone from the view, the key read again", async () => {
  await shown();
  await click(screen.getByText("Bastion test"));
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
  await shown();
  await click(screen.getByText("Bastion test"));
  await type("Adresse", " alice@203.0.113.9:22");
  const before = bastionForms.b2!;
  bastionForms.b2 = { ...before, address: "alice@203.0.113.9" };
  await click(button("Appliquer"));
  bastionForms.b2 = before;
  expect(screen.getByLabelText("Adresse")).toHaveProperty("value", "alice@203.0.113.9");
  expect(button("Appliquer")).toHaveProperty("disabled", true);
});

test("a test of the bastion at right that ends reads its key again; the question is over the form", async () => {
  const { now, closed } = await shown();
  await click(screen.getByText("Bastion test"));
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

test("« Rester » under « Ajouter un bastion »: the question is above it and has the keyboard, which goes back to it", async () => {
  const { guard, closed } = await shown();
  await type("Nom", "srv-interne 2");
  await openAdd();
  const typed = within(adding()).getByLabelText("Nom");
  const left = vi.fn();
  await act(async () => void guard.current!(left));
  const ask = () => screen.queryByRole("dialog", { name: "Les changements de srv-interne ne sont pas appliqués." });
  const above = (a: Element, b: Element) => Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_PRECEDING);
  expect(above(ask()!, adding())).toBe(true);
  expect(document.activeElement).toBe(button("Rester", ask()!));
  // (nothing under it takes the keyboard, and Tab stays inside)
  await act(async () => typed.focus());
  expect(document.activeElement).toBe(button("Rester", ask()!));
  await key("Tab");
  expect(document.activeElement).toBe(button("Appliquer", ask()!));
  await key("Escape");
  expect(ask()).toBeNull();
  expect(document.activeElement).toBe(typed);
  // « Abandonner » goes on, the window closed with the form
  await act(async () => void guard.current!(left));
  await click(button("Abandonner", ask()!));
  expect(left).toHaveBeenCalledOnce();
  expect(closed).not.toHaveBeenCalled();
});

test("« Rester » above the test's question gives it the keyboard, even one that came meanwhile", async () => {
  const { guard, now } = await shown();
  await type("Nom", "srv-interne 2");
  await openAdd();
  await click(button("Tester", adding()));
  await act(async () => void guard.current!(() => {}));
  const rester = () => screen.getByRole("button", { name: "Rester" });
  expect(document.activeElement).toBe(rester());
  await now({ bastionTrial: asks(hostNew) });
  expect(document.activeElement).toBe(rester());
  await click(rester());
  const question = screen.getByRole("dialog", { name: hostNew.title });
  expect(document.activeElement).toBe(button("Faire confiance et continuer", question));
  // and one already there keeps its own place
  await act(async () => button("Annuler", question).focus());
  await act(async () => void guard.current!(() => {}));
  await click(rester());
  expect(document.activeElement).toBe(button("Annuler", question));
});

test("« Ajouter… » of the section lets go of the test under way at right", async () => {
  const { now } = await shown();
  await click(screen.getByText("Bastion test"));
  await click(button("Tester"));
  await now({ bastionTrial: { trial: busy, question: null } });
  calls.length = 0;
  await click(button("Ajouter…"));
  expect(names()).toEqual(["clear"]);
  await click(button("Annuler", adding()));
  // (the snapshot still has it for a moment: not shown as this form's)
  expect(status()).toBe("Test annulé.");
});

test("a bastion left for another row lets its test go", async () => {
  const { now } = await shown();
  await click(screen.getByText("Bastion test"));
  await click(button("Tester"));
  await now({ bastionTrial: reached });
  calls.length = 0;
  await click(screen.getByText("Bastion prod", { selector: ".hold-bast *" }));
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
  await shown();
  await click(screen.getByText("Bastion test"));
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
  await shown();
  await click(screen.getByText("Bastion test"));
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
  await click(screen.getByText("srv-rapports"));
  await click(button("Abandonner"));
  await act(async () => answer());
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-rapports");
});

test("« Gérer les bastions… » without any: the keyboard on « Ajouter… »", async () => {
  await shown({ bastions: [] });
  await click(field());
  await click(screen.getByRole("menuitem", { name: "Gérer les bastions…" }));
  expect(document.activeElement).toBe(button("Ajouter…"));
});

test("a link of « Utilisé par » puts the keyboard on the connection's row, its folded group open", async () => {
  await shown({ groups: ["Travail"], list: view.list.map((c) => (c.id === "c2" ? { ...c, group: "Travail" } : c)) });
  await click(screen.getByText("Travail"));
  expect(screen.queryByText("srv-rapports")).toBeNull();
  await click(screen.getByText("Bastion prod"));
  await click(button("srv-rapports"));
  expect(document.activeElement).toBe(screen.getByText("srv-rapports").closest("[role=option]"));
});

test("a bastion used by one connection: the sentence is singular", async () => {
  rust.question = { kind: "used", names: ["srv-rapports"] };
  await shown();
  await click(screen.getByText("Bastion prod", { selector: ".hold-bast *" }));
  await click(button("Supprimer…"));
  expect(screen.getByRole("alertdialog").textContent).toContain(
    "Cette connexion passe par lui : srv-rapports. Choisissez-lui un autre bastion, ou aucun, avant de le supprimer.",
  );
});

test("a bastion used is not deleted: the names of its connections, and « Fermer »", async () => {
  rust.question = { kind: "used", names: ["srv-rapports", "labo"] };
  await shown();
  await click(screen.getByText("Bastion prod", { selector: ".hold-bast *" }));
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
  await shown();
  await click(screen.getByText("Bastion test"));
  await click(button("Supprimer…"));
  const box = () => screen.getByRole("alertdialog", { name: "Supprimer « Bastion test » ?" });
  expect(box().textContent).toContain("Aucune connexion ne passe par lui.");
  expect(document.activeElement).toBe(button("Annuler", box()));
  await key("Escape");
  expect(names()).not.toContain("delete");
  await click(button("Supprimer…"));
  await click(button("Supprimer", box()));
  expect(last("delete")).toEqual(["delete", "b2"]);
  expect(screen.getByLabelText("Nom")).toHaveProperty("value", "srv-interne");
  expect(document.activeElement).toBe(screen.getByText("srv-interne").closest("[role=option]"));
});
