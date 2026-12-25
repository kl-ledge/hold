import { expect, test } from "vitest";
import {
  cleanMasks,
  contrast,
  firstRule,
  isValidRule,
  LIGHT_PANE,
  maskTakes,
  previewSamples,
  proposedName,
  readableColor,
  RULE_SWATCHES,
  shadowText,
} from "./fileColors";
import type { ColorRule } from "./snapshot";

const programs: ColorRule = { name: "Programmes", masks: "*.exe *.msi", color: "#e07a5f" };
const archives: ColorRule = { name: "Archives", masks: "*.zip *.7z", color: "#c9a24a" };
const hidden: ColorRule = { name: "Fichiers cachés", attribute: "hidden", color: "#8a847c" };

test("only valid rules: exactly one of masks or attribute, and #RRGGBB (contract 9197a059)", () => {
  expect(isValidRule(programs)).toBe(true);
  expect(isValidRule(hidden)).toBe(true);
  expect(isValidRule({ name: "x", masks: "   ", color: "#e07a5f" })).toBe(false);
  expect(isValidRule({ name: "x", masks: "*.a", attribute: "hidden", color: "#e07a5f" })).toBe(false);
  expect(isValidRule({ name: "x", masks: "*.a", color: "#e07a5" })).toBe(false);
  expect(isValidRule({ name: "x", masks: "*.a", color: "C9A24A" })).toBe(false);
  expect(isValidRule({ name: "x", masks: "*.a", color: "#C9A24A" })).toBe(true);
  expect(isValidRule({ name: "x", attribute: "archive" as never, color: "#C9A24A" })).toBe(false);
  expect(cleanMasks("  *.zip   *.7z ")).toBe("*.zip *.7z");
});

test("masks as Total Commander: * and ?, no case, a mask without a dot is the whole name, a \\ mask takes no file", () => {
  expect(maskTakes("*.ZIP", "photos.zip")).toBe(true);
  expect(maskTakes("rapport-202?.pdf", "rapport-2026.pdf")).toBe(true);
  expect(maskTakes("Makefile", "makefile")).toBe(true);
  expect(maskTakes("Makefile", "Makefile.am")).toBe(false);
  expect(maskTakes("build\\", "build")).toBe(false);
  expect(maskTakes("*.zip", "zip")).toBe(false);
});

test("the first rule that takes a file wins", () => {
  const file = { name: "desktop", ext: "ini", size: "1 Ko", attributes: ["hidden" as const] };
  expect(firstRule([hidden, programs], file)).toBe(0);
  expect(firstRule([programs, archives], { ...file, attributes: [] })).toBeNull();
  // (a rule with masks and an attribute is not valid: it takes nothing)
  expect(firstRule([programs, { ...hidden, masks: "*.ini" }], file)).toBeNull();
  expect(firstRule([programs, { ...archives, masks: "*.INI" }, hidden], file)).toBe(1);
});

test("the proposed name follows the masks or the attribute", () => {
  expect(proposedName({ masks: "*.zip *.7z" })).toBe("zip, 7z");
  expect(proposedName({ attribute: "readonly" })).toBe("Lecture seule");
  expect(proposedName({ attribute: "hidden" })).toBe("Fichiers cachés");
});

test("the preview: four files, two the rule takes first", () => {
  const files = previewSamples({ masks: "*.zip *.7z *.rar" });
  expect(files).toHaveLength(4);
  expect(files.slice(0, 2).map((f) => `${f.name}.${f.ext}`)).toEqual(["sauvegarde-2026.zip", "photos-noel.7z"]);
  const ro = previewSamples({ attribute: "readonly" });
  expect(ro.slice(0, 2).every((f) => f.attributes.includes("readonly"))).toBe(true);
});

test("the amber sentence when a rule placed before takes the same files (spec)", () => {
  expect(shadowText([programs, hidden], 2, { attribute: "readonly" })).toBe(
    "La règle « Fichiers cachés » vient avant : un fichier caché et en lecture seule prend sa couleur. Glisser les règles pour changer l’ordre.",
  );
  expect(shadowText([hidden, programs], 0, { attribute: "readonly" })).toBeNull();
  expect(shadowText([archives], 1, { masks: "*.ZIP *.tar" })).toContain("prend déjà les fichiers *.ZIP");
  expect(shadowText([archives], 1, { masks: "*.tar" })).toBeNull();
});

test("the light theme darkens a colour until it reads at 4.5:1 on the pane; the dark one keeps it", () => {
  for (const s of RULE_SWATCHES) {
    expect(contrast(readableColor(s.value, "light"), LIGHT_PANE)).toBeGreaterThanOrEqual(4.5);
    expect(readableColor(s.value, "dark")).toBe(s.value);
  }
  expect(readableColor("#202020", "light")).toBe("#202020");
});
