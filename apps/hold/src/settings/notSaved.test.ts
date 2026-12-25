import { expect, test } from "vitest";
import type { SaveFailure } from "../lib/snapshot";
import { notSavedDetail, notSavedReason, notSavedTitle } from "./notSaved";

const PATH = "C:\\Users\\moi\\AppData\\Roaming\\Hold\\settings.json";
/**
 * A failure of this kind.
 * @param kind - Its kind.
 * @param code - Windows' code.
 * @returns The failure.
 */
const failure = (kind: SaveFailure["kind"], code: number | null = 5): SaveFailure => ({ kind, code, message: "x", path: PATH });

test("each kind is worded as the spec's table says, without a final stop", () => {
  expect(notSavedReason(failure("diskFull", 112))).toBe("le disque est plein");
  expect(notSavedReason(failure("readOnlyMedia", 19))).toBe("le support est protégé en écriture");
  expect(notSavedReason(failure("accessDenied", 5))).toBe("Windows refuse l’écriture du fichier");
  expect(notSavedReason(failure("inUse", 32))).toBe("un autre programme utilise le fichier");
  expect(notSavedReason(failure("folderMissing", 3))).toBe("le dossier des réglages est introuvable");
});

test("another error says its Windows code, or « erreur inconnue » without one", () => {
  expect(notSavedReason(failure("other", 1392))).toBe("erreur de Windows 1392");
  expect(notSavedReason(failure("other", null))).toBe("erreur inconnue");
});

test("the title holds the reason; the detail the file, then Windows' message, « error » held to its code", () => {
  expect(notSavedTitle(failure("diskFull", 112))).toBe(
    "Les réglages ne peuvent pas être enregistrés : le disque est plein. Ils restent valables jusqu’à la fermeture de Hold.",
  );
  const full = { ...failure("diskFull", 112), message: "There is not enough space on the disk. (os error 112)" };
  expect(notSavedDetail(full)).toBe(`${PATH} · There is not enough space on the disk. (os error\u00a0112)`);
});
