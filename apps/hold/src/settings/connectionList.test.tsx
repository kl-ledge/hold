// @vitest-environment jsdom
import { act, cleanup, createEvent, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ConnectionsView, FormAnswer } from "../lib/snapshot";

const calls: unknown[][] = [];
/** What Rust answers to the folders' commands; a pending answer to hold it back. */
const rust: { create: string; rename: (path: string, name: string) => Promise<string>; move: string | null; remove: () => Promise<void> } = {
  create: "Nouveau dossier",
  rename: () => Promise.resolve(""),
  move: null,
  remove: () => Promise.resolve(),
};
/** What « Créer » answers. */
const created: { next: () => Promise<FormAnswer> } = { next: () => Promise.reject(new Error("not asked")) };
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.resolve(null) }));
vi.mock("../lib/ipc", () => ({
  intents: {
    connectionForm: () => new Promise(() => {}), // (not answered yet)
    connectionServerKept: () => Promise.resolve(null),
    connectionCreate: (form: unknown) => (calls.push(["create", form]), created.next()),
    connectionTestClear: () => Promise.resolve(),
    connectionMove: (...a: unknown[]) => (calls.push(["move", ...a]), Promise.resolve()),
    connectionPlace: (...a: unknown[]) => (calls.push(["place", ...a]), Promise.resolve()),
    connectionFolderCreate: (parent: string | null) => (calls.push(["folderCreate", parent]), Promise.resolve(rust.create)),
    connectionFolderRename: (path: string, name: string) => (calls.push(["folderRename", path, name]), rust.rename(path, name)),
    connectionFolderMove: (...a: unknown[]) => (calls.push(["folderMove", ...a]), Promise.resolve(rust.move)),
    connectionFolderRemove: (path: string) => (calls.push(["folderRemove", path]), rust.remove()),
  },
}));

const { ConnectionsSection } = await import("./connections");

/** A snapshot: the connections as `[id, folder]`, each named by its id, and the folders. */
const view = (list: [string, string | null][], groups: string[]): ConnectionsView => ({
  list: list.map(([id, group]) => ({
    id,
    name: id,
    kind: "smb",
    group,
    address: `\\\\srv.exemple.lan\\${id}`,
    letter: null,
    inDrives: false,
    ftps: false,
    via: null,
  })),
  groups,
  sessions: [],
  trial: null,
  bastions: [],
  bastionsFolded: false,
  bastionTrial: null,
});

/** `Travail` only holds folders: it lives in the paths of its two. */
const GROUPS = ["Travail", "Travail/Prod", "Travail/Recette", "Perso"];
const WORK = view(
  [
    ["seul", null],
    ["api", "Travail/Prod"],
    ["web", "Travail/Prod"],
    ["essai", "Travail/Recette"],
    ["photos", "Perso"],
  ],
  GROUPS,
);

async function shown(first = WORK) {
  const guard = { current: null as ((go: () => void) => boolean) | null };
  const back = { current: null as (() => boolean) | null };
  const element = (v: ConnectionsView, locked: boolean) => (
    <ConnectionsSection connections={v} offered={["smb"]} go={null} locked={locked} openIn={null} guard={guard} back={back} />
  );
  const { rerender } = render(element(first, false));
  await act(async () => {});
  /** The next snapshot. */
  const again = async (v: ConnectionsView, locked = false) => {
    rerender(element(v, locked));
    await act(async () => {});
  };
  return { again, guard, back };
}

