// The settings that cannot be saved (spec `2026-12-24-hold-reglages-non-enregistres-design.md`): the banner's reason
// and detail, and what the bottom line says meanwhile.
import type { SaveFailure } from "../lib/snapshot";

/** The reason of each kind, a noun group in lower case without a final stop (spec, « Comment s'écrit la raison »). */
const REASONS: Record<Exclude<SaveFailure["kind"], "other">, string> = {
  diskFull: "le disque est plein",
  readOnlyMedia: "le support est protégé en écriture",
  accessDenied: "Windows refuse l’écriture du fichier",
  inUse: "un autre programme utilise le fichier",
  folderMissing: "le dossier des réglages est introuvable",
};

/**
 * Why the settings are not saved, as the banner's title says it.
 * @param failure - The last failure.
 * @returns « le disque est plein », « erreur de Windows 1392 », « erreur inconnue »…
 */
export function notSavedReason(failure: SaveFailure): string {
  if (failure.kind !== "other") return REASONS[failure.kind];
  return failure.code === null ? "erreur inconnue" : `erreur de Windows ${failure.code}`;
}

/**
 * The banner's title (validated by the owner).
 * @param failure - The last failure.
 * @returns The title.
 */
export function notSavedTitle(failure: SaveFailure): string {
  return `Les réglages ne peuvent pas être enregistrés : ${notSavedReason(failure)}. Ils restent valables jusqu’à la fermeture de Hold.`;
}

/**
 * The banner's detail: the file, then Windows' message as it wrote it; « error » and its code never part at the end
 * of a line (U+00A0).
 * @param failure - The last failure.
 * @returns « …/Hold/settings.json · There is not enough space on the disk. (os error 112) ».
 */
export function notSavedDetail(failure: SaveFailure): string {
  return `${failure.path} · ${failure.message.replace(/error (?=\d)/g, "error\u00a0")}`;
}

/** Added to the bottom line's change, or its undoing, while the settings are not saved. */
export const NOT_YET_SAVED = "Pas encore enregistré.";

/** The bottom line without a recent change while the settings are not saved. */
export const NOT_SAVED_REST = "Les changements valent jusqu’à la fermeture de Hold.";
