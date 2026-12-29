// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src/lib/ipc.ts at fde6d58, adapted for Hold.

/**
 * The intents the views send to Rust, one method per command of
 * `apps/hold/src-tauri/src/commands/`. Each command's arguments keep the names Rust gives them.
 *
 * What changes Hold's state goes through `intent`, which keeps the order; what reads, or waits for
 * the disk, through `invoke` (`commands/order.rs` checks it).
 */

import { invoke } from "@tauri-apps/api/core";
import { afterIntents, intent } from "./intentOrder";
import type {
  KeptKind,
  Action,
  Advanced,
  BastionAnswer,
  BastionDelete,
  ColumnId,
  CompareChoices,
  CompareFilters,
  CompareFilesLines,
  CompareFilesSaved,
  CompareLines,
  ConnectionsGo,
  FavoriteEdit,
  FormAnswer,
  JumpFrom,
  KeyResolve,
  KeyScheme,
  KeyTry,
  LinkKind,
  MenuAt,
  OnConflict,
  OpsWindow,
  PackFormat,
  Refusal,
  RenameLines,
  RenameMask,
  RouteView,
  RowsPage,
  Program,
  SettingChange,
  ShortcutEdit,
  ShortcutPreview,
  Snapshot,
  SortKey,
  SyncPart,
  TabId,
  TagColor,
  GroupBy,
  UsageItem,
} from "./snapshot";
import { isCompareFilesLines, isCompareFilesSaved, isCompareLines, isRowsPage } from "./snapshotGuards";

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
  act: (action: Action, pageRows: number, columns: number) => intent<void>("act", { action, pageRows, columns }),
  /** A click on row `row` of tab `tab`, drawn at `generation`; Rust drops it if the list changed since. */
  cursorTo: (tab: TabId, generation: number, row: number) => intent<void>("cursor_to", { tab, generation, row }),
  /** A double click on row `row` of tab `tab`, drawn at `generation`; Rust drops it if the list changed since. */
  openRow: (tab: TabId, generation: number, row: number) => intent<void>("open_row", { tab, generation, row }),
  /** A Ctrl click on row `row` of tab `tab`, drawn at `generation`: marks or unmarks it. */
  markRow: (tab: TabId, generation: number, row: number) => intent<void>("mark_row", { tab, generation, row }),
  /** A Shift click on row `row` of tab `tab`, drawn at `generation`: marks the rows from the cursor's to it. */
  markRange: (tab: TabId, generation: number, row: number) => intent<void>("mark_range", { tab, generation, row }),
  /** A drag that selects on tab `tab`, drawn at `generation`: pressed on row `anchor`, now on `row`, with Ctrl (`add`) or not; `first` on its first step. Rust keeps the marks from before it (decision 161). */
  dragMark: (tab: TabId, generation: number, anchor: number, row: number, add: boolean, first: boolean) =>
    intent<void>("drag_mark", { tab, generation, anchor, row, add, first }),
  /** The drag that selects is over. */
  dragMarkEnd: () => intent<void>("drag_mark_end"),
  /** « Marquer » (`mark`) or « Démarquer » in the mask dialog, with the masks typed. */
  markMask: (tab: TabId, mask: string, mark: boolean) => intent<void>("mark_mask", { tab, mask, mark }),
  /** Shift let go: the next Shift ↑ or ↓ starts a run of marks of its own. */
  endMarkRun: () => intent<void>("end_mark_run"),
  /** A click on a column header. */
  sortBy: (tab: TabId, column: SortKey) => intent<void>("sort_by", { tab, column }),
  /** A path typed in the path line, or a segment clicked. */
  navigate: (tab: TabId, path: string) => intent<void>("navigate", { tab, path }),
  /** Entrée in the command line: `cd`, a drive, a folder or a program in the active pane; an empty line opens the entry under the cursor. */
  runCommand: (text: string) => intent<void>("run_command", { text }),
  /** Tab in the command line: the lines `text` completes to with the names of the active pane's folder, in the list's order. */
  complete: (text: string) => invoke<string[]>("complete", { text }),
  /** Ctrl E, Ctrl ↓: the commands run, the most recent first. */
  commandHistory: () => invoke<string[]>("command_history"),
  /** Escape in the path line. */
  cancelEdit: (tab: TabId) => intent<void>("cancel_edit", { tab }),
  /** A click on a tab. */
  tabSelect: (tab: TabId) => intent<void>("tab_select", { tab }),
  /** A middle click on a tab, or « Fermer l'onglet ». */
  tabClose: (tab: TabId) => intent<void>("tab_close", { tab }),
  /** « Verrouiller l'onglet » or « Déverrouiller l'onglet ». */
  tabLock: (tab: TabId) => intent<void>("tab_lock", { tab }),
  /**
   * The sidebar's Ctrl click, middle click and « Ouvrir dans un nouvel onglet »: `path` in a new tab of the pane whose
   * active tab is `tab`, where « Position » puts it. Rust's `tab_open` (`commands/tabs.rs`).
   */
  tabOpen: (tab: TabId, path: string) => intent<void>("tab_open", { tab, path }),
  /** A drive of a pane's drives popup: its root in that pane's tab `tab`. */
  driveOpen: (tab: TabId, root: string) => intent<void>("drive_open", { tab, root }),
  /** A connection of the drives' window: it opens in the pane whose active tab is `tab`, at its start folder. */
  connectionOpen: (tab: TabId, id: string) => intent<void>("connection_open", { tab, id }),
  connectionOpenTab: (tab: TabId, id: string) => intent<void>("connection_open_tab", { tab, id }),
  /** Suppr on a connection of the drives' window: the question asked before removing it, `null` for a connection gone. */
  connectionDeleteQuestion: (id: string) => invoke<string | null>("connection_delete_question", { id }),
  /** The box of that question for an SMB connection (« Oublier aussi le mot de passe de nas retenu par Windows »), `null` for another kind. */
  connectionDeleteForget: (id: string) => invoke<string | null>("connection_delete_forget", { id }),
  /** « Supprimer », the question answered (`forget`: its box ticked): the connection goes, its tabs go back to a local folder. */
  connectionDelete: (id: string, forget: boolean) => intent<void>("connection_delete", { id, forget }),
  /** « Annuler » (or Échap) while connection `id` connects. */
  remoteCancel: (id: string) => intent<void>("remote_cancel", { id }),
  /** A key's question of connection `id`, drawn for `attempt`: « Faire confiance et se connecter », « Remplacer l'empreinte… » (it asks to confirm in the same window), then « Remplacer ». */
  remoteTrust: (id: string, attempt: number) => intent<void>("remote_trust", { id, attempt }),
  /** « Mettre en pause et se déconnecter » in `Ctrl Maj F`'s question of connection `id`, drawn for `attempt`. */
  remoteLeave: (id: string, attempt: number) => intent<void>("remote_leave", { id, attempt }),
  /** « Reconnecter », on a lost session. */
  remoteReconnect: (id: string) => intent<void>("remote_reconnect", { id }),
  /** « Réessayer », at the end of tab `tab`'s alert line, after a connection that did not open. */
  alertRetry: (tab: TabId) => intent<void>("alert_retry", { tab }),
  /** The AWS profiles read in `%USERPROFILE%\.aws` for an S3 connection's « Profil »: names only, `default` first (dev-back2, 228ae1f3). */
  s3Profiles: () => invoke<(string | { name: string; region: string | null })[]>("s3_profiles"),
  /** The region Amazon gives for `bucket` (`x-amz-bucket-region`), after an address is pasted; `null`: no answer, nothing said (design-ux b'). */
  s3BucketRegion: (bucket: string) => invoke<string | null>("s3_bucket_region", { bucket }),
  /** Paramètres › Connexions' form: connection `id` as `settings.json` writes it, `null` for a connection gone. Never a secret. */
  connectionForm: (id: string) => invoke<Record<string, unknown> | null>("connection_form", { id }),
  /** « Créer »: `form`, a connection as `settings.json` writes it without its `id`, and the password typed; `settings.json` is written before the answer. `null`: the form is not a connection. */
  connectionCreate: (form: Record<string, unknown>, password: string | null, forgetServer: boolean) =>
    invoke<FormAnswer | null>("connection_create", { form, password, forgetServer }),
  /** « Appliquer » on connection `id`: the line, or the refusals under the fields. */
  connectionApply: (id: string, form: Record<string, unknown>, password: string | null, forgetServer: boolean) =>
    invoke<FormAnswer | null>("connection_apply", { id, form, password, forgetServer }),
  /**
   * The account Windows keeps a password for, for the server of `form`'s share, when it is not the session's (owner,
   * e91df7b6, A): `null` when there is none, or it is the session's, or the form is not SMB. Its own call, as the address
   * changes (Rust: `Core::connection_server_kept`).
   */
  connectionServerKept: (form: Record<string, unknown>) => invoke<string | null>("connection_server_kept", { form }),
  /** « Dupliquer »: the copy's identifier, `null` for a connection gone. */
  connectionDuplicate: (id: string) => invoke<string | null>("connection_duplicate", { id }),
  /** `Alt ↑` (`by` = -1) and `Alt ↓` (1) on connection `id`, within its group. */
  connectionMove: (id: string, by: number) => intent<void>("connection_move", { id, by }),
  /** Connection `id` dropped in `group` (`null`: those without one) at `index` among that group's connections. */
  connectionPlace: (id: string, group: string | null, index: number) => intent<void>("connection_place", { id, group, index }),
  /** « Nouveau dossier » in `parent` (`null`: the root), numbered « (2) »… when taken: its path. */
  connectionFolderCreate: (parent: string | null) => invoke<string>("connection_folder_create", { parent }),
  /** « Renommer » the folder `path` to `name`, its name alone: its new path; the refusal is thrown. */
  connectionFolderRename: (path: string, name: string) => invoke<string>("connection_folder_rename", { path, name }),
  /** The folder `path` into `parent` (`null`: the root): its new path, `null` when refused. */
  connectionFolderMove: (path: string, parent: string | null) => invoke<string | null>("connection_folder_move", { path, parent }),
  /**
   * « Supprimer le dossier »: what is inside goes up to its parent; answers once it is done. Asked after the intents sent:
   * a connection dropped in the folder just before is in it by then.
   */
  connectionFolderRemove: async (path: string) => {
    await new Promise<void>((queued) => afterIntents(queued));
    await invoke<void>("connection_folder_remove", { path });
  },
  /** « Tester »: `form` tried as it is, with the password typed, else the one kept; the line comes in `connections.trial`. */
  connectionTest: (form: Record<string, unknown>, password: string | null) => intent<void>("connection_test", { form, password }),
  /** The form closed, or a field changed: « Tester » and its line start again. */
  connectionTestClear: () => intent<void>("connection_test_clear"),
  /** Which way a connection's form goes, saved or not, for « Bastion » (reads `~/.ssh/config`); `null`: the form is not a connection. */
  connectionRoute: (form: Record<string, unknown>) => invoke<RouteView | null>("connection_route", { form }),
  /** How a bastion's form is reached, by its `name` and `address` (reads `~/.ssh/config`). */
  bastionRoute: (form: Record<string, unknown>) => invoke<RouteView | null>("bastion_route", { form }),
  /** A bastion's form: `{ id, name, address, auth, key, remember }`, with `keeps` and `hostKey` to read only; `null` for a bastion gone. Never a secret. */
  bastionForm: (id: string) => invoke<Record<string, unknown> | null>("bastion_form", { id }),
  /** « Ajouter »: `form` without its `id`, and the password typed; `settings.json` is written before the answer. */
  bastionCreate: (form: Record<string, unknown>, password: string | null) => invoke<BastionAnswer | null>("bastion_create", { form, password }),
  /** A bastion made from `address` alone, with the SSH agent: its identifier, or the refusals; `settings.json` is written before the answer. */
  bastionCreateFrom: (address: string) => invoke<BastionAnswer | null>("bastion_create_from", { address }),
  /** « Appliquer » on bastion `id`: the line, or the refusals under `name` and `address`. */
  bastionApply: (id: string, form: Record<string, unknown>, password: string | null) =>
    invoke<BastionAnswer | null>("bastion_apply", { id, form, password }),
  /** « Supprimer… » on bastion `id`: the connections that go through it, or the question; `null` for a bastion gone. */
  bastionDeleteQuestion: (id: string) => invoke<BastionDelete | null>("bastion_delete_question", { id }),
  /** « Supprimer », the question answered; nothing while a connection goes through it. */
  bastionDelete: (id: string) => intent<void>("bastion_delete", { id }),
  /** « Tester » a bastion: `form` as it is, with the password typed, else the one kept; the line and the questions come in `connections.bastionTrial`. */
  bastionTest: (form: Record<string, unknown>, password: string | null) => intent<void>("bastion_test", { form, password }),
  /** The question of that test, drawn for `attempt`: the secret (« Continuer »), or `null` (« Faire confiance et continuer »). */
  bastionTestAnswer: (attempt: number, secret: string | null) => intent<void>("bastion_test_answer", { attempt, secret }),
  /** The bastion's form closed or changed, or « Annuler » in its test's question: the test is let go. */
  bastionTestClear: () => intent<void>("bastion_test_clear"),
  /** The drives' window's « Nouvelle connexion… », « Gérer les connexions… » or F4: Paramètres opens on Connexions there. */
  settingsGoConnections: (to: ConnectionsGo) => intent<void>("settings_go_connections", { to }),
  /** The Settings window went where `settings.go` asked (`seq`). */
  settingsWent: (seq: number) => intent<void>("settings_went", { seq }),
  /** A favourite chosen in the menu of the pane whose active tab is `tab`: its folder opens there. */
  favoriteOpen: (tab: TabId, path: string) => intent<void>("favorite_open", { tab, path }),
  /** « Ajouter le dossier courant »: tab `tab`'s folder, last of the first level. */
  favoriteAdd: (tab: TabId) => intent<void>("favorite_add", { tab }),
  /** « Retirer des favoris »: tab `tab`'s folder. */
  favoriteRemove: (tab: TabId) => intent<void>("favorite_remove", { tab }),
  /** A place of tab `tab`'s history popup, `step` places back (negative) or forward: the tab goes there as Alt ← or Alt → would. */
  historyGo: (tab: TabId, step: number) => intent<void>("history_go", { tab, step }),
  /** The quick jump's `text` in tab `tab`: the cursor goes to the first name that starts with it, or the next or previous one. */
  quickJump: (tab: TabId, text: string, from: JumpFrom) => intent<void>("quick_jump", { tab, text, from }),
  /** The quick filter's `text` in tab `tab` (Ctrl S): its list shows only `..` and the names that contain it, the cursor on the first; `""` takes the filter away. */
  quickFilter: (tab: TabId, text: string) => intent<void>("quick_filter", { tab, text }),
  /** A click on « Mise à jour prête », or « Installer » of Paramètres › À propos: Hold saves its settings, starts the installer and exits. */
  installUpdate: () => intent<void>("install_update"),
  /** Looks for an update now (« Rechercher », Paramètres › À propos); the snapshot shows what it finds. */
  checkForUpdate: () => invoke<void>("check_for_update"),
  /** « Quoi de neuf » closed: `keep` (« Ne plus afficher ») stops it coming back for this version. */
  whatsNewClose: (keep: boolean) => intent<void>("whats_new_close", { keep }),
};

