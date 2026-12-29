/** The « À plat » chip's tooltip and its name for screen readers. */
export const FLAT_TIP = "Vue à plat, sous-dossiers compris (Ctrl B)";

/**
 * Where a file of a flat view goes, as the Copy or Move window writes it under its field.
 * @param dest - The field, as typed.
 * @param folder - The file's subfolder (`2025\Énergie`), `""` for a file right in the folder.
 * @param keep - « Garder les sous-dossiers » is checked.
 * @param several - Several files: the destination is a folder, even without its last `\`.
 * @returns `E:\Tri\2025\Énergie\`, or the field alone.
 */
export function flatPlace(dest: string, folder: string, keep: boolean, several: boolean): string {
  const to = dest.trim();
  if (to === "") return "";
  // (a server's folder is written with `/`)
  const sep = to.includes("\\") || !to.includes("/") ? "\\" : "/";
  const base = to.endsWith(sep) ? to : `${to}${sep}`;
  if (!keep) return several ? base : to;
  return folder === "" ? base : `${base}${folder.replaceAll("\\", sep)}${sep}`;
}
