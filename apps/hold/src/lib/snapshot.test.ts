import { expect, test } from "vitest";
import agents from "../../../../crates/hold-core/tests/fixtures/agents.json";
import compare from "../../../../crates/hold-core/tests/fixtures/compare.json";
import cutCopies from "../../../../crates/hold-core/tests/fixtures/cut_copies.json";
import diskUsage from "../../../../crates/hold-core/tests/fixtures/disk_usage.json";
import git from "../../../../crates/hold-core/tests/fixtures/git.json";
import duplicates from "../../../../crates/hold-core/tests/fixtures/duplicates.json";
import link from "../../../../crates/hold-core/tests/fixtures/link.json";
import previews from "../../../../crates/hold-core/tests/fixtures/previews.json";
import rows from "../../../../crates/hold-core/tests/fixtures/rows.json";
import bastions from "../../../../crates/hold-core/tests/fixtures/bastions.json";
import sessions from "../../../../crates/hold-core/tests/fixtures/sessions.json";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { isAction, isCompareLines, isCompareView, isRowsPage, isSnapshot } from "./snapshotGuards";

test("the snapshot Rust publishes passes the check", () => {
  expect(isSnapshot(fixture)).toBe(true);
});

test("no agent, then a panel in every state and each question of an agent, pass the check", () => {
  expect(fixture.agents).toBeNull();
  for (const part of [agents.delete, agents.conflict, agents.sync]) expect(isSnapshot({ ...fixture, ...part })).toBe(true);
  expect(agents.delete.ops.question.kind).toBe("delete");
  expect(agents.sync.ops.question.kind).toBe("agentSync");
  const sync = { ...agents.sync.ops.question, parts: [{ label: "x" }] };
  expect(isSnapshot({ ...fixture, ...agents.sync, ops: { ...agents.sync.ops, question: sync } })).toBe(false);
  const agent = agents.conflict.agents.agents[0]!;
  const op = agent.ops[0]!;
  const withAgent = (more: object, opMore: object = {}) => ({
    ...fixture,
    agents: { ...agents.conflict.agents, agents: [{ ...agent, ...more, ops: [{ ...op, ...opMore }] }] },
  });
  const withOp = (more: object) => withAgent({}, more);
  expect(isSnapshot(withOp({}))).toBe(true);
  expect(isSnapshot(withOp({ state: "gone" }))).toBe(false);
  expect(isSnapshot(withOp({ kind: "deletePermanently" }))).toBe(true);
  expect(isSnapshot(withOp({ kind: "delete" }))).toBe(false);
  expect(isSnapshot(withOp({ kind: undefined }))).toBe(false);
  expect(isSnapshot(withOp({ percent: 120 }))).toBe(false);
  // the fields of a line and of an agent, apart (panneau Agents plus visuel, PR 2)
  expect(isSnapshot(withOp({ from: null, to: null, endedAt: 1797780780000 }))).toBe(true);
  expect(isSnapshot(withOp({ action: undefined }))).toBe(false);
  expect(isSnapshot(withOp({ endedAt: -1 }))).toBe(false);
  expect(isSnapshot(withAgent({ harness: null, nth: 2, display: "zed-agent" }))).toBe(true);
  expect(isSnapshot(withAgent({ harness: "gemini" }))).toBe(false);
  expect(isSnapshot(withAgent({ nth: 1 }))).toBe(false);
  expect(isSnapshot(withAgent({ client: undefined }))).toBe(false);
  expect(isSnapshot({ ...fixture, ops: { ...agents.delete.ops, question: { kind: "delete", op: 1, count: 1, paths: [1] } } })).toBe(false);
});

test("the copies cut short Rust writes (lot 8, PR 12) pass the check, the window open with their cards", () => {
  const cut = { ...fixture, ...cutCopies };
  expect(isSnapshot(cut)).toBe(true);
  expect(cutCopies.ops.window).toBe("open");
  expect(cutCopies.ops.cut).toHaveLength(2);
  expect(cutCopies.ops.cut[1]!.resumeOff).toBe("F: n’est pas branché");
  expect(cutCopies.ops.cutNote).not.toBeNull();
  const withCard = (more: object) => ({ ...cut, ops: { ...cutCopies.ops, cut: [{ ...cutCopies.ops.cut[0]!, ...more }] } });
  expect(isSnapshot(withCard({}))).toBe(true);
  expect(isSnapshot(withCard({ percent: 101 }))).toBe(false);
  expect(isSnapshot(withCard({ id: -1 }))).toBe(false);
  expect(isSnapshot(withCard({ missing: 3 }))).toBe(false);
  expect(cutCopies.ops.cut.map((c) => c.refused)).toEqual([null, null]);
  expect(isSnapshot(withCard({ refused: "E:\\Photos est introuvable : rien n’a été repris, la copie reste coupée." }))).toBe(true);
  expect(isSnapshot(withCard({ refused: 1 }))).toBe(false);
  expect(isSnapshot(withCard({ refused: undefined }))).toBe(false);
  expect(isSnapshot(withCard({ title: undefined }))).toBe(false);
  expect(isSnapshot({ ...cut, ops: { ...cutCopies.ops, cutNote: 1 } })).toBe(false);
});