const button = (name: string) => screen.getByRole("button", { name });
const more = (path: string) => button(`Autres actions sur ${path}`);
const ancestor = (path: string) => screen.getAllByRole("button", { name: `Actions sur ${path}` })[0]!;
const menu = () => screen.queryByRole("menu");
const entries = () => within(screen.getByRole("menu")).getAllByRole("menuitem");
const texts = () => entries().map((e) => e.textContent);
const click = (el: Element) => act(async () => void fireEvent.click(el));
const press = (el: Element, key: string, more = {}) => act(async () => void fireEvent.keyDown(el, { key, ...more }));
const pick = (text: string) => click(within(screen.getByRole("menu")).getByRole("menuitem", { name: text }));
const field = () => screen.queryByRole<HTMLInputElement>("textbox", { name: "Nom du dossier" });
const heading = (path: string) => button(path);
const row = (name: string) => screen.getByText(name, { selector: ".hold-conn-name" }).closest<HTMLElement>(".hold-conn-row")!;
const rows = () => [...document.querySelectorAll(".hold-conn-row .hold-conn-name")].map((n) => n.textContent);
const block = (path: string) => heading(path).closest<HTMLElement>("section")!;
const filter = (value: string) => fireEvent.change(screen.getByRole("searchbox", { name: "Filtrer" }), { target: { value } });
const type = (value: string) => fireEvent.change(field()!, { target: { value } });
const focused = () => document.activeElement;
/** What a person's gesture sent. */
const sent = () => calls.filter((c) => c[0] !== "create");

beforeEach(() => {
  calls.length = 0;
  rust.create = "Nouveau dossier";
  rust.rename = (path, name) => Promise.resolve([...path.split("/").slice(0, -1), name.trim()].join("/"));
  rust.move = null;
  rust.remove = () => Promise.resolve();
});
afterEach(cleanup);

const FIVE = ["Nouveau sous-dossier", "Nouvelle connexion ici", "Renommer", "Déplacer vers…", "Supprimer le dossier"];

test("« … », a parent in the path and a right click open the same menu, on the folder clicked", async () => {
  await shown();
  await click(more("Travail / Prod"));
  expect(texts()).toEqual(FIVE);
  expect(more("Travail / Prod").getAttribute("aria-expanded")).toBe("true");
  await pick("Supprimer le dossier");
  expect(menu()).toBeNull();
  await click(ancestor("Travail"));
  expect(texts()).toEqual(FIVE);
  await pick("Supprimer le dossier");
  await act(async () => void fireEvent.contextMenu(heading("Perso")));
  expect(texts()).toEqual(FIVE);
  await pick("Supprimer le dossier");
  await act(async () => void fireEvent.contextMenu(ancestor("Travail")));
  await pick("Supprimer le dossier");
  expect(sent()).toEqual([
    ["folderRemove", "Travail/Prod"],
    ["folderRemove", "Travail"],
    ["folderRemove", "Perso"],
    ["folderRemove", "Travail"],
  ]);
});

test("the menu by its keys: ↑ ↓ go round, Échap gives the button back and does not leave, a click elsewhere closes", async () => {
  const { back } = await shown();
  act(() => more("Perso").focus());
  await click(more("Perso"));
  expect(focused()).toBe(entries()[0]);
  await press(focused()!, "ArrowUp");
  expect(focused()).toBe(entries()[4]);
  await press(focused()!, "ArrowDown");
  expect(focused()).toBe(entries()[0]);
  const escape = createEvent.keyDown(focused()!, { key: "Escape" });
  await act(async () => void fireEvent(focused()!, escape));
  expect(escape.defaultPrevented).toBe(true);
  expect(menu()).toBeNull();
  expect(focused()).toBe(more("Perso"));
  await click(more("Perso"));
  fireEvent.mouseDown(document.body);
  expect(menu()).toBeNull();
  // the same button closes it too
  await click(more("Perso"));
  fireEvent.mouseDown(more("Perso"));
  await click(more("Perso"));
  expect(menu()).toBeNull();
  expect(back.current?.()).toBe(false);
});

test("the menu stays in the window", async () => {
  await shown();
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    return (this.getAttribute("role") === "menu" ? { width: 230, height: 180 } : { left: 0, right: 20, top: 750, bottom: 760 }) as unknown as DOMRect;
  });
  await click(more("Perso"));
  const { left, top } = screen.getByRole("menu").style;
  vi.restoreAllMocks();
  expect([left, top]).toEqual(["4px", `${window.innerHeight - 184}px`]);
});

