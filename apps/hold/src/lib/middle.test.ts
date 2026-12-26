import { expect, test } from "vitest";
import { middle, pathRoot } from "./middle";

test("a short text is kept whole", () => {
  expect(middle("D:\\Projets", 56)).toBe("D:\\Projets");
});

test("a long path is cut by the middle, as the mockup cuts it", () => {
  const cut = middle("C:\\Users\\jdupont\\Documents\\Factures\\Énergie", 24);
  expect([...cut].length).toBe(24);
  expect(cut).toBe("C:\\Users\\jd…ures\\Énergie");
});

test("a character outside the basic plane is never split", () => {
  const cut = middle("😀😀😀😀😀😀😀😀😀😀", 5);
  expect([...cut]).toEqual(["😀", "😀", "…", "😀", "😀"]);
});

test("a given start keeps only that much, the rest of the width goes to the end (decision 253)", () => {
  const folder = "C:\\Users\\Desan\\Photos de famille\\2026\\Sauvegardes du téléphone\\Marie";
  expect(middle(folder, 24, 3)).toBe("C:\\…s du téléphone\\Marie");
  expect(middle("\\\\nas\\photos\\2026\\Vacances en Bretagne\\Paul", 24, 13)).toBe("\\\\nas\\photos\\…tagne\\Paul");
});

test("a given start that would leave too little at the end gives the search's start back", () => {
  // 13 + « … » leave 6 characters of 20, fewer than 8: 45 % at the start
  expect(middle("\\\\nas\\photos\\2026\\Vacances\\Paul", 20, 13)).toBe(middle("\\\\nas\\photos\\2026\\Vacances\\Paul", 20));
});

test("the root of a path: a drive, a share, or none", () => {
  expect(pathRoot("C:\\Users\\Marie")).toBe(3);
  expect(pathRoot("\\\\nas\\photos\\2026")).toBe(13);
  expect(pathRoot("\\\\nas\\photos")).toBe(12);
  expect(pathRoot("Photos\\2026")).toBe(0);
});
