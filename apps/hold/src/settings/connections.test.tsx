// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ConnectionsView, FormAnswer, RemoteKind, SettingsGo } from "../lib/snapshot";

const calls: [string, ...unknown[]][] = [];
/** What « Créer » or « Appliquer » answers. */
const answer: { next: FormAnswer } = { next: { id: null, line: "Appliqué.", refusals: [], gone: false } };
const forms: Record<string, Record<string, unknown>> = {
  c1: {
    id: "c1",
    name: "photos (nas)",
    kind: "smb",
    group: "Perso",
    remember: true,
    share: "\\\\nas\\photos",
    account: "other",
    user: "NAS\\jdupont",
    letter: null,
  },
  c2: { id: "c2", name: "depot", kind: "smb", group: null, remember: true, share: "\\\\srv\\depot", account: "windows", user: "", letter: null },
};
/** What « Dupliquer » answers: the copy's id. */
const duplicated: { id: string | null } = { id: null };
/** The account Windows keeps for a share's server, by share. */
const keptBy: Record<string, string> = {};
/** What « Parcourir… » picks. */
const picked: { path: string | null } = { path: null };
const s3Profiles: { list: (string | { name: string; region: string | null })[]; region: (bucket: string) => Promise<string | null> } = {
  list: ["default", "perso"],
  region: () => Promise.reject(new Error("no command s3_bucket_region")),
};
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.resolve(picked.path) }));
vi.mock("../lib/ipc", () => ({
  intents: {
    connectionForm: (id: string) => Promise.resolve(forms[id] ?? null),
    s3Profiles: () => Promise.resolve(s3Profiles.list),
    s3BucketRegion: (bucket: string) => (calls.push(["bucketRegion", bucket]), s3Profiles.region(bucket)),
    connectionCreate: (form: unknown, password: unknown, forget: unknown) => (
      calls.push(["create", form, password, forget]),
      Promise.resolve({ ...answer.next, id: "c9" })
    ),
    connectionApply: (id: string, form: unknown, password: unknown, forget: unknown) => (
      calls.push(["apply", id, form, password, forget]),
      Promise.resolve(answer.next)
    ),
    connectionRoute: () => Promise.resolve({ jump: null, line: null }),
    connectionServerKept: (form: { share?: string }) => Promise.resolve(keptBy[form.share ?? ""] ?? null),
    connectionDuplicate: (id: string) => (calls.push(["duplicate", id]), Promise.resolve(duplicated.id)),
    connectionMove: (id: string, by: number) => (calls.push(["move", id, by]), Promise.resolve()),
    connectionPlace: (...a: unknown[]) => (calls.push(["place", ...a]), Promise.resolve()),
    connectionFolderCreate: (parent: string | null) => (calls.push(["folderCreate", parent]), Promise.resolve("Nouveau dossier")),
    connectionFolderRename: (path: string, name: string) => (
      calls.push(["folderRename", path, name]),
      name.trim() === "" ? Promise.reject("Indiquez un nom.") : Promise.resolve(name)
    ),
    connectionFolderRemove: (path: string) => (calls.push(["folderRemove", path]), Promise.resolve()),
    connectionTest: (form: unknown, password: unknown) => (calls.push(["test", form, password]), Promise.resolve()),
    connectionTestClear: () => (calls.push(["testClear"]), Promise.resolve()),
    connectionDeleteQuestion: () => Promise.resolve("Supprimer photos (nas) ?"),
    connectionDeleteForget: () => Promise.resolve("Oublier aussi le mot de passe de nas retenu par Windows"),
    connectionDelete: (id: string, forget: boolean) => (calls.push(["delete", id, forget]), Promise.resolve()),
    settingsWent: (seq: number) => (calls.push(["went", seq]), Promise.resolve()),
  },
}));

const { ftpCompose, ftpName, ftpParse, portRefusal, PORT_REFUSAL, sftpName, sftpCompose, sftpParse, smbName } = await import("./connectionDraft");
const { ConnectionsSection, chooseText, cardsOf } = await import("./connections");
const { intents } = await import("../lib/ipc");

const connections: ConnectionsView = {
  list: [
    {
      id: "c2",
      name: "depot",
      kind: "smb",
      group: null,
      address: "\\\\srv\\depot",
      letter: null,
      inDrives: false,
      ftps: false,
      via: null,
    },
    {
      id: "c1",
      name: "photos (nas)",
      kind: "smb",
      group: "Perso",
      address: "\\\\nas\\photos · NAS\\jdupont",
      letter: null,
      inDrives: false,
      ftps: false,
      via: null,
    },
  ],
  groups: ["Travail", "Perso"],
  sessions: [],
  trial: null,
  bastions: [],
  bastionsFolded: false,
  bastionTrial: null,
};

/**
 * Renders the section.
 * @param more - `go`, `openIn`.
 * @returns What the test reads.
 */
async function shown(more: Props = {}) {
  const guard = { current: null };
  const back = { current: null };
  const element = (props: Props) => (
    <ConnectionsSection
      connections={props.view ?? connections}
      offered={props.offered ?? ["smb"]}
      go={props.go ?? null}
      locked={props.locked ?? false}
      openIn={props.openIn ?? null}
      guard={guard}
      back={back}
    />
  );
  const view = render(element(more));
  await act(async () => {});
  /** Renders it again with other props, as a new snapshot does. */
  const again = async (props: Props) => {
    view.rerender(element(props));
    await act(async () => {});
  };
  return { ...view, guard, back, again };
}
type Props = { go?: SettingsGo | null; openIn?: ((id: string) => void) | null; view?: ConnectionsView; offered?: RemoteKind[]; locked?: boolean };

/** The row of a connection in the list. */
const row = (name: string) => screen.getByText(name, { selector: ".hold-conn-name" }).closest<HTMLElement>(".hold-conn-row")!;
/** The rows on screen, by their names. */
const rows = () => [...document.querySelectorAll(".hold-conn-row .hold-conn-name")].map((n) => n.textContent);
/** Opens a connection's page from the list. */
const open = (name: string) => act(async () => void fireEvent.click(row(name)));
/** « ‹ Connexions ». */
const back = () => act(async () => void fireEvent.click(screen.getByRole("button", { name: "Connexions" })));
const nameField = () => screen.queryByRole<HTMLInputElement>("textbox", { name: "Nom" });
const filterField = () => screen.getByRole<HTMLInputElement>("searchbox", { name: "Filtrer" });