test("« Nouveau sous-dossier »: its name is edited, selected, once the snapshot has it", async () => {
  const { again } = await shown();
  rust.create = "Travail/Nouveau dossier";
  await click(ancestor("Travail"));
  await pick("Nouveau sous-dossier");
  expect(sent()).toEqual([["folderCreate", "Travail"]]);
  expect(field()).toBeNull();
  await again(view([["api", "Travail/Prod"]], ["Travail", "Travail/Prod", "Travail/Nouveau dossier"]));
  expect(field()!.value).toBe("Nouveau dossier");
  expect(focused()).toBe(field());
  expect([field()!.selectionStart, field()!.selectionEnd]).toEqual([0, 15]);
  // Échap keeps the name it has, sends nothing, and leaves the keyboard on its heading
  type("Brouillon");
  await press(field()!, "Escape");
  expect(field()).toBeNull();
  expect(sent()).toHaveLength(1);
  expect(focused()).toBe(heading("Travail / Nouveau dossier"));
});

test("« Nouveau dossier » makes one at the root, « Sous-dossier » in its block's folder; the filter goes, to show it", async () => {
  const { again } = await shown();
  filter("photos");
  await click(button("Nouveau dossier"));
  await again({ ...WORK, groups: [...GROUPS, "Nouveau dossier"] });
  expect(screen.getByRole<HTMLInputElement>("searchbox").value).toBe("");
  expect(field()!.value).toBe("Nouveau dossier");
  await press(field()!, "Enter");
  expect(sent()).toEqual([["folderCreate", null]]);
  rust.create = "Perso/Nouveau dossier";
  await click(button("Sous-dossier dans Perso"));
  expect(sent()[1]).toEqual(["folderCreate", "Perso"]);
  // the snapshot before the answer does as well
  await again({ ...WORK, groups: [...GROUPS, "Perso/Nouveau dossier", "Nouveau dossier"] });
  expect(block("Perso").nextElementSibling!.contains(field())).toBe(true);
});

test("« Renommer »: Entrée sends the name; the fold follows, and the keyboard goes to the heading", async () => {
  const { again } = await shown();
  await click(heading("Travail / Prod"));
  expect(rows()).toEqual(["seul", "essai", "photos"]);
  await click(more("Travail / Prod"));
  await pick("Renommer");
  expect(field()!.value).toBe("Prod");
  type("Live");
  await press(field()!, "Enter");
  expect(sent()).toEqual([["folderRename", "Travail/Prod", "Live"]]);
  await again(
    view(
      [
        ["seul", null],
        ["api", "Travail/Live"],
      ],
      ["Travail", "Travail/Live"],
    ),
  );
  expect(rows()).toEqual(["seul"]);
  expect(focused()).toBe(heading("Travail / Live"));
  // a folder made later under the old name is not folded: nothing was kept of it
  await again(view([["api", "Travail/Prod"]], ["Travail", "Travail/Prod"]));
  expect(rows()).toEqual(["api"]);
});

test("a parent renamed, the snapshot before the answer: the folds inside follow it", async () => {
  const { again } = await shown();
  await click(heading("Travail / Prod"));
  let answer: (path: string) => void = () => {};
  rust.rename = () => new Promise((r) => (answer = r));
  await click(ancestor("Travail"));
  await pick("Renommer");
  // edited once, in the first path that shows it
  expect(block("Travail / Prod").contains(field())).toBe(true);
  type("Boulot");
  await press(field()!, "Enter");
  await again(
    view(
      [
        ["api", "Boulot/Prod"],
        ["essai", "Boulot/Recette"],
      ],
      ["Boulot", "Boulot/Prod", "Boulot/Recette"],
    ),
  );
  expect(field()).toBeNull();
  await act(async () => answer("Boulot"));
  expect(rows()).toEqual(["essai"]);
  expect(focused()).toBe(ancestor("Boulot"));
});