// ---- Lot 3, task 7: the operations' intents the views send ----
// Named after the Rust `Core` methods (crates/hold-core/src/state/ops.rs), each invoking the
// command of the same name in snake_case; the commands themselves come with task 6.

/** A button of the conflict window (`ConflictChoice` in Rust): « Renommer… » carries the name typed. */
export type ConflictChoice = "replace" | "skip" | "keepBoth" | "cancel" | { rename: string };

/** A button of « Pas assez de place » (`RoomChoice` in Rust); `null` is « Annuler la copie ». */
export type RoomChoice = "anyway" | "retry";
/** A button of « Renvoyer nginx.conf → vps-prod » that sends (`SendBackChoice` in Rust); `null` is « Annuler », nothing sent. */
export type SendBackChoice = "replace" | "keepBoth";

/**
 * The operation window's main button (Entrée), or « File d'attente » (F2).
 * @param text - Its field, `""` without one.
 * @param onConflict - « Si un fichier existe » (the Copy and Move windows; `ask` otherwise).
 * @param queued - « File d'attente »: behind every operation of the queue.
 * @param shown - The window's `shown` as drawn: a window that says something else since stays open.
 * @returns The command's pending result.
 */
export const dialogSubmit = (text: string, onConflict: OnConflict, queued: boolean, shown: number) =>
  intent<void>("dialog_submit", { text, onConflict, queued, shown });

