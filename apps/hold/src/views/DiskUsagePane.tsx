import { useCallback, useLayoutEffect, useRef, useState, type CSSProperties, type MouseEvent as ReactMouseEvent } from "react";
import {
  diskUsageEnter,
  diskUsageOpen,
  diskUsageStop,
  diskUsageUp,
  duplicatesClose,
  duplicatesMarkAllBut,
  duplicatesSetMin,
  duplicatesStart,
  duplicatesToggle,
} from "../lib/ipc";
import { counted, NBSP, sizeFr } from "../lib/format";
import { send } from "../lib/send";
import type { DiskUsageView, DuplicatesView, UsageCellView, UsageRowView } from "../lib/snapshot";
import { Alert, DupBody, DupTools, type DupActions } from "./Duplicates";
import { GoButton, UsageMenu, type OpenItem, type UsageMenuAt, type UsageSide } from "./UsageMenu";

const FOLDER = "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";

/** A cell writes its name only when it holds it: wider than 11 % and taller than 13 % of the map (the mockup's rule). */
const LABEL_W = 0.11;
const LABEL_H = 0.13;

/** `12 %`, with a no-break space. */
const percent = (share: number) => `${Math.round(share * 100)}${NBSP}%`;

const enter = (row: number) => send("disk_usage_enter", diskUsageEnter(row));
const up = () => send("disk_usage_up", diskUsageUp());
const stop = () => send("disk_usage_stop", diskUsageStop());

const openItem: OpenItem = (item, newTab) => send("disk_usage_open", diskUsageOpen(item, newTab));

/** The duplicates' controls, as commands (PR 21). */
const dupAct = (shown: boolean, side: UsageSide, open: OpenItem, menu: (at: UsageMenuAt) => void): DupActions => ({
  side,
  menu,
  open: (group, copy) => open({ kind: "copy", group, copy }, false),
  search: shown ? () => send("duplicates_close", duplicatesClose()) : () => send("duplicates_start", duplicatesStart()),
  setMin: (text) => send("duplicates_set_min", duplicatesSetMin(text)),
  // (« Arrêter » closes the list and gives the map back, as the button released: decision 204;
  // closing stops the reading)
  stop: () => send("duplicates_close", duplicatesClose()),
  toggle: (group, copy) => send("duplicates_toggle", duplicatesToggle(group, copy)),
  markAllBut: (keep) => send("duplicates_mark_all_but", duplicatesMarkAllBut(keep)),
});

const FolderIcon = () => (
  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="is-folder">
    <path d={FOLDER} />
  </svg>
);
const FileIcon = () => (
  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="is-line">
    <path d="M6 3h8l4 4v14H6z" />
    <path d="M14 3v4h4" />
  </svg>
);

/**
 * The lines under the list: what the walk could not count, and why the totals stop where they do.
 * @param view - The measure.
 * @returns The sentences, none when all was counted.
 */
export function usageNotes(view: DiskUsageView): string[] {
  const notes: string[] = [];
  if (view.gone) notes.push("Le dossier mesuré n’est plus là : les chiffres sont ceux trouvés avant.");
  else if (view.stopped) notes.push("Mesure arrêtée : les chiffres sont ceux trouvés jusque-là.");
  if (view.unreadable > 0)
    notes.push(
      view.unreadable === 1 ? "1 dossier illisible : non compté." : `${counted(view.unreadable, "dossier", "dossiers")} illisibles : non comptés.`,
    );
  if (view.onlineOnly > 0)
    notes.push(
      view.onlineOnly === 1
        ? "1 fichier en ligne seulement : non lu."
        : `${counted(view.onlineOnly, "fichier", "fichiers")} en ligne seulement : non lus.`,
    );
  return notes;
}

/**
 * A cell of the map: an entry, in the colour of its kind (folder or file), or the last cell of
 * the smallest entries (« 50 autres »). Its name and size are written when they fit.
 */
function Cell({
  cell,
  rows,
  total,
  k,
  cursor,
  onMenu,
}: {
  cell: UsageCellView;
  rows: UsageRowView[];
  total: number;
  k: number;
  cursor: number;
  onMenu: (event: ReactMouseEvent, row: number, name: string) => void;
}) {
  const row = cell.row === null ? null : (rows[cell.row] ?? null);
  const label = row ? row.name : counted(cell.rest, "autre", "autres");
  // (the last cell's entries may be past the list's 500 rows: its area is its share)
  const share = row ? row.share : cell.w * cell.h;
  const size = row ? row.size : Math.round(total * share);
  const kind = row === null ? "is-rest" : row.dir ? "is-dir" : "is-file";
  const style = {
    left: `${cell.x * 100}%`,
    top: `${cell.y * 100}%`,
    width: `${cell.w * 100}%`,
    height: `${cell.h * 100}%`,
    "--l8-mix": `${Math.max(70 - k * 6, 10)}%`,
  } as CSSProperties;
  const into = row?.dir && cell.row !== null ? cell.row : null;
  return (
    <button
      type="button"
      tabIndex={-1}
      className={`l8-cell ${kind}${cell.row !== null && cell.row === cursor ? " is-cursor" : ""}`}
      style={style}
      title={`${label} : ${sizeFr(size)}`}
      onClick={into === null ? undefined : () => enter(into)}
      onContextMenu={(e) => {
        if (row && cell.row !== null) onMenu(e, cell.row, row.name);
      }}
    >
      {cell.w > LABEL_W && cell.h > LABEL_H && (
        <>
          <b>{label}</b>
          <span>
            {sizeFr(size)} · {percent(share)}
          </span>
        </>
      )}
    </button>
  );
}