test("Utilisation du disque, while it walks and once stopped, passes the check; a bad cell does not", () => {
  expect(fixture.diskUsage).toBeNull();
  for (const view of [diskUsage.running, diskUsage.stopped]) expect(isSnapshot({ ...fixture, diskUsage: view })).toBe(true);
  const cells = diskUsage.stopped.cells.map((c) => (c.row === null ? { ...c, rest: -1 } : c));
  expect(isSnapshot({ ...fixture, diskUsage: { ...diskUsage.stopped, cells } })).toBe(false);
  expect(isSnapshot({ ...fixture, diskUsage: { ...diskUsage.stopped, keys: "oui" } })).toBe(false);
});

test("les doublons of the fixture pass the guard, and a broken one does not (lot 8, PR 21)", () => {
  expect(fixture.duplicates).toBeNull();
  const withMeasure = { ...fixture, diskUsage: diskUsage.stopped };
  for (const view of [duplicates.reading, duplicates.none, duplicates.found]) expect(isSnapshot({ ...withMeasure, duplicates: view })).toBe(true);
  expect(isSnapshot({ ...withMeasure, duplicates: { ...duplicates.found, cursor: [1] } })).toBe(false);
  const group = duplicates.found.groups[0]!;
  const copies = group.copies.map((c) => ({ ...c, protected: "oui" }));
  expect(isSnapshot({ ...withMeasure, duplicates: { ...duplicates.found, groups: [{ ...group, copies }] } })).toBe(false);
});

test("a page of rows Rust answers passes the check", () => {
  expect(isRowsPage(rows)).toBe(true);
});

test("Git (lot 8, PR 30): the rows' states and the pane's line pass the check; without them too; a bad one does not", () => {
  expect("git" in rows).toBe(false);
  expect(isRowsPage(git.rows)).toBe(true);
  expect(isRowsPage({ ...git.rows, git: git.rows.git.slice(1) })).toBe(false);
  expect(isRowsPage({ ...git.rows, git: git.rows.git.map(() => "changé") })).toBe(false);
  const pane = fixture.panes[0]!;
  expect("git" in pane.tab).toBe(false);
  for (const line of [git.line, git.slow]) {
    expect(isSnapshot({ ...fixture, panes: [{ ...pane, tab: { ...pane.tab, git: line } }] })).toBe(true);
  }
  expect(isSnapshot({ ...fixture, panes: [{ ...pane, tab: { ...pane.tab, git: { ...git.line, ahead: -1 } } }] })).toBe(false);
});

test("a snapshot without panes or with a bad active index is refused", () => {
  expect(isSnapshot({ ...fixture, panes: [] })).toBe(false);
  expect(isSnapshot({ ...fixture, activePane: 1 })).toBe(false);
  expect(isSnapshot({ ...fixture, split: "non" })).toBe(false);
  expect(isSnapshot({ ...fixture, split: true, panes: [fixture.panes[0], fixture.panes[0]], activePane: 1 })).toBe(true);
  expect(isSnapshot(null)).toBe(false);
});

test("« Quoi de neuf » is checked: the page open or not, and the latest notes", () => {
  const notes = fixture.whatsNew.latest;
  const open = { from: "0.1.0", notes: [notes] };
  expect(isSnapshot({ ...fixture, whatsNew: { open, latest: null } })).toBe(true);
  expect(isSnapshot({ ...fixture, whatsNew: { open: { ...open, from: null }, latest: notes } })).toBe(true);
  expect(isSnapshot({ ...fixture, whatsNew: undefined })).toBe(false);
  expect(isSnapshot({ ...fixture, whatsNew: { open: { from: null }, latest: null } })).toBe(false);
  expect(isSnapshot({ ...fixture, whatsNew: { open: null, latest: { ...notes, features: [{ id: "exemple" }] } } })).toBe(false);
});

