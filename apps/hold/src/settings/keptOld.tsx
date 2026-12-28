import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { keptOldDelete, keptOldOpenFolder } from "../lib/ipc";
import type { KeptOldGroup } from "../lib/snapshot";

/** The old file's icon: the page with a clock (maquette rubriques-f4). */
const OLD_ICON = (
  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="hold-f4-icon">
    <path d="M6 3h8l4 4v14H6z" />
    <path d="M14 3v4h4" />
    <circle cx="12" cy="14" r="3" />
    <path d="M12 12.6V14l.9.9" />
  </svg>
);

/**
 * Paramètres › « Anciens fichiers gardés » (maquette `sources-distantes/rubriques-f4`, scènes anciens, anciens-beaucoup,
 * anciens-vide): by server, the most recent first; a card per old file with « Supprimer… » and « Ouvrir le dossier »,
 * and « Supprimer les N anciens… » on a group of more than one. ↑ ↓ choose, Entrée opens the folder, Suppr deletes the
 * old file chosen.
 * @param props - `groups`, the snapshot's `keptOld`; `locked`, settings.json does not read (nothing here writes it);
 * `close`, closes the window (« Ouvrir le dossier » closes Paramètres, like « Ouvrir dans le volet »; « Supprimer… »
 * too, its confirmation being the files window's).
 * @returns The section's list, or its empty state.
 */
export function KeptOldSection({ groups, locked, close }: { groups: readonly KeptOldGroup[]; locked: boolean; close: () => void }) {
  void locked;
  const ids = groups.flatMap((g) => g.items.map((i) => i.id));
  const [chosen, setChosen] = useState<string | null>(null);
  // the first old file is chosen while none is, or once the one chosen left the list
  const current = chosen !== null && ids.includes(chosen) ? chosen : (ids[0] ?? null);
  const listRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(current ?? "")}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [current]);

  if (ids.length === 0) {
    return (
      <div className="hold-f4-empty">
        <b>Aucun ancien fichier gardé.</b>
        <span>Les anciens fichiers que Hold garde en remplaçant sur SFTP ou FTP apparaîtront ici.</span>
      </div>
    );
  }

  // « Supprimer définitivement » opens in the files window: Paramètres closes so that it shows (pilot-lead, 16:28Z)
  const remove = (which: string[]) => {
    send("kept_old_delete", keptOldDelete(which));
    close();
  };
  const openFolder = (id: string) => {
    send("kept_old_open_folder", keptOldOpenFolder(id));
    close();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.target instanceof HTMLButtonElement) return;
    const at = current === null ? -1 : ids.indexOf(current);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = ids[Math.min(ids.length - 1, Math.max(0, at + (e.key === "ArrowDown" ? 1 : -1)))];
      if (next) {
        setChosen(next);
        listRef.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(next)}"]`)?.focus();
      }
    } else if (e.key === "Enter" && current) {
      e.preventDefault();
      openFolder(current);
    } else if (e.key === "Delete" && current) {
      e.preventDefault();
      remove([current]);
    }
  };

  return (
    <div ref={listRef} className="hold-f4-list" role="list" aria-label="Anciens fichiers gardés" onKeyDown={onKey}>
      {groups
        .filter((g) => g.items.length > 0)
        .map((g) => {
          const n = g.items.length;
          return (
            <div key={g.connection} className="hold-f4-group" role="presentation">
              <div className="hold-f4-group-head">
                <span className="hold-f4-group-name">{g.name}</span>
                <span className="hold-f4-group-count">{n > 1 ? `${n} anciens` : "1 ancien"}</span>
                {n > 1 && (
                  <button type="button" className="hold-f4-button" data-quiet onClick={() => remove(g.items.map((i) => i.id))}>
                    Supprimer les {n} anciens…
                  </button>
                )}
              </div>
              {g.items.map((item) => (
                <div
                  key={item.id}
                  data-id={item.id}
                  className="hold-f4-card"
                  role="listitem"
                  tabIndex={item.id === current ? 0 : -1}
                  aria-current={item.id === current ? true : undefined}
                  onClick={() => setChosen(item.id)}
                  onFocus={() => setChosen(item.id)}
                >
                  {OLD_ICON}
                  <div className="hold-f4-text">
                    <div className="hold-f4-line">
                      <span className="hold-f4-name hold-f4-mono" title={item.name}>
                        {item.name}
                      </span>
                      <span className="hold-f4-when">{item.at}</span>
                    </div>
                    <div className="hold-f4-kv" data-wide>
                      <span>Remplaçait</span>
                      <span className="hold-f4-mono" title={item.replaced}>
                        {item.replaced}
                      </span>
                    </div>
                  </div>
                  <div className="hold-f4-acts">
                    <button type="button" className="hold-f4-button" data-quiet onClick={() => remove([item.id])}>
                      Supprimer…
                    </button>
                    <button type="button" className="hold-f4-button" onClick={() => openFolder(item.id)}>
                      Ouvrir le dossier
                    </button>
                  </div>
                </div>
              ))}
            </div>
          );
        })}
    </div>
  );
}

function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}
