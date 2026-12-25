import { useEffect, useState } from "react";
import type { ColorAttribute, ColorRule } from "./snapshot";

/** The eight swatches of a rule's dialog (mockup `Parametres.dc.html`, `swatch`). */
export const RULE_SWATCHES: readonly { value: string; name: string; color: string }[] = [
  ["#e07a5f", "Brique"],
  ["#c9a24a", "Ocre"],
  ["#7fae6e", "Sauge"],
  ["#5f9ec9", "Bleu"],
  ["#9b86d6", "Lavande"],
  ["#d0779f", "Rose"],
  ["#4fb0a5", "Sarcelle"],
  ["#8a847c", "Gris"],
].map(([value, name]) => ({ value: value!, name: name!, color: value! }));

/** The five attributes a rule can take, in the dialog's order (spec, « Le dialogue d'une règle »). */
export const COLOR_ATTRIBUTES: readonly ColorAttribute[] = ["hidden", "system", "readonly", "compressed", "encrypted"];

/** Each attribute as the dialog's buttons write it. */
export const ATTRIBUTE_NAMES: Record<ColorAttribute, string> = {
  hidden: "Caché",
  system: "Système",
  readonly: "Lecture seule",
  compressed: "Compressé",
  encrypted: "Chiffré",
};

/** The name proposed for a rule by attribute (mockup: « Fichiers cachés », « Lecture seule »). */
const ATTRIBUTE_RULE_NAMES: Record<ColorAttribute, string> = {
  hidden: "Fichiers cachés",
  system: "Fichiers système",
  readonly: "Lecture seule",
  compressed: "Fichiers compressés",
  encrypted: "Fichiers chiffrés",
};

/** The attribute's letter, as Windows and Total Commander write it (the list: « Attribut H »). */
export const ATTRIBUTE_LETTERS: Record<ColorAttribute, string> = { hidden: "H", system: "S", readonly: "R", compressed: "C", encrypted: "E" };

/** The attribute as a file is said to have it: « un fichier caché et en lecture seule ». */
const ATTRIBUTE_ADJECTIVES: Record<ColorAttribute, string> = {
  hidden: "caché",
  system: "système",
  readonly: "en lecture seule",
  compressed: "compressé",
  encrypted: "chiffré",
};

const HEX = /^#[0-9a-fA-F]{6}$/;

/**
 * A colour as the back keeps it: `#` and six hexadecimal digits, either case.
 * @param color - The text.
 * @returns It is one.
 */
export function isHexColor(color: string): boolean {
  return HEX.test(color);
}

/**
 * Masks as a rule keeps them: separated by single spaces, none at the ends.
 * @param masks - The field's text.
 * @returns The masks.
 */
export function cleanMasks(masks: string): string {
  return masks.trim().split(/\s+/).filter(Boolean).join(" ");
}

/**
 * A rule the back keeps: exactly one of masks (not empty) or an attribute, and a colour `#RRGGBB`. Any other makes
 * the back refuse the whole change (contract 9197a059): nothing else is ever sent.
 * @param rule - The rule.
 * @returns It is valid.
 */
export function isValidRule(rule: ColorRule): boolean {
  const masks = rule.masks !== undefined && cleanMasks(rule.masks) !== "";
  const attribute = rule.attribute !== undefined && COLOR_ATTRIBUTES.includes(rule.attribute);
  return masks !== attribute && isHexColor(rule.color);
}

/**
 * The name proposed for a rule while it was not changed: its attribute's, or its masks without « *. ».
 * @param rule - The masks or the attribute.
 * @returns The name.
 */
export function proposedName(rule: Pick<ColorRule, "masks" | "attribute">): string {
  if (rule.attribute) return ATTRIBUTE_RULE_NAMES[rule.attribute];
  return cleanMasks(rule.masks ?? "")
    .split(" ")
    .filter(Boolean)
    .map((m) => m.replace(/^\*\./, ""))
    .join(", ");
}

/** An entry the preview of a rule's dialog shows. */
export interface Sample {
  name: string;
  ext: string;
  size: string;
  attributes: readonly ColorAttribute[];
}

