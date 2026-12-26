import type { FileState, GitLine, GroupBy, TagColor } from "./snapshot";

/** The six colour tags, in the order of the « Étiquette » menu (spec, « Les étiquettes de couleur »). */
export const TAG_COLORS: readonly TagColor[] = ["red", "orange", "yellow", "green", "blue", "purple"];

/** Each colour's name until it is renamed in Paramètres › Affichage. */
export const TAG_DEFAULT_NAMES: Record<TagColor, string> = {
  red: "Rouge",
  orange: "Orange",
  yellow: "Jaune",
  green: "Vert",
  blue: "Bleu",
  purple: "Violet",
};

/** The Git column's word for each state (spec, « La colonne Git »). */
export const GIT_WORDS: Record<FileState, string> = {
  modified: "modifié",
  added: "ajouté",
  deleted: "supprimé",
  renamed: "renommé",
  untracked: "nouveau",
  ignored: "ignoré",
  conflicted: "en conflit",
};

/** « Regrouper par »'s choices, in the menu's order (decision 110). */
export const GROUP_CHOICES: readonly [GroupBy, string][] = [
  ["none", "Rien"],
  ["type", "Type"],
  ["date", "Date de modification"],
  ["size", "Taille"],
  ["tag", "Étiquette"],
  ["git", "État Git"],
];

/**
 * The Git part of the pane's line (decision 257): « main · 2 ↑ 1 ↓ », an ahead or a behind of 0 left out; « Git trop lent
 * ici : état non montré » past PR 30's 3 s.
 * @param git - `TabView.git`.
 * @returns The branch and the rest, or the slow line; `null` without Git or out of a repository.
 */
export function gitLineText(git: GitLine | undefined): { branch: string; rest: string } | { slow: string } | null {
  if (!git) return null;
  if (git.kind === "slow") return { slow: "Git trop lent ici\u00a0: état non montré" };
  const moves = [git.ahead > 0 ? `${git.ahead}\u00a0↑` : "", git.behind > 0 ? `${git.behind}\u00a0↓` : ""].filter(Boolean).join(" ");
  return { branch: git.head, rest: moves ? ` · ${moves}` : "" };
}
