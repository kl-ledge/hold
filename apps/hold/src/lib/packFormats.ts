import type { DialogView, PackFormat } from "./snapshot";

/** Another way to write a format's extension, as Rust reads it (`ENDS` in `ops/pack.rs`; a fixture ties the two). */
export const ALIASES: Partial<Record<PackFormat, string>> = { tarGz: "tgz", tarZst: "tzst" };

/**
 * The format a name typed says, by its extension, as `PackFormat::of` in Rust.
 * @param typed - What the field holds: a name or a path; the spaces around it do not count.
 * @param formats - The window's formats, whose labels are their extensions.
 * @returns The format, or `null` without one of these extensions, or with nothing before it.
 */
export function formatOf(typed: string, formats: DialogView["formats"]): PackFormat | null {
  const path = typed.trim();
  const ends = (extension: string | undefined) => {
    if (!extension || !path.toLowerCase().endsWith(`.${extension}`)) return false;
    const before = path.at(-extension.length - 2);
    return before !== undefined && !"\\/".includes(before);
  };
  return formats.find((f) => ends(f.label) || ends(ALIASES[f.format]))?.format ?? null;
}