test("the settings are checked (lot 6)", () => {
  expect(fixture.settings.file.state).toBe("ok");
  const broken: unknown = { ...fixture, settings: { ...fixture.settings, file: { state: "broken", reason: "expected value at line 3" } } };
  expect(isSnapshot(broken)).toBe(true);
  const missing = structuredClone(fixture) as Partial<typeof fixture>;
  delete missing.settings;
  expect(isSnapshot(missing)).toBe(false);
});

test("the settings not saved are checked", () => {
  expect(fixture.settings.notSaved).toEqual({
    kind: "diskFull",
    code: 112,
    message: "There is not enough space on the disk. (os error 112)",
    path: "C:\\Users\\jde\\AppData\\Roaming\\Hold\\settings.json",
  });
  const saved: unknown = { ...fixture, settings: { ...fixture.settings, notSaved: null } };
  expect(isSnapshot(saved)).toBe(true);
  const noCode: unknown = { ...fixture, settings: { ...fixture.settings, notSaved: { ...fixture.settings.notSaved, code: null } } };
  expect(isSnapshot(noCode)).toBe(true);
  const bad: unknown = { ...fixture, settings: { ...fixture.settings, notSaved: { ...fixture.settings.notSaved, code: "112" } } };
  expect(isSnapshot(bad)).toBe(false);
  const missing = structuredClone(fixture) as { settings: Partial<typeof fixture.settings> };
  delete missing.settings.notSaved;
  expect(isSnapshot(missing)).toBe(false);
});

test("the theme worn and the lot 6 settings are checked", () => {
  expect(fixture.theme.theme).toBe("dark");
  expect(fixture.theme.accent.kind).toBe("berth");
  expect(fixture.settings.values.panes.newTabAt).toBe("afterActive");
  expect(fixture.settings.terminals?.distros).toEqual(["Ubuntu"]);
  const noTheme = structuredClone(fixture) as Partial<typeof fixture>;
  delete noTheme.theme;
  expect(isSnapshot(noTheme)).toBe(false);
  expect(isSnapshot({ ...fixture, theme: { ...fixture.theme, theme: "sepia" } })).toBe(false);
  expect(isSnapshot({ ...fixture, settings: { ...fixture.settings, open: "oui" } })).toBe(false);
  expect(isSnapshot({ ...fixture, settings: { ...fixture.settings, berth: null, terminals: null } })).toBe(true);
  expect(isAction("settings") && isAction("openTerminal")).toBe(true);
});

test("a tab's fields are checked", () => {
  const snap = structuredClone(fixture);
  snap.panes[0]!.tab.generation = -1;
  expect(isSnapshot(snap)).toBe(false);
  const reading = structuredClone(fixture);
  (reading.panes[0]!.tab as { listing: string }).listing = "loading";
  expect(isSnapshot(reading)).toBe(false);
  const failed = structuredClone(fixture);
  failed.panes[0]!.tab.listing = "failed";
  expect(isSnapshot(failed)).toBe(true);
  const noMarks = structuredClone(fixture);
  delete (noMarks.panes[0]!.tab as { marked?: number }).marked;
  expect(isSnapshot(noMarks)).toBe(false);
  const noAlert = structuredClone(fixture);
  (noAlert.panes[0]!.tab as { alert: unknown }).alert = null;
  expect(isSnapshot(noAlert)).toBe(true);
});

test("the key table carries known actions only", () => {
  expect(isAction("sortReverse")).toBe(true);
  for (const action of ["otherPane", "twoPanes", "swapPanes", "openLeft", "openRight"]) expect(isAction(action)).toBe(true);
  for (const action of [
    "mark",
    "markNoSize",
    "markUp",
    "markDown",
    "markAll",
    "unmarkAll",
    "markMask",
    "unmarkMask",
    "invertMarks",
    "markSameExt",
    "restoreMarks",
    "folderSizes",
  ])
    expect(isAction(action)).toBe(true);
  for (const action of [
    "view",
    "edit",
    "copyToOther",
    "moveToOther",
    "newFolder",
    "delete",
    "insertName",
    "insertPath",
    "insertPanePath",
    "commandHistory",
    "complete",
    "clearLine",
  ])
    expect(isAction(action)).toBe(true);
  expect(isAction({ tabGo: 9 })).toBe(true);
  expect(isAction({ tabGo: 0 })).toBe(false);
  expect(isAction("copy")).toBe(false);
  const snap = structuredClone(fixture);
  (snap.keymap[0] as { action: unknown }).action = "copy";
  expect(isSnapshot(snap)).toBe(false);
});

