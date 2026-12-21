import { expect, test } from "vitest";
import rows from "../../../../crates/hold-core/tests/fixtures/rows.json";
import fixture from "../../../../crates/hold-core/tests/fixtures/snapshot.json";
import { isAction, isRowsPage, isSnapshot } from "./snapshotGuards";

test("the snapshot Rust publishes passes the check", () => {
  expect(isSnapshot(fixture)).toBe(true);
});

test("a page of rows Rust answers passes the check", () => {
  expect(isRowsPage(rows)).toBe(true);
});

test("a snapshot without panes or with a bad active index is refused", () => {
  expect(isSnapshot({ ...fixture, panes: [] })).toBe(false);
  expect(isSnapshot({ ...fixture, activePane: 1 })).toBe(false);
  expect(isSnapshot({ ...fixture, split: "non" })).toBe(false);
  expect(isSnapshot({ ...fixture, split: true, panes: [fixture.panes[0], fixture.panes[0]], activePane: 1 })).toBe(true);
  expect(isSnapshot(null)).toBe(false);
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
  const tabGo = fixture.keymap.filter((b) => typeof b.action === "object").map((b) => b.keys);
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