test("a refusal shows under the field, which stays; it goes as the name changes", async () => {
  await shown();
  rust.rename = () => Promise.reject("Un dossier porte déjà ce nom.");
  await click(more("Travail / Prod"));
  await pick("Renommer");
  type("recette");
  await press(field()!, "Enter");
  expect(screen.getByRole("alert").textContent).toBe("Un dossier porte déjà ce nom.");
  expect(field()!.getAttribute("aria-invalid")).toBe("true");
  expect(focused()).toBe(field());
  type("recette 2");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("the field left keeps the name, the keyboard where it went; refused, the old name is back; unchanged, nothing is sent", async () => {
  await shown();
  const rename = async (name: string) => {
    await click(more("Perso"));
    await pick("Renommer");
    type(name);
    await act(async () => row("seul").focus());
  };
  await rename("Maison");
  expect(field()).toBeNull();
  expect(focused()).toBe(row("seul"));
  rust.rename = () => Promise.reject("Indiquez un nom.");
  await rename(" ");
  expect(field()).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(heading("Perso")).toBeTruthy();
  await rename("Perso ");
  expect(sent()).toEqual([
    ["folderRename", "Perso", "Maison"],
    ["folderRename", "Perso", " "],
  ]);
});

test("Entrée, then the field left while Rust has not answered: the name is sent once", async () => {
  await shown();
  let answer: (path: string) => void = () => {};
  rust.rename = () => new Promise((r) => (answer = r));
  await click(more("Perso"));
  await pick("Renommer");
  type("Maison");
  await press(field()!, "Enter");
  await act(async () => row("seul").focus());
  await act(async () => answer("Maison"));
  expect(sent()).toEqual([["folderRename", "Perso", "Maison"]]);
  expect(field()).toBeNull();
  expect(focused()).toBe(row("seul"));
});

test.each(["kept", "refused"])("the list left while a rename is pending: its answer (%s) does nothing and logs nothing", async (how) => {
  await shown();
  let end: { resolve: (path: string) => void; reject: (why: string) => void } = { resolve: () => {}, reject: () => {} };
  rust.rename = () => new Promise((resolve, reject) => (end = { resolve, reject }));
  await click(more("Perso"));
  await pick("Renommer");
  type("Maison");
  await press(field()!, "Enter");
  await click(screen.getByRole("tab", { name: "Bastions · 0" }));
  expect(field()).toBeNull();
  const at = focused();
  expect(at).toBe(screen.getByRole("tab", { name: "Bastions · 0" }));
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  try {
    await act(async () => (how === "kept" ? end.resolve("Maison") : end.reject("Un dossier porte déjà ce nom.")));
    expect(log).not.toHaveBeenCalled();
  } finally {
    log.mockRestore();
  }
  expect(focused()).toBe(at);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(sent()).toEqual([["folderRename", "Perso", "Maison"]]);
});

test("« Déplacer vers… »: the root and the folders allowed, by their paths; the keyboard follows the folder", async () => {
  const deep = view([["api", "Travail/Prod/Web"]], ["Travail", "Travail/Prod", "Travail/Prod/Web", "Travail/Recette", "Perso"]);
  const { again } = await shown(deep);
  await click(ancestor("Travail / Prod"));
  await pick("Déplacer vers…");
  expect(texts()).toEqual(["À la racine", "Travail / Recette", "Perso"]);
  expect(focused()).toBe(entries()[0]);
  await press(focused()!, "Escape");
  expect(menu()).toBeNull();
  expect(focused()).toBe(ancestor("Travail / Prod"));
  await click(ancestor("Travail / Prod"));
  await pick("Déplacer vers…");
  rust.move = "Prod";
  await pick("À la racine");
  expect(sent()).toEqual([["folderMove", "Travail/Prod", null]]);
  await again(view([["api", "Prod/Web"]], ["Travail", "Travail/Recette", "Perso", "Prod", "Prod/Web"]));
  expect(focused()).toBe(ancestor("Prod"));
});

test("a folder alone at the root has nowhere to go: « Déplacer vers… » is greyed", async () => {
  await shown(view([["photos", "Perso"]], ["Perso"]));
  await click(more("Perso"));
  expect(entries()[3]!.getAttribute("aria-disabled")).toBe("true");
  await pick("Déplacer vers…");
  expect(texts()).toEqual(FIVE);
});

test("« Supprimer le dossier » asks nothing; the keyboard goes to the parent's heading, else to the next block", async () => {
  const { again } = await shown(view([["api", "Travail"]], ["Travail", "Travail/Prod", "Perso"]));
  await click(more("Travail / Prod"));
  await pick("Supprimer le dossier");
  expect(screen.queryByRole("dialog")).toBeNull();
  await again(view([["api", "Travail"]], ["Travail", "Perso"]));
  expect(focused()).toBe(heading("Travail"));
  await click(more("Travail"));
  await pick("Supprimer le dossier");
  await again(view([["api", null]], ["Perso"]));
  expect(focused()).toBe(heading("Perso"));
  await click(more("Perso"));
  await pick("Supprimer le dossier");
  await again(view([["api", null]], []));
  expect(focused()).toBe(row("api"));
});

test("a snapshot about something else, before or after Rust's answer, does not take the keyboard from a folder being removed", async () => {
  const { again } = await shown();
  let answer = () => {};
  rust.remove = () => new Promise((r) => (answer = r));
  await click(more("Travail / Prod"));
  await pick("Supprimer le dossier");
  const same = () =>
    view(
      WORK.list.map((c) => [c.id, c.group]),
      [...GROUPS],
    );
  await again(same());
  await act(async () => answer());
  expect(focused()).toBe(more("Travail / Prod"));
  await again(same());
  expect(focused()).toBe(more("Travail / Prod"));
  await again(view([["api", "Travail"]], ["Travail", "Travail/Recette", "Perso"]));
  expect(focused()).toBe(heading("Travail"));
});

test("a folder removed whose namesake inside takes its path: the keyboard is not lost with the heading it was on", async () => {
  const { again } = await shown(view([["api", "Prod/Prod/Web"]], ["Prod", "Prod/Prod", "Prod/Prod/Web"]));
  await click(ancestor("Prod"));
  await pick("Supprimer le dossier");
  await again(view([["api", "Prod/Web"]], ["Prod", "Prod/Web"]));
  expect(focused()).toBe(heading("Prod / Web"));
});

test("a folded folder removed does not fold its parent; the ones inside keep theirs", async () => {
  const { again } = await shown(
    view(
      [
        ["a", "Travail"],
        ["b", "Travail/Prod"],
        ["c", "Travail/Prod/Web"],
      ],
      ["Travail", "Travail/Prod", "Travail/Prod/Web"],
    ),
  );
  await click(heading("Travail / Prod"));
  await click(heading("Travail / Prod / Web"));
  await click(more("Travail / Prod"));
  await pick("Supprimer le dossier");
  await again(
    view(
      [
        ["a", "Travail"],
        ["b", "Travail"],
        ["c", "Travail/Web"],
      ],
      ["Travail", "Travail/Web"],
    ),
  );
  expect(rows()).toEqual(["a", "b"]);
});

test("a folder gone while its menu or its name is open closes it", async () => {
  const { again } = await shown();
  const without = view([["seul", null]], ["Travail", "Travail/Prod"]);
  await click(more("Perso"));
  await again(without);
  expect(menu()).toBeNull();
  await again(WORK);
  expect(menu()).toBeNull();
  await click(more("Perso"));
  await pick("Renommer");
  await again(without);
  expect(field()).toBeNull();
  expect(focused()).toBe(heading("Travail / Prod"));
  await again(WORK);
  expect(field()).toBeNull();
  expect(sent()).toEqual([]);
});

test("settings.json does not read: no menu, no button, no drag; what was open closes", async () => {
  const { again } = await shown();
  await click(more("Perso"));
  await again(WORK, true);
  expect(menu()).toBeNull();
  expect(screen.queryByRole("button", { name: /^(Autres actions|Sous-dossier)/ })).toBeNull();
  expect(ancestor("Travail")).toHaveProperty("disabled", true);
  expect(button("Nouveau dossier")).toHaveProperty("disabled", true);
  await act(async () => void fireEvent.contextMenu(heading("Perso")));
  expect(menu()).toBeNull();
  expect(document.querySelector('[draggable="true"]')).toBeNull();
  // folding is the view's own
  await click(heading("Perso"));
  expect(rows()).not.toContain("photos");
});

/** What the browser gives a drag, the same from its start to its end. */
const data = () => {
  const types: string[] = [];
  return { dataTransfer: { effectAllowed: "", dropEffect: "", types, setData: (type: string) => void types.push(type) } };
};
/** Drags `from` over `to`: whether it takes it, and what is lit; dropped when it does. */
async function drag(from: Element, to: Element, drop = true) {
  const what = data();
  fireEvent.dragStart(from, what);
  const over = createEvent.dragOver(to, what);
  fireEvent(to, over);
  const lit = [...document.querySelectorAll("[data-over]")];
  if (over.defaultPrevented && drop) await act(async () => void fireEvent.drop(to, what));
  await act(async () => void fireEvent.dragEnd(from, what));
  expect(document.querySelector("[data-over]")).toBeNull();
  return { taken: over.defaultPrevented, lit };
}
const nowhere = () => document.querySelector(".hold-conn-scroll")!;

test("a connection dropped on a row, a block, a heading, a parent, the empty area", async () => {
  await shown();
  expect((await drag(row("photos"), row("web"))).lit).toEqual([row("web")]);
  expect((await drag(row("photos"), block("Travail / Prod"))).lit).toEqual([block("Travail / Prod")]);
  await drag(row("photos"), heading("Travail / Recette"));
  expect((await drag(row("photos"), ancestor("Travail"))).lit).toEqual([ancestor("Travail")]);
  await drag(row("photos"), nowhere());
  // in its own folder, its place is counted without it
  await drag(row("api"), block("Travail / Prod"));
  expect(sent()).toEqual([
    ["place", "photos", "Travail/Prod", 1],
    ["place", "photos", "Travail/Prod", 2],
    ["place", "photos", "Travail/Recette", 1],
    ["place", "photos", "Travail", 0],
    ["place", "photos", null, 1],
    ["place", "api", "Travail/Prod", 1],
  ]);
});

test("the keyboard stays on the connection dropped, its new folder unfolded", async () => {
  const { again } = await shown();
  await click(heading("Perso"));
  act(() => row("api").focus());
  await drag(row("api"), heading("Perso"));
  await again(
    view(
      [
        ["web", "Travail/Prod"],
        ["photos", "Perso"],
        ["api", "Perso"],
      ],
      GROUPS,
    ),
  );
  expect(rows()).toEqual(["web", "photos", "api"]);
  expect(focused()).toBe(row("api"));
});

test("a folder dropped: a row counts as its block; refused targets are not lit and send nothing", async () => {
  await shown();
  const title = (path: string) => heading(path).closest<HTMLElement>("[draggable]")!;
  expect((await drag(title("Perso"), row("api"))).lit).toEqual([block("Travail / Prod")]);
  await drag(title("Perso"), ancestor("Travail"));
  await drag(title("Travail / Prod"), row("seul"));
  await drag(title("Travail / Prod"), nowhere());
  expect(sent()).toEqual([
    ["folderMove", "Perso", "Travail/Prod"],
    ["folderMove", "Perso", "Travail"],
    ["folderMove", "Travail/Prod", null],
    ["folderMove", "Travail/Prod", null],
  ]);
  calls.length = 0;
  for (const [from, to] of [
    [title("Perso"), row("photos")],
    [title("Perso"), heading("Perso")],
    [title("Perso"), nowhere()],
    [title("Travail / Prod"), ancestor("Travail")],
    [row("api"), row("api")],
  ] as const)
    expect(await drag(from, to)).toEqual({ taken: false, lit: [] });
  expect(sent()).toEqual([]);
});

test("the light goes when the drag leaves; what is not dragged from here is not taken", async () => {
  await shown();
  const what = data();
  fireEvent.dragStart(row("api"), what);
  fireEvent.dragOver(row("photos"), what);
  expect(row("photos").dataset.over).toBeDefined();
  fireEvent.dragLeave(nowhere(), { relatedTarget: document.body });
  expect(document.querySelector("[data-over]")).toBeNull();
  fireEvent.dragEnd(row("api"), what);
  const over = createEvent.dragOver(row("photos"), data());
  fireEvent(row("photos"), over);
  expect(over.defaultPrevented).toBe(false);
});

test.each(["connection", "folder"])("a %s gone while it is dragged, its end never told: a later drag from elsewhere moves nothing", async (kind) => {
  const { again } = await shown();
  const from = kind === "folder" ? heading("Perso").closest("[draggable]")! : row("photos");
  fireEvent.dragStart(from, data());
  await again(view([["api", "Travail/Prod"]], ["Travail", "Travail/Prod", "Travail/Recette"]));
  await again(WORK);
  const to = block("Travail / Recette");
  const foreign = data();
  foreign.dataTransfer.types.push("Files");
  const over = createEvent.dragOver(to, foreign);
  fireEvent(to, over);
  await act(async () => void fireEvent.drop(to, foreign));
  expect(over.defaultPrevented).toBe(false);
  expect(sent()).toEqual([]);
});

test("the filter's cross is there with a text only: it clears it, the keyboard back in the field", async () => {
  await shown();
  expect(screen.queryByRole("button", { name: "Effacer" })).toBeNull();
  filter("photos");
  expect(rows()).toEqual(["photos"]);
  await click(button("Effacer"));
  expect(rows()).toHaveLength(5);
  expect(focused()).toBe(screen.getByRole("searchbox"));
  expect(screen.queryByRole("button", { name: "Effacer" })).toBeNull();
});

test("under the filter, the rank counts the rows hidden too; Alt ↑ moves nothing", async () => {
  await shown(
    view(
      [
        ["d", null],
        ["a1", "Prod"],
        ["b", "Prod"],
        ["c1", "Prod"],
        ["d1", null],
      ],
      ["Prod"],
    ),
  );
  filter("1");
  expect(rows()).toEqual(["d1", "a1", "c1"]);
  await press(row("c1"), "ArrowUp", { altKey: true });
  await drag(row("d1"), row("c1"));
  expect(sent()).toEqual([["place", "d1", "Prod", 2]]);
});

test("« Nouvelle connexion ici » starts one in the folder: untouched, it is left without a question", async () => {
  const { guard } = await shown();
  await click(ancestor("Travail"));
  await pick("Nouvelle connexion ici");
  await click(screen.getByRole("radio"));
  let left = 0;
  expect(guard.current!(() => (left += 1))).toBe(false);
  expect(left).toBe(1);
  fireEvent.change(screen.getByRole("textbox", { name: "Adresse" }), { target: { value: "\\\\nas\\films" } });
  await act(async () => void expect(guard.current!(() => (left += 1))).toBe(true));
  await click(button("Rester"));
  await click(button("Créer"));
  expect(calls.find((c) => c[0] === "create")![1]).toMatchObject({ group: "Travail" });
});

test("created while text was typed: left before the snapshot has it, it asks; the earlier refusals are gone", async () => {
  const { guard } = await shown();
  await click(button("Nouvelle connexion"));
  await click(screen.getByRole("radio"));
  const address = () => screen.getByRole("textbox", { name: "Adresse" });
  const name = () => screen.getByRole("textbox", { name: "Nom" });
  fireEvent.change(address(), { target: { value: "\\\\nas\\films" } });
  created.next = () => Promise.resolve({ id: null, line: null, refusals: [{ field: "share", text: "Refus d’avant." }], gone: false });
  await click(button("Créer"));
  expect(screen.getByText("Refus d’avant.")).toBeTruthy();
  let answer: (a: FormAnswer) => void = () => {};
  created.next = () => new Promise((r) => (answer = r));
  await click(button("Créer"));
  fireEvent.change(name(), { target: { value: "cinéma" } });
  await act(async () => answer({ id: "c9", line: "Créé.", refusals: [], gone: false }));
  expect(screen.queryByText("Refus d’avant.")).toBeNull();
  await act(async () => void expect(guard.current!(() => {})).toBe(true));
  expect(screen.getByRole("dialog", { name: "Les changements de films (nas) ne sont pas appliqués." })).toBeTruthy();
});