/**
 * A mask taking a file's whole name (`name.ext`): `*` and `?` as in Total Commander, case ignored; a mask without a
 * dot aims at the whole name. A mask ending in `\` takes only folders: never a file.
 * @param mask - One mask.
 * @param file - The file's whole name.
 * @returns It takes it.
 */
export function maskTakes(mask: string, file: string): boolean {
  if (mask === "" || mask.endsWith("\\")) return false;
  const pattern = mask
    .replace(/[.+^${}()|[\]\\]/g, "\\$&")
    .replace(/\*/g, ".*")
    .replace(/\?/g, ".");
  return new RegExp(`^${pattern}$`, "i").test(file);
}

/**
 * A rule taking a sample file: one of its masks, or its attribute.
 * @param rule - The rule.
 * @param sample - The file.
 * @returns It takes it.
 */
export function ruleTakes(rule: ColorRule, sample: Sample): boolean {
  if (rule.attribute) return sample.attributes.includes(rule.attribute);
  const whole = sample.ext ? `${sample.name}.${sample.ext}` : sample.name;
  return cleanMasks(rule.masks ?? "")
    .split(" ")
    .some((m) => maskTakes(m, whole));
}

/**
 * The first rule that takes a sample (the first wins, as in the panes).
 * @param rules - The rules, in order.
 * @param sample - The file.
 * @returns Its index, or `null`.
 */
export function firstRule(rules: readonly ColorRule[], sample: Sample): number | null {
  const at = rules.findIndex((r) => isValidRule(r) && ruleTakes(r, sample));
  return at < 0 ? null : at;
}

/** Files that no rule of the mockup takes, to show what stays as it is. */
const PLAIN: readonly Sample[] = [
  { name: "notes", ext: "txt", size: "4 Ko", attributes: [] },
  { name: "setup", ext: "exe", size: "96 Mo", attributes: [] },
  { name: "rapport", ext: "docx", size: "48 Ko", attributes: [] },
  { name: "photo-plage", ext: "jpg", size: "3,2 Mo", attributes: [] },
  { name: "desktop", ext: "ini", size: "1 Ko", attributes: ["hidden", "system"] },
];

/** Two files having each attribute. */
const WITH_ATTRIBUTE: Record<ColorAttribute, readonly Sample[]> = {
  hidden: [
    { name: "thumbs", ext: "db", size: "36 Ko", attributes: ["hidden", "system"] },
    { name: ".gitconfig", ext: "", size: "1 Ko", attributes: ["hidden"] },
  ],
  system: [
    { name: "pagefile", ext: "sys", size: "4 Go", attributes: ["hidden", "system"] },
    { name: "bootmgr", ext: "", size: "402 Ko", attributes: ["hidden", "system", "readonly"] },
  ],
  readonly: [
    { name: "contrat-signé", ext: "pdf", size: "220 Ko", attributes: ["readonly"] },
    { name: "modèle", ext: "dotx", size: "31 Ko", attributes: ["readonly"] },
  ],
  compressed: [
    { name: "journal", ext: "log", size: "12 Mo", attributes: ["compressed"] },
    { name: "export-2025", ext: "csv", size: "88 Mo", attributes: ["compressed"] },
  ],
  encrypted: [
    { name: "coffre", ext: "kdbx", size: "64 Ko", attributes: ["encrypted"] },
    { name: "paie-2026", ext: "xlsx", size: "180 Ko", attributes: ["encrypted"] },
  ],
};

const BASES = ["sauvegarde-2026", "photos-noel"];
const SIZES = ["1,4 Go", "812 Mo"];

/**
 * A file a mask takes, made from it: its `*` and `?` filled.
 * @param mask - The mask.
 * @param i - Which of the first masks (its base name).
 * @returns The file, or `null` when the mask takes only folders.
 */
function sampleOf(mask: string, i: number): Sample | null {
  if (mask.endsWith("\\")) return null;
  let first = true;
  const whole = mask
    .replace(/\*/g, () => {
      const fill = first ? BASES[i]! : "";
      first = false;
      return fill;
    })
    .replace(/\?/g, "a");
  const dot = whole.lastIndexOf(".");
  const [name, ext] = dot > 0 ? [whole.slice(0, dot), whole.slice(dot + 1)] : [whole, ""];
  return name ? { name, ext, size: SIZES[i]!, attributes: [] } : null;
}

