import { expect, test } from "vitest";
import { iconUrl, isTypeKey } from "./icons";

test("an icon key becomes a hold-icon URL with the display's scale", () => {
  expect(iconUrl("t:md:16", 1.5)).toBe("http://hold-icon.localhost/t%3Amd%3A16?scale=1.5");
  expect(iconUrl("m:0123456789abcdef:96x80", 1)).toBe("http://hold-icon.localhost/m%3A0123456789abcdef%3A96x80?scale=1");
});

test("a type's key is shared by its files, a file's is its own", () => {
  expect(isTypeKey("t:md:16")).toBe(true);
  expect(isTypeKey("f:0123456789abcdef:16")).toBe(false);
  expect(isTypeKey("m:0123456789abcdef:96x80")).toBe(false);
});
