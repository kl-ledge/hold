// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import type { DriveRow, FavoriteEdit, FavoriteRow, LastChange, SettingChange, SettingsView, ThemeView } from "../lib/snapshot";

const applied: SettingChange[] = [];
const edits: FavoriteEdit[] = [];
let picked: string | null = null;
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: () => Promise.resolve(), close: () => Promise.resolve() }) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.resolve(picked) }));
vi.mock("../lib/ipc", () => ({
  tagNames: () => Promise.resolve(["Rouge", "Orange", "Jaune", "Vert", "Bleu", "Violet"]),
  tagOrphans: () => Promise.resolve(0),
  tagRename: () => Promise.resolve(),
  tagForgetOrphans: () => Promise.resolve(0),
  settingsApply: (change: SettingChange) => (applied.push(change), Promise.resolve()),
  favoriteEdit: (edit: FavoriteEdit) => (edits.push(edit), Promise.resolve()),
  settingsUndo: () => Promise.resolve(),
  filesFocus: () => Promise.resolve(),
  settingsOpenFile: () => Promise.resolve(),
  settingsShowBackup: () => Promise.resolve(),
}));

const { SettingsWindow } = await import("./SettingsWindow");
const { driveState, driveText, keptText } = await import("./more");
const { changeText, NO_DETAIL } = await import("./footer");
const { moveOf, flatten, moveIsIdle, afterRemoval } = await import("./favorites");

/** The fixture's settings, saved (the fixture pins a disk full in `notSaved`). */
const base = { ...(fixture.settings as unknown as SettingsView), notSaved: null };
const theme = fixture.theme as unknown as ThemeView;

const fav = (at: number[], name: string, path: string | null, items: FavoriteRow[] | null = null): FavoriteRow => ({
  at,
  name,
  path,
  missing: false,
  items,
});
const FAVORITES: FavoriteRow[] = [
  fav([0], "Projets", "D:\\Projets"),
  fav([1], "Travail", null, [fav([1, 0], "Recette", "D:\\Recette\\2026"), fav([1, 1], "Livraisons", "E:\\Livraisons")]),
  fav([2], "Vide", null, []),
  { ...fav([3], "Ancien", "Z:\\parti"), missing: true },
];
const drive = (letter: string, more: Partial<DriveRow>): DriveRow => ({
  letter,
  label: "",
  fs: "NTFS",
  indexed: false,
  names: null,
  byDefault: false,
  removable: false,
  media: null,
  building: null,
  ...more,
});
const DRIVES: DriveRow[] = [
  drive("C", { label: "Windows", indexed: true, names: 1214380, byDefault: true }),
  drive("E", { label: "Sauvegardes", indexed: false }),
  drive("F", { fs: "exFAT", removable: true }),
];
const settings: SettingsView = { ...base, favorites: FAVORITES, drives: DRIVES };

/**
 * The window on a section.
 * @param name - The section's name in the list.
 * @param s - The settings.
 * @returns The render's result.
 */
function open(name: string, s: SettingsView = settings) {
  const r = render(<SettingsWindow settings={s} theme={theme} pane="D:\Travail" />);
  fireEvent.click(screen.getByRole("button", { name }));
  return r;
}

beforeEach(() => {
  applied.length = 0;
  edits.length = 0;
  picked = null;
});
afterEach(() => cleanup());

test("Favoris: the tree, groups with their count, a folder gone « introuvable », no Rétablir", () => {
  open("Favoris");
  const tree = screen.getByRole("tree", { name: "Favoris" });
  const items = within(tree).getAllByRole("treeitem");
  expect(items.map((i) => i.getAttribute("aria-label"))).toEqual(["Projets", "Travail", "Recette", "Livraisons", "Vide", "Ancien"]);
  expect(items[1]!.textContent).toContain("2 favoris");
  expect(items[2]!.getAttribute("aria-level")).toBe("2");
  expect(items[4]!.textContent).toContain("Aucun favori");
  expect(items[5]!.textContent).toContain("introuvable");
  expect(screen.queryByRole("button", { name: "Rétablir cette rubrique" })).toBeNull();
  // the first row is chosen, its card under the tree
  expect(items[0]!.getAttribute("aria-selected")).toBe("true");
  expect(screen.getByText("Favori choisi")).toBeTruthy();
  expect((screen.getByRole("textbox", { name: "Dossier" }) as HTMLInputElement).value).toBe("D:\\Projets");
});