/**
 * The operation window's text or choice changed since its main button: what that press asked does
 * not start.
 * @param shown - The window's `shown` as drawn.
 * @returns The command's pending result.
 */
export const dialogEdited = (shown: number) => intent<void>("dialog_edited", { shown });

/**
 * Another format chosen in the « Compresser » window.
 * @param shown - The window's `shown` as drawn.
 * @param text - What its field holds.
 * @param format - The format.
 * @returns What the field is to hold: the same name, with the format's extension.
 */
export const dialogFormat = (shown: number, text: string, format: PackFormat) => intent<string>("dialog_format", { shown, text, format });
/**
 * « Garder les sous-dossiers » checked or not, in the Copy or Move window opened from a flat view.
 * @param shown - The window drawn (`DialogView.shown`).
 * @param keep - Checked.
 * @returns A promise settled once the state has it.
 */
export const dialogKeep = (shown: number, keep: boolean) => intent<void>("dialog_keep", { shown, keep });

/**
 * Échap, « Annuler », « Continuer les copies »: the operation window closes.
 * @returns The command's pending result.
 */
export const dialogCancel = (shown: number) => intent<void>("dialog_cancel", { shown });

/**
 * The password window's main button (Entrée). The view forgets the password once it is sent.
 * @param shown - The window's `shown` as drawn: nothing happens for a window replaced since.
 * @param password - Its field.
 * @returns The command's pending result.
 */
export const passwordSubmit = (shown: number, password: string) => intent<void>("password_submit", { shown, password });

/**
 * « Se connecter » in the account window (Entrée). The view forgets the password once it is sent.
 * @param shown - The window's `shown` as drawn: nothing happens for a window replaced since.
 * @param user - `DOMAINE\\utilisateur`, `utilisateur@domaine`, or a name of the server's own.
 * @param password - Its password.
 * @param remember - Windows keeps it, for Explorer too.
 * @returns The command's pending result.
 */
export const accountSubmit = (shown: number, user: string, password: string, remember: boolean) =>
  intent<void>("account_submit", { shown, user, password, remember });
/**
 * « Se connecter » in the secret's question of a remote connection (Entrée). The view forgets the secret once it is sent.
 * @param id - The connection.
 * @param attempt - The question's `attempt` as drawn: nothing happens for an older question.
 * @param secret - The password or passphrase typed.
 * @param remember - It is kept once the server takes it.
 * @returns The command's pending result.
 */
export const remoteSubmit = (id: string, attempt: number, secret: string, remember: boolean) =>
  intent<void>("remote_submit", { id, attempt, secret, remember });
/** The main button while Windows holds another account on that server: `password` is the field's, used only for Hold's own access. */
export const accountConflictAccept = (shown: number, password: string) => intent<void>("account_conflict_accept", { shown, password });

/**
 * Entrée (`next` false) or Tab (`next` true, the next row is renamed then) in the rename field.
 * @param tab - The tab whose row is renamed.
 * @param text - The name typed.
 * @param next - Tab.
 * @returns The command's pending result.
 */
export const renameCommit = (tab: TabId, text: string, next: boolean) => intent<void>("rename_commit", { tab, text, next });

/**
 * Échap or a click elsewhere: the rename field closes.
 * @param tab - Its tab.
 * @returns The command's pending result.
 */
export const renameCancel = (tab: TabId) => intent<void>("rename_cancel", { tab });

/**
 * A button of « Ce nom existe déjà ».
 * @param op - The operation asking.
 * @param at - The place of the conflict drawn: an answer to one that is no longer on screen does nothing.
 * @param choice - The button.
 * @param all - « Faire de même pour les … autres conflits ».
 * @returns The command's pending result.
 */
export const answerConflict = (op: number, at: number, choice: ConflictChoice, all: boolean) =>
  intent<void>("answer_conflict", { op, at, choice, all });

/**
 * A button of « Pas assez de place ».
 * @param op - The operation asking.
 * @param choice - « Copier quand même », « Réessayer », or `null` for « Annuler la copie ».
 * @returns The command's pending result.
 */
export const answerRoom = (op: number, choice: RoomChoice | null) => intent<void>("answer_room", { op, choice });

/**
 * A button of « Renvoyer nginx.conf → vps-prod » (F4 on a server's file).
 * @param op - The send back asking.
 * @param choice - « Remplacer quand même » or « Remplacer », « Garder les deux », or `null` for « Annuler »: nothing is sent, the next save asks again.
 * @returns The command's pending result.
 */
export const answerSendBack = (op: number, choice: SendBackChoice | null) => intent<void>("answer_send_back", { op, choice });
/** « Remplacer sur ovh-perso »'s answer: `null` is « Annuler »; `dontAsk`, a send back F4's box ticked. */
export const answerReplaceConfirm = (op: number, choice: SendBackChoice | null, dontAsk: boolean) =>
  intent<void>("answer_replace_confirm", { op, choice, dontAsk });

/**
 * A button of « Données annexes perdues ».
 * @param op - The operation that asks.
 * @param anyway - « Déplacer quand même »; `false` is « Annuler ».
 * @returns The command's pending result.
 */
export const answerStreams = (op: number, anyway: boolean) => intent<void>("answer_streams", { op, anyway });

/**
 * « Renvoyer… » on « Modifications non renvoyées »: sent as a save is.
 * @param id - The item shown.
 * @returns The command's pending result.
 */
export const unsentSend = (id: string) => intent<void>("unsent_send", { id });

/**
 * « Ouvrir la copie » (an edition), « Ouvrir le dossier » (a folder without a journal).
 * @param id - The item shown.
 * @returns The command's pending result.
 */
export const unsentOpen = (id: string) => intent<void>("unsent_open", { id });

/**
 * « Ouvrir le dossier »: the edition's folder in the active pane.
 * @param id - The item shown.
 * @returns The command's pending result.
 */
export const unsentOpenFolder = (id: string) => intent<void>("unsent_open_folder", { id });

/**
 * « Abandonner… », « Supprimer le dossier… »: asks first (the question `unsentAbandon`).
 * @param id - The item shown.
 * @returns The command's pending result.
 */
export const unsentAbandon = (id: string) => intent<void>("unsent_abandon", { id });

/**
 * The answer to `unsentAbandon`.
 * @param id - The item asked about.
 * @param confirmed - « Abandonner » or « Supprimer », else « Annuler ».
 * @returns The command's pending result.
 */
export const answerUnsentAbandon = (id: string, confirmed: boolean) => intent<void>("answer_unsent_abandon", { id, confirmed });

/**
 * « Garder pour plus tard »: this item only, until the next start.
 * @param id - The item shown.
 * @returns The command's pending result.
 */
export const unsentLater = (id: string) => intent<void>("unsent_later", { id });

/**
 * The window's cross, or Escape: this item and all the next ones, until the next start.
 * @returns The command's pending result.
 */
export const unsentLaterAll = () => intent<void>("unsent_later_all");

/**
 * Paramètres › « Anciens fichiers gardés »: « Supprimer… » (one id) or « Supprimer les 3 anciens… » (a server's
 * ids): the « Supprimer définitivement » window with the server's limit.
 * @param ids - The old files, all of one server.
 * @returns The command's pending result.
 */
export const keptOldDelete = (ids: string[]) => intent<void>("kept_old_delete", { ids });

/**
 * « Ouvrir le dossier » of an old file kept: its server's folder in the active pane.
 * @param id - The old file.
 * @returns The command's pending result.
 */
export const keptOldOpenFolder = (id: string) => intent<void>("kept_old_open_folder", { id });

/**
 * The question at closing, one window for all the copies: « Tout renvoyer » (`send`), « Garder les copies » (`keep`,
 * also Escape and the cross), « Abandonner les changements… » (`abandon`, confirmed with `answerCloseUnsentAbandon`).
 * @param choice - The answer.
 * @returns The command's pending result.
 */