test("the key table has Alt 1 to Alt 9", () => {
  const tabGo = fixture.keymap.filter((b) => typeof b.action === "object" && "tabGo" in b.action).map((b) => b.keys);
  expect(tabGo).toEqual([
    "Alt+Digit1",
    "Alt+Digit2",
    "Alt+Digit3",
    "Alt+Digit4",
    "Alt+Digit5",
    "Alt+Digit6",
    "Alt+Digit7",
    "Alt+Digit8",
    "Alt+Digit9",
  ]);
});

test("a malformed row is refused", () => {
  expect(isRowsPage({ ...rows, rows: [["a", "", "", "", "link", null, 0]] })).toBe(false);
  expect(isRowsPage({ ...rows, rows: [["a", "", "", ""]] })).toBe(false);
});

test("Hold's own update is checked by its state", () => {
  expect(fixture.update).toEqual({ state: "ready", version: "0.2.0" });
  const states: unknown[] = [
    { state: "idle" },
    { state: "checking" },
    { state: "upToDate" },
    { state: "downloading", version: "0.2.0" },
    { state: "installing", version: "0.2.0" },
    { state: "failed" },
  ];
  for (const update of states) expect(isSnapshot({ ...fixture, update })).toBe(true);
  expect(isSnapshot({ ...fixture, update: { state: "ready" } })).toBe(false);
  expect(isSnapshot({ ...fixture, update: { state: "done" } })).toBe(false);
  expect(isSnapshot({ ...fixture, update: undefined })).toBe(false);
});

test("the command line and the function key bar are checked", () => {
  expect(fixture.prompt).toBe("D:\\Projets\\berth>");
  expect(fixture.functionKeys.map((k) => k.key)).toEqual(["F3", "F4", "F5", "F6", "F7", "F8", "Alt F4"]);
  expect(fixture.panes[0]!.tab.cursorName).toBe("src");
  expect(isSnapshot({ ...fixture, letters: "quickJump" })).toBe(true);
  expect(isSnapshot({ ...fixture, letters: "partout" })).toBe(false);
  expect(isSnapshot({ ...fixture, prompt: undefined })).toBe(false);
  expect(isSnapshot({ ...fixture, functionBar: "oui" })).toBe(false);
  expect(isSnapshot({ ...fixture, functionKeys: [{ action: "quit", key: null, enabled: true }] })).toBe(true);
  expect(isSnapshot({ ...fixture, functionKeys: [{ action: "quit", key: 4, enabled: true }] })).toBe(false);
  const noName = structuredClone(fixture);
  (noName.panes[0]!.tab as { cursorName: unknown }).cursorName = null;
  expect(isSnapshot(noName)).toBe(true);
  const context = structuredClone(fixture);
  (context.keymap[0] as { context: unknown }).context = "partout";
  expect(isSnapshot(context)).toBe(false);
});

test("the favourites' tree and the folder's star are checked", () => {
  expect(fixture.panes[0]!.tab.favorite).toBe(true);
  expect(fixture.favorites.map((f) => f.name)).toEqual(["Projets", "Documents"]);
  expect(fixture.favorites[0]!.items?.[0]?.panes).toEqual([0]);
  expect(isAction("favorites")).toBe(true);
  const noStar = structuredClone(fixture);
  delete (noStar.panes[0]!.tab as { favorite?: boolean }).favorite;
  expect(isSnapshot(noStar)).toBe(false);
  expect(isSnapshot({ ...fixture, favorites: undefined })).toBe(false);
  expect(isSnapshot({ ...fixture, favorites: [] })).toBe(true);
  const nested = {
    name: "a",
    accel: null,
    path: null,
    drive: null,
    tip: "a : 1 favori",
    panes: [],
    items: [{ name: "b", accel: 0, path: "D:\\b", drive: "D:", tip: "D:\\b", panes: [1], items: null, unfolded: false }],
    unfolded: true,
  };
  expect(isSnapshot({ ...fixture, favorites: [nested] })).toBe(true);
  expect(isSnapshot({ ...fixture, favorites: [{ ...nested, items: [{ ...nested.items[0], panes: ["0"] }] }] })).toBe(false);
  expect(isSnapshot({ ...fixture, favorites: [{ ...nested, accel: -1 }] })).toBe(false);
  expect(isSnapshot({ ...fixture, favorites: [{ ...nested, unfolded: undefined }] })).toBe(false);
  expect(isSnapshot({ ...fixture, favorites: [{ ...nested, tip: undefined }] })).toBe(false);
});

