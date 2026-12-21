// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src/lib/ipc.ts at fde6d58, adapted for Hold.

/**
 * The intents the views send to Rust, one method per command of
 * `apps/hold/src-tauri/src/commands/`. Each command's arguments keep the names Rust gives them.
 */

import { invoke } from "@tauri-apps/api/core";
import type { Action, JumpFrom, OnConflict, OpsWindow, Refusal, RowsPage, Snapshot, SortKey, TabId } from "./snapshot";
import { isRowsPage } from "./snapshotGuards";

const REFUSALS: readonly unknown[] = ["stale", "unknownTab"] satisfies Refusal[];

/** Every intent, by name. */
export const intents = {
  /** Returns the current snapshot, for the first paint; check it with `isSnapshot`. */
  getSnapshot: () => invoke<unknown>("get_snapshot") as Promise<Snapshot>,
  /**
   * Asks for rows `start` to `start + count` of tab `tab` at `generation`.
   * @returns The page, or why Rust refused it: `stale` means the view asks again with the next snapshot's generation.
   */
  rows: async (tab: TabId, generation: number, start: number, count: number): Promise<RowsPage | Refusal> => {
    try {
      const page = await invoke<unknown>("rows", { tab, generation, start, count });
      if (!isRowsPage(page)) throw new Error("invalid rows page");
      return page;
    } catch (error: unknown) {
      if (REFUSALS.includes(error)) return error as Refusal;
      throw error;
    }
  },
  /**
   * An action of the key table, on the active pane; `pageRows` is how many rows the list shows
   * (PgUp, PgDn), `columns` how many tiles a line of the Icons view holds (↑, ↓ there).
   */
  act: (action: Action, pageRows: number, columns: number) => invoke<void>("act", { action, pageRows, columns }),
  /** A click on row `row` of tab `tab`, drawn at `generation`; Rust drops it if the list changed since. */
  cursorTo: (tab: TabId, generation: number, row: number) => invoke<void>("cursor_to", { tab, generation, row }),
  /** A double click on row `row` of tab `tab`, drawn at `generation`; Rust drops it if the list changed since. */
  openRow: (tab: TabId, generation: number, row: number) => invoke<void>("open_row", { tab, generation, row }),
  /** A Ctrl click on row `row` of tab `tab`, drawn at `generation`: marks or unmarks it. */
  markRow: (tab: TabId, generation: number, row: number) => invoke<void>("mark_row", { tab, generation, row }),
  /** A Shift click on row `row` of tab `tab`, drawn at `generation`: marks the rows from the cursor's to it. */
  markRange: (tab: TabId, generation: number, row: number) => invoke<void>("mark_range", { tab, generation, row }),
  /** « Marquer » (`mark`) or « Démarquer » in the mask dialog, with the masks typed. */
  markMask: (tab: TabId, mask: string, mark: boolean) => invoke<void>("mark_mask", { tab, mask, mark }),
  /** Shift let go: the next Shift ↑ or ↓ starts a run of marks of its own. */
  endMarkRun: () => invoke<void>("end_mark_run"),
  /** A click on a column header. */
  sortBy: (tab: TabId, column: SortKey) => invoke<void>("sort_by", { tab, column }),
  /** A path typed in the path line, or a segment clicked. */
  navigate: (tab: TabId, path: string) => invoke<void>("navigate", { tab, path }),
  /** Entrée in the command line: `cd`, a drive, a folder or a program in the active pane; an empty line opens the entry under the cursor. */
  runCommand: (text: string) => invoke<void>("run_command", { text }),
  /** Tab in the command line: the lines `text` completes to with the names of the active pane's folder, in the list's order. */
  complete: (text: string) => invoke<string[]>("complete", { text }),
  /** Ctrl E, Ctrl ↓: the commands run, the most recent first. */
  commandHistory: () => invoke<string[]>("command_history"),
  /** Escape in the path line. */
  cancelEdit: (tab: TabId) => invoke<void>("cancel_edit", { tab }),
  /** A click on a tab. */
  tabSelect: (tab: TabId) => invoke<void>("tab_select", { tab }),
  /** A middle click on a tab, or « Fermer l'onglet ». */
  tabClose: (tab: TabId) => invoke<void>("tab_close", { tab }),
  /** « Verrouiller l'onglet » or « Déverrouiller l'onglet ». */
  tabLock: (tab: TabId) => invoke<void>("tab_lock", { tab }),
  /** A drive of a pane's drives popup: its root in that pane's tab `tab`. */
  driveOpen: (tab: TabId, root: string) => invoke<void>("drive_open", { tab, root }),
  /** A favourite chosen in the menu of the pane whose active tab is `tab`: its folder opens there. */
  favoriteOpen: (tab: TabId, path: string) => invoke<void>("favorite_open", { tab, path }),
  /** « Ajouter le dossier courant »: tab `tab`'s folder, last of the first level. */
  favoriteAdd: (tab: TabId) => invoke<void>("favorite_add", { tab }),
  /** « Retirer des favoris »: tab `tab`'s folder. */
  favoriteRemove: (tab: TabId) => invoke<void>("favorite_remove", { tab }),
  /** A place of tab `tab`'s history popup, `step` places back (negative) or forward: the tab goes there as Alt ← or Alt → would. */
  historyGo: (tab: TabId, step: number) => invoke<void>("history_go", { tab, step }),
  /** The quick jump's `text` in tab `tab`: the cursor goes to the first name that starts with it, or the next or previous one. */
  quickJump: (tab: TabId, text: string, from: JumpFrom) => invoke<void>("quick_jump", { tab, text, from }),
  /** The quick filter's `text` in tab `tab` (Ctrl S): its list shows only `..` and the names that contain it, the cursor on the first; `""` takes the filter away. */
  quickFilter: (tab: TabId, text: string) => invoke<void>("quick_filter", { tab, text }),
  /** A click on « Mise à jour prête »: Hold saves its settings, starts the installer and exits. */
  installUpdate: () => invoke<void>("install_update"),
  /** Looks for an update now (« Rechercher », for a page Hold does not have yet); the snapshot shows what it finds. */
  checkForUpdate: () => invoke<void>("check_for_update"),
};

