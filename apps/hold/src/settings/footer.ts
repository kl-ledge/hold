import type { ColumnId, FavoriteDone, FavoriteRow, LastChange, SettingsSection } from "../lib/snapshot";
import { COLUMN_NAMES, LABELS, SECTION_NAMES, SIDEBAR_FOLDERS, SIDEBAR_SECTIONS, valueText, type FactContext } from "./facts";
import { keysDoneText } from "./keys";
import { historyText } from "./sections";

/** How long the bottom line shows a change or a reading (spec, « Ligne du bas »). */
export const TOAST_MS = 8000;

/** The bottom line at rest. */
export const AT_REST = "Les changements sont enregistrés aussitôt.";

/** The bottom line once `settings.json` was changed outside Hold and read again (spec, « Textes »). */
export const RELOADED = "settings.json a été modifié hors de Hold : réglages relus.";

/** The bottom line, in red, while `settings.json` does not read (spec, « Compléments pour la PR 5 »). */
export const BROKEN = "settings.json ne se lit plus : rien n’est enregistré tant qu’il n’est pas réparé.";

/** What the view knows of its last change that `last` does not say. */
export interface ChangeDetail {
  /** How many settings the last « Rétablir » put back, as its dialog counted them. */
  resetCount: number;
  /** The last change of Dossiers exclus: an entry added or taken out, or the list put back. */
  exclusion: { kind: "added" | "removed"; entry: string } | { kind: "restored" } | null;
  /** The last move of Favoris kept its row in the same list (Alt ↑ ↓, a drop between rows of the same level). */
  movedWithin: boolean;
  /** The last change of Colonnes: a column shown or hidden, or their order changed. */
  column: { kind: "shown" | "hidden"; id: ColumnId } | { kind: "order" } | null;
  /** The last change of Couleurs des fichiers: a rule added, changed, removed or moved, by its name; `null`: the switch. */
  rule: { kind: "added" | "changed" | "removed" | "moved"; name: string } | null;
}

/** No detail yet. */
export const NO_DETAIL: ChangeDetail = { resetCount: 0, exclusion: null, movedWithin: false, column: null, rule: null };

/**
 * What the bottom line says after a change (spec, « Textes » and « Compléments pour la PR 5 », validated by the owner
 * on 2026-12-24): the row's label then the choice, « Thème : Sombre. »; once undone, « Annulé : Thème revient à
 * Sombre. ». A section put back says how many settings came back; Favoris, the drives, the folders left out and the
 * searches kept have their own lines (« Compléments pour la PR 4 »; some proposed by design-ux, at the owner's).
 * @param last - The last change.
 * @param ctx - Berth and the terminals.
 * @param detail - What the view knows of it beyond `last`.
 * @param favorites - Favoris' tree now (a folder changed is told with its path).
 * @returns The line.
 */
export function changeText(last: LastChange, ctx: FactContext, detail: ChangeDetail = NO_DETAIL, favorites: readonly FavoriteRow[] = []): string {
  const { change, undone } = last;
  switch (change.key) {
    case "reset":
      return resetText(change.value, undone, detail.resetCount);
    case "commandHistory":
      return undone ? `Annulé : ${LABELS.commandHistory} revient à ${historyText(change.value.length)}.` : "Historique des commandes effacé.";
    case "searchHistory":
      return undone ? "Annulé : l’historique des recherches revient." : "Historique des recherches effacé.";
    case "indexDrive":
    case "indexDrives":
    case "indexSkipped":
      if (undone) return "Annulé : les lecteurs indexés reviennent comme avant.";
      return change.key === "indexDrive" ? `${change.value.letter}: ${change.value.on ? "ajouté à l’index" : "retiré de l’index"}.` : "";
    case "indexExcluded":
      return undone ? "Annulé : les dossiers exclus reviennent comme avant." : exclusionText(detail.exclusion);
    case "columns":
      // (spec « Affichage (PR 7 et 8) »; the line once undone is as the other lists', not written in the spec)
      return undone ? "Annulé : les colonnes reviennent comme avant." : columnText(detail.column);
    case "colorRules":
      // (spec « Le dialogue d'une règle »: Supprimer la règle asks nothing, this line offers Annuler)
      return undone ? "Annulé : les couleurs des fichiers reviennent comme avant." : ruleText(detail.rule, change.value.enabled);
    case "keys":
      return keysDoneText(change.value, undone);
    case "favorite":
      return undone ? "Annulé : les favoris reviennent comme avant." : favoriteText(change.value, favorites, detail.movedWithin);
    // Barre latérale (mockup `barre-laterale`): « Section Récents : affichée. », « Dossier Images : affiché. »
    case "sidebarSectionShown":
    case "sidebarFolder": {
      const [what, name] =
        change.key === "sidebarFolder"
          ? ["Dossier", SIDEBAR_FOLDERS.find((f) => f.id === change.value.id)?.name ?? change.value.id]
          : ["Section", SIDEBAR_SECTIONS[change.value.id].name];
      const state = change.key === "sidebarFolder" ? (change.value.on ? "affiché" : "masqué") : change.value.on ? "affichée" : "masquée";
      return undone ? `Annulé : ${what} ${name} revient à ${state}.` : `${what} ${name} : ${state}.`;
    }
    case "sidebarMove":
      return undone ? "Annulé : les sections reviennent dans leur ordre." : `Section déplacée : ${SIDEBAR_SECTIONS[change.value.id].name}.`;
    // (kept without a last change: never said)
    case "sidebarWidth":
    case "sidebarSectionFolded":
    case "sidebarConnectionsFolded":
    case "sidebarFavoritesFolded":
    case "bastionsFolded":
      return "";
    default: {
      const label = LABELS[change.key];
      const value = valueText(change, ctx);
      return undone ? `Annulé : ${label} revient à ${value}.` : `${label} : ${value}.`;
    }
  }
}

