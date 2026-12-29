import { open as openFolder } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import type { DeleteTo, DriveRow, EnterOpens, PackFormat, PackLevel, RememberPasswords, ViewerEncoding } from "../lib/snapshot";
import type { ChangeDetail } from "./footer";
import { CHOICES } from "./facts";
import { Speed } from "./speed";
import { cardRows, chosenIsGroup, FavoritesTree } from "./favorites";
import { Check, RowButton, Segmented, Select, Toggle } from "./controls";
import type { Section, SectionContext } from "./sections";

/** The pairs of a segmented row, from `CHOICES`. */
const options = <T extends string>(key: keyof typeof CHOICES) => Object.entries(CHOICES[key] ?? {}) as [T, string][];

export const favorites: Section = {
  id: "favorites",
  name: "Favoris",
  family: "Fichiers",
  lead: "Les dossiers de l’étoile et de Ctrl\u00a0D, rangés en groupes : un groupe s’ouvre en sous-menu.",
  reset: false,
  blocks: (ctx) => [
    {
      name: "",
      rows: [
        {
          id: "favorites",
          tall: true,
          label: "Favoris",
          sub: "Glisser pour ranger ou mettre dans un groupe ; F2 renomme, Suppr retire.",
          controls: null,
          below: <FavoritesTree ctx={ctx} />,
        },
      ],
    },
    { name: chosenIsGroup(ctx) ? "Groupe choisi" : "Favori choisi", rows: cardRows(ctx) },
  ],
};

export const copies: Section = {
  id: "copies",
  name: "Copies",
  family: "Fichiers",
  lead: "La copie, le déplacement et la suppression de fichiers.",
  reset: true,
  blocks: (ctx) => [
    {
      name: "Copier et déplacer",
      rows: [
        {
          id: "speedLimit",
          label: "Vitesse",
          hint: "Utile sur un réseau partagé. Vaut pour toutes les copies en cours.",
          controls: <Speed ctx={ctx} />,
        },
        {
          id: "verify",
          label: "Vérifier après la copie",
          sub: "Relit chaque fichier copié ; plus lent",
          controls: (
            <Toggle
              label="Vérifier après la copie"
              on={ctx.settings.values.copies.verify}
              disabled={ctx.locked}
              onFlip={(value) => ctx.apply({ key: "verify", value })}
            />
          ),
        },
      ],
    },
    {
      name: "Supprimer",
      rows: [
        {
          id: "deleteDefault",
          label: "F8 et Suppr",
          sub: "Maj\u00a0Suppr supprime toujours définitivement",
          controls: (
            <Segmented
              label="F8 et Suppr"
              options={options<DeleteTo>("deleteDefault")}
              value={ctx.settings.values.delete.default}
              disabled={ctx.locked}
              onPick={(value) => ctx.apply({ key: "deleteDefault", value })}
            />
          ),
        },
        {
          id: "confirmRecycle",
          label: "Confirmer",
          hint: "Décochée, F8 envoie à la corbeille sans demander. La fenêtre s’ouvre quand même si un élément ne peut pas y aller.",
          controls: (
            <Check
              text="Avant de mettre à la corbeille"
              on={ctx.settings.values.delete.confirmRecycle}
              disabled={ctx.locked}
              onFlip={(value) => ctx.apply({ key: "confirmRecycle", value })}
            />
          ),
        },
      ],
    },
  ],
};

const MEDIA: Record<string, string> = { ssd: "SSD", hdd: "disque dur", usb: "clé USB" };

/**
 * A drive's second column: its name then its support and file system, « Windows · SSD NTFS »; without a name, the
 * support takes its place, « Clé USB · exFAT » (mockup).
 * @param drive - The drive.
 * @returns The text.
 */
