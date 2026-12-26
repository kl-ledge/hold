import { useCallback, useEffect, useState } from "react";
import { TAG_COLORS, TAG_DEFAULT_NAMES } from "../lib/gitTags";
import { tagForgetOrphans, tagNames, tagOrphans, tagRename } from "../lib/ipc";
import { send } from "../lib/send";
import type { TagColor } from "../lib/snapshot";

/**
 * Paramètres › Affichage › Étiquettes (lot 8, mockup scene 24): the six colours, a dot and a field each; a name is kept
 * when the field is left or on Entrée, an empty one gives the colour its own name back (`tag_rename`). Échap puts the
 * field back as it was.
 * @returns The list.
 */
export function TagNames() {
  const [names, setNames] = useState<string[] | null>(null);
  useEffect(() => {
    let live = true;
    tagNames().then(
      (n) => live && setNames(n),
      (error: unknown) => console.error("tag_names failed", error),
    );
    return () => {
      live = false;
    };
  }, []);
  const keep = (color: TagColor, i: number, text: string) => {
    const name = text.trim() || TAG_DEFAULT_NAMES[color];
    if (!names || names[i] === name) return;
    setNames(names.map((n, k) => (k === i ? name : n)));
    send("tag_rename", tagRename(color, text.trim()));
  };
  return (
    <div role="list" aria-label="Étiquettes" className="hold-set-list hold-set-tagnames">
      {TAG_COLORS.map((color, i) => (
        <div role="listitem" key={color} className="hold-set-item">
          <span className={`hold-tag-dot is-${color}`} aria-hidden="true" />
          <input
            key={names?.[i] ?? ""}
            className="hold-set-input"
            aria-label={`Nom de l’étiquette ${TAG_DEFAULT_NAMES[color].toLowerCase()}`}
            defaultValue={names?.[i] ?? TAG_DEFAULT_NAMES[color]}
            disabled={names === null}
            spellCheck={false}
            maxLength={40}
            onBlur={(e) => keep(color, i, e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
              else if (e.key === "Escape") {
                e.currentTarget.value = names?.[i] ?? TAG_DEFAULT_NAMES[color];
                e.stopPropagation();
                e.currentTarget.blur();
              }
            }}
          />
        </div>
      ))}
    </div>
  );
}

/**
 * The tags on paths not found, counted while Affichage is shown (spec, « Où elles sont gardées »), and « Les retirer ».
 * @param shown - Affichage is the section shown: counted when it opens.
 * @returns The count (0 while not known) and the removal.
 */
export function useTagOrphans(shown: boolean): { orphans: number; forget: () => void } {
  const [orphans, setOrphans] = useState(0);
  useEffect(() => {
    if (!shown) return;
    let live = true;
    tagOrphans().then(
      (n) => live && setOrphans(n),
      (error: unknown) => console.error("tag_orphans failed", error),
    );
    return () => {
      live = false;
    };
  }, [shown]);
  const forget = useCallback(() => {
    tagForgetOrphans().then(
      () => setOrphans(0),
      (error: unknown) => console.error("tag_forget_orphans failed", error),
    );
  }, []);
  return { orphans, forget };
}

/**
 * « 3 étiquettes sur des fichiers introuvables », the bottom line of Affichage while some are.
 * @param n - How many.
 * @returns The line.
 */
export function orphansText(n: number): string {
  return n === 1 ? "1 étiquette sur un fichier introuvable" : `${n.toLocaleString("fr-FR")} étiquettes sur des fichiers introuvables`;
}
