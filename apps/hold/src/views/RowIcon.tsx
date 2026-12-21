import type { RowKind } from "../lib/snapshot";

/**
 * The mockup's folder or file icon, drawn while a row has no icon from Windows yet (task 11
 * brings the shell's): the coral-gold folder, or the outlined page.
 * @param props - `kind` of the row, `size` in pixels, `dim` for a hidden entry.
 * @returns The icon.
 */
export function RowIcon({ kind, size, dim = false }: { kind: RowKind; size: number; dim?: boolean }) {
  if (kind === "file") {
    return (
      <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" className="hold-icon-file" strokeWidth={size > 16 ? 1.2 : 1.8}>
        <path d="M6 3h8l4 4v14H6z" />
        <path d="M14 3v4h4" />
      </svg>
    );
  }
  return (
    <svg
      aria-hidden="true"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      className="hold-icon-folder"
      fillOpacity={dim ? 0.45 : size > 16 ? 0.9 : 0.85}
    >
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    </svg>
  );
}