beforeEach(() => {
  calls.length = 0;
  answer.next = { id: null, line: "Appliqué.", refusals: [], gone: false };
  duplicated.id = null;
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

test("the name proposed from the share (design-ux 5)", () => {
  expect(smbName("\\\\nas\\photos")).toBe("photos (nas)");
  expect(smbName("\\\\nas")).toBe("nas");
  expect(smbName("\\\\nas\\")).toBe("nas");
  expect(smbName("nas")).toBe("");
});

test("only the kinds offered have a card, numbered 1 to n; the bottom line follows (design-ux, bac8530d)", () => {
  expect(cardsOf(["smb"]).map((c) => [c.key, c.name])).toEqual([["1", "Partage SMB"]]);
  expect(cardsOf(["sftp", "smb"]).map((c) => [c.key, c.name])).toEqual([
    ["1", "Partage SMB"],
    ["2", "SFTP"],
  ]);
  expect(chooseText(1)).toBe("Choisissez un type : 1 ou un clic.");
  expect(chooseText(2)).toBe("Choisissez un type : 1 ou 2, ou un clic.");
  expect(chooseText(3)).toBe("Choisissez un type : 1, 2 ou 3, ou un clic.");
  expect(chooseText(4)).toBe("Choisissez un type : 1, 2, 3 ou 4, ou un clic.");
});

/** The snapshot of `connections` with these ones instead: `[id, name, folder, via]`. */
const listed = (list: [string, string, string | null, (string | null)?][], groups: string[], bastions: ConnectionsView["bastions"] = []) => ({
  ...connections,
  list: list.map(([id, name, group, via = null]) => ({ ...connections.list[0]!, id, name, group, address: `\\\\${name}`, via })),
  groups,
  bastions,
});

test("the section opens on the list, without a form: those without a folder first, then a block for each folder, empty ones too", async () => {
  await shown();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Connexions");
  expect(rows()).toEqual(["depot", "photos (nas)"]);
  expect([...document.querySelectorAll(".hold-conn-folder")].map((c) => c.textContent)).toEqual(["Travail0", "Perso1"]);
  expect(screen.getByText("Dossier vide. Glissez-y une connexion.")).toBeTruthy();
  expect(nameField()).toBeNull();
  expect(screen.queryByRole("button", { name: "Appliquer" })).toBeNull();
});

test("a folder's title is its whole path; one that only holds folders has no block", async () => {
  await shown({ view: listed([["a", "api", "Travail/Prod"]], ["Travail", "Travail/Prod"]) });
  expect([...document.querySelectorAll(".hold-conn-folder")].map((c) => c.textContent)).toEqual(["Travail / Prod1"]);
});

test("a click on a row opens its page: its name as the title, Dupliquer, Supprimer…, nothing to apply", async () => {
  await shown();
  await open("depot");
  expect(screen.getByRole("group", { name: "depot" }).contains(nameField())).toBe(true);
  expect(nameField()!.value).toBe("depot");
  expect(screen.getByRole("button", { name: "Dupliquer" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", true);
  // the list has given way, and the keyboard is in the page
  expect(rows()).toEqual([]);
  expect(document.activeElement).toBe(screen.getByRole("group", { name: "depot" }));
});

test("the list by its keys: one tab stop, ↑ ↓ go from a row to the next without opening, Entrée opens", async () => {
  await shown();
  const stops = () => [...document.querySelectorAll<HTMLElement>(".hold-conn-row")].filter((r) => r.tabIndex === 0).map((r) => r.dataset.id);
  expect(stops()).toEqual(["c2"]);
  act(() => row("depot").focus());
  await act(async () => void fireEvent.keyDown(row("depot"), { key: "ArrowDown" }));
  expect(document.activeElement).toBe(row("photos (nas)"));
  expect(stops()).toEqual(["c1"]);
  expect(nameField()).toBeNull();
  await act(async () => void fireEvent.keyDown(row("photos (nas)"), { key: "ArrowUp" }));
  expect(document.activeElement).toBe(row("depot"));
  await act(async () => void fireEvent.keyDown(row("depot"), { key: "Enter" }));
  expect(nameField()!.value).toBe("depot");
});

test("« ‹ Connexions » comes back to the same filter, the same folds, the keyboard on the row left", async () => {
  const view = listed(
    [
      ["c2", "depot", null],
      ["c1", "photos (nas)", "Perso"],
      ["c3", "vps", "Travail"],
    ],
    ["Travail", "Perso"],
  );
  await shown({ view });
  fireEvent.click(screen.getByText("Travail"));
  await open("photos (nas)");
  await back();
  expect(rows()).toEqual(["depot", "photos (nas)"]);
  expect(document.activeElement).toBe(row("photos (nas)"));
  fireEvent.change(filterField(), { target: { value: "depot" } });
  await open("depot");
  await back();
  expect(filterField().value).toBe("depot");
  expect(document.activeElement).toBe(row("depot"));
});

test("back from a page opened under the filter, the folder folded before stays folded", async () => {
  await shown({ view: listed([["c2", "api", "Prod"]], ["Prod"]) });
  fireEvent.click(screen.getByText("Prod"));
  for (const leave of ["Connexions", "Annuler"]) {
    fireEvent.change(filterField(), { target: { value: "prod" } });
    await open("api");
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: leave })));
    expect(document.activeElement).toBe(row("api"));
    fireEvent.change(filterField(), { target: { value: "" } });
    expect(rows()).toEqual([]);
  }
});

/** `api`'s page, changed and left by « Appliquer » in the question; `before` acts on the list; `after`, the
 * snapshot then, comes before the answer or `late`. */
async function appliedAndLeft(view: ConnectionsView, before: () => void, after: ConnectionsView, late: boolean) {
  forms.a = { ...forms.c2, id: "a", name: "api", group: "Perso" };
  const { again } = await shown({ view });
  before();
  await open("api");
  fireEvent.change(nameField()!, { target: { value: "neuf" } });
  await back();
  let answered: (a: FormAnswer) => void = () => {};
  answer.next = new Promise<FormAnswer>((r) => (answered = r)) as never;
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Appliquer" }));
  if (!late) await again({ view: after });
  await act(async () => answered({ id: null, line: "Appliqué.", refusals: [], gone: false }));
  if (late) await again({ view: after });
  delete forms.a;
  return again;
}

test.each([false, true])(
  "applied in the question, now in a folded folder: that one unfolds, no other (snapshot after the answer: %s)",
  async (late) => {
    const others: Parameters<typeof listed>[0] = [
      ["t", "outil", "Travail"],
      ["p", "vps", "Travail/Prod"],
    ];
    const groups = ["Travail", "Travail/Prod", "Perso"];
    const after = listed([...others, ["a", "neuf", "Travail/Prod"]], groups);
    const again = await appliedAndLeft(
      listed([...others, ["a", "api", "Perso"]], groups),
      () => {
        fireEvent.click(screen.getByRole("button", { name: "Travail" }));
        fireEvent.click(screen.getByRole("button", { name: "Travail / Prod" }));
      },
      after,
      late,
    );
    expect(document.activeElement).toBe(row("neuf"));
    // (a folder's fold hides its own block only: « Travail », above, hides nothing of it and stays folded)
    expect(rows()).toEqual(["vps", "neuf"]);
    // folded again by hand, it stays so
    fireEvent.click(screen.getByRole("button", { name: "Travail / Prod" }));
    await again({ view: { ...after } });
    expect(rows()).toEqual([]);
  },
);

test.each([false, true])("applied in the question, the filter finds it no more: the filter stays, with the keyboard (late: %s)", async (late) => {
  const after = listed([["a", "neuf", "Perso"]], ["Perso"]);
  await appliedAndLeft(listed([["a", "api", "Perso"]], ["Perso"]), () => fireEvent.change(filterField(), { target: { value: "api" } }), after, late);
  expect(filterField().value).toBe("api");
  expect(rows()).toEqual([]);
  expect(document.activeElement).toBe(filterField());
});

test("settings.json does not read: « Annuler » on the type's step gives the keyboard to the tab", async () => {
  const { again } = await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  await again({ locked: true });
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Annuler" })));
  expect(document.activeElement).toBe(screen.getByRole("tab", { name: "Connexions · 2" }));
});

test("what is typed while « Appliquer » is not answered stays, the password too", async () => {
  await shown();
  await open("photos (nas)");
  const password = () => screen.getByLabelText<HTMLInputElement>("Mot de passe");
  fireEvent.change(password(), { target: { value: "un" } });
  let answered: (a: FormAnswer) => void = () => {};
  answer.next = new Promise<FormAnswer>((r) => (answered = r)) as never;
  fireEvent.click(screen.getByRole("button", { name: "Appliquer" }));
  fireEvent.change(password(), { target: { value: "deux" } });
  fireEvent.change(nameField()!, { target: { value: "vacances" } });
  await act(async () => answered({ id: null, line: "Appliqué.", refusals: [], gone: false }));
  expect(password().value).toBe("deux");
  expect(nameField()!.value).toBe("vacances");
  expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", false);
});

test("what is typed while « Créer » is not answered stays, to apply to the new connection", async () => {
  const { again } = await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.click(screen.getByRole("radio"));
  fireEvent.click(screen.getByRole("radio", { name: "Un autre compte" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "\\\\nas\\films" } });
  const password = () => screen.getByLabelText<HTMLInputElement>("Mot de passe");
  fireEvent.change(password(), { target: { value: "un" } });
  let answered: (a: FormAnswer) => void = () => {};
  const { intents } = await import("../lib/ipc");
  vi.spyOn(intents, "connectionCreate").mockReturnValue(new Promise<FormAnswer>((r) => (answered = r)));
  fireEvent.click(screen.getByRole("button", { name: "Créer" }));
  act(() => nameField()!.focus());
  fireEvent.change(nameField()!, { target: { value: "cinéma" } });
  fireEvent.change(password(), { target: { value: "deux" } });
  forms.c9 = { ...forms.c1, id: "c9", name: "films (nas)", group: null, share: "\\\\nas\\films", user: "NAS\\rust" };
  await act(async () => answered({ id: "c9", line: "Créé.", refusals: [], gone: false }));
  await again({ view: listed([["c9", "films (nas)", null]], []) });
  expect(nameField()!.value).toBe("cinéma");
  expect(password().value).toBe("deux");
  // (the rest is as Rust saved it, and the keyboard is still in « Nom »)
  expect(screen.getByRole("textbox", { name: "Utilisateur" })).toHaveProperty("value", "NAS\\rust");
  expect(document.activeElement).toBe(nameField());
  expect(screen.getByRole("status").textContent).toBe("Créé.");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
  expect(calls.find((c) => c[0] === "apply")).toMatchObject(["apply", "c9", { name: "cinéma" }, "deux", false]);
  delete forms.c9;
});

test("the list comes back scrolled where it was", async () => {
  await shown();
  const box = () => document.querySelector<HTMLElement>(".hold-conn-scroll")!;
  box().scrollTop = 120;
  await open("depot");
  expect(box().scrollTop).toBe(0);
  await back();
  expect(box().scrollTop).toBe(120);
});

test("« ‹ Connexions » on a page changed asks; « Rester » leaves the page and its fields", async () => {
  await shown();
  await open("photos (nas)");
  fireEvent.change(nameField()!, { target: { value: "vacances" } });
  await back();
  const dialog = screen.getByRole("dialog", { name: "Les changements de photos (nas) ne sont pas appliqués." });
  await act(async () => void fireEvent.click(within(dialog).getByRole("button", { name: "Rester" })));
  expect(nameField()!.value).toBe("vacances");
  await back();
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Abandonner" })));
  expect(document.activeElement).toBe(row("photos (nas)"));
  expect(calls.filter((c) => c[0] === "apply")).toEqual([]);
});

test("« Annuler » goes back to the list, no question, nothing sent: a saved connection, a new one, the type's step", async () => {
  await shown();
  await open("depot");
  fireEvent.change(nameField()!, { target: { value: "autre" } });
  const cancel = () => act(async () => void fireEvent.click(screen.getByRole("button", { name: "Annuler" })));
  await cancel();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(row("depot"));
  // (what was typed is gone)
  await open("depot");
  expect(nameField()!.value).toBe("depot");
  await cancel();
  const create = screen.getByRole("button", { name: "Nouvelle connexion" });
  fireEvent.click(create);
  fireEvent.keyDown(screen.getByRole("radio"), { key: "&", code: "Digit1" });
  fireEvent.change(nameField()!, { target: { value: "neuve" } });
  await cancel();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(rows()).toEqual(["depot", "photos (nas)"]);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  await cancel();
  expect(rows()).toHaveLength(2);
  expect(calls.filter((c) => c[0] === "apply" || c[0] === "create")).toEqual([]);
});

test("Échap on a page goes back to the list, asking when it is changed; on the list it is the window's", async () => {
  await shown();
  const escape = (el: Element) => {
    let taken = false;
    act(() => void (taken = !fireEvent.keyDown(el, { key: "Escape" })));
    return taken;
  };
  expect(escape(row("depot"))).toBe(false);
  await open("depot");
  expect(escape(nameField()!)).toBe(true);
  expect(document.activeElement).toBe(row("depot"));
  await open("depot");
  fireEvent.change(nameField()!, { target: { value: "autre" } });
  expect(escape(nameField()!)).toBe(true);
  const ask = () => screen.queryByRole("dialog", { name: "Les changements de depot ne sont pas appliqués." });
  // (Échap in the question closes it alone)
  expect(escape(within(ask()!).getByRole("button", { name: "Rester" }))).toBe(true);
  expect(ask()).toBeNull();
  expect(nameField()!.value).toBe("autre");
});

test("the window's own Échap, the keyboard nowhere, goes back from a page too", async () => {
  const { back: escape } = await shown();
  const press = () => act(async () => void (taken = (escape.current as unknown as () => boolean)()));
  let taken = false;
  await press();
  expect(taken).toBe(false);
  await open("depot");
  fireEvent.change(nameField()!, { target: { value: "autre" } });
  await press();
  expect(taken).toBe(true);
  expect(screen.getByRole("dialog")).toBeTruthy();
  // (the question is up: it does not close under it)
  await press();
  expect(taken).toBe(true);
  expect(screen.getByRole("dialog")).toBeTruthy();
});

test("the filter reads the folder's path and the bastion; empty blocks go, folded ones show", async () => {
  const view = listed(
    [
      ["a", "racine", null],
      ["b", "api", "Travail/Prod"],
      ["c", "nas", "Perso"],
      ["d", "labo", "Perso", "Bastion prod"],
    ],
    ["Travail", "Travail/Prod", "Travail/Vide", "Perso"],
    [{ id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "agent", usedBy: ["d"] }],
  );
  await shown({ view });
  const folders = () => [...document.querySelectorAll<HTMLElement>(".hold-conn-own")];
  fireEvent.click(screen.getByText("Prod"));
  expect(rows()).toEqual(["racine", "nas", "labo"]);
  fireEvent.change(filterField(), { target: { value: "PROD" } });
  expect(rows()).toEqual(["api", "labo"]);
  expect(folders().map((f) => [f.getAttribute("aria-label"), f.textContent, f.getAttribute("aria-expanded")])).toEqual([
    ["Travail / Prod", "Prod1", "true"],
    ["Perso", "Perso1", "true"],
  ]);
  // the path as it is written too; nothing found is said
  fireEvent.change(filterField(), { target: { value: "travail / prod" } });
  expect(rows()).toEqual(["api"]);
  fireEvent.change(filterField(), { target: { value: "zzz" } });
  expect(screen.getByText("Aucune connexion ne correspond.")).toBeTruthy();
  // emptied, the folds are back
  fireEvent.change(filterField(), { target: { value: "" } });
  expect(rows()).toEqual(["racine", "nas", "labo"]);
});

test("Alt ↑ ↓ move nothing while the filter is typed, nor while settings.json does not read", async () => {
  const { again } = await shown();
  fireEvent.change(filterField(), { target: { value: "p" } });
  fireEvent.keyDown(row("photos (nas)"), { key: "ArrowUp", altKey: true });
  fireEvent.change(filterField(), { target: { value: "" } });
  await again({ locked: true });
  fireEvent.keyDown(row("photos (nas)"), { key: "ArrowUp", altKey: true });
  expect(calls.filter((c) => c[0] === "move")).toEqual([]);
  expect(screen.getByRole("button", { name: "Nouvelle connexion" })).toHaveProperty("disabled", true);
});

test("a row says its bastion and its kind; « Bastion introuvable » is a refusal", async () => {
  const view = listed(
    [
      ["a", "api", null, "Bastion prod"],
      ["b", "perdu", null, "Bastion introuvable"],
    ],
    [],
    [{ id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "agent", usedBy: ["a"] }],
  );
  await shown({ view });
  const via = (name: string) => row(name).querySelector(".hold-conn-via")!;
  expect(via("api").textContent).toBe("Bastion prod");
  expect(via("api").hasAttribute("data-refused")).toBe(false);
  expect(via("perdu").textContent).toBe("Bastion introuvable");
  expect(via("perdu").hasAttribute("data-refused")).toBe(true);
  expect(row("api").querySelector(".hold-conn-kind")!.textContent).toBe("SMB");
});

test("the tabs: their counts, ← → go from one to the other, the keyboard with them", async () => {
  await shown({
    view: { ...connections, bastions: [{ id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "agent", usedBy: [] }] },
  });
  const tabs = () => within(screen.getByRole("tablist")).getAllByRole("tab");
  expect(tabs().map((t) => [t.textContent, t.getAttribute("aria-selected"), t.tabIndex])).toEqual([
    ["Connexions · 2", "true", 0],
    ["Bastions · 1", "false", -1],
  ]);
  act(() => tabs()[0]!.focus());
  await act(async () => void fireEvent.keyDown(tabs()[0]!, { key: "ArrowRight" }));
  expect(tabs()[1]!.getAttribute("aria-selected")).toBe("true");
  expect(document.activeElement).toBe(tabs()[1]);
  expect(screen.getByRole("tabpanel", { name: "Bastions · 1" }).textContent).toContain("alice@bastion.exemple.fr");
  expect(rows()).toEqual(["Bastion prod"]);
  await act(async () => void fireEvent.keyDown(tabs()[1]!, { key: "ArrowRight" }));
  expect(document.activeElement).toBe(tabs()[0]);
  expect(screen.getByRole("tabpanel", { name: "Connexions · 2" })).toBeTruthy();
});

test("« Gérer les connexions… » shows the list, asking first when the page is changed", async () => {
  const { again } = await shown();
  await open("depot");
  await again({ go: { seq: 1, to: { kind: "list" } } });
  expect(rows()).toHaveLength(2);
  await open("depot");
  fireEvent.change(nameField()!, { target: { value: "autre" } });
  await again({ go: { seq: 2, to: { kind: "list" } } });
  expect(screen.getByRole("dialog", { name: "Les changements de depot ne sont pas appliqués." })).toBeTruthy();
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Abandonner" })));
  expect(rows()).toHaveLength(2);
});

test("F4 on a connection of a folded folder: back on the list, its row is there", async () => {
  const { again } = await shown();
  fireEvent.click(screen.getByText("Perso"));
  fireEvent.change(filterField(), { target: { value: "depot" } });
  await again({ go: { seq: 1, to: { kind: "connection", id: "c1" } } });
  await back();
  expect(document.activeElement).toBe(row("photos (nas)"));
});

test("an answer that comes after the page changed touches nothing", async () => {
  await shown();
  await open("depot");
  fireEvent.change(nameField()!, { target: { value: "autre" } });
  let late: (a: FormAnswer) => void = () => {};
  answer.next = new Promise<FormAnswer>((r) => (late = r)) as never;
  fireEvent.click(screen.getByRole("button", { name: "Appliquer" }));
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  await open("photos (nas)");
  await act(async () => late({ id: null, line: "Appliqué.", refusals: [], gone: true }));
  expect(nameField()!.value).toBe("photos (nas)");
  expect(screen.getByRole("status").textContent).toBe("Pas encore testée.");
  // (and this page's own « Appliquer » is not held back by the other's)
  answer.next = { id: null, line: "Appliqué.", refusals: [], gone: false };
  fireEvent.change(nameField()!, { target: { value: "vacances" } });
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
  expect(calls.filter((c) => c[0] === "apply").map((c) => c[1])).toEqual(["c2", "c1"]);
  expect(screen.getByRole("status").textContent).toBe("Appliqué.");
});

test("« Nouvelle connexion »: the type first, then the SMB form with Nom; « Créer » sends it, no password under « Mon compte Windows »", async () => {
  await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  expect(screen.getByRole("status").textContent).toBe("Choisissez un type : 1 ou un clic.");
  expect(screen.getAllByRole("radio").map((r) => r.textContent)).toEqual(["1Partage SMBWindows, NAS, Samba\\\\nas\\photos"]);
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Nouvelle connexion");
  // 2, 3, 4 do nothing; 1 chooses SMB
  fireEvent.keyDown(screen.getByRole("radio"), { key: "é", code: "Digit2" });
  expect(screen.getByRole("button", { name: "Continuer" })).toBeTruthy();
  fireEvent.keyDown(screen.getByRole("radio"), { key: "&", code: "Digit1" });
  expect(screen.getByRole("button", { name: "Créer" })).toBeTruthy();
  expect(screen.getByRole("status").textContent).toBe("Pas encore testée.");
  // « Ouvrir dans le volet » greyed before Créer (design-ux 6)
  expect(screen.getByRole("button", { name: "Ouvrir dans le volet" })).toHaveProperty("disabled", true);
  // under « Mon compte Windows », no user, password nor Retenir (design-ux 3)
  expect(screen.queryByRole("textbox", { name: "Utilisateur" })).toBeNull();
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "\\\\nas\\photos" } });
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "photos (nas)");
  expect(screen.getByText("Proposé d’après l’adresse ; modifiable.")).toBeTruthy();
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  const create = calls.find((c) => c[0] === "create");
  expect(create?.[1]).toMatchObject({ kind: "smb", name: "photos (nas)", share: "\\\\nas\\photos", account: "windows", user: "" });
  expect(create?.[2]).toBeNull();
});

