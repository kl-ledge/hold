import { beforeEach, expect, test, vi } from "vitest";
import rowsFixture from "../../../../crates/hold-core/tests/fixtures/rows.json";

const invoke = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import {
  answerConflict,
  answerRoom,
  dialogCancel,
  dialogSubmit,
  intents,
  opCancel,
  opDismiss,
  opPause,
  opResume,
  opsWindow,
  renameCancel,
  renameEntry,
} from "./ipc";

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});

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
    [() => intents.driveOpen(3, "C:\\"), "drive_open", { tab: 3, root: "C:\\" }],
    [() => intents.favoriteOpen(3, "D:\\Projets"), "favorite_open", { tab: 3, path: "D:\\Projets" }],
    [() => intents.favoriteAdd(3), "favorite_add", { tab: 3 }],
    [() => intents.favoriteRemove(3), "favorite_remove", { tab: 3 }],
    [() => intents.historyGo(3, -2), "history_go", { tab: 3, step: -2 }],
    [() => intents.quickJump(3, "ec", "next"), "quick_jump", { tab: 3, text: "ec", from: "next" }],
    [() => intents.quickFilter(3, "rap"), "quick_filter", { tab: 3, text: "rap" }],
    [() => dialogSubmit("E:\\Sauvegarde\\", "keepBoth", true), "dialog_submit", { text: "E:\\Sauvegarde\\", onConflict: "keepBoth", queued: true }],
    [() => dialogCancel(), "dialog_cancel", undefined],
    [() => renameEntry(3, "neuf.pdf", true), "rename_entry", { tab: 3, text: "neuf.pdf", next: true }],
    [() => renameCancel(3), "rename_cancel", { tab: 3 }],
    [() => opPause(4), "op_pause", { op: 4 }],
    [() => opResume(4), "op_resume", { op: 4 }],
    [() => opCancel(4), "op_cancel", { op: 4 }],
    [() => opDismiss(4), "op_dismiss", { op: 4 }],
    [() => opsWindow("minimized"), "ops_window", { window: "minimized" }],
    [() => answerConflict(4, { rename: "neuf.pdf" }, false), "answer_conflict", { op: 4, choice: { rename: "neuf.pdf" }, all: false }],
    [() => answerRoom(4, null), "answer_room", { op: 4, choice: null }],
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
