import type { LastChange, SettingsSection } from "../lib/snapshot";
import { LABELS, SECTION_NAMES, valueText, type FactContext } from "./facts";
import { historyText } from "./sections";

/** How long the bottom line shows a change or a reading (spec, « Ligne du bas »). */
export const TOAST_MS = 8000;

/** The bottom line at rest. */
export const AT_REST = "Les changements sont enregistrés aussitôt.";

/** The bottom line once `settings.json` was changed outside Hold and read again (spec, « Textes »). */
export const RELOADED = "settings.json a été modifié hors de Hold : réglages relus.";

/** The bottom line, in red, while `settings.json` does not read (spec, « Compléments pour la PR 5 »). */
export const BROKEN = "settings.json ne se lit plus : rien n’est enregistré tant qu’il n’est pas réparé.";

/**
 * What the bottom line says after a change (spec, « Textes » and « Compléments pour la PR 5 », validated by the owner
 * on 2026-12-24): the row's label then the choice, « Thème : Sombre. »; once undone, « Annulé : Thème revient à
 * Sombre. ». A section put back says how many settings came back (wording proposed by design-ux, at the owner's).
 * @param last - The last change.
 * @param ctx - Berth and the terminals.
 * @param resetCount - How many settings the last « Rétablir » put back, as its dialog counted them.
 * @returns The line.
 */
export function changeText(last: LastChange, ctx: FactContext, resetCount: number): string {
  const { change, undone } = last;
  if (change.key === "reset") return resetText(change.value, undone, resetCount);
  if (change.key === "commandHistory") {
    return undone ? `Annulé : ${LABELS.commandHistory} revient à ${historyText(change.value.length)}.` : "Historique des commandes effacé.";
  }
  const label = LABELS[change.key];
  const value = valueText(change, ctx);
  return undone ? `Annulé : ${label} revient à ${value}.` : `${label} : ${value}.`;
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
