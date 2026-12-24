import type { SettingChange } from "../lib/snapshot";
import { ACCENTS, HOSTS, shellName, sortText } from "./sections";

/** How long the bottom line shows a change or a reading (spec, « Ligne du bas »). */
export const TOAST_MS = 8000;

/** The bottom line at rest. */
export const AT_REST = "Les changements sont enregistrés aussitôt.";

/** The bottom line once `settings.json` was changed outside Hold and read again (spec, « Textes »). */
export const RELOADED = "settings.json a été modifié hors de Hold : réglages relus.";

const CHOICES: Partial<Record<SettingChange["key"], [string, Record<string, string>]>> = {
  theme: ["Thème", { berth: "Comme Berth", system: "Comme Windows", light: "Clair", dark: "Sombre" }],
  startupTabs: ["À l’ouverture", { restore: "Rouvrir les onglets de la dernière fois", home: "Un onglet sur le dossier personnel" }],
  startupPanes: ["Volets", { one: "Un volet", two: "Deux volets", last: "Comme la dernière fois" }],
  textSize: ["Taille du texte", { small: "Petite", normal: "Normale", large: "Grande" }],
  newTabView: ["Vue d’un nouvel onglet", { details: "Détails", icons: "Icônes" }],
  newTabPath: ["Nouvel onglet (Ctrl T)", { same: "Sur le même dossier", home: "Sur le dossier personnel" }],
  newTabAt: ["Position", { afterActive: "Après l’onglet actif", end: "À la fin" }],
  letters: ["Une lettre seule", { commandLine: "Va dans la ligne de commande", quickJump: "Saute au nom" }],
};

/**
 * What the bottom line says after a change: « Thème : Sombre. » (spec, « Textes »), the row's label then the choice as
 * the control writes it. The wording of switches, the terminal, the sort, the editor and « Effacer » waits for
 * design-ux and the owner (qitem-20261224102312-5791ee9bc28a6cc1, point 1).
 * @param change - The last change.
 * @returns The line.
 */
export function changeText(change: SettingChange): string {
  const choice = CHOICES[change.key];
  if (choice && typeof change.value === "string") return `${choice[0]} : ${choice[1][change.value] ?? change.value}.`;
  switch (change.key) {
    case "accent":
      return `Accent : ${ACCENTS.find((a) => a.value === change.value)?.name ?? "Corail"}.`;
    case "newTabSort":
      return `Tri d’un nouvel onglet : ${sortText(change.value.by, change.value.desc)}.`;
    case "terminal":
      // (`null`, no terminal chosen, comes only from « Rétablir », whose line waits for the owner)
      return change.value ? `Terminal : ${HOSTS[change.value.host]}, ${shellName(change.value)}.` : AT_REST;
    case "showHidden":
      return `Fichiers cachés et système : ${change.value ? "affichés" : "masqués"}.`;
    case "functionBar":
      return `Barre des touches de fonction : ${change.value ? "affichée" : "masquée"}.`;
    case "commandLine":
      return `Ligne de commande : ${change.value ? "affichée" : "masquée"}.`;
    case "commandHistory":
      return "Historique des commandes effacé.";
    case "editor":
      return `Éditeur : ${change.value ?? "celui de Windows pour ce type"}.`;
    default:
      return AT_REST;
  }
}
