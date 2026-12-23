import { expect, test } from "vitest";
import { middle } from "./middle";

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