test("the key table has Alt ↓ and Ctrl Alt A to Z but C, P and T; a tab carries its history", () => {
  expect(isAction("history")).toBe(true);
  expect(isAction({ quickJump: "A" })).toBe(true);
  expect(isAction({ quickJump: "" })).toBe(false);
  expect(isAction({ quickJump: "AB" })).toBe(false);
  expect(isAction({ quickJump: 1 })).toBe(false);
  const jumps = fixture.keymap.filter((b) => typeof b.action === "object" && "quickJump" in b.action).map((b) => b.keys);
  // Ctrl Alt C copies the names, Ctrl Alt P pauses the copies (lot 3), Ctrl Alt T opens a terminal (lot 6)
  expect(jumps).toHaveLength(23);
  expect(jumps).not.toContain("Ctrl+Alt+C");
  expect(jumps).not.toContain("Ctrl+Alt+P");
  expect(jumps).not.toContain("Ctrl+Alt+T");
  expect(fixture.keymap.find((b) => b.keys === "Ctrl+Alt+T")?.action).toBe("openTerminal");
  expect(fixture.keymap.find((b) => b.keys === "Ctrl+,")?.action).toBe("settings");
  expect(jumps[0]).toBe("Ctrl+Alt+A");
  expect(jumps[22]).toBe("Ctrl+Alt+Z");
  expect(fixture.keymap.find((b) => b.action === "history")?.keys).toBe("Alt+ArrowDown");
  expect(fixture.panes[0]!.tab.history).toEqual([{ name: "berth", path: "D:\\Projets\\berth", step: 0 }]);
  const noHistory = structuredClone(fixture);
  delete (noHistory.panes[0]!.tab as { history?: unknown }).history;
  expect(isSnapshot(noHistory)).toBe(false);
  const badStep = structuredClone(fixture);
  (badStep.panes[0]!.tab.history[0] as { step: unknown }).step = 0.5;
  expect(isSnapshot(badStep)).toBe(false);
  const back = structuredClone(fixture);
  back.panes[0]!.tab.history.push({ name: "Projets", path: "D:\\Projets", step: -1 });
  expect(isSnapshot(back)).toBe(true);
});

test("the quick view and the viewer are checked", () => {
  expect([fixture.preview, fixture.viewer]).toEqual([null, null]);
  expect(isSnapshot({ ...fixture, preview: undefined })).toBe(false);
  for (const preview of previews.previews) expect(isSnapshot({ ...fixture, preview }), preview.content.kind).toBe(true);
  expect(new Set(previews.previews.map((p) => p.content.kind)).size).toBe(6);
  expect(previews.viewer.position).toBe("1 / 2");
  expect(isSnapshot({ ...fixture, viewer: previews.viewer })).toBe(true);
  expect(isSnapshot({ ...fixture, viewer: { ...previews.viewer, preview: null } })).toBe(false);
  expect(isSnapshot({ ...fixture, viewer: { ...previews.viewer, position: 1 } })).toBe(false);
  const preview = previews.previews[0]!;
  const contents: unknown[] = [{ kind: "film" }, { kind: "text" }, { kind: "pdf", pages: [[1]] }, { kind: "image", width: "8", height: null }];
  for (const content of contents) expect(isSnapshot({ ...fixture, preview: { ...preview, content } })).toBe(false);
  expect(isSnapshot({ ...fixture, preview: { ...preview, facts: [["Type"]] } })).toBe(false);
  for (const action of ["quickView", "focusPreview", "viewerNext", "zoomReset", "scrollBottom"]) expect(isAction(action)).toBe(true);
  // a video or a sound (lot 8, PR 16)
  expect(isSnapshot({ ...fixture, preview: { ...preview, content: { kind: "media", mime: "video/mp4", video: true } } })).toBe(true);
  for (const content of [
    { kind: "media", mime: "video/mp4" },
    { kind: "media", mime: null, video: false },
  ])
    expect(isSnapshot({ ...fixture, preview: { ...preview, content } })).toBe(false);
  for (const action of ["mediaPlay", "mediaBack", "mediaForward", "mediaMute"]) expect(isAction(action)).toBe(true);
});