test("« Un autre compte » shows Utilisateur, Mot de passe and Retenir; what was typed stays while the form is open", async () => {
  await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getByRole("radio"), { key: "Enter" });
  fireEvent.click(screen.getByRole("radio", { name: "Un autre compte" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Utilisateur" }), { target: { value: "NAS\\moi" } });
  expect(screen.getByRole("checkbox", { name: "Retenir pour ce serveur dans le Gestionnaire d’identification de Windows" })).toBeTruthy();
  fireEvent.click(screen.getByRole("radio", { name: "Mon compte Windows" }));
  expect(screen.queryByRole("textbox", { name: "Utilisateur" })).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: "Un autre compte" }));
  expect(screen.getByRole("textbox", { name: "Utilisateur" })).toHaveProperty("value", "NAS\\moi");
});

test("a form changed and not applied asks before it is left: Appliquer, Abandonner, Rester", async () => {
  await shown();
  await open("depot");
  fireEvent.change(screen.getByRole("textbox", { name: "Nom" }), { target: { value: "dépôt" } });
  await back();
  const dialog = screen.getByRole("dialog", { name: "Les changements de depot ne sont pas appliqués." });
  expect(
    within(dialog)
      .getAllByRole("button")
      .map((b) => b.textContent),
  ).toEqual(["Appliquer", "Abandonner", "Rester"]);
  expect(document.activeElement?.textContent).toBe("Rester");
  await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: "Appliquer" })));
  expect(calls.find((c) => c[0] === "apply")?.slice(0, 2)).toEqual(["apply", "c2"]);
  await act(async () => {});
  expect(nameField()).toBeNull();
  expect(document.activeElement).toBe(row("depot"));
});

test("Alt ↑ Alt ↓ move a row within its group", async () => {
  await shown();
  fireEvent.keyDown(row("photos (nas)"), { key: "ArrowUp", altKey: true });
  expect(calls).toContainEqual(["move", "c1", -1]);
});

test("the drives' window's F4 opens the connection, then says it went", async () => {
  await shown({ go: { seq: 4, to: { kind: "connection", id: "c1" } } });
  await act(async () => {});
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "photos (nas)");
  expect(calls).toContainEqual(["went", 4]);
});

test("Supprimer… asks with the box « Oublier aussi … » unticked", async () => {
  await shown({ go: { seq: 1, to: { kind: "connection", id: "c1" } } });
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Supprimer…" })));
  // the drives' window's question (review-qa m-j)
  const dialog = screen.getByRole("alertdialog", { name: "Supprimer photos (nas) ?" });
  const box = within(dialog).getByRole("checkbox", { name: "Oublier aussi le mot de passe de nas retenu par Windows" });
  expect((box as HTMLInputElement).checked).toBe(false);
  fireEvent.click(box);
  fireEvent.click(within(dialog).getByRole("button", { name: "Supprimer" }));
  expect(calls).toContainEqual(["delete", "c1", true]);
});

test("a click on a group's title folds it, and again unfolds it", async () => {
  await shown();
  const cap = screen.getByText("Perso");
  fireEvent.click(cap);
  expect(screen.queryByText("photos (nas)")).toBeNull();
  expect(cap.closest("[aria-expanded]")?.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(cap);
  expect(screen.getByText("photos (nas)")).toBeTruthy();
});

test("« Ouvrir dans le volet » stays greyed on a new connection until « Créer » succeeds, even with a tab to open in (owner, 06ad4dfe)", async () => {
  const openIn = vi.fn();
  await shown({ openIn });
  const inPane = () => screen.getByRole("button", { name: "Ouvrir dans le volet" });
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getByRole("radio"), { key: "&", code: "Digit1" });
  expect(inPane()).toHaveProperty("disabled", true);
  // a refused « Créer »: still new, still greyed
  answer.next = { id: null, line: null, refusals: [{ field: "share", text: "Adresse à compléter." }], gone: false };
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  expect(inPane()).toHaveProperty("disabled", true);
  fireEvent.click(inPane());
  expect(openIn).not.toHaveBeenCalled();
  // a saved connection: active
  answer.next = { id: null, line: "Appliqué.", refusals: [], gone: false };
  await back();
  await act(async () => fireEvent.click(row("photos (nas)")));
  expect(inPane()).toHaveProperty("disabled", false);
});

test("« Créer » shows the line Rust gives, as « Appliquer » does (owner, e91df7b6, B)", async () => {
  await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getByRole("radio"), { key: "&", code: "Digit1" });
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "\\\\nas\\photos" } });
  answer.next = {
    id: null,
    line: null,
    spans: [
      { text: "Créé. Windows reste connecté à ", mono: false },
      { text: "nas", mono: true },
      { text: " avec ", mono: false },
      { text: "NAS\\jdupont", mono: true },
      { text: " par le lecteur ", mono: false },
      { text: "Z:", mono: true },
      { text: " : Hold utilisera ce compte tant que cet accès est ouvert.", mono: false },
    ],
    refusals: [],
    gone: false,
  };
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  const status = screen.getByRole("status");
  expect(status.textContent).toBe(
    "Créé. Windows reste connecté à nas avec NAS\\jdupont par le lecteur Z: : Hold utilisera ce compte tant que cet accès est ouvert.",
  );
  // the server, the account and the letter in Geist Mono (design-ux, 14:57Z)
  expect([...status.querySelectorAll(".hold-conn-mono")].map((m) => m.textContent)).toEqual(["nas", "NAS\\jdupont", "Z:"]);
});

test("« Tester »'s SMB line in pieces: the account and the share in Geist Mono, the line's text as its title", async () => {
  const before = "Connexion réussie avec ";
  await shown({
    view: {
      ...connections,
      trial: {
        button: "Tester",
        busy: false,
        line: { before: "Connexion réussie avec NAS\\jdupont : 2 312 éléments dans ", subject: "\\\\nas\\photos", after: "." },
        spans: [
          { text: before, mono: false },
          { text: "NAS\\jdupont", mono: true },
          { text: " : 2 312 éléments dans ", mono: false },
          { text: "\\\\nas\\photos", mono: true },
          { text: ".", mono: false },
        ],
        failed: false,
      },
    },
  });
  await act(async () => fireEvent.click(screen.getByText("photos (nas)")));
  const status = screen.getByRole("status");
  expect(status.textContent).toBe("Connexion réussie avec NAS\\jdupont : 2 312 éléments dans \\\\nas\\photos.");
  expect([...status.querySelectorAll(".hold-conn-mono")].map((m) => m.textContent)).toEqual(["NAS\\jdupont", "\\\\nas\\photos"]);
});

test("« Mon compte Windows » with another account kept by Windows: the box, unticked, sent at « Appliquer » (owner, e91df7b6, A)", async () => {
  keptBy["\\\\srv\\depot"] = "SRV\\ancien";
  await shown();
  await act(async () => fireEvent.click(screen.getByText("depot")));
  const box = screen.getByRole("checkbox", { name: "Oublier le mot de passe de srv retenu par Windows" });
  expect(box.getAttribute("aria-checked")).toBe("false");
  const help = [...document.querySelectorAll(".hold-conn-hint")].find((h) => h.textContent?.startsWith("Windows l’a retenu"));
  expect(help?.textContent).toBe(
    "Windows l’a retenu pour SRV\\ancien : tant qu’il est là, Hold et l’Explorateur se connectent à srv avec ce compte, pas avec le vôtre.",
  );
  // the account and the server in Geist Mono, the rest in text (design-ux, 14:57Z)
  expect([...(help?.querySelectorAll(".hold-conn-mono") ?? [])].map((m) => m.textContent)).toEqual(["SRV\\ancien", "srv"]);
  // ticking it is a change: « Appliquer » sends it
  fireEvent.click(box);
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
  expect(calls.find((c) => c[0] === "apply")?.[4]).toBe(true);
  // under « Un autre compte », no box
  fireEvent.click(screen.getByRole("radio", { name: "Un autre compte" }));
  expect(screen.queryByRole("checkbox", { name: /^Oublier le mot de passe/ })).toBeNull();
  delete keptBy["\\\\srv\\depot"];
});