export const answerCloseUnsent = (choice: "send" | "keep" | "abandon") => intent<void>("answer_close_unsent", { choice });

/**
 * The confirmation of « Abandonner les changements ».
 * @param confirmed - Confirmed, else « Annuler », back to the question.
 * @returns The command's pending result.
 */
export const answerCloseUnsentAbandon = (confirmed: boolean) => intent<void>("answer_close_unsent_abandon", { confirmed });

/**
 * The view shows the question at closing (at its start): until it says so, Hold closes without asking, the copies of
 * F4 not sent coming back at the next launch.
 * @returns The command's pending result.
 */
export const closeUnsentShown = () => intent<void>("close_unsent_shown");

/**
 * « Pause » on a card.
 * @param id - The operation.
 * @returns The command's pending result.
 */
export const opPause = (id: number) => intent<void>("op_pause", { id });

/**
 * « Reprendre » on a card.
 * @param id - The operation.
 * @returns The command's pending result.
 */
export const opResume = (id: number) => intent<void>("op_resume", { id });

/**
 * « Annuler » on a card, running or waiting.
 * @param id - The operation.
 * @returns The command's pending result.
 */
export const opCancel = (id: number) => intent<void>("op_cancel", { id });

/**
 * « Fermer » on a card in error.
 * @param id - The operation.
 * @returns The command's pending result.
 */
export const opDismiss = (id: number) => intent<void>("op_dismiss", { id });

/**
 * A button of a finished card with a server (« Supprimer les sources sur vps-prod… », « Supprimer les 2 anciens… »): « Supprimer
 * définitivement » opens for what the operation kept there, with the server's limit (spec l.290, l.308).
 * @param op - The operation.
 * @param kind - What it kept: the sources of a move, or the old files of a replacement.
 * @returns The command's pending result.
 */
export const opDeleteKept = (op: number, kind: KeptKind) => intent<void>("op_delete_kept", { op, kind });

/**
 * « Réduire dans la barre de titre » (`minimized`), a click on the indicator (`open`).
 * @param window - Where the copies window goes.
 * @returns The command's pending result.
 */
export const opsWindow = (window: OpsWindow) => intent<void>("ops_window", { window });

/**
 * « Reprendre » on a copy Hold stopped in the middle of: it goes on with the choices already made.
 * @param id - The cut copy (`CutCard.id`).
 * @returns The command's pending result.
 */
export const cutResume = (id: number) => intent<void>("cut_resume", { id });

/**
 * « Abandonner » on a cut copy: what is copied stays, its temporary files go.
 * @param id - The cut copy (`CutCard.id`).
 * @returns The command's pending result.
 */
export const cutDiscard = (id: number) => intent<void>("cut_discard", { id });

// ---- The « Agents » panel ----

/**
 * « Répondre »: an agent's question comes on screen (`ops.question`).
 * @param id - Its operation.
 * @returns The command's pending result.
 */
export const agentAnswer = (id: number) => intent<void>("agent_answer", { id });

/**
 * « Plus tard », Échap: the agent's question on screen goes back to waiting, nothing decided.
 * @returns The command's pending result.
 */
export const agentLater = () => intent<void>("agent_later");

/**
 * « Supprimer définitivement » or « Refuser », on the deletion on screen.
 * @param id - Its operation: nothing happens when another one took its place.
 * @param allow - Deletes what the window shows; `false` refuses.
 * @returns The command's pending result.
 */
export const agentApprove = (id: number, allow: boolean) => intent<void>("agent_approve", { id, allow });

/**
 * « Montrer »: a tab goes to what the operation made, or to its folder.
 * @param id - The operation.
 * @returns The command's pending result.
 */
export const agentShow = (id: number) => invoke<void>("agent_show", { id });

/**
 * « Annuler »: what the operation did is undone.
 * @param id - The operation.
 * @returns The command's pending result.
 */
export const agentUndo = (id: number) => intent<void>("agent_undo", { id });

/**
 * « Arrêter »: the operation stops; what it did stays.
 * @param id - The operation.
 * @returns The command's pending result.
 */
export const agentStop = (id: number) => intent<void>("agent_stop", { id });

/**
 * A right-click on tab `tab`'s list drawn at `generation`, or Maj F10 and the menu key
 * (`selection`): Windows' menu opens at `x`, `y`, in the page's pixels.
 * @param tab - The tab.
 * @param generation - The generation the list was drawn at.
 * @param at - A row, under the rows, or the selection.
 * @param x - Where, from the page's left.
 * @param y - Where, from the page's top.
 * @returns The command's pending result.
 */
export const contextMenu = (tab: TabId, generation: number, at: MenuAt, x: number, y: number) =>
  intent<void>("context_menu", { tab, generation, at, x, y });

// ---- Lot 4: the quick view and the viewer ----
// They open and close by their keys (`intents.act`); what they show is asked for with the
// token the snapshot gives with it, never by path.

/**
 * The text of a preview whose content is `text`.
 * @param token - The preview's token.
 * @returns The text, or `null` when another content took its place: the next snapshot tells it.
 */
export const previewText = (token: number) => invoke<string | null>("preview_text", { token });

/**
 * « Précédent » (-1) or « Suivant » (1): the viewer goes to a neighbouring file, the pane's cursor with it.
 * @param delta - How many files down the list, up when negative.
 * @returns The command's pending result.
 */
export const viewerStep = (delta: number) => intent<void>("viewer_step", { delta });

/**
 * « Fermer », a click beside the viewer.
 * @returns The command's pending result.
 */
export const viewerClose = () => intent<void>("viewer_close");

/**
 * « Ouvrir »: the viewer's file, with its default program.
 * @returns The command's pending result.
 */
export const viewerOpen = () => intent<void>("viewer_open");

// ---- Lot 5: « Rechercher partout » (Ctrl F) ----
// Ctrl F and the list's keys go through `intents.act`; these come from the field and the mouse.

/**
 * The field's text changed: searched again, an older answer dropped.
 * @param text - The field's text.
 * @returns The command's pending result.
 */
export const searchText = (text: string) => intent<void>("search_text", { text });

/**
 * ↑ ↓ (±1), PgPréc PgSuiv (±12): another row chosen.
 * @param delta - How many rows down, up when negative.
 * @returns The command's pending result.
 */
export const searchStep = (delta: number) => intent<void>("search_step", { delta });

/**
 * A click on a result: as Entrée on it.
 * @param index - The result's index among all the results (not among the rows shown).
 * @returns The command's pending result.
 */
export const searchPick = (index: number) => intent<void>("search_pick", { index });

/**
 * Entrée, Ctrl Entrée: the chosen result's folder, the cursor on it.
 * @param other - In the other pane (Ctrl Entrée).
 * @returns The command's pending result.
 */
export const searchOpen = (other: boolean) => intent<void>("search_open", { other });

/**
 * Échap: empties the field, then gives the keyboard back to the pane.
 * @returns The command's pending result.
 */
export const searchClose = () => intent<void>("search_close");

/**
 * Tab, a click outside the field: the keyboard back to the pane, the text kept.
 * @returns The command's pending result.
 */
export const searchLeave = () => intent<void>("search_leave");

/**
 * Takes a past search off the list (the field empty).
 * @param index - The past search's index in `search.history`.
 * @returns The command's pending result.
 */
export const searchForget = (index: number) => intent<void>("search_forget", { index });

/**
 * « Indexer E: »: the drive joins the index, kept in the settings.
 * @param letter - The drive's letter.
 * @returns The command's pending result.
 */
export const indexAddDrive = (letter: string) => intent<void>("index_add_drive", { letter });

/**
 * « Réessayer »: the failed drive is walked again.
 * @param letter - The drive's letter.
 * @returns The command's pending result.
 */
export const indexRetry = (letter: string) => intent<void>("index_retry", { letter });

// ---- Lot 6: the Settings window ----

/**
 * A setting changed in the Settings window: applied and saved at once.
 * @param change - The setting and its new value, `{ key, value }`.
 * @returns The command's pending result.
 */
export const settingsApply = (change: SettingChange) => intent<void>("settings_apply", { change });

/**
 * « Annuler » in the bottom line: the last change undone.
 * @returns The command's pending result.
 */