test("what was just copied is checked", () => {
  const copied = (value: unknown) => isSnapshot({ ...fixture, copied: value });
  for (const what of [{ kind: "row", row: 3 }, { kind: "marked" }, { kind: "folder" }]) expect(copied({ seq: 1, tab: 2, what })).toBe(true);
  expect(copied({ seq: 1, tab: 2, what: { kind: "row" } })).toBe(false);
  expect(copied({ seq: 1, tab: 2, what: { kind: "autre" } })).toBe(false);
  expect(copied(undefined)).toBe(false);
});

test("Ctrl Maj F5's window passes the guard, a kind it does not know does not", () => {
  const link = {
    id: 3,
    title: "Créer un lien vers 2 éléments",
    dest: "E:\\Sauvegarde",
    kind: "shortcut",
    kinds: [
      { kind: "shortcut", name: "Raccourci (.lnk)", says: "Un petit fichier…", refusal: null },
      { kind: "junction", name: "Jonction", says: "Comme un lien…", refusal: "« budget-2027.xlsx » est un fichier." },
    ],
    lines: [{ from: "Photos", to: "Photos - Raccourci.lnk", refusal: "" }],
    summary: "2 raccourcis dans E:\\Sauvegarde. Ctrl Z les retire.",
    button: "Créer 2 raccourcis",
    canCreate: true,
  };
  expect(isSnapshot({ ...fixture, link })).toBe(true);
  expect(isSnapshot({ ...fixture, link: { ...link, kind: "lnk" } })).toBe(false);
  expect(isSnapshot({ ...fixture, link: { ...link, lines: [{ from: "a", to: "b", refusal: null }] } })).toBe(false);
});

test("Ctrl Maj F5's window as Rust writes it passes the guard (lot 8)", () => {
  // (link.json: the four kinds, two greyed with their reason, a name taken, nothing can be made)
  expect(isSnapshot({ ...fixture, link: link.link })).toBe(true);
  expect(link.link.kinds.map((kind) => kind.kind)).toEqual(["shortcut", "symbolic", "junction", "hard"]);
  expect(link.link.kinds.filter((kind) => kind.refusal !== null)).toHaveLength(2);
  expect(link.link.lines.some((line) => line.refusal !== "")).toBe(true);
});

test("« Comparer les dossiers » as Rust publishes it, its head and a slice of its lines, pass the checks (lot 8)", () => {
  // (compare.json: open, stopped, « Asymétrique » checked, a line of each sign, a ← held, a way turned to nothing, two reasons)
  expect(compare.compare).not.toBeNull();
  expect(isSnapshot({ ...fixture, compare: compare.compare })).toBe(true);
  expect(isCompareLines(compare.lines)).toBe(true);
  const signs = new Set(compare.lines.lines.flatMap((line) => [line.base, line.way]));
  for (const sign of ["right", "left", "differs", "equal", "bin", "nothing"]) expect(signs).toContain(sign);
  expect(compare.lines.lines.some((line) => line.why !== null && line.fixed)).toBe(true);
  expect(compare.lines.lines.some((line) => line.held)).toBe(true);
  expect(compare.compare.end).not.toBeNull();
  // a field gone or of another kind is refused
  const head = (more: object) => isSnapshot({ ...fixture, compare: { ...compare.compare, ...more } });
  expect(head({ canSync: undefined })).toBe(false);
  expect(head({ options: { ...compare.compare.options, ignoreDate: undefined } })).toBe(false);
  expect(head({ filters: { ...compare.compare.filters, oneSide: "oui" } })).toBe(false);
  expect(head({ end: { ...compare.compare.end, tooDeep: -1 } })).toBe(false);
  const line = compare.lines.lines[0]!;
  const lines = (more: object) => isCompareLines({ ...compare.lines, lines: [{ ...line, ...more }] });
  expect(lines({})).toBe(true);
  expect(lines({ way: "up" })).toBe(false);
  expect(lines({ left: { ...line.left, dir: undefined } })).toBe(false);
  expect(lines({ fixed: undefined })).toBe(false);
});