test("no account kept by Windows, or not known: no box", async () => {
  for (const k of Object.keys(keptBy)) delete keptBy[k];
  await shown();
  await act(async () => fireEvent.click(screen.getByText("depot")));
  expect(screen.queryByRole("checkbox", { name: /^Oublier le mot de passe/ })).toBeNull();
});

test("F4 on the connection already chosen keeps its form (review-qa2 M1)", async () => {
  const { again } = await shown({ go: { seq: 1, to: { kind: "connection", id: "c1" } } });
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "photos (nas)");
  await again({ go: { seq: 2, to: { kind: "connection", id: "c1" } } });
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "photos (nas)");
  expect(screen.getByRole("button", { name: "Appliquer" })).toBeTruthy();
  expect(calls).toContainEqual(["went", 2]);
});

test("« Créer » and « Dupliquer » show the new connection before the snapshot lists it, not the first row (review-qa2 M2)", async () => {
  forms.c9 = { ...forms.c1, id: "c9", name: "photos 2 (nas)", group: null };
  const { again } = await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getByRole("radio"), { key: "&", code: "Digit1" });
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "\\\\nas\\photos2" } });
  answer.next = { id: null, line: "Créé.", refusals: [], gone: false };
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "photos 2 (nas)");
  expect(screen.getByRole("status").textContent).toBe("Créé.");
  // the snapshot lists it: still on it
  const listed = {
    ...connections,
    list: [
      ...connections.list,
      {
        id: "c9",
        name: "photos 2 (nas)",
        kind: "smb" as const,
        group: null,
        address: "\\\\nas\\photos2",
        letter: null,
        inDrives: false,
        ftps: false,
        via: null,
      },
    ],
  };
  await again({ view: listed });
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "photos 2 (nas)");
  // Dupliquer: the copy, not listed yet
  forms.c8 = { ...forms.c2, id: "c8", name: "depot (2)" };
  duplicated.id = "c8";
  await back();
  await open("depot");
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Dupliquer" })));
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "depot (2)");
  delete forms.c9;
  delete forms.c8;
});

test.each(["saved", "abandoned"])("text typed before « Dupliquer » answers keeps the page, the copy in the list (%s)", async (how) => {
  let answer: () => void = () => {};
  duplicated.id = new Promise<string>((resolve) => (answer = () => resolve("c8"))) as never;
  await shown();
  await open("depot");
  if (how === "abandoned") fireEvent.change(nameField()!, { target: { value: "depot modifié" } });
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Dupliquer" })));
  if (how === "abandoned") await act(async () => fireEvent.click(screen.getByRole("button", { name: "Abandonner" })));
  fireEvent.change(nameField()!, { target: { value: "tapé depuis" } });
  await act(async () => answer());
  expect(nameField()!.value).toBe("tapé depuis");
  expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", false);
  duplicated.id = null;
});

test("« Annuler » unticks « Oublier le mot de passe … » (review-qa2 m1)", async () => {
  keptBy["\\\\srv\\depot"] = "SRV\\ancien";
  await shown();
  await act(async () => fireEvent.click(screen.getByText("depot")));
  const box = () => screen.getByRole("checkbox", { name: "Oublier le mot de passe de srv retenu par Windows" });
  fireEvent.click(box());
  expect(box().getAttribute("aria-checked")).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  await open("depot");
  expect(box().getAttribute("aria-checked")).toBe("false");
  expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", true);
  delete keptBy["\\\\srv\\depot"];
});

test("↑ ↓ pass over a folded group's rows (review-qa2 m3)", async () => {
  const view: ConnectionsView = {
    ...connections,
    // in the list's order vps comes between them; on screen Travail, folded, hides it
    list: [
      connections.list[0]!,
      { id: "c3", name: "vps", kind: "smb", group: "Travail", address: "\\\\vps\\www", letter: null, inDrives: false, ftps: false, via: null },
      connections.list[1]!,
    ],
  };
  forms.c3 = { ...forms.c2, id: "c3", name: "vps", group: "Travail" };
  await shown({ view });
  fireEvent.click(screen.getByText("Travail"));
  await act(async () => fireEvent.keyDown(row("depot"), { key: "ArrowDown" }));
  expect(document.activeElement).toBe(row("photos (nas)"));
  delete forms.c3;
});

test("a digit typed in « Filtrer » is written, not a choice (review-qa2 d1)", async () => {
  await shown();
  expect(fireEvent.keyDown(filterField(), { key: "&", code: "Digit1" })).toBe(true);
  expect(rows()).toHaveLength(2);
});

test("at the type's step, the digit is read by its key: AZERTY's top row and the keypad choose, a & typed elsewhere does not (review-qa M3)", async () => {
  await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  // the key alone (no physical place) is not a digit
  fireEvent.keyDown(screen.getByRole("radio"), { key: "1" });
  expect(screen.getByRole("status").textContent).toBe("Choisissez un type : 1 ou un clic.");
  fireEvent.keyDown(screen.getByRole("radio"), { key: "1", code: "Numpad1" });
  expect(screen.getByRole("button", { name: "Créer" })).toBeTruthy();
});

test("Échap closing « Dossier »'s list stays in the form (review-qa M4)", async () => {
  await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getByRole("radio"), { key: "&", code: "Digit1" });
  const folder = screen.getByRole("combobox", { name: "Dossier" });
  fireEvent.click(folder);
  expect(screen.getByRole("listbox", { name: "Dossier" })).toBeTruthy();
  fireEvent.keyDown(folder, { key: "Escape" });
  expect(screen.queryByRole("listbox", { name: "Dossier" })).toBeNull();
  expect(screen.getByRole("button", { name: "Créer" })).toBeTruthy();
  // a second Échap, on the form, goes back as before
  fireEvent.keyDown(folder, { key: "Escape" });
  expect(screen.queryByRole("button", { name: "Créer" })).toBeNull();
});

test("leaving the section (another section, Paramètres closed) clears « Tester »'s line in Rust (decision 167, review-qa M5)", async () => {
  const { unmount } = await shown();
  calls.length = 0;
  unmount();
  expect(calls).toEqual([["testClear"]]);
});

