import { beforeEach, expect, test, vi } from "vitest";
import rowsFixture from "../../../../crates/hold-core/tests/fixtures/rows.json";

const invoke = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import * as order from "./intentOrder";
import * as ipc from "./ipc";
import { intents } from "./ipc";
import type { Advanced } from "./snapshot";

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});

/** A rule as Alt F7 sends it, in the core's own shapes (`advanced_round_trips_with_its_text`). */
const RULE: Advanced = {
  text: "*.pdf",
  places: { kind: "folders", paths: ["D:\\Projets"] },
  content: { text: "facture", case: false, wholeWords: false, regex: false },
  size: { kind: "over", bytes: 102400 },
  modified: { kind: "last", count: 6, unit: "months" },
  subfolders: true,
  inArchives: false,
  hidden: false,
  folders: true,
};

test("every command has an intent with its own argument names", async () => {
  const calls: [() => Promise<unknown>, string, Record<string, unknown> | undefined][] = [
    [() => intents.getSnapshot(), "get_snapshot", undefined],
    [() => intents.act({ tabGo: 2 }, 24, 7), "act", { action: { tabGo: 2 }, pageRows: 24, columns: 7 }],
    [() => intents.cursorTo(3, 12, 7), "cursor_to", { tab: 3, generation: 12, row: 7 }],
    [() => intents.openRow(3, 12, 7), "open_row", { tab: 3, generation: 12, row: 7 }],
    [() => intents.sortBy(3, "size"), "sort_by", { tab: 3, column: "size" }],
    [() => intents.markRow(3, 12, 7), "mark_row", { tab: 3, generation: 12, row: 7 }],
    [() => intents.markRange(3, 12, 7), "mark_range", { tab: 3, generation: 12, row: 7 }],
    [() => intents.markMask(3, "*.rs;*.toml", false), "mark_mask", { tab: 3, mask: "*.rs;*.toml", mark: false }],
    [() => intents.endMarkRun(), "end_mark_run", undefined],
    [() => intents.navigate(3, "D:\\Projets"), "navigate", { tab: 3, path: "D:\\Projets" }],
    [() => intents.cancelEdit(3), "cancel_edit", { tab: 3 }],
    [() => intents.runCommand("cd .."), "run_command", { text: "cd .." }],
    [() => intents.complete("type Ca"), "complete", { text: "type Ca" }],
    [() => intents.commandHistory(), "command_history", undefined],
    [() => intents.tabSelect(3), "tab_select", { tab: 3 }],
    [() => intents.tabClose(3), "tab_close", { tab: 3 }],
    [() => intents.tabLock(3), "tab_lock", { tab: 3 }],
    [() => intents.tabOpen(3, "D:\\x"), "tab_open", { tab: 3, path: "D:\\x" }],
    [() => intents.driveOpen(3, "C:\\"), "drive_open", { tab: 3, root: "C:\\" }],
    [() => intents.favoriteOpen(3, "D:\\Projets"), "favorite_open", { tab: 3, path: "D:\\Projets" }],
    [() => intents.favoriteAdd(3), "favorite_add", { tab: 3 }],
    [() => intents.favoriteRemove(3), "favorite_remove", { tab: 3 }],
    [() => intents.historyGo(3, -2), "history_go", { tab: 3, step: -2 }],
    [() => intents.quickJump(3, "ec", "next"), "quick_jump", { tab: 3, text: "ec", from: "next" }],
    [() => intents.quickFilter(3, "rap"), "quick_filter", { tab: 3, text: "rap" }],
  ];
  for (const [call, command, args] of calls) {
    invoke.mockClear();
    await call();
    expect(invoke).toHaveBeenCalledWith(...(args === undefined ? [command] : [command, args]));
  }
});

test("rows gives the page, or Rust's refusal", async () => {
  invoke.mockResolvedValueOnce(rowsFixture);
  expect(await intents.rows(2, 6, 0, 128)).toEqual(rowsFixture);
  expect(invoke).toHaveBeenCalledWith("rows", { tab: 2, generation: 6, start: 0, count: 128 });
  invoke.mockRejectedValueOnce("stale");
  expect(await intents.rows(2, 5, 0, 128)).toBe("stale");
  invoke.mockRejectedValueOnce("unknownTab");
  expect(await intents.rows(9, 5, 0, 128)).toBe("unknownTab");
});