test("an open « Comparer les dossiers » and its confirmation are checked", () => {
  const part = (label: string) => ({ label, extra: null, on: true, enabled: true });
  const confirm = {
    toRight: part("Copier vers la droite : 4 fichiers, 12,4 Mo"),
    toLeft: { ...part("Copier vers la gauche : rien"), extra: "Asymétrique : la gauche ne change pas.", on: false, enabled: false },
    bin: part("Envoyer à la corbeille, à droite : 2 éléments"),
    binPaths: ["E:\\b\\vieux.txt", "E:\\b\\Brouillons"],
    notes: [],
    checking: false,
    button: "Synchroniser et supprimer 2 fichiers",
    canGo: true,
  };
  const compare = {
    id: 3,
    version: 7,
    left: "D:\\a",
    right: "E:\\b",
    options: { subfolders: true, contents: false, ignoreDate: false, asymmetric: true },
    filters: { right: true, left: true, differs: true, equal: false, bin: true, bothSides: true, oneSide: true },
    counts: { right: 4, left: 0, differs: 1, equal: 12, bin: 2 },
    shown: 7,
    note: "4 à copier à droite, 2 à la corbeille",
    busy: null,
    canSync: true,
    alert: null,
    end: { stopped: true, unreadable: 2, linksNotEntered: 0, tooDeep: 0 },
    endNote: "Comparaison arrêtée : tout n’a pas été vu. 2 emplacements illisibles.",
    said: null,
    confirm,
    info: [],
    download: null,
  };
  expect(isCompareView(compare)).toBe(true);
  const download = { lead: "a", amount: "b", warning: "c", button: "d" };
  expect(isCompareView({ ...compare, info: ["x"], download })).toBe(true);
  expect(isCompareView({ ...compare, info: [1] })).toBe(false);
  expect(isCompareView({ ...compare, download: { ...download, button: 1 } })).toBe(false);
  expect(isSnapshot({ ...fixture, compare })).toBe(true);
  expect(isSnapshot({ ...fixture, compare: { ...compare, confirm: null } })).toBe(true);
  expect(isSnapshot({ ...fixture, compare: { ...compare, confirm: { ...confirm, bin: null, checking: true, canGo: false } } })).toBe(true);
  expect(isCompareView({ ...compare, endNote: null })).toBe(true);
  expect(isCompareView({ ...compare, said: "logo.svg : copié vers la droite à la synchronisation." })).toBe(true);
  expect(isCompareView({ ...compare, said: 3 })).toBe(false);
  expect(isCompareView({ ...compare, endNote: undefined })).toBe(false);
  expect(isCompareView({ ...compare, confirm: undefined })).toBe(false);
  expect(isCompareView({ ...compare, confirm: { ...confirm, canGo: undefined } })).toBe(false);
  expect(isCompareView({ ...compare, confirm: { ...confirm, binPaths: [1] } })).toBe(false);
  expect(isCompareView({ ...compare, confirm: { ...confirm, toLeft: { ...confirm.toLeft, extra: 0 } } })).toBe(false);
  expect(isSnapshot({ ...fixture, compare: { ...compare, canSync: "oui" } })).toBe(false);
});

test("the remote sessions, their states and questions, pass the guard; a secret's never in them", () => {
  expect(isSnapshot({ ...fixture, connections: sessions.connections })).toBe(true);
  const asking = sessions.connections.sessions[0]!;
  const lost = sessions.connections.sessions[1]!;
  const bad = (session: object) => isSnapshot({ ...fixture, connections: { ...sessions.connections, sessions: [session] } });
  expect(bad({ ...lost, state: { kind: "gone" } })).toBe(false);
  expect(bad({ ...asking, question: { ...asking.question, kind: "pin" } })).toBe(false);
  expect(bad({ ...asking, question: { ...asking.question, remember: { label: "x" } } })).toBe(false);
  expect(bad({ ...asking, target: 22 })).toBe(false);
  // a line of the keys' box: « Noms illisibles » muted, never coral; `muted` is required
  const nom = { label: "Nom", value: "Noms illisibles", coral: false, muted: true };
  expect(bad({ ...asking, question: { ...asking.question, keys: [nom] } })).toBe(true);
  const noMuted = Object.fromEntries(Object.entries(nom).filter(([k]) => k !== "muted"));
  expect(bad({ ...asking, question: { ...asking.question, keys: [noMuted] } })).toBe(false);
  const day = sessions.connections.sessions[2]!;
  expect(day.keep).toBe("Garder ftp-ops.exemple.fr comme connexion");
  expect(bad({ ...day, keep: 1 })).toBe(false);
  const trial = sessions.connections.trial!;
  expect(trial.line?.before).toBe("Connexion réussie en 0,4 s.");
  expect(isSnapshot({ ...fixture, connections: { ...sessions.connections, trial: { ...trial, busy: "non" } } })).toBe(false);
  expect(isSnapshot({ ...fixture, connections: { ...sessions.connections, trial: null } })).toBe(true);
});