test("a connection removed elsewhere while its form is shown, changed: the form goes, the list is back (review-qa m-e)", async () => {
  const { again } = await shown();
  fireEvent.click(screen.getByText("photos (nas)"));
  await act(async () => {});
  fireEvent.change(screen.getByRole("textbox", { name: "Nom" }), { target: { value: "photos changé" } });
  // Suppr in the drives' window: the snapshot comes without it
  await again({ view: { ...connections, list: connections.list.filter((c) => c.id !== "c1") } });
  expect(rows()).toEqual(["depot"]);
  expect(nameField()).toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("without any connection, the type's step opens; « Annuler » shows the empty list, its button goes back (mockup connexions-vide)", async () => {
  await shown({ view: { ...connections, list: [], groups: [] } });
  // A: the card focused, the bottom line of the type's step
  expect(document.activeElement?.textContent).toContain("Partage SMB");
  expect(screen.getByRole("button", { name: "Continuer" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
  await act(async () => {});
  // B: the empty list, no bar, the focus on « Nouvelle connexion »
  expect(screen.getByText("Aucune connexion")).toBeTruthy();
  expect(screen.queryByRole("radio")).toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.queryByRole("button", { name: "Annuler" })).toBeNull();
  const button = screen.getByRole("button", { name: "Nouvelle connexion" });
  expect(document.activeElement).toBe(button);
  fireEvent.click(button);
  await act(async () => {});
  expect(screen.getByRole("radio")).toBeTruthy();
  // Échap at the type's step goes back to B too
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  await act(async () => {});
  expect(screen.getByText("Aucune connexion")).toBeTruthy();
});

test("the last connection removed elsewhere: the empty list (mockup connexions-vide, B)", async () => {
  const one = { ...connections, list: connections.list.filter((c) => c.id === "c2"), groups: [] };
  const { again } = await shown({ view: one });
  await open("depot");
  await again({ view: { ...one, list: [] } });
  expect(nameField()).toBeNull();
  expect(screen.getByText("Aucune connexion")).toBeTruthy();
});

test("« Mot de passe » shows dots while Windows keeps one for the account, never sent back (design-ux m-l)", async () => {
  forms.c1 = { ...forms.c1, windowsKeeps: true };
  try {
    await shown();
    fireEvent.click(screen.getByText("photos (nas)"));
    await act(async () => {});
    const field = () => screen.getByRole("textbox", { name: "Utilisateur" });
    const dots = () => document.querySelector<HTMLInputElement>('input[aria-label="Mot de passe"]')!.placeholder;
    expect(dots()).toBe("••••••••••");
    // another user: the kept one is not his
    fireEvent.change(field(), { target: { value: "NAS\\autre" } });
    expect(dots()).toBe("");
    fireEvent.change(field(), { target: { value: "NAS\\jdupont" } });
    expect(dots()).toBe("••••••••••");
    // « Appliquer » sends the form without the flag
    fireEvent.change(screen.getByRole("textbox", { name: "Nom" }), { target: { value: "photos" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
    const applied = calls.find((c) => c[0] === "apply");
    expect(applied?.[2]).not.toHaveProperty("windowsKeeps");
  } finally {
    delete forms.c1.windowsKeeps;
  }
});

test("« Créer » clicked twice sends one (review-qa2 d2)", async () => {
  await shown();
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getByRole("radio"), { key: "&", code: "Digit1" });
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "\\\\nas\\photos" } });
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Créer" }));
    fireEvent.click(screen.getByRole("button", { name: "Créer" }));
  });
  expect(calls.filter((c) => c[0] === "create")).toHaveLength(1);
});

test("a password typed goes when « Mon compte Windows » is chosen: nothing left to ask about (review-qa2 d4)", async () => {
  await shown();
  await act(async () => fireEvent.click(screen.getByText("photos (nas)")));
  fireEvent.change(screen.getByLabelText("Mot de passe"), { target: { value: "secret" } });
  fireEvent.click(screen.getByRole("radio", { name: "Mon compte Windows" }));
  fireEvent.click(screen.getByRole("radio", { name: "Un autre compte" }));
  expect(screen.getByLabelText("Mot de passe")).toHaveProperty("value", "");
});

/** A saved SFTP connection, as Rust gives its form: the address composed, the host key read (dev-back2, aee5c62d). */
const sftpForm = {
  id: "c5",
  name: "vps-prod",
  kind: "sftp",
  group: null,
  remember: true,
  host: "vps-prod.exemple.fr",
  port: 22,
  user: "deploy",
  start: "/var/www/site",
  auth: "key",
  key: "C:\\Users\\moi\\.ssh\\id_ed25519",
  hostKey: {
    key: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o",
    file: "C:\\Users\\moi\\.ssh\\known_hosts",
    accepted: "23/12/2026",
    help: "Acceptée le 23/12/2026, lue dans C:\\Users\\moi\\.ssh\\known_hosts.",
  },
};
const withSftp: ConnectionsView = {
  ...connections,
  list: [
    ...connections.list,
    {
      id: "c5",
      name: "vps-prod",
      kind: "sftp",
      group: null,
      address: "deploy@vps-prod.exemple.fr",
      letter: null,
      inDrives: false,
      ftps: false,
      via: null,
    },
  ],
};
const hintOf = (label: string) => screen.getByLabelText(label).closest(".hold-conn-cell")?.querySelector(".hold-conn-hint")?.textContent;

test("an SFTP address composed from Rust's parts, and parsed back (dev-back2)", () => {
  expect(sftpCompose({ kind: "sftp", host: "vps-prod.exemple.fr", port: 22, user: "deploy", start: "/var/www/site" })).toBe(
    "sftp://deploy@vps-prod.exemple.fr:22/var/www/site",
  );
  expect(sftpCompose({ kind: "sftp", host: "vps-prod", port: 22, user: "", start: "" })).toBe("sftp://vps-prod:22");
  expect(sftpParse("sftp://deploy@vps-prod.exemple.fr:2222/var/www")).toEqual({
    host: "vps-prod.exemple.fr",
    user: "deploy",
    start: "/var/www",
    port: 2222,
  });
  expect(sftpParse("vps-prod")).toEqual({ host: "vps-prod", user: "", start: "" });
  expect(sftpParse("sftp://moi@[2001:db8::1]:22/")).toEqual({ host: "2001:db8::1", user: "moi", start: "/", port: 22 });
  expect(sftpCompose({ kind: "sftp", host: "2001:db8::1", port: 22, user: "moi", start: "/" })).toBe("sftp://moi@[2001:db8::1]:22/");
  // « / » is the root, kept; an empty start is the home folder (review-qa m1)
  expect(sftpParse(sftpCompose({ kind: "sftp", host: "vps-prod", port: 22, user: "deploy", start: "/" })).start).toBe("/");
  expect(sftpCompose({ kind: "sftp", host: "vps-prod", port: 22, user: "deploy", start: "var/www" })).toBe("sftp://deploy@vps-prod:22/var/www");
});

test("the name proposed for SFTP: the host as written, whole (design-ux, 47acd491, 5)", () => {
  expect(sftpName("sftp://deploy@vps-prod.exemple.fr:22/var/www")).toBe("vps-prod.exemple.fr");
  expect(sftpName("sftp://vps-prod.exemple.fr")).toBe("vps-prod.exemple.fr");
  expect(sftpName("vps-prod")).toBe("vps-prod");
  expect(sftpName("sftp://deploy@[2001:db8::1]:22/")).toBe("[2001:db8::1]");
  expect(sftpName("")).toBe("");
});

test("an SFTP connection: Adresse, Authentification « Clé » with Parcourir…, the host key read only with Rust's line", async () => {
  forms.c5 = sftpForm;
  await shown({ view: withSftp, offered: ["smb", "sftp"] });
  await act(async () => fireEvent.click(screen.getByText("vps-prod")));
  expect(screen.getByRole("textbox", { name: "Adresse" })).toHaveProperty("value", "sftp://deploy@vps-prod.exemple.fr:22/var/www/site");
  expect(hintOf("Adresse")).toBe(
    "Le type, l’hôte, le port, l’utilisateur et le dossier de départ se lisent dans l’adresse. Un nom de ~/.ssh/config marche aussi.",
  );
  expect(screen.getByRole("radio", { name: "Clé" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("textbox", { name: "Clé" })).toHaveProperty("value", "C:\\Users\\moi\\.ssh\\id_ed25519");
  const hostKey = screen.getByRole("textbox", { name: "Empreinte de l’hôte" });
  expect(hostKey).toHaveProperty("value", "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o");
  expect(hostKey).toHaveProperty("readOnly", true);
  expect(hintOf("Empreinte de l’hôte")).toBe("Acceptée le 23/12/2026, lue dans C:\\Users\\moi\\.ssh\\known_hosts.");
  // Parcourir… puts the file picked in Clé
  picked.path = "C:\\Users\\moi\\.ssh\\id_rsa";
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Parcourir…" })));
  expect(screen.getByRole("textbox", { name: "Clé" })).toHaveProperty("value", "C:\\Users\\moi\\.ssh\\id_rsa");
  // Appliquer sends the address, not the host key
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
  const apply = calls.find((c) => c[0] === "apply");
  // (as the parts Rust keeps: the view composes the address, dev-back2)
  expect(apply?.[2]).toMatchObject({
    host: "vps-prod.exemple.fr",
    port: 22,
    user: "deploy",
    start: "/var/www/site",
    key: "C:\\Users\\moi\\.ssh\\id_rsa",
  });
  expect(apply?.[2]).not.toHaveProperty("address");
  expect(apply?.[2]).not.toHaveProperty("hostKey");
  expect(apply?.[3]).toBeNull();
  delete forms.c5;
  picked.path = null;
});

test("SFTP, a password kept: dots, typing replaces them, back to « Mot de passe » brings them; never sent (design-ux m1)", async () => {
  forms.c5 = { ...sftpForm, auth: "password", keeps: { password: true, passphrase: false } };
  try {
    await shown({ view: withSftp, offered: ["smb", "sftp"] });
    await act(async () => fireEvent.click(screen.getByText("vps-prod")));
    const field = () => document.querySelector<HTMLInputElement>('input[aria-label="Mot de passe"]');
    expect(field()!.placeholder).toBe("••••••••••");
    expect(field()!.hasAttribute("data-kept")).toBe(true);
    expect(screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }).getAttribute("aria-checked")).toBe("true");
    // « Clé », then back: nothing is forgotten before « Appliquer »
    fireEvent.click(screen.getByRole("radio", { name: "Clé" }));
    expect(field()).toBeNull();
    fireEvent.click(screen.getByRole("radio", { name: "Mot de passe" }));
    expect(field()!.placeholder).toBe("••••••••••");
    // « Retenir… » off and « Appliquer »: the form says so; Rust forgets, the flag is never sent back
    fireEvent.click(screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
    const apply = calls.find((c) => c[0] === "apply");
    expect(apply?.[2]).toMatchObject({ auth: "password", remember: false });
    expect(apply?.[2]).not.toHaveProperty("keeps");
    expect(apply?.[3]).toBeNull();
  } finally {
    delete forms.c5;
  }
});

test("SFTP, another host or user typed: no dots, the kept password is not that account's (review-qa m1)", async () => {
  forms.c5 = { ...sftpForm, auth: "password", keeps: { password: true, passphrase: false } };
  try {
    await shown({ view: withSftp, offered: ["smb", "sftp"] });
    await act(async () => fireEvent.click(screen.getByText("vps-prod")));
    const dots = () => document.querySelector<HTMLInputElement>('input[aria-label="Mot de passe"]')!.placeholder;
    const address = () => screen.getByRole("textbox", { name: "Adresse" });
    expect(dots()).toBe("••••••••••");
    const remember = () => screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }).getAttribute("aria-checked");
    fireEvent.change(address(), { target: { value: "sftp://admin@autre.exemple.fr:22/var/www/site" } });
    expect(dots()).toBe("");
    expect(remember()).toBe("false");
    fireEvent.change(address(), { target: { value: "sftp://deploy@vps-prod.exemple.fr:22/" } });
    expect(dots()).toBe("••••••••••");
    expect(remember()).toBe("true");
    fireEvent.change(address(), { target: { value: "sftp://admin@vps-prod.exemple.fr:22/var/www/site" } });
    expect(dots()).toBe("");
    // another port: Rust forgets it too (dev-back2, ce1eff59)
    fireEvent.change(address(), { target: { value: "sftp://deploy@vps-prod.exemple.fr:2222/var/www/site" } });
    expect(dots()).toBe("");
  } finally {
    delete forms.c5;
  }
});

test("SFTP, another bastion applied: the dots go as Rust forgot the password; what was typed meanwhile stays", async () => {
  const bastions = [{ id: "b1", name: "Bastion prod", address: "alice@bastion.exemple.fr", auth: "agent" as const, usedBy: [] }];
  forms.c5 = { ...sftpForm, auth: "password", keeps: { password: true, passphrase: false } };
  const read = vi.spyOn(intents, "connectionForm");
  try {
    await shown({ view: { ...withSftp, bastions }, offered: ["smb", "sftp"] });
    await open("vps-prod");
    const dots = () => document.querySelector<HTMLInputElement>('input[aria-label="Mot de passe"]')!.placeholder;
    expect(dots()).toBe("••••••••••");
    const bastion = screen.getByRole("combobox", { name: "Bastion" });
    fireEvent.click(bastion);
    await act(async () => void fireEvent.click(screen.getByRole("option", { name: /^Bastion prod/ })));
    expect(dots()).toBe("");
    let give: (form: Record<string, unknown>) => void = () => {};
    read.mockImplementationOnce(() => new Promise((r) => (give = r)));
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
    expect(calls.find((c) => c[0] === "apply")?.[2]).toMatchObject({ bastion: "b1", remember: false });
    const name = screen.getByRole("textbox", { name: "Nom" });
    fireEvent.change(name, { target: { value: "vps de Bob" } });
    await act(async () => give({ ...forms.c5, bastion: "b1", remember: false, keeps: { password: false, passphrase: false } }));
    expect(dots()).toBe("");
    expect(name).toHaveProperty("value", "vps de Bob");
    expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", false);
  } finally {
    read.mockRestore();
    delete forms.c5;
  }
});

test("SFTP, no password kept: an empty field, no dots (design-ux m1)", async () => {
  forms.c5 = { ...sftpForm, auth: "password", keeps: { password: false, passphrase: false } };
  try {
    await shown({ view: withSftp, offered: ["smb", "sftp"] });
    await act(async () => fireEvent.click(screen.getByText("vps-prod")));
    expect(document.querySelector<HTMLInputElement>('input[aria-label="Mot de passe"]')!.placeholder).toBe("");
  } finally {
    delete forms.c5;
  }
});

test("SFTP « Mot de passe »: the field and « Retenir … », ticked; « Agent SSH » shows neither and drops what was typed", async () => {
  forms.c5 = { ...sftpForm, auth: "agent" };
  await shown({ view: withSftp, offered: ["smb", "sftp"] });
  await act(async () => fireEvent.click(screen.getByText("vps-prod")));
  expect(screen.queryByRole("textbox", { name: "Clé" })).toBeNull();
  expect(screen.queryByLabelText("Mot de passe")).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: "Mot de passe" }));
  fireEvent.change(screen.getByLabelText("Mot de passe"), { target: { value: "secret" } });
  const keep = screen.getByRole("checkbox", { name: "Retenir le mot de passe dans le Gestionnaire d’identification de Windows" });
  expect(keep.getAttribute("aria-checked")).toBe("true");
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
  expect(calls.find((c) => c[0] === "apply")?.[3]).toBe("secret");
  fireEvent.click(screen.getByRole("radio", { name: "Agent SSH" }));
  fireEvent.click(screen.getByRole("radio", { name: "Mot de passe" }));
  expect(screen.getByLabelText("Mot de passe")).toHaveProperty("value", "");
  delete forms.c5;
});

