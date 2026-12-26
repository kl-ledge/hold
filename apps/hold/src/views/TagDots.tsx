import type { TagColor } from "../lib/snapshot";

/**
 * The colour dots before a name (lot 8, « Les étiquettes de couleur »), one per tag, in the menu's order: in Détails
 * and under a tile in Icônes. Its own module: FileList and IconGrid both draw it, and neither may import the other
 * (an import cycle between views breaks the bundle).
 * @param props - `tags`, the row's tags.
 * @returns The dots.
 */
export function TagDots({ tags }: { tags: readonly TagColor[] }) {
  return (
    <span className="hold-tag-dots" aria-hidden="true">
      {tags.map((c) => (
        <span key={c} className={`hold-tag-dot is-${c}`} />
      ))}
    </span>
  );
}