test("Favoris: each row's grip is drawn as two columns of three dots, not typed (review-qa F2)", () => {
  open("Favoris");
  const grip = screen.getByRole("treeitem", { name: "Projets" }).querySelector(".hold-set-handle")!;
  expect(grip.tagName.toLowerCase()).toBe("svg");
  expect(grip.textContent).toBe("");
  const dots = [...grip.querySelectorAll("rect")].map((r) => [r.getAttribute("x"), r.getAttribute("y")]);
  expect(new Set(dots.map(([x]) => x)).size).toBe(2);
  expect(new Set(dots.map(([, y]) => y)).size).toBe(3);
  expect(dots).toHaveLength(6);
});

test("every section names its keys with a no-break space, so « Alt F7 » never breaks over two lines (review-qa F3)", () => {
  const sections = ["Général", "Affichage", "Volets et onglets", "Favoris", "Recherche et index", "Ligne de commande", "Archives", "Visionneuse"];
  for (const name of sections) {
    const { container, unmount } = open(name);
    expect(container.textContent).not.toMatch(/\b(Ctrl|Alt|Maj) (Alt|Maj|[A-Z0-9=↓↑+-](?![a-zà-ÿ])|F\d|Pg|Suppr|lettre)/);
    unmount();
  }
});

test("Favoris: ↑ ↓ choose, Alt and an arrow move, F2 renames, Échap keeps the name", () => {
  open("Favoris");
  const tree = screen.getByRole("tree");
  fireEvent.keyDown(tree, { key: "ArrowDown" });
  fireEvent.keyDown(tree, { key: "ArrowDown" });
  expect(screen.getByRole("treeitem", { name: "Recette" }).getAttribute("aria-selected")).toBe("true");
  fireEvent.keyDown(tree, { key: "ArrowLeft", altKey: true });
  expect(edits.pop()).toEqual({ op: "move", at: [1, 0], to: [], index: 2 });
  fireEvent.keyDown(tree, { key: "ArrowDown", altKey: true });
  expect(edits.pop()).toEqual({ op: "move", at: [1, 0], to: [1], index: 2 });
  fireEvent.keyDown(tree, { key: "ArrowUp", altKey: true });
  expect(edits).toEqual([]);
  fireEvent.keyDown(tree, { key: "F2" });
  const field = within(tree).getByRole("textbox", { name: "Nom" }) as HTMLInputElement;
  fireEvent.change(field, { target: { value: "Recette 2027" } });
  fireEvent.keyDown(field, { key: "Escape" });
  expect(edits).toEqual([]);
  fireEvent.keyDown(tree, { key: "F2" });
  const again = within(tree).getByRole("textbox", { name: "Nom" });
  fireEvent.change(again, { target: { value: "Recette 2027" } });
  fireEvent.keyDown(again, { key: "Enter" });
  expect(edits).toEqual([{ op: "rename", at: [1, 0], name: "Recette 2027" }]);
});

test("Favoris: Alt → puts a row at the end of the group above", () => {
  const line = flatten(FAVORITES).find((l) => l.row.name === "Vide")!;
  expect(moveOf(line, "ArrowRight")).toEqual({ op: "move", at: [2], to: [1], index: 2 });
  const first = flatten(FAVORITES)[0]!;
  expect(moveOf(first, "ArrowRight")).toBeNull();
});