test("the bastions, and the questions of their test, pass the guard", () => {
  const { connections, hostNew, reached } = bastions;
  const pass = (part: object) => isSnapshot({ ...fixture, connections: { ...connections, ...part } });
  expect(pass({})).toBe(true);
  expect(connections.list.map((c) => c.via)).toEqual([null, "Bastion prod", "Bastion introuvable"]);
  expect(connections.bastions[0]!.usedBy).toEqual(["c2"]);
  for (const bastionTrial of [hostNew, reached, null]) expect(pass({ bastionTrial })).toBe(true);
  expect(pass({ bastionTrial: { ...reached, question: undefined } })).toBe(false);
  expect(pass({ bastionTrial: { ...reached, trial: null } })).toBe(false);
  expect(pass({ bastions: [{ ...connections.bastions[0]!, usedBy: null }] })).toBe(false);
  expect(connections.bastions.map((b) => b.auth)).toEqual(["key", "agent"]);
  expect(pass({ bastions: [{ ...connections.bastions[0]!, auth: "password" }] })).toBe(true);
  expect(pass({ bastions: [{ ...connections.bastions[0]!, auth: "pin" }] })).toBe(false);
  expect(pass({ bastions: [{ ...connections.bastions[0]!, auth: undefined }] })).toBe(false);
  expect(pass({ bastionsFolded: undefined })).toBe(false);
  expect(pass({ list: [{ ...connections.list[0]!, via: 1 }] })).toBe(false);
});

test("each connection has its address line; the kinds offered and Paramètres › Connexions pass the guard", () => {
  const list = sessions.connections.list;
  expect(list.length).toBeGreaterThan(0);
  expect(list.every((c) => typeof c.address === "string")).toBe(true);
  const noAddress = Object.fromEntries(Object.entries(list[0]!).filter(([k]) => k !== "address"));
  expect(isSnapshot({ ...fixture, connections: { ...sessions.connections, list: [noAddress] } })).toBe(false);
  // SMB is offered with Paramètres › Connexions (decision 69)
  expect(fixture.offeredKinds).toEqual(["smb", "sftp", "ftp", "s3"]);
  expect(fixture.connectionsSettings).toBe(true);
  expect(isSnapshot({ ...fixture, offeredKinds: ["sftp", "smb"] })).toBe(true);
  expect(isSnapshot({ ...fixture, offeredKinds: ["webdav"] })).toBe(false);
  expect(isSnapshot({ ...fixture, offeredKinds: undefined })).toBe(false);
  expect(isSnapshot({ ...fixture, connectionsSettings: "non" })).toBe(false);
});

test("« Renvoyer nginx.conf → vps-prod » (PR 8b1) passes the check; a bad reason does not", () => {
  const sendBack = {
    kind: "sendBack",
    op: 7,
    why: "cannotKnow",
    title: "Renvoyer nginx.conf → vps-prod",
    text: "Hold ne peut pas savoir si nginx.conf a changé sur vps-prod.",
    note: "Le fichier fait plus de 16 Mo et vps-prod n'en donne pas d'empreinte : Hold le demande à chaque renvoi.",
    replace: "Remplacer",
    freeName: "nginx (2).conf",
  };
  expect(isSnapshot({ ...fixture, ops: { ...fixture.ops, question: sendBack } })).toBe(true);
  expect(isSnapshot({ ...fixture, ops: { ...fixture.ops, question: { ...sendBack, why: "maybe" } } })).toBe(false);
});

test("« Abandonner… »'s question (« Modifications non renvoyées », Rust's UnsentAbandon) passes the check, without an operation", () => {
  const asked = (question: object) => isSnapshot({ ...fixture, ops: { ...fixture.ops, question } });
  const question = {
    kind: "unsentAbandon",
    id: "u1",
    title: "Abandonner les modifications de nginx.conf ?",
    text: "La copie modifiée va à la corbeille ; sftp://vps-prod/etc/nginx/nginx.conf ne change pas.",
    mono: "sftp://vps-prod/etc/nginx/nginx.conf",
    confirm: "Abandonner",
  };
  expect(asked(question)).toBe(true);
  expect(asked({ ...question, mono: null })).toBe(true);
  expect(asked({ ...question, id: 1 })).toBe(false);
  expect(asked({ ...question, confirm: undefined })).toBe(false);
});