// ---- the operations (lot 3): one exported function per command of `commands/ops.rs` ----

/** A button of « Ce nom existe déjà »: `{ rename: "neuf.pdf" }` is « Renommer… » with the name typed, `cancel` « Annuler la copie » (Escape). */
export type ConflictChoice = "replace" | "skip" | "keepBoth" | { rename: string } | "cancel";

/** « Copier quand même » or « Réessayer » in « Pas assez de place ». */
export type RoomChoice = "anyway" | "retry";

/**
 * The main button of the operation window open (Enter): `text` is its field (`""` without one), `onConflict`
 * « Si un fichier existe », `queued` « File d'attente » (F2). A refusal keeps the window open with its sentence.
 */
export function dialogSubmit(text: string, onConflict: OnConflict, queued: boolean): Promise<void> {
  return invoke<void>("dialog_submit", { text, onConflict, queued });
}

/** Escape, « Annuler », « Continuer les copies »: the operation window closes, nothing is done. */
export function dialogCancel(): Promise<void> {
  return invoke<void>("dialog_cancel");
}

/** Enter in tab `tab`'s rename field; `next` is Tab, which then renames the next row. */
export function renameEntry(tab: TabId, text: string, next: boolean): Promise<void> {
  return invoke<void>("rename_entry", { tab, text, next });
}

/** Escape or a click elsewhere: tab `tab`'s rename field closes, the name stays. */
export function renameCancel(tab: TabId): Promise<void> {
  return invoke<void>("rename_cancel", { tab });
}

/** « Pause » on operation `op`'s card. */
export function opPause(op: number): Promise<void> {
  return invoke<void>("op_pause", { op });
}

/** « Reprendre » on operation `op`'s card. */
export function opResume(op: number): Promise<void> {
  return invoke<void>("op_resume", { op });
}

/** « Annuler » on operation `op`'s card: a waiting one leaves the queue, one under way stops. */
export function opCancel(op: number): Promise<void> {
  return invoke<void>("op_cancel", { op });
}

/** « Fermer » on operation `op`'s card in error. */
export function opDismiss(op: number): Promise<void> {
  return invoke<void>("op_dismiss", { op });
}

/** « Réduire dans la barre de titre » or Escape in the copies window (`minimized`), a click on the indicator (`open`). */
export function opsWindow(window: OpsWindow): Promise<void> {
  return invoke<void>("ops_window", { window });
}

/** A button of « Ce nom existe déjà » for the conflict shown of operation `op`; `all` is the box « Faire de même pour les … autres conflits ». */
export function answerConflict(op: number, choice: ConflictChoice, all: boolean): Promise<void> {
  return invoke<void>("answer_conflict", { op, choice, all });
}

/** A button of « Pas assez de place » for operation `op`; `null` is « Annuler la copie ». */
export function answerRoom(op: number, choice: RoomChoice | null): Promise<void> {
  return invoke<void>("answer_room", { op, choice });
}