/**
 * « Utilisation du disque » (Ctrl Maj U), in the place of the other pane, as the quick view is:
 * the folder seen and its total, the map of its entries, and their list, the biggest first,
 * each with its bar. While the walk goes on, « Mesure… N fichiers » and « Arrêter ». A click on
 * a folder goes into it, « .. » goes up. The keys are Rust's: Tab gives them to the measure
 * (decision 70, `keys`), whose edge is then the coral one.
 * A row, a copy or a cell opens in the pane beside the measure (its button, the right click's menu, Ctrl PgPréc and
 * Ctrl ↑), the measure left as it is.
 * @param props - `view`, the snapshot's measure; `dups`, « Chercher les doublons » in it, or `null` while the map shows;
 * `side`, where the other pane is; `open`, opens an item there.
 * @returns The pane.
 */
export function DiskUsagePane({
  view,
  dups = null,
  side = "left",
  open = openItem,
}: {
  view: DiskUsageView;
  dups?: DuplicatesView | null;
  side?: UsageSide;
  open?: OpenItem;
}) {
  const [menu, setMenu] = useState<UsageMenuAt | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const onMenu = (event: ReactMouseEvent, row: number, name: string) => {
    event.preventDefault();
    setMenu({ item: { kind: "row", row }, name, x: event.clientX, y: event.clientY });
  };
  const act = dupAct(dups !== null, side, open, setMenu);
  const list = useRef<HTMLDivElement>(null);
  const biggest = view.rows[0]?.size ?? 0;
  const notes = usageNotes(view);
  // (the row under the cursor stays in sight)
  useLayoutEffect(() => {
    const row = list.current?.querySelector<HTMLElement>(".l8-urow.is-cursor");
    row?.scrollIntoView?.({ block: "nearest" });
  }, [view.cursor, view.path]);
  return (
    <section aria-label="Utilisation du disque" className={`hold-pane hold-preview l8-usage${view.keys ? " is-keys" : ""}`}>
      <div className="hold-preview-head">
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
          <rect x="3" y="3" width="10" height="18" rx="1" />
          <rect x="15" y="3" width="6" height="8" rx="1" />
          <rect x="15" y="13" width="6" height="8" rx="1" />
        </svg>
        <span className="hold-preview-name" title={view.path}>
          {view.path}
        </span>
        <span className="hold-preview-what">Utilisation du disque</span>
      </div>
      <div className="l8-usage-sum">
        <b>{sizeFr(view.total)}</b>
        {view.running ? (
          <>
            <span className="l8-busy" role="status">
              Mesure… {counted(view.filesSoFar, "fichier", "fichiers")}
            </span>
            <button type="button" tabIndex={-1} className="hold-modal-button l8-stop" onClick={stop}>
              Arrêter
            </button>
          </>
        ) : (
          <span>
            {counted(view.files, "fichier", "fichiers")}, {counted(view.folders, "dossier", "dossiers")}
          </span>
        )}
      </div>
      <DupTools dups={dups} busy={view.running} act={act} />
      {view.say !== "" && <Alert text={view.say} />}
      {dups ? (
        <DupBody dups={dups} act={act} />
      ) : (
        <>
          <div className="l8-map" role="img" aria-label={`Carte des tailles de ${view.path}`}>
            {view.cells.map((cell, k) => (
              <Cell key={cell.row ?? "rest"} cell={cell} rows={view.rows} total={view.total} k={k} cursor={view.cursor} onMenu={onMenu} />
            ))}
          </div>
          <div ref={list} className="l8-ulist" role="list">
            {view.canGoUp && (
              <button type="button" tabIndex={-1} role="listitem" className="l8-urow" onClick={up}>
                <span>
                  <FolderIcon />
                  <span>..</span>
                </span>
                <span />
                <span />
                <span />
              </button>
            )}
            {view.rows.map((row, i) => (
              <div
                key={row.name}
                role="listitem"
                className={`l8-urow${row.dir ? "" : " is-file"}${i === view.cursor ? " is-cursor" : ""}`}
                onClick={row.dir ? () => enter(i) : undefined}
                onContextMenu={(e) => onMenu(e, i, row.name)}
              >
                <span>
                  {row.dir ? <FolderIcon /> : <FileIcon />}
                  <span title={`${row.name} : ${counted(row.files, "fichier", "fichiers")}`}>{row.name}</span>
                  <GoButton side={side} onOpen={() => open({ kind: "row", row: i }, false)} />
                </span>
                <span className="l8-bar">
                  <span style={{ width: `${biggest > 0 ? (row.size / biggest) * 100 : 0}%` }} />
                </span>
                <span className="is-num">{sizeFr(row.size)}</span>
                <span className="is-pct">{percent(row.share)}</span>
              </div>
            ))}
          </div>
          {notes.length > 0 && (
            <div className="l8-usage-notes" role="status">
              {notes.map((note) => (
                <span key={note}>{note}</span>
              ))}
            </div>
          )}
        </>
      )}
      {menu && <UsageMenu at={menu} side={side} onOpen={open} onClose={closeMenu} />}
    </section>
  );
}