export function driveText(drive: DriveRow): string {
  const media = drive.media ? MEDIA[drive.media] : undefined;
  const parts = drive.label ? [drive.label, [media, drive.fs].filter(Boolean).join(" ")] : [media, drive.fs];
  const text = parts.filter(Boolean).join(" · ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/**
 * A drive's state at right: its names (« 402 115 noms »), « en construction · 62 % », « non indexé » or « amovible ».
 * @param drive - The drive.
 * @returns The text.
 */
export function driveState(drive: DriveRow): string {
  if (!drive.indexed) return drive.removable ? "amovible" : "non indexé";
  if (drive.names === null) return drive.building !== null ? `en construction · ${drive.building} %` : "en construction";
  return `${drive.names.toLocaleString("fr-FR").replace(/\s/g, " ")} ${drive.names > 1 ? "noms" : "nom"}`;
}

/**
 * An entry of Dossiers exclus is a path when it has `\`, `/` or `:` (« ce dossier »), else a name (« partout »).
 * @param entry - The entry.
 * @returns It is a path.
 */
const isPath = (entry: string) => /[\\/:]/.test(entry);

/**
 * Lecteurs indexés: a box per drive; checking one builds its index at once (`indexDrive`).
 * @param props - `ctx`.
 * @returns The list.
 */
function Drives({ ctx }: { ctx: SectionContext }) {
  return (
    <div className="hold-set-list" role="group" aria-label="Lecteurs">
      {ctx.settings.drives.map((d) => (
        <div key={d.letter} className="hold-set-item">
          <button
            type="button"
            role="checkbox"
            aria-checked={d.indexed}
            aria-label={`${d.letter}:`}
            disabled={ctx.locked}
            className="hold-set-check hold-set-item-box"
            onClick={() => ctx.apply({ key: "indexDrive", value: { letter: d.letter, on: !d.indexed } })}
          >
            <span aria-hidden="true" className="hold-set-check-box">
              {d.indexed && (
                <svg width="11" height="11" viewBox="0 0 24 24">
                  <path d="M5 12.5l4.5 4.5L19 7.5" />
                </svg>
              )}
            </span>
          </button>
          <span className="hold-set-item-a" data-mono style={{ flexBasis: 40 }}>
            {d.letter}:
          </span>
          <span className="hold-set-item-b">{driveText(d)}</span>
          <span className="hold-set-item-c">{driveState(d)}</span>
        </div>
      ))}
    </div>
  );
}

/**
 * Dossiers exclus: rustyfiles' list and the folders added (« ajouté »); Ajouter un dossier…, Retirer the one chosen,
 * Rétablir la liste.
 * @param props - `ctx`.
 * @returns The list and its buttons.
 */
function Excluded({ ctx }: { ctx: SectionContext }) {
  const list = ctx.settings.values.indexExcluded;
  const defaults = ctx.settings.defaults.indexExcluded;
  const [chosen, setChosen] = useState<string | null>(null);
  const send = (value: string[], exclusion: ChangeDetail["exclusion"]) => {
    ctx.note({ exclusion });
    ctx.apply({ key: "indexExcluded", value });
  };
  const add = () =>
    openFolder({ directory: true }).then(
      (picked) => {
        // (Windows' paths do not care for case: an entry already there is not added twice)
        if (typeof picked === "string" && !list.some((e) => e.toLowerCase() === picked.toLowerCase()))
          send([...list, picked], { kind: "added", entry: picked });
      },
      (error: unknown) => console.error("Ajouter un dossier…", error),
    );
  const atDefault = JSON.stringify(list) === JSON.stringify(defaults);
  return (
    <>
      <div
        className="hold-set-list"
        role="listbox"
        aria-label="Exclus de l’index"
        tabIndex={0}
        aria-activedescendant={chosen !== null ? `excl-${list.indexOf(chosen)}` : undefined}
        onKeyDown={(e) => {
          // ↑ ↓ choose, as in Favoris; Retirer is the next Tab
          if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
          e.preventDefault();
          const i = chosen === null ? -1 : list.indexOf(chosen);
          const next = list[Math.min(list.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
          if (next !== undefined) setChosen(next);
        }}
      >
        {list.map((entry) => (
          <div key={entry} role="option" aria-selected={entry === chosen} className="hold-set-item" onClick={() => setChosen(entry)}>
            <span className="hold-set-item-a" data-mono style={{ flexBasis: 260 }}>
              {entry}
            </span>
            <span className="hold-set-item-b">{isPath(entry) ? "ce dossier" : "partout"}</span>
            {!defaults.includes(entry) && <span className="hold-set-tag">ajouté</span>}
          </div>
        ))}
      </div>
      <div className="hold-set-list-buttons">
        <RowButton disabled={ctx.locked} onClick={add}>
          Ajouter un dossier…
        </RowButton>
        <RowButton
          disabled={ctx.locked || chosen === null || !list.includes(chosen)}
          onClick={() => {
            if (chosen === null) return;
            send(
              list.filter((e) => e !== chosen),
              { kind: "removed", entry: chosen },
            );
            setChosen(null);
          }}
        >
          Retirer
        </RowButton>
        <RowButton disabled={ctx.locked || atDefault} onClick={() => send([...defaults], { kind: "restored" })}>
          Rétablir la liste
        </RowButton>
      </div>
    </>
  );
}

/**
 * What Dernières recherches says: « 8 dans Ctrl F, 20 noms dans Alt F7 », « Aucune recherche gardée » (proposed by
 * dev-front, at the owner's, spec 1a627ac).
 * @param kept - The searches and names kept.
 * @returns The note.
 */
export function keptText(kept: { searches: number; names: number }): string {
  if (kept.searches + kept.names === 0) return "Aucune recherche gardée";
  return `${kept.searches} dans Ctrl\u00a0F, ${kept.names} ${kept.names > 1 ? "noms" : "nom"} dans Alt\u00a0F7`;
}

export const search: Section = {
  id: "search",
  name: "Recherche et index",
  family: "Fichiers",
  lead: "Les lecteurs que Ctrl\u00a0F connaît par cœur, et les dossiers qu’il laisse de côté.",
  reset: true,
  rest: "L’index se met à jour en arrière-plan ; un lecteur ajouté se construit tout de suite.",
  blocks: (ctx) => {
    const kept = ctx.settings.values.searchHistory;
    return [
      {
        name: "Lecteurs indexés",
        rows: [
          {
            id: "indexDrives",
            tall: true,
            label: "Lecteurs",
            sub: "Un lecteur non coché se cherche avec Alt\u00a0F7",
            controls: null,
            below: <Drives ctx={ctx} />,
          },
        ],
      },
      {
        name: "Dossiers exclus",
        rows: [
          {
            id: "indexExcluded",
            tall: true,
            label: "Exclus de l’index",
            sub: "Le dossier lui-même reste trouvable",
            controls: null,
            below: <Excluded ctx={ctx} />,
          },
        ],
      },
      {
        name: "Historique",
        rows: [
          {
            id: "searchHistory",
            label: "Dernières recherches",
            controls: (
              <>
                <span className="hold-set-note">{keptText(kept)}</span>
                <RowButton
                  disabled={ctx.locked || kept.searches + kept.names === 0}
                  onClick={() => ctx.apply({ key: "searchHistory", value: { searches: [], names: [] } })}
                >
                  Effacer
                </RowButton>
              </>
            ),
          },
        ],
      },
    ];
  },
};

export const archives: Section = {
  id: "archives",
  name: "Archives",
  family: "Fichiers",
  lead: "Les archives ouvertes comme des dossiers, et celles que fait Alt\u00a0F5.",
  reset: true,
  blocks: ({ settings, apply, locked }) => {
    const a = settings.values.archives;
    return [
      {
        name: "Ouvrir",
        rows: [
          {
            id: "enterOpens",
            label: "Entrée sur une archive",
            sub: "Ctrl\u00a0PgSuiv entre toujours dedans",
            controls: (
              <Segmented
                label="Entrée sur une archive"
                options={options<EnterOpens>("enterOpens")}
                value={a.enterOpens}
                disabled={locked}
                onPick={(value) => apply({ key: "enterOpens", value })}
              />
            ),
          },
        ],
      },
      {
        name: "Compresser (Alt\u00a0F5)",
        rows: [
          {
            id: "archiveFormat",
            label: "Format",
            controls: (
              <Segmented
                label="Format"
                options={options<PackFormat>("archiveFormat")}
                value={a.format}
                disabled={locked}
                onPick={(value) => apply({ key: "archiveFormat", value })}
              />
            ),
          },
          {
            id: "archiveLevel",
            label: "Compression",
            controls: (
              <Segmented
                label="Compression"
                options={options<PackLevel>("archiveLevel")}
                value={a.level}
                disabled={locked}
                onPick={(value) => apply({ key: "archiveLevel", value })}
              />
            ),
          },
          {
            id: "deleteAfter",
            label: "Après la compression",
            controls: (
              <Check
                text="Supprimer les fichiers compressés"
                on={a.deleteAfter}
                disabled={locked}
                onFlip={(value) => apply({ key: "deleteAfter", value })}
              />
            ),
          },
        ],
      },
      {
        name: "Mots de passe",
        rows: [
          {
            id: "rememberPasswords",
            label: "Mots de passe des archives",
            hint: "Ils restent en mémoire jusqu’à la fermeture de Hold ; rien n’est écrit sur le disque.",
            controls: (
              <Segmented
                label="Mots de passe des archives"
                options={options<RememberPasswords>("rememberPasswords")}
                value={a.rememberPasswords}
                disabled={locked}
                onPick={(value) => apply({ key: "rememberPasswords", value })}
              />
            ),
          },
        ],
      },
    ];
  },
};

/** The entries of Encodage par défaut (validated by the owner, 11:10Z). */
const ENCODINGS = options<ViewerEncoding>("viewerEncoding").map(([value, text]) => ({ value, text }));

/**
 * Windows' file picker for the editor's program; the one picked is sent.
 * @param ctx - The section's context.
 * @param from - The program now, where the picker opens.
 */
function pickProgram(ctx: SectionContext, from: string | null) {
  openFolder({ directory: false, ...(from ? { defaultPath: from } : {}), filters: [{ name: "Programmes", extensions: ["exe"] }] }).then(
    (picked) => {
      if (typeof picked === "string") ctx.apply({ key: "editor", value: picked });
    },
    (error: unknown) => console.error("Parcourir…", error),
  );
}

/**
 * The program field of Éditeur: what is typed is sent on Entrée or when it is left.
 * @param props - `ctx`; `value`, the program.
 * @returns The field and Parcourir….
 */
function EditorField({ ctx, value }: { ctx: SectionContext; value: string }) {
  const [text, setText] = useState(value);
  const [was, setWas] = useState(value);
  if (was !== value) {
    setWas(value);
    setText(value);
  }
  const commit = () => {
    const t = text.trim();
    if (t && t !== value) ctx.apply({ key: "editor", value: t });
    else setText(value);
  };
  return (
    <>
      <input
        className="hold-set-input"
        data-mono
        aria-label="Programme"
        style={{ flexBasis: 300 }}
        value={text}
        disabled={ctx.locked}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commit();
          }
        }}
      />
      <RowButton disabled={ctx.locked} onClick={() => pickProgram(ctx, value)}>
        Parcourir…
      </RowButton>
    </>
  );
}

export const viewer: Section = {
  id: "viewer",
  name: "Visionneuse",
  family: "Fichiers",
  lead: "F3 pour voir, F4 pour modifier, Ctrl\u00a0Q pour l’aperçu.",
  reset: true,
  blocks: (ctx) => {
    const { settings, apply, locked } = ctx;
    const v = settings.values.viewer;
    const editor = settings.values.editor;
    const program = editor !== null;
    // « Un programme » without one yet asks for it: nothing is sent until one is picked
    const setProgram = (on: boolean) => (on ? pickProgram(ctx, null) : apply({ key: "editor", value: null }));
    return [
      {
        name: "Voir (F3)",
        rows: [
          {
            id: "viewerText",
            label: "Texte",
            controls: (
              <>
                <Check text="Retour à la ligne" on={v.wrap} disabled={locked} onFlip={(value) => apply({ key: "viewerWrap", value })} />
                <Check text="Numéros de ligne" on={v.lineNumbers} disabled={locked} onFlip={(value) => apply({ key: "lineNumbers", value })} />
              </>
            ),
          },
          {
            id: "viewerEncoding",
            label: "Encodage par défaut",
            controls: (
              <Select
                label="Encodage par défaut"
                choices={ENCODINGS}
                value={v.encoding}
                width={300}
                disabled={locked}
                onPick={(value) => apply({ key: "viewerEncoding", value })}
              />
            ),
          },
        ],
      },
      {
        name: "Modifier (F4)",
        rows: [
          {
            id: "editor",
            tall: true,
            label: "Éditeur",
            hint: "C’est la clé editor de settings.json.",
            controls: (
              <>
                <Segmented
                  label="Éditeur"
                  options={[
                    ["windows", "Celui de Windows pour ce type"],
                    ["program", "Un programme"],
                  ]}
                  value={program ? "program" : "windows"}
                  disabled={locked}
                  onPick={(value) => setProgram(value === "program")}
                />
                {program && <EditorField ctx={ctx} value={editor ?? ""} />}
              </>
            ),
          },
        ],
      },
    ];
  },
};