/**
 * The four files of the dialog's preview: two the rule takes, then others, those another rule colours first.
 * @param rule - The rule as the dialog has it.
 * @returns The files.
 */
export function previewSamples(rule: Pick<ColorRule, "masks" | "attribute">): Sample[] {
  const taken = rule.attribute
    ? [...WITH_ATTRIBUTE[rule.attribute]]
    : cleanMasks(rule.masks ?? "")
        .split(" ")
        .filter(Boolean)
        .map((m, i) => (i < 2 ? sampleOf(m, i) : null))
        .filter((s): s is Sample => s !== null);
  const probe: ColorRule = { name: "", color: "#000000", ...rule };
  const others = PLAIN.filter((s) => !ruleTakes(probe, s));
  return [...taken, ...others].slice(0, 4);
}

/**
 * The amber sentence under the field when a rule placed before takes the same files (spec): an attribute rule before
 * an attribute rule, or a mask rule with one of its masks.
 * @param rules - The rules, in order.
 * @param at - The rule's place (`rules.length` for a new one).
 * @param rule - The rule as the dialog has it.
 * @returns The sentence, or `null`.
 */
export function shadowText(rules: readonly ColorRule[], at: number, rule: Pick<ColorRule, "masks" | "attribute">): string | null {
  const tail = " Glisser les règles pour changer l’ordre.";
  for (const before of rules.slice(0, at)) {
    if (!isValidRule(before)) continue;
    if (rule.attribute && before.attribute) {
      if (before.attribute === rule.attribute) return `La règle « ${before.name} » vient avant et prend les mêmes fichiers.${tail}`;
      return `La règle « ${before.name} » vient avant : un fichier ${ATTRIBUTE_ADJECTIVES[before.attribute]} et ${ATTRIBUTE_ADJECTIVES[rule.attribute]} prend sa couleur.${tail}`;
    }
    if (!rule.attribute && before.masks) {
      const theirs = cleanMasks(before.masks).toLowerCase().split(" ");
      const shared = cleanMasks(rule.masks ?? "")
        .split(" ")
        .find((m) => m && theirs.includes(m.toLowerCase()));
      if (shared) return `La règle « ${before.name} » vient avant et prend déjà les fichiers ${shared}.${tail}`;
    }
  }
  return null;
}

/**
 * A colour's relative luminance (WCAG 2).
 * @param hex - `#rrggbb`.
 * @returns 0 to 1.
 */
function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
}

/**
 * The contrast of two colours (WCAG 2).
 * @param a - `#rrggbb`.
 * @param b - `#rrggbb`.
 * @returns 1 to 21.
 */
export function contrast(a: string, b: string): number {
  const [l1, l2] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (l1! + 0.05) / (l2! + 0.05);
}

/** The pane's background in the light theme (`tokens.css`, `--at-pane`). */
export const LIGHT_PANE = "#fbf7f1";

/**
 * A rule's colour as the panes show it: in the light theme, darkened until it reads at 4.5:1 on the pane; the colour
 * kept in the settings does not change (spec).
 * @param color - `#rrggbb`.
 * @param theme - The theme the window wears.
 * @returns The colour to draw.
 */
export function readableColor(color: string, theme: "light" | "dark"): string {
  if (theme === "dark" || !isHexColor(color)) return color;
  const rgb = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
  for (let k = 1; k >= 0; k -= 0.02) {
    const hex = `#${rgb
      .map((c) =>
        Math.round(c * k)
          .toString(16)
          .padStart(2, "0"),
      )
      .join("")}`;
    if (contrast(hex, LIGHT_PANE) >= 4.5) return hex;
  }
  return "#000000";
}

/**
 * The theme the window wears now (`data-theme` on the root, as `applyTheme` puts it), followed as it changes.
 * @returns `"light"` or `"dark"`.
 */
export function useWornTheme(): "light" | "dark" {
  const read = () => (document.documentElement.dataset.theme === "light" ? "light" : "dark");
  const [theme, setTheme] = useState<"light" | "dark">(read);
  useEffect(() => {
    const watch = new MutationObserver(() => setTheme(read()));
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    setTheme(read());
    return () => watch.disconnect();
  }, []);
  return theme;
}