test("rows rejects a page of the wrong shape and other errors", async () => {
  invoke.mockResolvedValueOnce({ generation: 1, start: 0, rows: [["x"]] });
  await expect(intents.rows(2, 1, 0, 10)).rejects.toThrow("invalid rows page");
  invoke.mockRejectedValueOnce("broken pipe");
  await expect(intents.rows(2, 1, 0, 10)).rejects.toBe("broken pipe");
});

test("the previews' intents (lot 4) ask by token, never by path", async () => {
  invoke.mockResolvedValueOnce("bonjour");
  expect(await ipc.previewText(12)).toBe("bonjour");
  expect(invoke).toHaveBeenCalledWith("preview_text", { token: 12 });
  invoke.mockResolvedValueOnce(null);
  expect(await ipc.previewText(11)).toBeNull();
  await ipc.viewerStep(-1);
  expect(invoke).toHaveBeenLastCalledWith("viewer_step", { delta: -1 });
  await ipc.viewerClose();
  expect(invoke).toHaveBeenLastCalledWith("viewer_close");
  await ipc.viewerOpen();
  expect(invoke).toHaveBeenLastCalledWith("viewer_open");
});

test("the previews' pictures are asked for by token", () => {
  expect(ipc.previewImageUrl(12)).toBe("http://hold-view.localhost/12/image");
  expect(ipc.previewPageUrl(12, 0, 959.6)).toBe("http://hold-view.localhost/12/page/0?width=960");
});

test("the operations' intents (lot 3) name the Core method in snake_case, with its arguments", async () => {
  const calls: [() => Promise<unknown>, string, Record<string, unknown> | undefined][] = [
    [() => ipc.dialogSubmit("E:\\", "keepBoth", true, 3), "dialog_submit", { text: "E:\\", onConflict: "keepBoth", queued: true, shown: 3 }],
    [() => ipc.dialogEdited(3), "dialog_edited", { shown: 3 }],
    [() => ipc.dialogFormat(3, "a.zip", "tarGz"), "dialog_format", { shown: 3, text: "a.zip", format: "tarGz" }],
    [() => ipc.dialogKeep(3, true), "dialog_keep", { shown: 3, keep: true }],
    [() => ipc.dialogCancel(3), "dialog_cancel", { shown: 3 }],
    [() => ipc.passwordSubmit(4, "sésame"), "password_submit", { shown: 4, password: "sésame" }],
    [() => ipc.renameCommit(3, "a.txt", true), "rename_commit", { tab: 3, text: "a.txt", next: true }],
    [() => ipc.renameCancel(3), "rename_cancel", { tab: 3 }],
    [() => ipc.answerConflict(7, 2, { rename: "b.txt" }, false), "answer_conflict", { op: 7, at: 2, choice: { rename: "b.txt" }, all: false }],
    [() => ipc.answerRoom(7, null), "answer_room", { op: 7, choice: null }],
    [() => ipc.answerStreams(7, true), "answer_streams", { op: 7, anyway: true }],
    [() => ipc.opPause(7), "op_pause", { id: 7 }],
    [() => ipc.opResume(7), "op_resume", { id: 7 }],
    [() => ipc.opCancel(7), "op_cancel", { id: 7 }],
    [() => ipc.opDismiss(7), "op_dismiss", { id: 7 }],
    [() => ipc.opsWindow("minimized"), "ops_window", { window: "minimized" }],
    [() => ipc.contextMenu(3, 12, { row: 4 }, 10, 20), "context_menu", { tab: 3, generation: 12, at: { row: 4 }, x: 10, y: 20 }],
    [() => ipc.contextMenu(3, 12, "background", 1, 2), "context_menu", { tab: 3, generation: 12, at: "background", x: 1, y: 2 }],
    [() => ipc.advancedStart(RULE), "advanced_start", { rule: RULE }],
    [() => ipc.advancedStop(), "advanced_stop", undefined],
    [() => ipc.settingsApply({ key: "letters", value: "quickJump" }), "settings_apply", { change: { key: "letters", value: "quickJump" } }],
    [() => ipc.settingsUndo(), "settings_undo", undefined],
    [() => ipc.uiScaleStep("up"), "ui_scale_step", { step: "up" }],
    [() => ipc.keymapDropUnread(), "keymap_drop_unread", undefined],
    [() => ipc.settingsSaveNow(), "settings_save_now", undefined],
    [() => ipc.settingsShowFile(), "settings_show_file", undefined],
    [() => ipc.settingsApply({ key: "newTabAt", value: "end" }), "settings_apply", { change: { key: "newTabAt", value: "end" } }],
    [() => ipc.filesFocus(), "files_focus", undefined],
    [() => ipc.compareSync(5), "compare_sync", { id: 5 }],
    [() => ipc.compareSyncSet(5, "bin", false), "compare_sync_set", { id: 5, part: "bin", on: false }],
    [() => ipc.compareSyncBack(5), "compare_sync_back", { id: 5 }],
    [() => ipc.compareDownload(5, true), "compare_download", { id: 5, yes: true }],
    [() => ipc.compareSetPaths(5, "D:\\a", "E:\\b"), "compare_set_paths", { id: 5, left: "D:\\a", right: "E:\\b" }],
    [() => ipc.compareSyncGo(5), "compare_sync_go", { id: 5 }],
    [() => ipc.compareMark(5), "compare_mark", { id: 5 }],
    [() => ipc.compareView(5, 12), "compare_view", { id: 5, index: 12 }],
    [() => ipc.compareFilesFromCompare(5, 12), "compare_files_from_compare", { compareId: 5, index: 12 }],
    [() => ipc.compareFilesClose(7), "compare_files_close", { id: 7 }],
    [() => ipc.compareFilesNext(7), "compare_files_next", { id: 7 }],
    [() => ipc.compareFilesPrev(7), "compare_files_prev", { id: 7 }],
    [() => ipc.compareFilesIgnoreSpaces(7, true), "compare_files_ignore_spaces", { id: 7, on: true }],
    [() => ipc.compareFilesTake(7, 3, "right"), "compare_files_take", { id: 7, diff: 3, toward: "right" }],
    [() => ipc.compareFilesEdit(7, "left", "a\nb"), "compare_files_edit", { id: 7, side: "left", text: "a\nb" }],
    [() => ipc.compareFilesUndo(7), "compare_files_undo", { id: 7 }],
    [() => ipc.compareFilesRedo(7), "compare_files_redo", { id: 7 }],
    [() => ipc.compareFilesCopyTo(7, "right"), "compare_files_copy_to", { id: 7, side: "right" }],
    [() => ipc.compareFilesReload(7, "left"), "compare_files_reload", { id: 7, side: "left" }],
  ];
  for (const [call, command, args] of calls) {
    invoke.mockClear();
    await call();
    expect(invoke).toHaveBeenCalledWith(...(args === undefined ? [command] : [command, args]));
  }
});