export const settingsUndo = () => intent<void>("settings_undo");

/**
 * Ctrl =, Ctrl - and Ctrl 0 in the Settings window: « Taille de l'interface » one step from Hold's own value, so two quick
 * steps give two; « Annuler » undoes the last one. At a bound, or at 100 % for `"reset"`, nothing changes.
 * @param step - `"up"`, `"down"` or `"reset"`.
 * @returns The command's pending result.
 */
export const uiScaleStep = (step: "up" | "down" | "reset") => intent<void>("ui_scale_step", { step });

/**
 * A change made in Paramètres › Favoris: saved at once; « Annuler » in the bottom line puts the list back.
 * @param edit - What to change, `{ op, … }`; rows by their address.
 * @returns The command's pending result.
 */
export const favoriteEdit = (edit: FavoriteEdit) => intent<void>("favorite_edit", { edit });

/** A column's width, pulled by its header in the pane: kept and saved, said nowhere. */
export const columnWidth = (id: ColumnId, width: number) => intent<void>("column_width", { id, width });

/**
 * Paramètres › Raccourcis clavier: what a combination given to a cell would do. Nothing changes.
 * @param action - The cell's `action` (`KeyCell.action`).
 * @param slot - The cell's `slot`, 0 or 1.
 * @param keys - The combination pressed, as the view reads it: modifiers `Ctrl+Alt+Shift+` (the Windows key `Meta+`), then `KeyboardEvent.key` (`Ctrl+Shift+C`, `Alt+ArrowDown`, a digit as `DigitN` by its `code`). Not through `matchKey`.
 * @returns Free, taken (by whom, « Échanger » offered or not), or refused and why.
 */
export const keymapTry = (action: Action, slot: number, keys: string) => invoke<KeyTry>("keymap_try", { action, slot, keys });

/**
 * Gives a combination to a cell, saved at once and acting at once (a block for `Alt 1…9`, `Ctrl Alt lettre`); `keys: null` takes it away (Retour arrière). A key refused, or `swap` not offered, changes nothing.
 * @param action - The cell's `action`.
 * @param slot - The cell's `slot`.
 * @param keys - As for `keymapTry`, or `null`.
 * @param resolve - `take` (free key, « Prendre la touche ») or `swap` (« Échanger »).
 * @returns The command's pending result.
 */
export const keymapSet = (action: Action, slot: number, keys: string | null, resolve: KeyResolve) =>
  intent<void>("keymap_set", { action, slot, keys, resolve });

/**
 * A line's Rétablir (its `action`), or « Tout rétablir » (`null`, no dialog): the scheme stays.
 * @param action - The line's action, or `null` for all.
 * @returns The command's pending result.
 */
export const keymapReset = (action: Action | null) => intent<void>("keymap_reset", { action });

/**
 * « Retirer ces entrées » (Raccourcis clavier's amber banner): the entries of `keymap` Hold did not understand
 * taken out of settings.json, the rest kept as written; the snapshot's `last` says it (`{ kind: "dropped" }`).
 * @returns The command's pending result.
 */
export const keymapDropUnread = () => intent<void>("keymap_drop_unread");

/**
 * The scheme chosen: with changes, after the dialog, `keep` « Les garder » (they win over the scheme) or « Les abandonner ».
 * @param scheme - `hold` or `explorer`.
 * @param keep - Keep the changes.
 * @returns The command's pending result.
 */
export const keymapScheme = (scheme: KeyScheme, keep: boolean) => intent<void>("keymap_scheme", { scheme, keep });

/**
 * « Exporter… », the path chosen in Windows' Save dialog: written off the window's thread; the bottom line says it (`exported` or `exportFailed`).
 * @param path - The file.
 * @returns The command's pending result.
 */
export const keymapExport = (path: string) => intent<void>("keymap_export", { path });

/**
 * « Importer… », the path chosen in Windows' Open dialog (« Autre fichier… » too): read off the window's thread, then `settings.keys.preview`.
 * @param path - The file.
 * @returns The command's pending result.
 */
export const keymapPreview = (path: string) => intent<void>("keymap_preview", { path });

/**
 * « Importer » in the preview: the file read again; its scheme and changes replace the user's (Annuler puts them back).
 * @param path - The file previewed.
 * @returns The command's pending result.
 */
export const keymapImport = (path: string) => intent<void>("keymap_import", { path });

/**
 * « Fichiers » in the Settings window's title bar: the files window to the front. (The gear button and Ctrl , open
 * the Settings window through `act("settings")`.)
 * @returns The command's pending result.
 */
export const filesFocus = () => invoke<void>("files_focus");

/**
 * « Ouvrir settings.json » (the banners of a broken file and of the notes): the file opens in F4's editor, Notepad
 * when none is set. A failure is only logged.
 * @returns The command's pending result.
 */
export const settingsOpenFile = () => invoke<void>("settings_open_file");

/**
 * « Ouvrir le dossier » (the banner of the file set aside, `setAside`): Explorer opens its folder with the file
 * selected. Nothing happens when the file is no longer set aside. A failure is only logged.
 * @returns The command's pending result.
 */
export const settingsShowBackup = () => invoke<void>("settings_show_backup");

/** Réessayer, on the banner of the settings not saved: saves now. `true` when saved (the banner goes with the next snapshot); `false` when it failed again (the banner stays, with the new reason). Grey the button until it answers. */
export const settingsSaveNow = () => invoke<boolean>("settings_save_now");

/** « Ouvrir le dossier », on the banner of the settings not saved: Explorer on settings.json, selected (its folder, or %APPDATA%, when gone). */
export const settingsShowFile = () => invoke<void>("settings_show_file");

// ---- Lot 5: Alt F7, the advanced search ----
// Alt F7 and Échap (stopping a search) go through `intents.act`; these are the window's buttons.

/**
 * « Rechercher »: the search starts in a results tab of the active pane; a rule that cannot run
 * keeps the window open with its line (`placeError`, `contentError`).
 * @param rule - The search, as the window filled it.
 * @returns The command's pending result.
 */
export const advancedStart = (rule: Advanced) => intent<void>("advanced_start", { rule });

/**
 * « Annuler », Échap: the window closes.
 * @returns The command's pending result.
 */
export const advancedStop = () => intent<void>("advanced_stop");

// ---- Lot 8: Ctrl Maj U, Utilisation du disque ----
// Ctrl Maj U and the pane's keys (Tab, decision 70) go through `intents.act`; these are its clicks.

/**
 * A click on a row of the measure's list or on its cell of the map: into it when it is a folder of the finished measure.
 * @param row - The row (`diskUsage.rows` index, `cells[i].row`).
 * @returns The command's pending result.
 */
export const diskUsageEnter = (row: number) => intent<void>("disk_usage_enter", { row });

/**
 * The pane's « remonter »: up one folder, never above the one measured (`diskUsage.canGoUp`).
 * @returns The command's pending result.
 */
export const diskUsageUp = () => intent<void>("disk_usage_up");

/**
 * « Ouvrir dans le volet gauche »: the pane beside the measure shows the item (a folder: its inside; a file: its folder,
 * the cursor on it) and takes the keyboard. One gone from the disk is said in `diskUsage.say`, and no pane moves.
 * @param item - A row, a copy of the doublons, or what is under the measure's cursor.
 * @param newTab - In a new tab instead of the pane's active one.
 */
export const diskUsageOpen = (item: UsageItem, newTab = false) => intent<void>("disk_usage_open", { item, newTab });

/**
 * « Arrêter »: the walk ends with what it found (`diskUsage.stopped`).
 * @returns The command's pending result.
 */
export const diskUsageStop = () => intent<void>("disk_usage_stop");

// ---- Lot 8: the colour tags (« Étiquettes ») ----
// Nothing of them is in the snapshot: the view asks (decision 216, masked until PR 32).

/**
 * The view shows the tags: from now on the pages of rows carry them (`RowsPage.tags`), and a change asks for the
 * rows again (a new generation).
 * @returns The command's pending result.
 */
export const tagsShow = () => intent<void>("tags_show");

/**
 * « Étiquette › <couleur> »: on the marked entries of tab `tab`, else the one under the cursor; off them when every
 * one has it.
 * @param tab - The tab.
 * @param color - The colour.
 * @returns The command's pending result.
 */
