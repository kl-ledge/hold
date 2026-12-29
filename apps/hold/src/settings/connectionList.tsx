import { useId, useState, type KeyboardEvent, type ReactNode } from "react";
import { blocksOf, folderName, parentOf, shownPath } from "../lib/folders";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { ConnectionsView, ConnectionView, RemoteKind } from "../lib/snapshot";
import { BastionIcon, Chevron } from "./formParts";

/** The kind's word at the end of a row. */
const KIND_NAMES: Record<RemoteKind, string> = { smb: "SMB", sftp: "SFTP", ftp: "FTP", s3: "S3" };
/** Without any connection (owner, mockup connexions-vide, B). */
const NONE_TITLE = "Aucune connexion";
const NONE_TEXT =
  "Une connexion garde un serveur, son compte et son dossier de départ. Elle s’ouvre ensuite sous la puce du lecteur (Alt F1, Alt F2).";
/** Under the kinds' cards, and without any connection. */
export const ONCE = "Pour ouvrir un serveur une seule fois, tapez son adresse dans la ligne du chemin du volet : rien n’est enregistré.";
const NO_MATCH = "Aucune connexion ne correspond.";
const EMPTY_FOLDER = "Dossier vide. Glissez-y une connexion.";

/** The two lists of Paramètres › Connexions. */
export type ConnectionsTab = "connections" | "bastions";

/**
 * The tabs « Connexions · 8 » and « Bastions · 2 »: ← → go from one to the other.
 * @param props - `tab`, the one shown; `counts`; `panel`, the id of what they show; `onTab`.
 * @returns The tabs.
 */
export function ConnectionTabs({
  tab,
  counts,
  panel,
  onTab,
}: {
  tab: ConnectionsTab;
  counts: Record<ConnectionsTab, number>;
  panel: string;
  onTab: (tab: ConnectionsTab) => void;
}) {
  const other = tab === "connections" ? "bastions" : "connections";
  const onKey = (e: KeyboardEvent) => {
    if ((e.key !== "ArrowLeft" && e.key !== "ArrowRight") || e.altKey || e.ctrlKey) return;
    e.preventDefault();
    onTab(other);
  };
  const one = (id: ConnectionsTab, text: string) => (
    <button
      type="button"
      role="tab"
      id={`${panel}-${id}`}
      aria-selected={id === tab}
      aria-controls={id === tab ? panel : undefined}
      tabIndex={id === tab ? 0 : -1}
      className="hold-set-seg-option"
      onClick={() => id !== tab && onTab(id)}
    >
      {`${text} · ${counts[id]}`}
    </button>
  );
  return (
    <div role="tablist" aria-label="Connexions et bastions" className="hold-set-seg" onKeyDown={onKey}>
      {one("connections", "Connexions")}
      {one("bastions", "Bastions")}
    </div>
  );
}

/**
 * The head of a list: the section's title, then the tabs and the filter.
 * @param props - `action`, at right of the title; `tabs`; `filter`, at right of the tabs.
 * @returns The head.
 */
export function ListHead({ action, tabs, filter }: { action?: ReactNode; tabs: ReactNode; filter?: ReactNode }) {
  return (
    <>
      <div className="hold-conn-top">
        <h1>Connexions</h1>
        {action}
      </div>
      <div className="hold-conn-tools">
        {tabs}
        {filter}
      </div>
    </>
  );
}

/**
 * The connections, full width (spec « La liste des connexions »; mockup `reglages-connexions`): those without a folder,
 * then a block for each folder under its path, which folds it. A click or Entrée opens a connection's page; ↑ ↓ go from a
 * row to the next, Alt ↑ ↓ move it in its folder. While the filter holds text nothing is folded, the blocks without a row
 * found go, and Alt ↑ ↓ move nothing: the row beside may be hidden.
 * @param props - `connections`; `filter` and `folded`, kept by the section while a page is open; `locked`, settings.json
 * does not read; `tabs`, beside the filter; `panel`, the id the tabs name; `onFilter`; `onFold`; `onOpen`; `onNew`, a new
 * connection in a folder (`null`: in none).
 * @returns The list, its head included.
 */