test("saving a side (PR 34b) answers what it did, and an answer that is not one is refused", async () => {
  for (const saved of [
    { kind: "saved" },
    { kind: "changedOnDisk", at: "10:42" },
    { kind: "noRecycleBin" },
    { kind: "refused", reason: "Accès refusé" },
  ]) {
    invoke.mockResolvedValueOnce(saved);
    expect(await ipc.compareFilesSave(7, "left", false)).toEqual(saved);
  }
  expect(invoke).toHaveBeenLastCalledWith("compare_files_save", { id: 7, side: "left", force: false });
  for (const bad of [undefined, { kind: "changedOnDisk" }, { kind: "refused" }, { kind: "written" }]) {
    invoke.mockResolvedValueOnce(bad);
    await expect(ipc.compareFilesSave(7, "right", true)).rejects.toThrow("invalid compare files saved");
  }
});

test("saving a side is asked once the intents sent before it are in Hold's queue: the last edit first", async () => {
  // (the setup's `afterIntents` answers at once; here it waits for the queue, as the real one)
  const queued: (() => void)[] = [];
  const spy = vi.spyOn(order, "afterIntents").mockImplementation((then) => void queued.push(then));
  invoke.mockResolvedValueOnce({ kind: "saved" });
  const saving = ipc.compareFilesSave(7, "left", false);
  await new Promise((r) => setTimeout(r));
  expect(invoke).not.toHaveBeenCalled();
  queued.forEach((then) => then());
  expect(await saving).toEqual({ kind: "saved" });
  expect(invoke).toHaveBeenCalledWith("compare_files_save", { id: 7, side: "left", force: false });
  spy.mockRestore();
});