export const tagToggle = (tab: TabId, color: TagColor) => intent<void>("tag_toggle", { tab, color });

/**
 * « Étiquette › Sans étiquette »: their colours come off.
 * @param tab - The tab.
 * @returns The command's pending result.
 */
export const tagClear = (tab: TabId) => intent<void>("tag_clear", { tab });

/**
 * A colour's name changed in Paramètres › Affichage; empty gives its default name back.
 * @param color - The colour.
 * @param name - Its new name.
 * @returns The command's pending result.
 */
export const tagRename = (color: TagColor, name: string) => intent<void>("tag_rename", { color, name });

// ---- Lot 8: « Regrouper par » (masked until PR 32, decision 216) ----

/**
 * « Regrouper par › … » in tab `tab`'s menu: its list grouped by `by` (« Rien »: `none`). The folded groups open again.
 * @param tab - The tab.
 * @param by - The grouping.
 * @returns The command's pending result.
 */
export const groupBy = (tab: TabId, by: GroupBy) => intent<void>("group_by", { tab, by });

/**
 * A click on the group header at `row` of tab `tab`: its group folds, or opens.
 * @param tab - The tab.
 * @param row - The header's row.
 * @returns The command's pending result.
 */
export const groupToggle = (tab: TabId, row: number) => intent<void>("group_toggle", { tab, row });

/**
 * The six names, in the menu's order (« Rouge »… until renamed).
 * @returns The names.
 */
export const tagNames = () => invoke<string[]>("tag_names");

/**
 * How many tagged paths are not found: « N étiquettes sur des fichiers introuvables ».
 * @returns The count.
 */
export const tagOrphans = () => invoke<number>("tag_orphans");

/**
 * « Les retirer »: the tags of the paths not found are forgotten.
 * @returns How many.
 */
export const tagForgetOrphans = () => invoke<number>("tag_forget_orphans");
/**
 * « Chercher les doublons » (lot 8, PR 21): the folder measured is searched, once its measure is done (`duplicates` becomes non-null).
 */
export const duplicatesStart = () => intent<void>("duplicates_start");

/**
 * « Arrêter »: the reading ends, with nothing shown (`duplicates.cancelled`).
 */
export const duplicatesStop = () => intent<void>("duplicates_stop");

/**
 * The second press on « Chercher les doublons » (`aria-pressed`): the list closes, a reading under way stops, `duplicates` is null again and the map is back (decision 201).
 */
export const duplicatesClose = () => intent<void>("duplicates_close");

/**
 * The field « Taille minimale »: the text typed, read by Rust (« 1 Mo », « 500 Ko », « 1,5 Go », base 1024, decision 200). Read, the list shown is searched again with it; not read, the value stays and `duplicates.say` says why.
 * @param text - What the field holds.
 */
export const duplicatesSetMin = (text: string) => intent<void>("duplicates_set_min", { text });

/**
 * A click on a copy: the cursor goes there, then the copy is marked or unmarked (a refusal lands in `duplicates.say`).
 * @param group - The group (`duplicates.groups` index).
 * @param copy - The copy (`groups[group].copies` index).
 */
export const duplicatesToggle = (group: number, copy: number) => intent<void>("duplicates_toggle", { group, copy });

/**
 * « Marquer tous sauf le plus ancien » (`oldest`) or « … sauf le plus récent » (`newest`).
 * @param keep - The copy each group keeps.
 */
export const duplicatesMarkAllBut = (keep: "oldest" | "newest") => intent<void>("duplicates_mark_all_but", { keep });

// ---- Lot 8: Ctrl M, the multi-rename ----
// Ctrl M goes through `intents.act`; these are the window's fields, buttons and lines.

/**
 * A field changed: the new names of `mask`, in the next snapshot's `multiRename` (its `version` grows).
 * @param id - The window's number (`multiRename.id`).
 * @param mask - What the fields say.
 * @returns The command's pending result.
 */
export const multiRenameSet = (id: number, mask: RenameMask) => intent<void>("multi_rename_set", { id, mask });

/**
 * « Renommer »: the names that change are renamed, all of them or none; the window closes. Nothing is done while
 * `canRename` is false.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const multiRenameConfirm = (id: number) => intent<void>("multi_rename_confirm", { id });

/**
 * « Annuler », Échap: the window closes, nothing is renamed.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const multiRenameCancel = (id: number) => intent<void>("multi_rename_cancel", { id });

/**
 * Lines `start..start + count` of Ctrl M's list; `null` once the window is closed. A slice whose `version` is older
 * than the snapshot's `multiRename.version` is of an older mask: ask again.
 * @param id - The window's number.
 * @param start - The first line.
 * @param count - How many.
 * @returns The slice.
 */
export const multiRenameLines = (id: number, start: number, count: number) => invoke<RenameLines | null>("multi_rename_lines", { id, start, count });
// ---- Ctrl K, la palette de commandes ----
// Ctrl K goes through `intents.act`.

/**
 * The palette closes.
 * @param ran - The action chosen in it, kept among the last used: the view runs it once the palette is gone; `null` for
 * Échap or a click elsewhere.
 * @returns The command's pending result.
 */
export const paletteClose = (ran: Action | null) => intent<void>("palette_close", { ran });

// ---- The toolbar of the shortcuts ----

/**
 * A click on a program of the toolbar.
 * @param rev - The list it was drawn from (`shortcuts.rev`).
 * @param at - Its place.
 * @returns The command's pending result.
 */
export const shortcutRun = (rev: number, at: number) => intent<void>("shortcut_run", { rev, at });

/**
 * Opens the window that adds a shortcut, or changes a program.
 * @param rev - The list shown.
 * @param on - `at`, the program to change; else `before`, where the new one goes (at the end without), and `file`, the
 * program dropped on the bar.
 * @returns The command's pending result.
 */
export const shortcutForm = (rev: number, on: { at?: number; before?: number | null; file?: string } = {}) =>
  intent<void>("shortcut_form", { rev, at: on.at ?? null, before: on.before ?? null, file: on.file ?? null });

/** « Annuler » or Échap in a window of the shortcuts. */
export const shortcutClose = () => intent<void>("shortcut_close");

/** A shortcut added, changed, moved or taken out of list `rev`. */
export const shortcutEdit = (rev: number, edit: ShortcutEdit) => intent<void>("shortcut_edit", { rev, edit });

/** « Icônes et noms » (`true`) or « Icônes seules ». */
export const shortcutNames = (on: boolean) => intent<void>("shortcut_names", { on });

/** The command of the program being written, as it would run now. */
export const shortcutPreview = (program: Program) => invoke<ShortcutPreview>("shortcut_preview", { program });

// ---- Lot 8: Ctrl Maj F5, « Créer un lien » ----
// Ctrl Maj F5 goes through `intents.act`; these are the window's kinds and buttons.

/**
 * A kind chosen, in the next snapshot's `link`. A greyed one (`refusal` not null) is not taken.
 * @param id - The window's number (`link.id`).
 * @param kind - The kind.
 * @returns The command's pending result.
 */
export const linkSetKind = (id: number, kind: LinkKind) => intent<void>("link_set_kind", { id, kind });

/**
 * « Créer »: the links, in one operation that Ctrl Z undoes; the window closes. Nothing is done while `canCreate` is
 * false.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const linkConfirm = (id: number) => intent<void>("link_confirm", { id });

/**
 * « Annuler », Échap: the window closes, nothing is made.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const linkCancel = (id: number) => intent<void>("link_cancel", { id });
// ---- Lot 8: « Comparer les dossiers » ----
// Maj F2 and Ctrl Maj S go through `intents.act`; these are the window's options, buttons, signs, filters and lines.

/**
 * The options changed: « Sous-dossiers », « Par contenu » and « Ignorer la date » compare again (and are kept for the next
 * opening); « Asymétrique » only changes the signs.
 * @param id - The window's number (`compare.id`).
 * @param choices - The four options, all of them.
 * @returns The command's pending result.
 */
export const compareSet = (id: number, choices: CompareChoices) => intent<void>("compare_set", { id, choices });