export function ConnectionList({
  connections,
  filter,
  folded,
  locked,
  tabs,
  panel,
  onFilter,
  onFold,
  onOpen,
  onNew,
}: {
  connections: ConnectionsView;
  filter: string;
  folded: ReadonlySet<string>;
  locked: boolean;
  tabs: ReactNode;
  panel: string;
  onFilter: (text: string) => void;
  onFold: (path: string) => void;
  onOpen: (id: string) => void;
  onNew: (folder: string | null) => void;
}) {
  const id = useId();
  // the row Tab goes to: the last one that had the keyboard
  const [stop, setStop] = useState<string | null>(null);
  const { list, groups, bastions } = connections;
  const q = fold(filter.trim());
  const hit = (c: ConnectionView) => {
    const folder = c.group === null ? [] : [c.group, shownPath(c.group)];
    return [c.name, c.address, KIND_NAMES[c.kind], c.via ?? "", ...folder].some((text) => fold(text).includes(q));
  };
  const blocks = q ? blocksOf(list.filter(hit), groups).filter((b) => b.rows.length > 0) : blocksOf(list, groups);
  const isFolded = (path: string | null) => !q && path !== null && folded.has(path);
  // the rows on screen, in their order: none of a folded folder (review-qa2 m3)
  const onScreen = blocks.flatMap((b) => (isFolded(b.path) ? [] : b.rows));
  const tabStop = (onScreen.find((c) => c.id === stop) ?? onScreen[0])?.id;

  const onRowKey = (e: KeyboardEvent<HTMLElement>, c: ConnectionView) => {
    if (e.key === "Enter") {
      e.preventDefault();
      onOpen(c.id);
    }
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    const by = e.key === "ArrowUp" ? -1 : 1;
    if (e.altKey) {
      if (!locked && !q) send("connection_move", intents.connectionMove(c.id, by));
      return;
    }
    const next = onScreen[onScreen.indexOf(c) + by];
    if (next) e.currentTarget.closest(".hold-conn-blocks")?.querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus();
  };

  const row = (c: ConnectionView) => (
    <button
      key={c.id}
      type="button"
      data-id={c.id}
      tabIndex={c.id === tabStop ? 0 : -1}
      className="hold-conn-row"
      onFocus={() => setStop(c.id)}
      onClick={() => onOpen(c.id)}
      onKeyDown={(e) => onRowKey(e, c)}
    >
      <KindIcon kind={c.kind} />
      <span className="hold-conn-text">
        <span className="hold-conn-name">{c.name}</span>
        <span className="hold-conn-addr">{c.address}</span>
      </span>
      <span className="hold-conn-meta">
        <span className="hold-conn-kind">{KIND_NAMES[c.kind]}</span>
        {c.via !== null && (
          // (a bastion that is gone has nobody going through it: `via` is then the sentence that says so)
          <span className="hold-conn-via" title={c.via} data-refused={!bastions.some((b) => b.usedBy.includes(c.id)) || undefined}>
            <BastionIcon />
            <span>{c.via}</span>
          </span>
        )}
      </span>
      <svg aria-hidden="true" className="hold-conn-go" width="16" height="16" viewBox="0 0 24 24">
        <path d="M9 6l6 6-6 6" />
      </svg>
    </button>
  );

  return (
    <>
      <ListHead
        tabs={tabs}
        action={
          <button type="button" className="hold-conn-new" disabled={locked} onClick={() => onNew(null)}>
            Nouvelle connexion
          </button>
        }
        filter={
          <label className="hold-conn-filter">
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <input
              type="search"
              placeholder="Nom, adresse, dossier ou bastion"
              aria-label="Filtrer"
              value={filter}
              onChange={(e) => onFilter(e.target.value)}
            />
          </label>
        }
      />
      <div role="tabpanel" id={panel} aria-labelledby={`${panel}-connections`} className="hold-conn-blocks">
        {list.length === 0 && (
          <div className="hold-conn-nothing">
            <span className="hold-conn-nothing-title">{NONE_TITLE}</span>
            <span>{NONE_TEXT}</span>
            <span className="hold-conn-once">{ONCE}</span>
          </div>
        )}
        {q && list.length > 0 && blocks.length === 0 && <p className="hold-conn-none">{NO_MATCH}</p>}
        {blocks.map(({ path, rows }, i) => {
          if (path === null)
            return (
              <div key="" className="hold-conn-card-list">
                {rows.map(row)}
              </div>
            );
          const title = `${id}-${i}`;
          const up = parentOf(path);
          return (
            <section key={path} aria-labelledby={title}>
              <h2 className="hold-conn-folder">
                {/* (the filter unfolds all: the title folds nothing meanwhile) */}
                <button
                  id={title}
                  type="button"
                  aria-expanded={!isFolded(path)}
                  aria-disabled={q ? true : undefined}
                  aria-label={shownPath(path)}
                  title={shownPath(path)}
                  onClick={() => !q && onFold(path)}
                >
                  <Chevron />
                  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
                    <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
                  </svg>
                  {up !== null && <span className="hold-conn-folder-up">{`${shownPath(up)} / `}</span>}
                  <span className="hold-conn-folder-name">{folderName(path)}</span>
                  <span className="hold-conn-folder-count">{rows.length}</span>
                </button>
              </h2>
              {!isFolded(path) &&
                (rows.length > 0 ? <div className="hold-conn-card-list">{rows.map(row)}</div> : <p className="hold-conn-empty">{EMPTY_FOLDER}</p>)}
            </section>
          );
        })}
      </div>
    </>
  );
}

/**
 * A kind's icon (mockup's list).
 * @param props - `kind`.
 * @returns The icon.
 */
function KindIcon({ kind }: { kind: RemoteKind }) {
  const paths: Record<RemoteKind, ReactNode> = {
    smb: (
      <>
        <rect x="3" y="4" width="18" height="9" rx="2" />
        <path d="M7 8.5h.01M12 13v4M4 20h16M12 17v3" />
      </>
    ),
    sftp: (
      <>
        <rect x="3" y="4" width="18" height="16" rx="2" />
        <path d="M7 9l3 3-3 3M13 15h4" />
      </>
    ),
    ftp: (
      <>
        <circle cx="12" cy="12" r="9" />
        <path d="M3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3z" />
      </>
    ),
    s3: (
      <>
        <ellipse cx="12" cy="6" rx="8" ry="3" />
        <path d="M4 6l2 12.5c.2 1.4 2.8 2.5 6 2.5s5.8-1.1 6-2.5L20 6" />
      </>
    ),
  };
  return (
    <span className="hold-conn-icon">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        {paths[kind]}
      </svg>
    </span>
  );
}

/**
 * Lower case without accents, for « Filtrer ».
 * @param text - The text.
 * @returns It folded.
 */
function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}