test("a connections' folder is removed once the intents sent before it are in Hold's queue: a connection dropped in it first", async () => {
  const queued: (() => void)[] = [];
  const spy = vi.spyOn(order, "afterIntents").mockImplementation((then) => void queued.push(then));
  invoke.mockResolvedValueOnce(undefined);
  const removing = ipc.intents.connectionFolderRemove("Travail/Production");
  await new Promise((r) => setTimeout(r));
  expect(invoke).not.toHaveBeenCalled();
  queued.forEach((then) => then());
  await removing;
  expect(invoke).toHaveBeenCalledWith("connection_folder_remove", { path: "Travail/Production" });
  spy.mockRestore();
});

test("drag and drop (lot 8) asks with the core's own shapes, and a hint that is not one is refused", async () => {
  const keys = { ctrl: true, shift: false, alt: false };
  invoke.mockResolvedValueOnce({ kind: "will", effect: "copy", label: "Copier dans Projets" });
  expect(await ipc.dropHint(3, "D:\\Projets", ["E:\\a.txt"], keys)).toEqual({
    kind: "will",
    effect: "copy",
    label: "Copier dans Projets",
  });
  expect(invoke).toHaveBeenCalledWith("drop_hint", { tab: 3, into: "D:\\Projets", items: ["E:\\a.txt"], keys });
  invoke.mockResolvedValueOnce({ kind: "refused", refusal: "intoItself", text: "Un dossier ne va pas dans lui-même" });
  expect((await ipc.dropHint(3, null, ["D:\\x"], keys)).kind).toBe("refused");
  invoke.mockResolvedValueOnce({ kind: "will", label: 3 });
  await expect(ipc.dropHint(3, null, ["D:\\x"], keys)).rejects.toThrow("invalid drop hint");
  invoke.mockClear();
  await ipc.dropFiles(3, null, ["E:\\a.txt"], keys);
  expect(invoke).toHaveBeenCalledWith("drop_files", { tab: 3, into: null, paths: ["E:\\a.txt"], keys });
  await ipc.dragOut(["D:\\x\\a.txt"]);
  expect(invoke).toHaveBeenCalledWith("drag_out", { paths: ["D:\\x\\a.txt"] });
});

test("a text or a picture from a browser (decisions 212, 213): the picture's words, then the drop, by tab and folder only", async () => {
  invoke.mockResolvedValueOnce({ kind: "will", effect: "copy", label: "Coller dans Projets" });
  expect(await ipc.contentHint(3, "D:\\Projets")).toEqual({ kind: "will", effect: "copy", label: "Coller dans Projets" });
  expect(invoke).toHaveBeenLastCalledWith("content_hint", { tab: 3, into: "D:\\Projets" });
  invoke.mockResolvedValueOnce({ kind: "refused" });
  await expect(ipc.contentHint(3, null)).rejects.toThrow("invalid drop hint");
  await ipc.dropContent(3, null);
  expect(invoke).toHaveBeenLastCalledWith("drop_content", { tab: 3, into: null });
});

test("what the page asks while it drags (PR 15): the keys, the paths carried, a row's folder; anything else is refused", async () => {
  invoke.mockResolvedValueOnce({ ctrl: false, shift: true, alt: false, right: true });
  expect(await ipc.dragKeys()).toEqual({ ctrl: false, shift: true, alt: false, right: true });
  expect(invoke).toHaveBeenLastCalledWith("drag_keys");
  invoke.mockResolvedValueOnce({ ctrl: false, shift: true, alt: false });
  await expect(ipc.dragKeys()).rejects.toThrow("invalid drag keys");

  invoke.mockResolvedValueOnce(["D:\\a", "D:\\b"]);
  expect(await ipc.dragPaths(3, 8, 2)).toEqual(["D:\\a", "D:\\b"]);
  expect(invoke).toHaveBeenLastCalledWith("drag_paths", { tab: 3, generation: 8, row: 2 });
  invoke.mockResolvedValueOnce(["D:\\a", 4]);
  await expect(ipc.dragPaths(3, 8, 2)).rejects.toThrow("invalid drag paths");

  invoke.mockResolvedValueOnce("D:\\Projets");
  expect(await ipc.rowFolder(3, 8, 1)).toBe("D:\\Projets");
  expect(invoke).toHaveBeenLastCalledWith("row_folder", { tab: 3, generation: 8, row: 1 });
  invoke.mockResolvedValueOnce(null);
  expect(await ipc.rowFolder(3, 8, 5)).toBeNull();
  invoke.mockResolvedValueOnce(7);
  await expect(ipc.rowFolder(3, 8, 5)).rejects.toThrow("invalid row folder");
});