/**
 * « Comparer »: compares again, the ways chosen by hand forgotten.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const compareRun = (id: number) => intent<void>("compare_run", { id });

/**
 * « Comparer » with the folders typed in the window's fields (`%NOM%` expanded, one not from a root read from the folder
 * it replaces): compared from nothing. A path that cannot be a folder is refused in `alert`; a folder that does not exist
 * is said there by the comparison. The window stays open either way.
 * @param id - The window's number.
 * @param left - What the « Dossier de gauche » field holds.
 * @param right - What the « Dossier de droite » field holds.
 * @returns The command's pending result.
 */
export const compareSetPaths = (id: number, left: string, right: string) => intent<void>("compare_set_paths", { id, left, right });

/**
 * « Arrêter »: the comparison stops; what it found stays.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const compareStop = (id: number) => intent<void>("compare_stop", { id });
/** The download asked before contents are compared: `yes` downloads and compares, else they are not compared. */
export const compareDownload = (id: number, yes: boolean) => intent<void>("compare_download", { id, yes });

/**
 * A click on a line's sign: its way turns (→ ← ·; a fixed line does not change).
 * @param id - The window's number.
 * @param index - The line's `index`, its place among all the lines.
 * @returns The command's pending result.
 */
export const compareWay = (id: number, index: number) => intent<void>("compare_way", { id, index });

/**
 * The filters changed: they show or hide lines, they change nothing that will be done.
 * @param id - The window's number.
 * @param filters - The seven filters, all of them.
 * @returns The command's pending result.
 */
export const compareFilter = (id: number, filters: CompareFilters) => intent<void>("compare_filter", { id, filters });

/**
 * « Fermer », Échap: the window closes, its comparison stops.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const compareClose = (id: number) => intent<void>("compare_close", { id });

/**
 * « Synchroniser… »: its confirmation opens (`compare.confirm`), and the recycle bin is asked what it refuses. Nothing while
 * the comparison runs, or with nothing to do.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const compareSync = (id: number) => intent<void>("compare_sync", { id });

/**
 * A box of the confirmation is checked or unchecked.
 * @param id - The window's number.
 * @param part - The box: `right` (« Copier vers la droite »), `left` (« Copier vers la gauche »), `bin` (« Envoyer à la corbeille, à droite »).
 * @param on - Checked.
 * @returns The command's pending result.
 */
export const compareSyncSet = (id: number, part: SyncPart, on: boolean) => intent<void>("compare_sync_set", { id, part, on });

/**
 * « Retour »: the confirmation closes, the window stays.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const compareSyncBack = (id: number) => intent<void>("compare_sync_back", { id });

/**
 * « Synchroniser » (or « Synchroniser et supprimer N fichiers »): one operation with what is checked, through the queue, one
 * Ctrl Z undoes it; the window closes. Nothing while the recycle bin has not answered (`confirm.canGo`).
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const compareSyncGo = (id: number) => intent<void>("compare_sync_go", { id });

/**
 * « Marquer dans les volets »: the window closes, and each pane still on its folder marks what would be copied to the other side.
 * @param id - The window's number.
 * @returns The command's pending result.
 */
export const compareMark = (id: number) => intent<void>("compare_mark", { id });

/**
 * F3 on a line: the viewer opens above the window on its left file, or on its right one when the left is missing; « Précédent »
 * and « Suivant » go to the other side. Nothing on a folder.
 * @param id - The window's number.
 * @param index - The line's `index`, its place among all the lines.
 * @returns The command's pending result.
 */
export const compareView = (id: number, index: number) => intent<void>("compare_view", { id, index });

/**
 * Lines `start..start + count` of those the filters show; `null` once the window is closed. A slice whose `version` is
 * older than the snapshot's `compare.version` is of an older state: ask again.
 * @param id - The window's number.
 * @param start - The first line, among those shown.
 * @param count - How many.
 * @returns The slice.
 */
export const compareLines = async (id: number, start: number, count: number): Promise<CompareLines | null> => {
  const slice = await invoke<unknown>("compare_lines", { id, start, count });
  if (slice !== null && !isCompareLines(slice)) throw new Error("invalid compare lines");
  return slice;
};

// ---- Lot 8, PR 34 and 35: « Comparer deux fichiers » (crates/hold-core/src/state/compare_files.rs) ----

/**
 * « Comparer les fichiers » or a double click on a line of « Comparer les dossiers » (decision 234): the screen opens on the
 * line's two files. Nothing on a folder or a line with one side.
 * @param compareId - « Comparer les dossiers »'s number.
 * @param index - The line's `index`, its place among all the lines.
 * @returns The command's pending result.
 */
export const compareFilesFromCompare = (compareId: number, index: number) => intent<void>("compare_files_from_compare", { compareId, index });

/**
 * « Fermer » or Échap: the screen closes.
 * @param id - The screen's number.
 * @returns The command's pending result.
 */
export const compareFilesClose = (id: number) => intent<void>("compare_files_close", { id });

/**
 * « ↓ Suivante » or Alt ↓: the next difference; nothing after the last one.
 * @param id - The screen's number.
 * @returns The command's pending result.
 */
export const compareFilesNext = (id: number) => intent<void>("compare_files_next", { id });

/**
 * « ↑ Précédente » or Alt ↑: the previous difference; nothing before the first one.
 * @param id - The screen's number.
 * @returns The command's pending result.
 */
export const compareFilesPrev = (id: number) => intent<void>("compare_files_prev", { id });

/**
 * « Ignorer les espaces et fins de ligne » (decision 233), kept for the next opening.
 * @param id - The screen's number.
 * @param on - Checked.
 * @returns The command's pending result.
 */
export const compareFilesIgnoreSpaces = (id: number, on: boolean) => intent<void>("compare_files_ignore_spaces", { id, on });

/** A side of « Comparer deux fichiers ». */
export type FileSide = "left" | "right";

/**
 * An arrow of the middle, or Alt → / Alt ←: the difference `diff` takes the other side's block, on `toward`, the side that
 * receives it (→ gives `"right"`). A new version follows: the rows are asked again.
 * @param id - The screen's number.
 * @param diff - The difference (from 0).
 * @param toward - The side that receives.
 * @returns The command's pending result.
 */
export const compareFilesTake = (id: number, diff: number, toward: FileSide) => intent<void>("compare_files_take", { id, diff, toward });

/**
 * A side typed in: its whole text, its lines joined by `\n` (Rust puts back the file's own line ends), 400 ms after the last
 * key. Rust counts again, the side is « modifié », and a new version follows.
 * @param id - The screen's number.
 * @param side - The side typed in.
 * @param text - Its whole text.
 * @returns The command's pending result.
 */
export const compareFilesEdit = (id: number, side: FileSide, text: string) => intent<void>("compare_files_edit", { id, side, text });

/**
 * Ctrl Z in the screen: the last change undone.
 * @param id - The screen's number.
 * @returns The command's pending result.
 */
export const compareFilesUndo = (id: number) => intent<void>("compare_files_undo", { id });

/**
 * Ctrl Y in the screen: the change undone done again.
 * @param id - The screen's number.
 * @returns The command's pending result.
 */
export const compareFilesRedo = (id: number) => intent<void>("compare_files_redo", { id });

/**
 * « Copier vers la gauche » or « Copier vers la droite » (decision 229, from « Comparer les dossiers » only): the whole file
 * copied onto the other at the synchronisation.
 * @param id - The screen's number.
 * @param side - The destination.
 * @returns The command's pending result.
 */
export const compareFilesCopyTo = (id: number, side: FileSide) => intent<void>("compare_files_copy_to", { id, side });

/**
 * « Enregistrer à gauche » (or à droite), Ctrl S: the side written, its old version to the recycle bin (decision 240). A
 * command that waits for the writing (dev-rust, 14:16Z), not an intent: it is asked once the intents sent before it are in
 * Hold's queue (the last edit first), and answers what it did. The screen closes on `saved` only.
 * @param id - The screen's number.
 * @param side - The file saved.
 * @param force - « Enregistrer quand même », after `changedOnDisk` or `noRecycleBin`: written anyway (never past a refusal).
 * @returns What it did.
 */
export const compareFilesSave = async (id: number, side: FileSide, force: boolean): Promise<CompareFilesSaved> => {
  await new Promise<void>((queued) => afterIntents(queued));
  const saved = await invoke<unknown>("compare_files_save", { id, side, force });
  if (!isCompareFilesSaved(saved)) throw new Error("invalid compare files saved");
  return saved;
};

