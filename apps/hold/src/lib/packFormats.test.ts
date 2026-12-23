import { expect, test } from "vitest";
import ends from "../../../../crates/hold-core/tests/fixtures/pack_formats.json";
import { ALIASES, formatOf } from "./packFormats";
import type { DialogView, PackFormat } from "./snapshot";

const formats: DialogView["formats"] = [
  { format: "zip", label: "zip" },
  { format: "sevenZ", label: "7z" },
  { format: "tarGz", label: "tar.gz" },
  { format: "tarZst", label: "tar.zst" },
];

test("the extensions are Rust's, no more and no less", () => {
  const says = ends as Record<string, PackFormat | null>;
  for (const [end, format] of Object.entries(says)) {
    expect(formatOf(`E:\\photos${end}`, formats), end).toBe(format);
    expect(formatOf(` E:\\PHOTOS${end.toUpperCase()}  `, formats), end).toBe(format);
    expect(formatOf(`E:\\${end}`, formats), end).toBeNull();
    expect(formatOf(end, formats), end).toBeNull();
  }
  const known = [...formats.map((f) => f.label), ...Object.values(ALIASES)].map((e) => `.${e}`);
  expect(known.sort()).toEqual(
    Object.keys(says)
      .filter((end) => says[end])
      .sort(),
  );
});
