import { expect, test } from "vitest";
import { counted, countFr, sizeFr } from "./format";

/** The no-break spaces Hold writes: in a number (`1 234`) and before a unit (`24,0 Ko`, `96 %`). */
const nb = (s: string) => s.replace(/(\d) (?=\d|[KMGT]?o(?![a-zé])|%)/g, "$1\u00a0");

// (the cases of `size_fr`'s tests in hold-core/src/format.rs: both write the same)
test("sizes are written as the Size column writes them", () => {
  expect(sizeFr(0)).toBe(nb("0 o"));
  expect(sizeFr(260)).toBe(nb("260 o"));
  expect(sizeFr(1023)).toBe(nb("1023 o"));
  expect(sizeFr(1024)).toBe(nb("1,0 Ko"));
  expect(sizeFr(24_576)).toBe(nb("24,0 Ko"));
  expect(sizeFr(151_859)).toBe(nb("148,3 Ko"));
  expect(sizeFr(1_258_291)).toBe(nb("1,2 Mo"));
  expect(sizeFr(5 * 1024 * 1024 * 1024)).toBe(nb("5,0 Go"));
  expect(sizeFr(1_979_120_929_996)).toBe(nb("1,8 To"));
});

test("a size that rounds up to 1024 takes the next unit", () => {
  expect(sizeFr(1024 * 1024 - 1)).toBe(nb("1,0 Mo"));
  expect(sizeFr(1024 * 1024 - 60)).toBe(nb("1023,9 Ko"));
});

test("counts are grouped by three, and the noun is singular for 0 and 1", () => {
  expect(countFr(0)).toBe("0");
  expect(countFr(999)).toBe("999");
  expect(countFr(41_200)).toBe(nb("41 200"));
  expect(countFr(1_234_567)).toBe(nb("1 234 567"));
  expect(counted(1, "dossier", "dossiers")).toBe("1 dossier");
  expect(counted(0, "fichier", "fichiers")).toBe("0 fichier");
  expect(counted(12_480, "fichier", "fichiers")).toBe(nb("12 480 fichiers"));
});