/**
 * « Recharger le fichier », after `changedOnDisk`: both files read from the disk again, `side` losing its changes and its
 * undo; the other keeps its own.
 * @param id - The screen's number.
 * @param side - The file reloaded.
 * @returns The command's pending result.
 */
export const compareFilesReload = (id: number, side: FileSide) => intent<void>("compare_files_reload", { id, side });

/**
 * Rows `start..start + count` of the two files side by side (decision 243); `null` once the screen is closed or without
 * lines. A slice whose `version` is older than the snapshot's `compareFiles.version` is of an older state: ask again.
 * @param id - The screen's number.
 * @param start - The first row.
 * @param count - How many.
 * @returns The slice.
 */
export const compareFilesLines = async (id: number, start: number, count: number): Promise<CompareFilesLines | null> => {
  const slice = await invoke<unknown>("compare_files_lines", { id, start, count });
  if (slice !== null && !isCompareFilesLines(slice)) throw new Error("invalid compare files lines");
  return slice;
};

// ---- Lot 8, PR 14: drag and drop (crates/hold-core/src/dnd.rs, src-tauri/src/commands/dnd.rs) ----

/** What a drop does (`DropEffect` in Rust). */
export type DropEffect = "copy" | "move" | "link";

/** The keys held while a drag hovers or drops (`DropKeys` in Rust): Ctrl copies, Shift moves, Alt makes shortcuts. */
export type DropKeys = { ctrl: boolean; shift: boolean; alt: boolean };

/** Why a drop is refused (`DropRefusal` in Rust). */
export type DropRefusal = "intoItself" | "alreadyThere" | "readOnlyArchive" | "results" | "shares" | "distributions" | "nothing";

/** What the drag picture says (`DropHint` in Rust): what the drop will do, or why it is refused (`text` null: nothing is said). */
export type DropHint = { kind: "will"; effect: DropEffect; label: string } | { kind: "refused"; refusal: DropRefusal; text: string | null };

const isDropHint = (v: unknown): v is DropHint => {
  if (typeof v !== "object" || v === null) return false;
  const h = v as Record<string, unknown>;
  if (h.kind === "will") return typeof h.effect === "string" && typeof h.label === "string";
  return h.kind === "refused" && typeof h.refusal === "string" && (h.text === null || typeof h.text === "string");
};

/**
 * What the drag picture says while `items` hover tab `tab`, or `into` (a folder of its list or of the sidebar).
 * @param tab - The tab under the pointer (the active tab for the sidebar).
 * @param into - The folder under the pointer; `null` for the tab's own folder.
 * @param items - The paths dragged.
 * @param keys - The keys held.
 * @returns The picture's words.
 */
export const dropHint = async (tab: TabId, into: string | null, items: string[], keys: DropKeys): Promise<DropHint> => {
  const hint = await invoke<unknown>("drop_hint", { tab, into, items, keys });
  if (!isDropHint(hint)) throw new Error("invalid drop hint");
  return hint;
};

/**
 * What the drag picture says while a text or a picture without files (a browser's) hovers tab `tab`, or `into`: « Coller dans Projets », whatever the keys, or why it is refused (decision 213).
 * @param tab - The tab under the pointer (the active tab for the sidebar).
 * @param into - The folder under the pointer; `null` for the tab's own folder.
 * @returns The picture's words.
 */
export const contentHint = async (tab: TabId, into: string | null): Promise<DropHint> => {
  const hint = await invoke<unknown>("content_hint", { tab, into });
  if (!isDropHint(hint)) throw new Error("invalid drop hint");
  return hint;
};

/**
 * The text or picture of the last drop without files (a browser's), dropped onto tab `tab`, or `into`: written as Ctrl V writes it (decision 212).
 * @param tab - The tab dropped on (the active tab for the sidebar).
 * @param into - The folder dropped on; `null` for the tab's own folder.
 * @returns The command's pending result.
 */
export const dropContent = (tab: TabId, into: string | null) => invoke<void>("drop_content", { tab, into });

/**
 * `paths` dropped onto tab `tab`, or `into`: copied or moved through the copy queue at once, without a window; Ctrl Z undoes it.
 * @param tab - The tab dropped on (the active tab for the sidebar).
 * @param into - The folder dropped on; `null` for the tab's own folder.
 * @param paths - The paths dropped.
 * @param keys - The keys held at the drop.
 * @returns The command's pending result.
 */
export const dropFiles = (tab: TabId, into: string | null, paths: string[], keys: DropKeys) => invoke<void>("drop_files", { tab, into, paths, keys });

/**
 * Drags `paths` out of the window, the button still held (once the pointer has gone 4 px from an entry already selected).
 * @param paths - The entries dragged.
 * @returns What the place dropped on did, or `null` (Échap, refused, the button up again).
 */
export const dragOut = (paths: string[]) => invoke<DropEffect | null>("drag_out", { paths });

/** The keys and the button held now (`DragKeys` in Rust): `right` is the secondary button, which asks what to do at the drop. */
export type DragKeys = { ctrl: boolean; shift: boolean; alt: boolean; right: boolean };

const isDragKeys = (v: unknown): v is DragKeys => {
  if (typeof v !== "object" || v === null) return false;
  const k = v as Record<string, unknown>;
  return [k.ctrl, k.shift, k.alt, k.right].every((b) => typeof b === "boolean");
};

/**
 * Ctrl, Shift, Alt and the secondary button as held now: asked at each step of a drag over Hold (the page's events do not carry them while Windows drags); the drop keeps the last.
 * @returns The keys held.
 */
export const dragKeys = async (): Promise<DragKeys> => {
  const keys = await invoke<unknown>("drag_keys");
  if (!isDragKeys(keys)) throw new Error("invalid drag keys");
  return keys;
};

/**
 * The paths a drag pressed on row `row` takes out of Hold: the marked entries when the row is one of them (never `..`).
 * @param tab - The tab of the list.
 * @param generation - The generation the list was drawn at.
 * @param row - The row pressed.
 * @returns The paths; empty for an older generation or a row not taken: then nothing is dragged.
 */
export const dragPaths = async (tab: TabId, generation: number, row: number): Promise<string[]> => {
  const paths = await invoke<unknown>("drag_paths", { tab, generation, row });
  if (!Array.isArray(paths) || !paths.every((p) => typeof p === "string")) throw new Error("invalid drag paths");
  return paths;
};

/**
 * The folder a drag hovering row `row` drops into: a folder's path (inside an archive, its path there), the parent folder for `..`.
 * @param tab - The tab of the list.
 * @param generation - The generation the list was drawn at.
 * @param row - The row under the pointer.
 * @returns The folder; `null` for a file, past the end or an older generation.
 */
export const rowFolder = async (tab: TabId, generation: number, row: number): Promise<string | null> => {
  const folder = await invoke<unknown>("row_folder", { tab, generation, row });
  if (folder !== null && typeof folder !== "string") throw new Error("invalid row folder");
  return folder;
};

/**
 * The address of a preview's image (the `hold-view` protocol, `apps/hold/src-tauri/src/view.rs`); a 404 once another content is shown.
 * @param token - The preview's token.
 * @returns The URL, for an `<img>`.
 */
export const previewImageUrl = (token: number) => `http://hold-view.localhost/${token}/image`;

/**
 * The address of a preview's video or sound, read by pieces (`Range`); a 404 when the file does not answer, or once another content is shown.
 * @param token - The preview's token.
 * @returns The URL.
 */
export const previewMediaUrl = (token: number) => `http://hold-view.localhost/${token}/media`;

/**
 * The address of a page of a preview's PDF, as a picture. A 404 once another content is shown, and
 * for a page scrolled past before its turn came: it is asked again when it is back on screen.
 * @param token - The preview's token.
 * @param page - The page, from 0.
 * @param width - Its width on the display, in device pixels (Rust keeps it within 64 to 4096).
 * @returns The URL, for an `<img>`.
 */
export const previewPageUrl = (token: number, page: number, width: number) =>
  `http://hold-view.localhost/${token}/page/${page}?width=${Math.round(width)}`;