test("Favoris: Suppr on a group with favourites asks first; an empty one goes at once", () => {
  open("Favoris");
  const tree = screen.getByRole("tree");
  fireEvent.click(screen.getByRole("treeitem", { name: "Travail" }));
  expect(screen.getByText("Groupe choisi")).toBeTruthy();
  expect(screen.queryByRole("textbox", { name: "Dossier" })).toBeNull();
  fireEvent.keyDown(tree, { key: "Delete" });
  const dialog = screen.getByRole("dialog", { name: "Retirer le groupe « Travail » ?" });
  expect(dialog.textContent).toContain("Ses 2 favoris sont retirés avec lui.");
  fireEvent.click(within(dialog).getByRole("button", { name: "Retirer" }));
  expect(edits.pop()).toEqual({ op: "remove", at: [1] });
  fireEvent.click(screen.getByRole("treeitem", { name: "Vide" }));
  fireEvent.keyDown(tree, { key: "Delete" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(edits.pop()).toEqual({ op: "remove", at: [2] });
});

test("Favoris: the buttons add after the row chosen; a group created takes its name as a field", () => {
  const { rerender } = open("Favoris");
  fireEvent.click(screen.getByRole("button", { name: "Ajouter le dossier du volet" }));
  expect(edits.pop()).toEqual({ op: "add", path: "D:\\Travail", after: [0] });
  fireEvent.click(screen.getByRole("button", { name: "Nouveau groupe" }));
  expect(edits.pop()).toEqual({ op: "newGroup", after: [0], name: "Nouveau groupe" });
  const created: FavoriteRow[] = [FAVORITES[0]!, fav([1], "Nouveau groupe", null, []), ...FAVORITES.slice(1).map((r, i) => ({ ...r, at: [i + 2] }))];
  const last: LastChange = {
    change: { key: "favorite", value: { kind: "groupCreated", name: "Nouveau groupe", group: true, at: [1], into: null, count: 0 } },
    seq: 9,
    undoable: true,
    undone: false,
  };
  rerender(<SettingsWindow settings={{ ...settings, favorites: created, last }} theme={theme} pane="D:\Travail" />);
  const field = within(screen.getByRole("tree")).getByRole("textbox", { name: "Nom" }) as HTMLInputElement;
  expect(field.value).toBe("Nouveau groupe");
  expect(document.activeElement).toBe(field);
  expect(screen.getByRole("status").textContent).toBe("Groupe créé : Nouveau groupe.");
});

test("Favoris: an empty list says how to add one", () => {
  open("Favoris", { ...settings, favorites: [] });
  expect(screen.getByText("Aucun favori : l’étoile ou Ctrl D en ajoutent.")).toBeTruthy();
  expect(screen.queryByText("Favori choisi")).toBeNull();
});

test("the bottom line after a change of Favoris", () => {
  const ctx = { berth: false, followsBerth: false, terminals: null };
  const said = (value: Partial<import("../lib/snapshot").FavoriteDone>, undone = false) =>
    changeText(
      {
        change: { key: "favorite", value: { kind: "added", name: "Projets", group: false, at: [0], into: null, count: 0, ...value } },
        seq: 1,
        undoable: true,
        undone,
      },
      ctx,
      NO_DETAIL,
      FAVORITES,
    );
  expect(said({})).toBe("Favori ajouté : Projets.");
  expect(said({ kind: "renamed", name: "Travail", group: true })).toBe("Groupe renommé : Travail.");
  expect(said({ kind: "pathChanged" })).toBe("Dossier de Projets : D:\\Projets.");
  expect(said({ kind: "moved", into: "Travail" })).toBe("Favori déplacé dans Travail.");
  const within = changeText(
    {
      change: { key: "favorite", value: { kind: "moved", name: "Projets", group: false, at: [1], into: null, count: 0 } },
      seq: 1,
      undoable: true,
      undone: false,
    },
    ctx,
    { ...NO_DETAIL, movedWithin: true },
  );
  expect(within).toBe("Favori déplacé : Projets.");
  expect(said({ kind: "moved", into: null, group: true })).toBe("Groupe déplacé hors des groupes.");
  expect(said({ kind: "removed", name: "Travail", group: true, count: 3 })).toBe("Groupe retiré : Travail, avec 3 favoris.");
  expect(said({ kind: "removed", name: "Vide", group: true })).toBe("Groupe retiré : Vide.");
  expect(said({ kind: "already" })).toBe("Projets est déjà dans les favoris.");
  expect(said({ kind: "removed" }, true)).toBe("Annulé : les favoris reviennent comme avant.");
});

test("Copies: F8 et Suppr and Confirmer, with the validated hint", () => {
  open("Copies");
  fireEvent.click(screen.getByRole("radio", { name: "Définitivement" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Avant de mettre à la corbeille" }));
  expect(applied).toEqual([
    { key: "deleteDefault", value: "permanent" },
    { key: "confirmRecycle", value: !base.values.delete.confirmRecycle },
  ]);
  expect(screen.getByText(/^Décochée, F8 envoie à la corbeille sans demander/)).toBeTruthy();
  expect(
    changeText(
      { change: { key: "confirmRecycle", value: false }, seq: 1, undoable: true, undone: false },
      { berth: false, followsBerth: false, terminals: null },
    ),
  ).toBe("Confirmer avant la corbeille : non.");
});

test("Recherche et index: a box per drive, its state, and the section's own line at rest", () => {
  open("Recherche et index");
  expect(screen.getByRole("status").textContent).toBe("L’index se met à jour en arrière-plan ; un lecteur ajouté se construit tout de suite.");
  fireEvent.click(screen.getByRole("checkbox", { name: "F:" }));
  expect(applied.pop()).toEqual({ key: "indexDrive", value: { letter: "F", on: true } });
  expect(driveState(DRIVES[0]!)).toBe("1 214 380 noms");
  expect(driveState(DRIVES[1]!)).toBe("non indexé");
  expect(driveState(DRIVES[2]!)).toBe("amovible");
  expect(driveState({ ...DRIVES[2]!, indexed: true, building: 62 })).toBe("en construction · 62 %");
  expect(driveText({ ...DRIVES[0]!, media: "ssd" })).toBe("Windows · SSD NTFS");
  expect(driveText({ ...DRIVES[2]!, media: "usb" })).toBe("Clé USB · exFAT");
  expect(keptText({ searches: 8, names: 20 })).toBe("8 dans Ctrl\u00a0F, 20 noms dans Alt\u00a0F7");
  expect(keptText({ searches: 0, names: 0 })).toBe("Aucune recherche gardée");
});

test("Recherche et index: Dossiers exclus adds, takes out and puts the list back, the bottom line saying which", async () => {
  const added = { ...settings, values: { ...settings.values, indexExcluded: [...base.defaults.indexExcluded, "D:\\Projets\\archives-2019"] } };
  const { rerender } = open("Recherche et index", added);
  const list = screen.getByRole("listbox", { name: "Exclus de l’index" });
  const mine = within(list).getByRole("option", { name: /archives-2019/ });
  expect(mine.textContent).toContain("ce dossier");
  expect(mine.textContent).toContain("ajouté");
  expect(within(list).getByRole("option", { name: /^node_modules/ }).textContent).toContain("partout");
  fireEvent.click(mine);
  fireEvent.click(screen.getByRole("button", { name: "Retirer" }));
  expect(applied.pop()).toEqual({ key: "indexExcluded", value: base.defaults.indexExcluded });
  const last = (value: string[], seq: number): LastChange => ({ change: { key: "indexExcluded", value }, seq, undoable: true, undone: false });
  rerender(<SettingsWindow settings={{ ...added, last: last(base.defaults.indexExcluded, 3) }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("Exclusion retirée : D:\\Projets\\archives-2019.");
  fireEvent.click(screen.getByRole("button", { name: "Rétablir la liste" }));
  expect(applied.pop()).toEqual({ key: "indexExcluded", value: base.defaults.indexExcluded });
  rerender(<SettingsWindow settings={{ ...added, last: last(base.defaults.indexExcluded, 4) }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("Liste des exclusions rétablie.");
  picked = "E:\\Vieux";
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Ajouter un dossier…" })));
  expect(applied.pop()).toEqual({ key: "indexExcluded", value: [...added.values.indexExcluded, "E:\\Vieux"] });
});

test("Rétablir Recherche et index lists the drives as one line", () => {
  const skipped = { ...settings, drives: [{ ...DRIVES[0]!, indexed: false }, DRIVES[1]!], notDefault: { ...base.notDefault, search: 1 } };
  open("Recherche et index", skipped);
  fireEvent.click(screen.getByRole("button", { name: "Rétablir cette rubrique" }));
  const dialog = screen.getByRole("dialog", { name: "Rétablir la rubrique Recherche et index ?" });
  expect(dialog.textContent).toContain("1 réglage revient à sa valeur par défaut.");
  expect(dialog.textContent).toContain("Lecteurs— → C:");
});

test("Archives: its five settings", () => {
  open("Archives");
  fireEvent.click(screen.getByRole("radio", { name: "TAR.ZST" }));
  fireEvent.click(screen.getByRole("radio", { name: "Forte" }));
  fireEvent.click(screen.getByRole("radio", { name: "Jamais retenus" }));
  expect(applied).toEqual([
    { key: "archiveFormat", value: "tarZst" },
    { key: "archiveLevel", value: "strong" },
    { key: "rememberPasswords", value: "never" },
  ]);
});

test("Visionneuse: the editor's field and Parcourir… only for « Un programme »; « Un programme » asks for one", async () => {
  open("Visionneuse", { ...settings, values: { ...settings.values, editor: null } });
  expect(screen.queryByRole("textbox", { name: "Programme" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Parcourir…" })).toBeNull();
  picked = "C:\\Outils\\code.exe";
  await act(async () => fireEvent.click(screen.getByRole("radio", { name: "Un programme" })));
  expect(applied.pop()).toEqual({ key: "editor", value: "C:\\Outils\\code.exe" });
  cleanup();
  open("Visionneuse", { ...settings, values: { ...settings.values, editor: "C:\\Program Files\\Notepad++\\notepad++.exe" } });
  expect((screen.getByRole("textbox", { name: "Programme" }) as HTMLInputElement).value).toBe("C:\\Program Files\\Notepad++\\notepad++.exe");
  fireEvent.click(screen.getByRole("radio", { name: "Celui de Windows pour ce type" }));
  expect(applied.pop()).toEqual({ key: "editor", value: null });
});

test("Favoris: a drop where the row already is sends nothing; a row taken out gives way to the next, else the last, else its group", () => {
  expect(moveIsIdle({ op: "move", at: [1, 0], to: [1], index: 0 })).toBe(true);
  expect(moveIsIdle({ op: "move", at: [1, 0], to: [1], index: 1 })).toBe(true);
  expect(moveIsIdle({ op: "move", at: [1, 0], to: [1], index: 2 })).toBe(false);
  expect(moveIsIdle({ op: "move", at: [1, 0], to: [], index: 1 })).toBe(false);
  expect(afterRemoval(FAVORITES, [1, 1])).toEqual([1, 1]);
  const gone = [FAVORITES[0]!, { ...FAVORITES[1]!, items: [fav([1, 0], "Recette", "D:\\Recette\\2026")] }];
  expect(afterRemoval(gone, [1, 1])).toEqual([1, 0]);
  expect(afterRemoval([fav([0], "Vide", null, [])], [0, 0])).toEqual([0]);
  expect(afterRemoval([], [0])).toBeNull();
});

test("Favoris: Alt ↓ remembers the row stays in its list; after « Retirer le groupe », the focus is back on the tree", () => {
  const { rerender } = open("Favoris");
  const tree = screen.getByRole("tree");
  fireEvent.keyDown(tree, { key: "ArrowDown", altKey: true });
  expect(edits.pop()).toEqual({ op: "move", at: [0], to: [], index: 2 });
  const last: LastChange = {
    change: { key: "favorite", value: { kind: "moved", name: "Projets", group: false, at: [1], into: null, count: 0 } },
    seq: 5,
    undoable: true,
    undone: false,
  };
  rerender(<SettingsWindow settings={{ ...settings, last }} theme={theme} />);
  expect(screen.getByRole("status").textContent).toBe("Favori déplacé : Projets.");
  fireEvent.click(screen.getByRole("treeitem", { name: "Travail" }));
  fireEvent.keyDown(tree, { key: "Delete" });
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Annuler" }));
  expect(document.activeElement).toBe(screen.getByRole("tree"));
});

test("Rétablir Recherche counts a drive added and not plugged in", () => {
  const away = { ...settings, values: { ...settings.values, indexDrives: ["G"] }, notDefault: { ...base.notDefault, search: 1 } };
  open("Recherche et index", away);
  fireEvent.click(screen.getByRole("button", { name: "Rétablir cette rubrique" }));
  expect(screen.getByRole("dialog").textContent).toContain("LecteursC:, G: → C:");
});

test("Dossiers exclus: the same folder in another case is not added twice; ↑ ↓ choose an entry", async () => {
  const added = { ...settings, values: { ...settings.values, indexExcluded: [...base.defaults.indexExcluded, "D:\\Projets\\x"] } };
  open("Recherche et index", added);
  picked = "d:\\projets\\X";
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Ajouter un dossier…" })));
  expect(applied).toEqual([]);
  const list = screen.getByRole("listbox", { name: "Exclus de l’index" });
  fireEvent.keyDown(list, { key: "ArrowDown" });
  expect(within(list).getAllByRole("option")[0]!.getAttribute("aria-selected")).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "Retirer" }));
  expect(applied.pop()).toEqual({ key: "indexExcluded", value: added.values.indexExcluded.slice(1) });
});

test("Copies › Vitesse: « Limitée » sends 20 then the last limit of the session; the field refuses 0 and empty without a message", () => {
  const { rerender } = open("Copies");
  // the mockup's first sentence, then the spec's second (lot 6 spec, l. 451)
  expect(document.body.textContent).toContain("Utile sur un réseau partagé. Vaut pour toutes les copies en cours.");
  const field = screen.getByRole("textbox", { name: "Mo/s" }) as HTMLInputElement;
  expect(field.disabled).toBe(true);
  expect(field.value).toBe("");
  fireEvent.click(screen.getByRole("radio", { name: "Limitée" }));
  expect(applied.pop()).toEqual({ key: "speedLimit", value: 20 });
  const at = (speedLimit: number | null) => ({ ...settings, values: { ...settings.values, copies: { speedLimit, verify: false } } });
  rerender(<SettingsWindow settings={at(20)} theme={theme} />);
  const live = screen.getByRole("textbox", { name: "Mo/s" }) as HTMLInputElement;
  expect(live.disabled).toBe(false);
  expect(live.value).toBe("20");
  fireEvent.change(live, { target: { value: "0" } });
  fireEvent.keyDown(live, { key: "Enter" });
  expect(live.getAttribute("aria-invalid")).toBe("true");
  expect(applied).toEqual([]);
  fireEvent.change(live, { target: { value: "35a" } });
  expect(live.value).toBe("35");
  fireEvent.blur(live);
  expect(applied.pop()).toEqual({ key: "speedLimit", value: 35 });
  rerender(<SettingsWindow settings={at(35)} theme={theme} />);
  fireEvent.click(screen.getByRole("radio", { name: "Sans limite" }));
  expect(applied.pop()).toEqual({ key: "speedLimit", value: null });
  rerender(<SettingsWindow settings={at(null)} theme={theme} />);
  fireEvent.click(screen.getByRole("radio", { name: "Limitée" }));
  expect(applied.pop()).toEqual({ key: "speedLimit", value: 35 });
  fireEvent.click(screen.getByRole("switch", { name: "Vérifier après la copie" }));
  expect(applied.pop()).toEqual({ key: "verify", value: true });
});

test("Copies: the bottom line and Rétablir say Vitesse and Vérifier as the spec writes them", () => {
  const ctx = { berth: false, followsBerth: false, terminals: null };
  const said = (change: SettingChange, undone = false) => changeText({ change, seq: 1, undoable: true, undone }, ctx);
  expect(said({ key: "speedLimit", value: 20 })).toBe("Vitesse : limitée à 20\u00a0Mo/s.");
  expect(said({ key: "speedLimit", value: null })).toBe("Vitesse : sans limite.");
  expect(said({ key: "verify", value: true })).toBe("Vérifier après la copie : oui.");
  const changed = {
    ...settings,
    values: { ...settings.values, copies: { speedLimit: 20, verify: true } },
    notDefault: { ...settings.notDefault, copies: 2 },
  };
  open("Copies", changed);
  fireEvent.click(screen.getByRole("button", { name: "Rétablir cette rubrique" }));
  const dialog = screen.getByRole("dialog", { name: "Rétablir la rubrique Copies ?" });
  expect(dialog.textContent).toContain("VitesseLimitée à 20\u00a0Mo/s → Sans limite");
  expect(dialog.textContent).toContain("Vérifier après la copieOui → Non");
});