test("a new SFTP connection: the example in the empty address, Nom from the host, the host key not checked yet (design-ux, 47acd491)", async () => {
  await shown({ offered: ["smb", "sftp"] });
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
  const address = screen.getByRole("textbox", { name: "Adresse" });
  expect(address.getAttribute("placeholder")).toBe("sftp://utilisateur@serveur/dossier");
  expect(document.activeElement).toBe(address);
  expect(screen.getByRole("radio", { name: "Agent SSH" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("textbox", { name: "Empreinte de l’hôte" })).toHaveProperty("value", "Pas encore vérifiée");
  expect(hintOf("Empreinte de l’hôte")).toBe("Vous la vérifierez à la première ouverture dans le volet.");
  fireEvent.change(address, { target: { value: "sftp://deploy@vps-prod.exemple.fr/var/www" } });
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "vps-prod.exemple.fr");
  expect(screen.getByRole("status").textContent).toBe("Pas encore testée.");
  expect(screen.getByRole("button", { name: "Ouvrir dans le volet" })).toHaveProperty("disabled", true);
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  const create = calls.find((c) => c[0] === "create");
  expect(create?.[1]).toMatchObject({
    kind: "sftp",
    name: "vps-prod.exemple.fr",
    host: "vps-prod.exemple.fr",
    user: "deploy",
    start: "/var/www",
    auth: "agent",
  });
  // (no port written: none sent, Rust's default; the address itself never goes)
  expect(create?.[1]).not.toHaveProperty("port");
  expect(create?.[1]).not.toHaveProperty("address");
  expect(create?.[2]).toBeNull();
});

/** A saved FTPS connection, as Rust gives its form: no port written, it follows the encryption (dev-back, bec38ebc). */
const ftpForm = {
  id: "c6",
  name: "ovh-perso",
  kind: "ftp",
  group: null,
  remember: true,
  host: "ftp.exemple.fr",
  user: "moi",
  anonymous: false,
  tls: "explicit",
  passive: true,
  start: "/www",
};
const withFtp: ConnectionsView = {
  ...connections,
  list: [
    ...connections.list,
    {
      id: "c6",
      name: "ovh-perso",
      kind: "ftp",
      group: null,
      address: "ftps://moi@ftp.exemple.fr",
      letter: null,
      inDrives: false,
      ftps: true,
      via: null,
    },
  ],
};

/**
 * Shows the saved FTP connection `c6` with `form`.
 * @param form - What Rust gives.
 */
async function ftpShown(form: Record<string, unknown>) {
  forms.c6 = form;
  await shown({ view: withFtp, offered: ["smb", "ftp"] });
  await act(async () => fireEvent.click(screen.getByText("ovh-perso")));
}
const ftpAddress = () => screen.getByRole("textbox", { name: "Adresse" });
const ftpApplied = async () => {
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
  return calls.find((c) => c[0] === "apply");
};

test("an FTP address composed from Rust's parts, the port shown by its encryption when none is written, and parsed back", () => {
  expect(ftpCompose({ host: "ftp.exemple.fr", user: "moi", tls: "explicit", start: "/www" })).toBe("ftps://moi@ftp.exemple.fr:21/www");
  expect(ftpCompose({ host: "ftp.exemple.fr", user: "moi", tls: "implicit", start: "/www" })).toBe("ftps://moi@ftp.exemple.fr:990/www");
  expect(ftpCompose({ host: "ftp.exemple.fr", user: "moi", tls: "none", port: 2121, start: "" })).toBe("ftp://moi@ftp.exemple.fr:2121");
  expect(ftpCompose({ host: "ftp.exemple.fr", user: "moi", anonymous: true, tls: "explicit", start: "/" })).toBe("ftps://ftp.exemple.fr:21/");
  expect(ftpCompose({ host: "2001:db8::1", user: "", tls: "explicit", start: "" })).toBe("ftps://[2001:db8::1]:21");
  expect(ftpParse("ftps://moi@ftp.exemple.fr:990/www")).toEqual({ host: "ftp.exemple.fr", user: "moi", start: "/www", port: 990, scheme: "ftps" });
  expect(ftpParse("ftp://ftp.exemple.fr")).toEqual({ host: "ftp.exemple.fr", user: "", start: "", scheme: "ftp" });
  expect(ftpParse("ftp.exemple.fr/www")).toEqual({ host: "ftp.exemple.fr", user: "", start: "/www", scheme: null });
  expect(ftpName("ftps://moi@ftp.exemple.fr/www")).toBe("ftp.exemple.fr");
});

test("an FTP connection (mockup scene ftp): Adresse and its hint, Chiffrement, Anonyme, Mot de passe, Retenir, Mode", async () => {
  try {
    await ftpShown(ftpForm);
    expect(ftpAddress()).toHaveProperty("value", "ftps://moi@ftp.exemple.fr:21/www");
    expect(hintOf("Adresse")).toBe("ftps:// choisit le chiffrement ; ftp:// sans chiffrement est accepté mais signalé.");
    expect(screen.getByRole("radio", { name: "FTPS explicite" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByRole("checkbox", { name: "Anonyme" }).getAttribute("aria-checked")).toBe("false");
    expect(screen.getByLabelText("Mot de passe")).toBeTruthy();
    expect(
      screen.getByRole("checkbox", { name: "Retenir le mot de passe dans le Gestionnaire d’identification de Windows" }).getAttribute("aria-checked"),
    ).toBe("true");
    expect(screen.getByRole("radio", { name: "Passif" }).getAttribute("aria-checked")).toBe("true");
    // the two cards of the spec's table: the server, then how to sign in
    const labels = [...document.querySelectorAll(".hold-conn-label")].map((l) => l.textContent);
    expect(labels).toEqual(["Nom", "Adresse", "Chiffrement", "Bastion", "Proxy", "Mode", "Dossier", "", "Mot de passe", ""]);
    // nothing changed: « Appliquer » greyed
    expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("radio", { name: "Actif" }));
    const apply = await ftpApplied();
    expect(apply?.[2]).toMatchObject({
      kind: "ftp",
      host: "ftp.exemple.fr",
      user: "moi",
      start: "/www",
      tls: "explicit",
      passive: false,
      anonymous: false,
    });
    // no port written: none sent, it follows the encryption (dev-back, bec38ebc); the view's own fields never go
    for (const k of ["port", "address", "portWanted", "userBefore", "keeps"]) expect(apply?.[2]).not.toHaveProperty(k);
  } finally {
    delete forms.c6;
  }
});

test("FTPS implicite: the port shown goes 21 → 990 and back, with the 990 hint; no port sent (rules 1, 3, 5)", async () => {
  try {
    await ftpShown(ftpForm);
    const hint = () => screen.getByRole("radio", { name: "FTPS implicite" }).closest(".hold-conn-cell")?.querySelector(".hold-conn-hint");
    expect(hint()).toBeNull();
    fireEvent.click(screen.getByRole("radio", { name: "FTPS implicite" }));
    expect(ftpAddress()).toHaveProperty("value", "ftps://moi@ftp.exemple.fr:990/www");
    expect(hint()?.textContent).toBe("Le FTPS implicite utilise en général le port 990.");
    expect(hint()?.hasAttribute("data-refused")).toBe(false);
    const apply = await ftpApplied();
    expect(apply?.[2]).toMatchObject({ tls: "implicit" });
    expect(apply?.[2]).not.toHaveProperty("port");
    fireEvent.click(screen.getByRole("radio", { name: "FTPS explicite" }));
    expect(ftpAddress()).toHaveProperty("value", "ftps://moi@ftp.exemple.fr:21/www");
  } finally {
    delete forms.c6;
  }
});

test("a port changed by hand, :21 typed included, no longer follows the encryption and is sent (rules 2 and 4)", async () => {
  try {
    await ftpShown(ftpForm);
    fireEvent.change(ftpAddress(), { target: { value: "ftps://moi@ftp.exemple.fr:2121/www" } });
    fireEvent.click(screen.getByRole("radio", { name: "FTPS implicite" }));
    expect(ftpAddress()).toHaveProperty("value", "ftps://moi@ftp.exemple.fr:2121/www");
    expect(screen.getByText("Le FTPS implicite utilise en général le port 990.")).toBeTruthy();
    expect((await ftpApplied())?.[2]).toMatchObject({ port: 2121, tls: "implicit" });
  } finally {
    delete forms.c6;
  }
  cleanup();
  calls.length = 0;
  try {
    // a port Rust gives is a wanted one, :21 included: it stays as the encryption changes
    await ftpShown({ ...ftpForm, port: 21 });
    fireEvent.click(screen.getByRole("radio", { name: "FTPS implicite" }));
    expect(ftpAddress()).toHaveProperty("value", "ftps://moi@ftp.exemple.fr:21/www");
    expect((await ftpApplied())?.[2]).toMatchObject({ port: 21 });
  } finally {
    delete forms.c6;
  }
});

test("Aucun : FTP simple: ftp:// in the address and the warning in coral in the 990 hint's place; ftp:// typed chooses it", async () => {
  try {
    await ftpShown(ftpForm);
    fireEvent.click(screen.getByRole("radio", { name: "Aucun : FTP simple" }));
    expect(ftpAddress()).toHaveProperty("value", "ftp://moi@ftp.exemple.fr:21/www");
    const warning = screen.getByText("Sans chiffrement, le mot de passe et les fichiers passent en clair sur le réseau.");
    expect(warning.hasAttribute("data-refused")).toBe(true);
    expect(screen.queryByText("Le FTPS implicite utilise en général le port 990.")).toBeNull();
    fireEvent.change(ftpAddress(), { target: { value: "ftps://moi@ftp.exemple.fr:21/www" } });
    expect(screen.getByRole("radio", { name: "FTPS explicite" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(screen.getByRole("radio", { name: "FTPS implicite" }));
    // ftp:// typed over implicit FTPS: no encryption, the port not wanted back to 21
    fireEvent.change(ftpAddress(), { target: { value: "ftp://moi@ftp.exemple.fr:990/www" } });
    expect(screen.getByRole("radio", { name: "Aucun : FTP simple" }).getAttribute("aria-checked")).toBe("true");
    expect(ftpAddress()).toHaveProperty("value", "ftp://moi@ftp.exemple.fr:21/www");
  } finally {
    delete forms.c6;
  }
});

test("Anonyme (design-ux, a): the user leaves the address, the password lines hide; unticked, the user comes back", async () => {
  try {
    await ftpShown({ ...ftpForm, keeps: { password: true, passphrase: false } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Anonyme" }));
    expect(ftpAddress()).toHaveProperty("value", "ftps://ftp.exemple.fr:21/www");
    expect(screen.queryByLabelText("Mot de passe")).toBeNull();
    expect(screen.queryByRole("checkbox", { name: /Retenir le mot de passe/ })).toBeNull();
    const apply = await ftpApplied();
    expect(apply?.[2]).toMatchObject({ anonymous: true, user: "" });
    expect(apply?.[3]).toBeNull();
    fireEvent.click(screen.getByRole("checkbox", { name: "Anonyme" }));
    expect(ftpAddress()).toHaveProperty("value", "ftps://moi@ftp.exemple.fr:21/www");
    expect(document.activeElement).toBe(ftpAddress());
    expect(screen.getByLabelText("Mot de passe")).toHaveProperty("value", "");
    // utilisateur@ typed unticks it
    fireEvent.click(screen.getByRole("checkbox", { name: "Anonyme" }));
    fireEvent.change(ftpAddress(), { target: { value: "ftps://bob@ftp.exemple.fr:21/www" } });
    expect(screen.getByRole("checkbox", { name: "Anonyme" }).getAttribute("aria-checked")).toBe("false");
  } finally {
    delete forms.c6;
  }
});

test("FTP, Rust's refusals of the host, the port or the user show under the address, and go as it changes", async () => {
  try {
    await ftpShown(ftpForm);
    answer.next = { id: null, line: null, refusals: [{ field: "user", text: "Indiquez un utilisateur." }], gone: false };
    fireEvent.change(ftpAddress(), { target: { value: "ftps://ftp.exemple.fr:21/www" } });
    await ftpApplied();
    expect(hintOf("Adresse")).toBe("Indiquez un utilisateur.");
    fireEvent.change(ftpAddress(), { target: { value: "ftps://moi@ftp.exemple.fr:21/www" } });
    expect(hintOf("Adresse")).toBe("ftps:// choisit le chiffrement ; ftp:// sans chiffrement est accepté mais signalé.");
  } finally {
    delete forms.c6;
  }
});

test("FTP, a password kept: dots for the account saved only; another user, host or port used, none (as SFTP's)", async () => {
  try {
    await ftpShown({ ...ftpForm, keeps: { password: true, passphrase: false } });
    const dots = () => document.querySelector<HTMLInputElement>('input[aria-label="Mot de passe"]')!.placeholder;
    expect(dots()).toBe("••••••••••");
    fireEvent.change(ftpAddress(), { target: { value: "ftps://bob@ftp.exemple.fr:21/www" } });
    expect(dots()).toBe("");
    fireEvent.change(ftpAddress(), { target: { value: "ftps://moi@FTP.exemple.fr:21/" } });
    expect(dots()).toBe("••••••••••");
    // implicit FTPS uses 990: another server for Rust, which forgets the password
    fireEvent.click(screen.getByRole("radio", { name: "FTPS implicite" }));
    expect(dots()).toBe("");
  } finally {
    delete forms.c6;
  }
});

test("a new FTP connection (design-ux, c): the example, FTPS explicite and Passif, Nom from the host, no port typed none sent", async () => {
  await shown({ offered: ["smb", "ftp"] });
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
  const address = ftpAddress();
  expect(address.getAttribute("placeholder")).toBe("ftps://utilisateur@serveur/dossier");
  expect(document.activeElement).toBe(address);
  expect(hintOf("Adresse")).toBe("ftps:// choisit le chiffrement ; ftp:// sans chiffrement est accepté mais signalé.");
  expect(screen.getByRole("radio", { name: "FTPS explicite" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("radio", { name: "Passif" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("checkbox", { name: "Anonyme" }).getAttribute("aria-checked")).toBe("false");
  expect(screen.getByRole("checkbox", { name: /Retenir le mot de passe/ }).getAttribute("aria-checked")).toBe("true");
  const labels = [...document.querySelectorAll(".hold-conn-label")].map((l) => l.textContent);
  expect(labels).toEqual(["Nom", "Adresse", "Chiffrement", "Bastion", "Proxy", "Mode", "Dossier", "", "Mot de passe", ""]);
  fireEvent.change(address, { target: { value: "ftps://moi@ftp.exemple.fr/www" } });
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "ftp.exemple.fr");
  // no port typed: implicit FTPS adds none (rule 5)
  fireEvent.click(screen.getByRole("radio", { name: "FTPS implicite" }));
  expect(ftpAddress()).toHaveProperty("value", "ftps://moi@ftp.exemple.fr/www");
  fireEvent.change(screen.getByLabelText("Mot de passe"), { target: { value: "secret" } });
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  const create = calls.find((c) => c[0] === "create");
  expect(create?.[1]).toMatchObject({
    kind: "ftp",
    name: "ftp.exemple.fr",
    host: "ftp.exemple.fr",
    user: "moi",
    start: "/www",
    tls: "implicit",
    passive: true,
  });
  expect(create?.[1]).not.toHaveProperty("port");
  expect(create?.[2]).toBe("secret");
});

/** A saved S3 connection, as Rust gives its form (dev-back2's contract, PR 11): no secret, the bucket apart. */
const s3Form = {
  id: "c7",
  name: "archives-compat",
  kind: "s3",
  group: null,
  remember: true,
  start: "",
  service: "compatible",
  endpoint: "https://s3.exemple.lan:9000",
  region: "garage",
  pathStyle: true,
  bucket: "archives",
  access: "keys",
  profile: "",
  accessKeyId: "EXEMPLEACCESSKEY0001",
  keeps: { secretKey: true, password: false, passphrase: false },
};
const withS3: ConnectionsView = {
  ...connections,
  list: [
    ...connections.list,
    { id: "c7", name: "archives-compat", kind: "s3", group: null, address: "s3://archives", letter: null, inDrives: false, ftps: false, via: null },
  ],
};

test("a new S3 connection: s3://bucket, Amazon, the first profile, Nom from the bucket; Créer sends the bucket (design-ux, PR 11)", async () => {
  await shown({ offered: ["smb", "s3"] });
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
  await act(async () => {});
  const address = screen.getByRole("textbox", { name: "Adresse" });
  expect(address.getAttribute("placeholder")).toBe("s3://bucket");
  expect(hintOf("Adresse")).toBe("Une adresse s3:// collée remplit le bucket et la région.");
  expect(screen.getByRole("radio", { name: "Amazon S3" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("button", { name: "Région" }).textContent).toContain("us-east-1 · Virginie du Nord");
  expect(screen.getByRole("radio", { name: "Profil AWS" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByRole("button", { name: "Profil" }).textContent).toContain("default");
  expect(hintOf("Profil")).toBe("Lu dans %USERPROFILE%\\.aws : Hold ne copie pas ses clés.");
  expect(screen.queryByRole("textbox", { name: "Point d’accès" })).toBeNull();
  fireEvent.change(address, { target: { value: "s3://photos-famille" } });
  expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "photos-famille");
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  const create = calls.find((c) => c[0] === "create");
  expect(create?.[1]).toMatchObject({
    kind: "s3",
    name: "photos-famille",
    bucket: "photos-famille",
    service: "amazon",
    access: "profile",
    profile: "default",
  });
  expect(create?.[1]).not.toHaveProperty("address");
  // (the region left empty: hold-s3 takes the profile's)
  expect(create?.[1]).toMatchObject({ region: "" });
  expect(create?.[2]).toBeNull();
});

test("a saved compatible S3 with keys: Point d’accès, Région and the path style, the secret key's dots for that key only (design-ux, PR 11)", async () => {
  forms.c7 = s3Form;
  try {
    await shown({ view: withS3, offered: ["smb", "s3"] });
    await act(async () => fireEvent.click(screen.getByText("archives-compat")));
    expect(screen.getByRole("textbox", { name: "Adresse" })).toHaveProperty("value", "s3://archives");
    expect(screen.getByRole("radio", { name: "Autre service compatible S3" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByRole("textbox", { name: "Point d’accès" })).toHaveProperty("value", "https://s3.exemple.lan:9000");
    expect(hintOf("Point d’accès")).toBe("L’adresse que donne le fournisseur (MinIO, Wasabi, Scaleway, R2…).");
    // (no help under the address on a compatible service: nothing fills its region; design-ux 13:06Z)
    expect(hintOf("Adresse")).toBeUndefined();
    expect(screen.getByRole("textbox", { name: "Région" })).toHaveProperty("value", "garage");
    expect(screen.getByRole("checkbox", { name: "Adresse avec le bucket dans le chemin" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByRole("textbox", { name: "Clé d’accès" })).toHaveProperty("value", "EXEMPLEACCESSKEY0001");
    const secret = () => document.querySelector<HTMLInputElement>('input[aria-label="Clé secrète"]')!;
    expect(secret().placeholder).toBe("••••••••••");
    expect(screen.getByRole("checkbox", { name: /Retenir la clé secrète/ }).getAttribute("aria-checked")).toBe("true");
    // another key: the kept secret is not its
    fireEvent.change(screen.getByRole("textbox", { name: "Clé d’accès" }), { target: { value: "EXEMPLEAUTRE" } });
    expect(secret().placeholder).toBe("");
    fireEvent.change(screen.getByRole("textbox", { name: "Clé d’accès" }), { target: { value: "EXEMPLEACCESSKEY0001" } });
    expect(secret().placeholder).toBe("••••••••••");
    // a secret typed goes as the password, never in the form; the address goes back as the bucket
    fireEvent.change(secret(), { target: { value: "s3cr3t" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
    const apply = calls.find((c) => c[0] === "apply");
    expect(apply?.[2]).toMatchObject({ bucket: "archives", endpoint: "https://s3.exemple.lan:9000", accessKeyId: "EXEMPLEACCESSKEY0001" });
    expect(apply?.[2]).not.toHaveProperty("address");
    expect(apply?.[2]).not.toHaveProperty("keeps");
    expect(apply?.[3]).toBe("s3cr3t");
  } finally {
    delete forms.c7;
  }
});

test("S3 without any AWS profile: a new one takes « Clés d’accès »; « Profil » shows « Aucun profil », greyed (design-ux 5)", async () => {
  s3Profiles.list = [];
  try {
    await shown({ offered: ["smb", "s3"] });
    fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
    fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
    await act(async () => {});
    expect(screen.getByRole("radio", { name: "Clés d’accès" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(screen.getByRole("radio", { name: "Profil AWS" }));
    const profile = screen.getByRole("button", { name: "Profil" });
    expect(profile.textContent).toContain("Aucun profil");
    expect(profile).toHaveProperty("disabled", true);
  } finally {
    s3Profiles.list = ["default", "perso"];
  }
});

test("the S3 component absent or not answering: Rust's short line in coral under an S3 address (design-ux, composant S3)", async () => {
  forms.c7 = s3Form;
  try {
    const line = "Le composant S3 de Hold ne répond pas : réinstallez Hold pour le réparer.";
    await shown({ view: { ...withS3, s3: { state: "mute", card: null, line: null, short: line } }, offered: ["smb", "s3"] });
    await act(async () => fireEvent.click(screen.getByText("archives-compat")));
    expect(hintOf("Adresse")).toBe(line);
  } finally {
    delete forms.c7;
  }
});

test("design-ux (b'): an Amazon address pasted, the list takes the bucket's region Amazon gives; none, or a region picked by hand meanwhile, keeps it", async () => {
  s3Profiles.region = (bucket) => Promise.resolve(bucket === "photos-famille" ? "eu-west-3" : null);
  try {
    await shown({ offered: ["smb", "s3"] });
    fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
    fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
    await act(async () => {});
    const region = () => screen.getByRole("button", { name: "Région" }).textContent;
    fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "s3://photos-famille" } });
    expect(region()).toContain("us-east-1"); // (nothing meanwhile)
    await waitFor(() => expect(region()).toContain("eu-west-3 · Paris"));
    expect(calls.filter((c) => c[0] === "bucketRegion")).toEqual([["bucketRegion", "photos-famille"]]);
    // no answer: the region stays
    fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "s3://inconnu" } });
    await act(async () => new Promise((r) => setTimeout(r, 500)));
    expect(region()).toContain("eu-west-3 · Paris");
    // a region picked by hand before the answer: the late answer is kept out
    let answer: (r: string | null) => void = () => {};
    s3Profiles.region = () => new Promise((r) => (answer = r));
    fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "s3://photos-famille" } });
    await act(async () => new Promise((r) => setTimeout(r, 500)));
    fireEvent.click(screen.getByRole("button", { name: "Région" }));
    fireEvent.click(screen.getByRole("option", { name: "eu-west-1 · Irlande" }));
    await act(async () => answer("eu-west-3"));
    expect(region()).toContain("eu-west-1 · Irlande");
  } finally {
    s3Profiles.region = () => Promise.reject(new Error("no command s3_bucket_region"));
  }
});

test("design-ux (b'): no question for a compatible service, nor without the command (the region stays)", async () => {
  await shown({ offered: ["smb", "s3"] });
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
  await act(async () => {});
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "s3://photos-famille" } });
  await act(async () => new Promise((r) => setTimeout(r, 500)));
  expect(screen.getByRole("button", { name: "Région" }).textContent).toContain("us-east-1");
  calls.length = 0;
  fireEvent.click(screen.getByRole("radio", { name: "Autre service compatible S3" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "s3://archives" } });
  await act(async () => new Promise((r) => setTimeout(r, 500)));
  expect(calls.filter((c) => c[0] === "bucketRegion")).toEqual([]);
  expect(screen.getByRole("textbox", { name: "Région" })).toHaveProperty("value", "");
});

test("review-qa M1: the bucket's region answering late changes the region only, what was typed meanwhile stays", async () => {
  let answer: (r: string | null) => void = () => {};
  s3Profiles.region = () => new Promise((r) => (answer = r));
  try {
    await shown({ offered: ["smb", "s3"] });
    fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
    fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
    await act(async () => {});
    fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "s3://photos-famille" } });
    await act(async () => new Promise((r) => setTimeout(r, 500)));
    fireEvent.click(screen.getByRole("radio", { name: "Clés d’accès" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Clé d’accès" }), { target: { value: "EXEMPLEACCESSKEY0001" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Nom" }), { target: { value: "mes-photos" } });
    await act(async () => answer("eu-west-3"));
    expect(screen.getByRole("button", { name: "Région" }).textContent).toContain("eu-west-3 · Paris");
    expect(screen.getByRole("radio", { name: "Clés d’accès" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByRole("textbox", { name: "Clé d’accès" })).toHaveProperty("value", "EXEMPLEACCESSKEY0001");
    expect(screen.getByRole("textbox", { name: "Nom" })).toHaveProperty("value", "mes-photos");
  } finally {
    s3Profiles.region = () => Promise.reject(new Error("no command s3_bucket_region"));
  }
});

test("design-ux 4 (13:04Z): the list shows the chosen profile's region, the one hold-s3 takes; another profile, its own; none, us-east-1", async () => {
  s3Profiles.list = [
    { name: "default", region: null },
    { name: "perso", region: "eu-west-3" },
  ];
  forms.c7 = { ...s3Form, service: "amazon", endpoint: "", region: "", access: "profile", profile: "perso", accessKeyId: "" };
  try {
    await shown({ view: withS3, offered: ["smb", "s3"] });
    await act(async () => fireEvent.click(screen.getByText("archives-compat")));
    await act(async () => {});
    const region = () => screen.getByRole("button", { name: "Région" }).textContent;
    expect(region()).toContain("eu-west-3 · Paris");
    fireEvent.click(screen.getByRole("button", { name: "Profil" }));
    fireEvent.click(screen.getByRole("option", { name: "default" }));
    expect(region()).toContain("us-east-1 · Virginie du Nord");
    // (shown, not written: hold-s3 takes the profile's)
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
    expect(calls.find((c) => c[0] === "apply")?.[2]).toMatchObject({ profile: "default", region: "" });
  } finally {
    s3Profiles.list = ["default", "perso"];
    delete forms.c7;
  }
});

test("a port typed outside 1 to 65535 is refused by the view, Rust's text, and the others pass (recette 1.6)", () => {
  expect(PORT_REFUSAL).toBe("Le port est un nombre de 1 à 65535.");
  const refused = { field: "port", text: "Le port est un nombre de 1 à 65535." };
  expect(portRefusal({ kind: "sftp", address: "sftp://x@192.0.2.10:70000/" })).toEqual(refused);
  expect(portRefusal({ kind: "sftp", address: "sftp://x@192.0.2.10:0/" })).toEqual(refused);
  expect(portRefusal({ kind: "ftp", address: "ftps://moi@ftp.exemple.fr:70000/www" })).toEqual(refused);
  expect(portRefusal({ kind: "sftp", address: "sftp://x@192.0.2.10:65535/" })).toBeNull();
  expect(portRefusal({ kind: "sftp", address: "sftp://x@192.0.2.10:1/" })).toBeNull();
  expect(portRefusal({ kind: "sftp", address: "sftp://x@192.0.2.10/" })).toBeNull();
  expect(portRefusal({ kind: "ftp", address: "ftps://moi@ftp.exemple.fr:21/www" })).toBeNull();
  expect(portRefusal({ kind: "smb", share: "\\\\nas\\photos" })).toBeNull();
});

test("a new SFTP connection on port 70000: « Créer » sends nothing, the refusal under Adresse, gone as it changes (recette 1.6)", async () => {
  await shown({ offered: ["smb", "sftp"] });
  fireEvent.click(screen.getByRole("button", { name: "Nouvelle connexion" }));
  fireEvent.keyDown(screen.getAllByRole("radio")[0]!, { key: "é", code: "Digit2" });
  const address = screen.getByRole("textbox", { name: "Adresse" });
  fireEvent.change(address, { target: { value: "sftp://x@192.0.2.10:70000/" } });
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  expect(calls.find((c) => c[0] === "create")).toBeUndefined();
  expect(hintOf("Adresse")).toBe("Le port est un nombre de 1 à 65535.");
  expect(address.closest(".hold-conn-cell")?.querySelector(".hold-conn-hint")?.getAttribute("data-refused")).toBe("true");
  // « Tester » does not try the default port either
  fireEvent.click(screen.getByRole("button", { name: "Tester" }));
  expect(calls.find((c) => c[0] === "test")).toBeUndefined();
  fireEvent.change(address, { target: { value: "sftp://x@192.0.2.10:2222/" } });
  expect(hintOf("Adresse")).not.toBe("Le port est un nombre de 1 à 65535.");
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Créer" })));
  expect(calls.find((c) => c[0] === "create")?.[1]).toMatchObject({ kind: "sftp", host: "192.0.2.10", port: 2222 });
});

test("a saved SFTP connection moved to port 70000: « Appliquer » sends nothing and says why (recette 1.6)", async () => {
  try {
    forms.c5 = sftpForm;
    await shown({ view: withSftp, offered: ["smb", "sftp"] });
    await act(async () => fireEvent.click(screen.getByText("vps-prod")));
    fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "sftp://deploy@vps-prod.exemple.fr:70000/var/www/site" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
    expect(calls.find((c) => c[0] === "apply")).toBeUndefined();
    expect(hintOf("Adresse")).toBe("Le port est un nombre de 1 à 65535.");
    expect(screen.queryByText("Appliqué.")).toBeNull();
  } finally {
    delete forms.c5;
  }
});

test("an SFTP refusal of Rust on the host or the port shows under Adresse too (recette 1.6)", async () => {
  try {
    forms.c5 = sftpForm;
    await shown({ view: withSftp, offered: ["smb", "sftp"] });
    await act(async () => fireEvent.click(screen.getByText("vps-prod")));
    answer.next = { id: null, line: null, refusals: [{ field: "host", text: "Indiquez un hôte." }], gone: false };
    fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "sftp://deploy@:22/" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
    expect(hintOf("Adresse")).toBe("Indiquez un hôte.");
  } finally {
    delete forms.c5;
  }
});

test("an FTP connection moved to port 70000: « Appliquer » sends nothing and says why (recette 1.6)", async () => {
  try {
    await ftpShown(ftpForm);
    fireEvent.change(ftpAddress(), { target: { value: "ftps://moi@ftp.exemple.fr:70000/www" } });
    expect(await ftpApplied()).toBeUndefined();
    expect(hintOf("Adresse")).toBe("Le port est un nombre de 1 à 65535.");
  } finally {
    delete forms.c6;
  }
});

/** The labels of a card, an empty one left out. */
const cardLabels = (name: string) =>
  [...screen.getByRole("region", { name }).querySelectorAll(".hold-conn-label")].map((l) => l.textContent).filter(Boolean);

test("each kind's page: its fields in the cards « Serveur » and « Identification », in the spec's order", async () => {
  const base = { group: null, remember: true, hostKey: null };
  forms.k1 = {
    ...base,
    id: "k1",
    name: "k",
    kind: "sftp",
    host: "vps.exemple.fr",
    user: "alice",
    address: "sftp://alice@vps.exemple.fr",
    auth: "password",
    key: "",
  };
  forms.k2 = {
    ...base,
    id: "k2",
    name: "k",
    kind: "ftp",
    host: "ftp.exemple.fr",
    user: "alice",
    start: "",
    tls: "explicit",
    passive: true,
    anonymous: false,
  };
  forms.k3 = {
    ...base,
    id: "k3",
    name: "k",
    kind: "s3",
    address: "s3://photos",
    service: "compatible",
    endpoint: "https://s3.exemple.fr",
    region: "",
    access: "keys",
    accessKeyId: "A",
    pathStyle: false,
  };
  forms.k4 = { ...base, id: "k4", name: "k", kind: "smb", share: "\\\\nas\\photos", account: "other", user: "alice", letter: null };
  const expected: [string, string[], string[]][] = [
    ["k1", ["Nom", "Adresse", "Bastion", "Dossier"], ["Authentification", "Mot de passe", "Empreinte de l’hôte"]],
    ["k2", ["Nom", "Adresse", "Chiffrement", "Bastion", "Proxy", "Mode", "Dossier"], ["Mot de passe"]],
    ["k3", ["Nom", "Adresse", "Service", "Point d’accès", "Région", "Bastion", "Dossier"], ["Accès", "Clé d’accès", "Clé secrète"]],
    ["k4", ["Nom", "Adresse", "Lettre de lecteur", "Dossier"], ["Compte", "Utilisateur", "Mot de passe"]],
  ];
  try {
    for (const [id, server, sign] of expected) {
      await shown({ view: listed([[id, "k", null]], []) });
      await open("k");
      expect(cardLabels("Serveur")).toEqual(server);
      expect(cardLabels("Identification")).toEqual(sign);
      cleanup();
    }
  } finally {
    for (const [id] of expected) delete forms[id];
  }
});

test("the page's title follows the name typed, « Nouvelle connexion » without one", async () => {
  await shown();
  await open("depot");
  const title = () => screen.getByRole("heading", { level: 1 }).textContent;
  expect(title()).toBe("depot");
  fireEvent.change(nameField()!, { target: { value: "archives" } });
  expect(title()).toBe("archives");
  fireEvent.change(nameField()!, { target: { value: "" } });
  expect(title()).toBe("Nouvelle connexion");
});

const NESTED = ["Travail", "Travail/Prod", "Perso"];
const folderField = () => screen.getByRole<HTMLInputElement>("combobox", { name: "Dossier" });
const folderOptions = () => screen.queryAllByRole("option").map((o) => o.textContent);
const typeFolder = (value: string) => fireEvent.change(folderField(), { target: { value } });
const applied = async () => {
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Appliquer" })));
  return calls.filter((c) => c[0] === "apply").at(-1)?.[2] as { group: string | null };
};

test("« Dossier » proposes the folders as « Travail / Prod » and sends the path of the one picked", async () => {
  await shown({ view: { ...connections, groups: NESTED } });
  await open("photos (nas)");
  expect(folderField().value).toBe("Perso");
  expect(screen.getByText("Un dossier qui n’existe pas est créé. « / » fait un sous-dossier : Travail/Documents/Production.")).toBeTruthy();
  // unchanged: every folder, not only the one that matches
  fireEvent.click(folderField());
  expect(folderOptions()).toEqual(["Travail", "Travail / Prod", "Perso"]);
  typeFolder("prod");
  expect(folderOptions()).toEqual(["Travail / Prod"]);
  fireEvent.click(screen.getByRole("option", { name: "Travail / Prod" }));
  expect(folderField().value).toBe("Travail / Prod");
  expect((await applied()).group).toBe("Travail/Prod");
});

test("« Dossier » keeps a free text, cleans it, and sends null once emptied", async () => {
  await shown({ view: { ...connections, groups: NESTED } });
  await open("photos (nas)");
  typeFolder(" Travail /  / Archives / ");
  expect(folderField().value).toBe(" Travail /  / Archives / ");
  fireEvent.blur(folderField());
  expect(folderField().value).toBe("Travail / Archives");
  expect((await applied()).group).toBe("Travail/Archives");
  typeFolder(" / ");
  expect((await applied()).group).toBeNull();
});

test("« Dossier » typed as the folder it already is, is no change", async () => {
  await shown({ view: { ...connections, groups: NESTED } });
  await open("photos (nas)");
  typeFolder("Travail / Prod");
  expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", false);
  typeFolder(" Perso ");
  fireEvent.blur(folderField());
  expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", true);
});

test("Rust's refusal under `group` shows under « Dossier »", async () => {
  await shown();
  await open("photos (nas)");
  typeFolder("Ailleurs");
  answer.next = { id: null, line: null, refusals: [{ field: "group", text: "Nom de dossier refusé." }], gone: false } as unknown as FormAnswer;
  await applied();
  expect(folderField().closest(".hold-conn-cell")!.querySelector("[data-refused]")!.textContent).toBe("Nom de dossier refusé.");
});

test("a folder typed in another case is the folder itself: no change, and its spelling is what is sent", async () => {
  await shown({ view: { ...connections, groups: NESTED } });
  await open("photos (nas)");
  typeFolder("perso");
  expect(folderField().value).toBe("perso");
  expect(screen.getByRole("button", { name: "Appliquer" })).toHaveProperty("disabled", true);
  fireEvent.blur(folderField());
  expect(folderField().value).toBe("Perso");
  typeFolder("travail / PROD");
  expect((await applied()).group).toBe("Travail/Prod");
  // an unknown child takes its parent's spelling
  typeFolder("travail/Neuf");
  expect((await applied()).group).toBe("Travail/Neuf");
});

test("« Dossier » is described by the hint under it, then by Rust's refusal", async () => {
  await shown();
  await open("photos (nas)");
  const described = () => document.getElementById(folderField().getAttribute("aria-describedby") ?? "")?.textContent;
  expect(described()).toBe("Un dossier qui n’existe pas est créé. « / » fait un sous-dossier : Travail/Documents/Production.");
  typeFolder("Ailleurs");
  answer.next = { id: null, line: null, refusals: [{ field: "group", text: "Nom de dossier refusé." }], gone: false } as unknown as FormAnswer;
  await applied();
  expect(described()).toBe("Nom de dossier refusé.");
});