/**
 * The line after a change of Couleurs des fichiers.
 * @param rule - What it was; `null`: the switch.
 * @param enabled - The switch now.
 * @returns The line.
 */
function ruleText(rule: ChangeDetail["rule"], enabled: boolean): string {
  if (!rule) return enabled ? "Couleurs des fichiers : activées." : "Couleurs des fichiers : désactivées.";
  const done = { added: "ajoutée", changed: "modifiée", removed: "supprimée", moved: "déplacée" }[rule.kind];
  return `Règle ${done} : ${rule.name}.`;
}

/**
 * The line after a change of Dossiers exclus.
 * @param exclusion - What it was.
 * @returns The line.
 */
function exclusionText(exclusion: ChangeDetail["exclusion"]): string {
  if (!exclusion) return "";
  if (exclusion.kind === "restored") return "Liste des exclusions rétablie.";
  return exclusion.kind === "added" ? `Exclusion ajoutée : ${exclusion.entry}.` : `Exclusion retirée : ${exclusion.entry}.`;
}

/**
 * The line after a change of Colonnes: « Colonne Attributs affichée. », « Colonnes : ordre changé. ».
 * @param column - What it was.
 * @returns The line.
 */
function columnText(column: ChangeDetail["column"]): string {
  if (!column) return "";
  if (column.kind === "order") return "Colonnes : ordre changé.";
  return `Colonne ${COLUMN_NAMES[column.id]} ${column.kind === "shown" ? "affichée" : "masquée"}.`;
}

/**
 * « 3 favoris », « 1 favori ».
 * @param count - How many.
 * @returns The text.
 */
export function favoritesText(count: number): string {
  return count > 1 ? `${count} favoris` : `${count} favori`;
}

/**
 * The line after a change of Favoris.
 * @param done - What it did.
 * @param favorites - The tree now.
 * @param within - A move kept the row in its list.
 * @returns The line.
 */
function favoriteText(done: FavoriteDone, favorites: readonly FavoriteRow[], within: boolean): string {
  const what = done.group ? "Groupe" : "Favori";
  switch (done.kind) {
    case "added":
      return `Favori ajouté : ${done.name}.`;
    case "renamed":
      return `${what} renommé : ${done.name}.`;
    case "pathChanged":
      return `Dossier de ${done.name} : ${rowAt(favorites, done.at)?.path ?? ""}.`;
    case "moved":
      // (a row moved in its own list: validated by the owner at 12:39Z)
      if (within) return `${what} déplacé : ${done.name}.`;
      return done.into === null ? `${what} déplacé hors des groupes.` : `${what} déplacé dans ${done.into}.`;
    case "removed":
      if (done.group && done.count > 0) return `Groupe retiré : ${done.name}, avec ${favoritesText(done.count)}.`;
      return `${what} retiré : ${done.name}.`;
    case "groupCreated":
      return `Groupe créé : ${done.name}.`;
    case "already":
      return `${done.name} est déjà dans les favoris.`;
  }
}

/**
 * The row at an address of the tree.
 * @param rows - The tree.
 * @param at - The address.
 * @returns The row, or `undefined`.
 */
export function rowAt(rows: readonly FavoriteRow[], at: readonly number[]): FavoriteRow | undefined {
  let list: readonly FavoriteRow[] | null = rows;
  let row: FavoriteRow | undefined;
  for (const i of at) {
    row = list?.find((r) => r.at[r.at.length - 1] === i);
    if (!row) return undefined;
    list = row.items;
  }
  return row;
}

/**
 * The line after « Rétablir cette rubrique », or once it was undone.
 * @param section - The section put back.
 * @param undone - Annuler undid it.
 * @param count - How many settings came back.
 * @returns The line.
 */
function resetText(section: SettingsSection, undone: boolean, count: number): string {
  const name = SECTION_NAMES[section];
  if (undone) return `Annulé : la rubrique ${name} revient comme avant.`;
  return `Rubrique ${name} rétablie : ${count} ${count > 1 ? "réglages" : "réglage"}.`;
}
