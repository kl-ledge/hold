import { Fragment, useEffect, useRef, useState } from "react";
import { intents } from "../lib/ipc";
import { KIND_NAMES, liveWords, remotePlace, shownConnections } from "../lib/remote";
import { send } from "../lib/send";
import { ConnectionDeleteDialog } from "./ConnectionDeleteDialog";
import type { ConnectionView, ConnectionsGo, ConnectionsView, DriveView, RemoteKind, TabId } from "../lib/snapshot";

/**
 * The digit 1 to 9 of a key, by its place, as the rest of Hold reads them (`lib/keyboard.ts`): AZERTY's top row
 * gives & é " without Shift; the keypad's, with Verr Num.
 * @param event - The key.
 * @returns The digit, or `null`.
 */
function digitOf(event: { code: string; key: string }): number | null {
  const d = /^(Digit|Numpad)([1-9])$/.exec(event.code);
  if (d === null || (d[1] === "Numpad" && event.key !== d[2])) return null;
  return Number(d[2]);
}

/**
 * A drive's name cut before its letter: « work (\\srvfichier1) » and « (W:) ». The label alone
 * is cut with an ellipsis when it is too long, so that the letter always shows.
 * @param name - `Système (C:)`, as Rust names the drive.
 * @returns The label and the letter in brackets (`""` for a name without one).
 */
export function splitDriveName(name: string): { label: string; letter: string } {
  const m = /^(.*?)\s*(\([A-Za-z]:\))$/.exec(name);
  return m ? { label: m[1]!, letter: m[2]! } : { label: name, letter: "" };
}

/** The 16 px icons of the drives: a disk, a USB key, a network drive, a terminal prompt for Linux. */
const ICONS = {
  disk: (
    <>
      <rect x="3" y="7" width="18" height="10" rx="2" />
      <path d="M7 12h.01M11 12h6" />
    </>
  ),
  usb: (
    <>
      <rect x="7" y="9" width="10" height="12" rx="2" />
      <path d="M9 9V4h6v5M11 6.5h.01M13 6.5h.01" />
    </>
  ),
  net: (
    <>
      <rect x="3" y="4" width="18" height="9" rx="2" />
      <path d="M7 8.5h.01M12 13v4M4 20h16M12 17v3" />
    </>
  ),
  wsl: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M7 9l3 3-3 3M12.5 15H17" />
    </>
  ),
};

/** The 16 px icons of the remote kinds, at the mockup's stroke: SMB the network drive's, SFTP a terminal prompt, FTP a globe, S3 a bucket. */
export const KIND_ICONS: Record<RemoteKind, React.ReactNode> = {
  smb: ICONS.net,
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

export const NO_CONNECTIONS: ConnectionsView = { list: [], groups: [], sessions: [], trial: null };

/**
 * The drives popup, under the drive's chip of the path line (Alt F1, Alt F2, or a click on the
 * chip): « LECTEURS », then a row per drive with the letter that picks it, its icon, its name
 * with its letter, a gauge and « 612,0 Go libres sur 1,8 To »; last, « Linux (WSL) », without a
 * letter nor a gauge, when Windows has a distribution. The pane's drive has a check,
 * and the keyboard starts on it. A letter, or ↑ ↓ and Entrée, opens a drive's root in the
 * pane (a locked tab opens it in a new tab); Échap or a click elsewhere closes the popup.
 * Sources distantes (PR 4): after a line, « CONNEXIONS » lists the saved connections of a kind
 * offered, 340 px wide, each with the digit that picks it (1 to 9), its kind's icon, its name, the
 * kind (« SFTP »), « connectée » while its session answers, a check for the pane's connection,
 * and its address in Geist Mono. A digit, a click or Entrée opens it in the pane, at its start
 * folder. Without a connection shown, the popup is the one of lot 1.
 * With Paramètres › Connexions (`manage`, PR 5), the last two lines, out of the scrolling,
 * « Nouvelle connexion… » (N) and « Gérer les connexions… » (G) open Paramètres on Connexions,
 * on a new connection or on the list, even without a connection; F4 opens the connection under
 * the cursor there. A drive whose letter is N or G keeps its letter: the line's letter is then not
 * underlined, and the line is chosen by ↑ ↓ and Entrée, or a click (design-ux, PR 5).
 * @param props - `drives`, `current` (the pane's drive, `D:`), `tab` (the pane's active tab,
 * where a drive opens), `path` (its path: a remote one names its connection), `connections`,
 * `offered` (the kinds offered), `manage` (Paramètres › Connexions exists), `pane` (« Volet
 * gauche », « Volet droit »), `left` (its place in the pane, in pixels), `onClose`.
 * @returns The popup.
 */
export function DrivesMenu({
  drives,
  current,
  tab,
  path = "",
  connections = NO_CONNECTIONS,
  offered = [],
  manage = false,
  pane,
  left,
  onClose,
}: {
  drives: DriveView[];
  current: string;
  tab: TabId;
  path?: string;
  connections?: ConnectionsView;
  offered?: readonly RemoteKind[];
  manage?: boolean;
  pane: string;
  left: number;
  onClose: () => void;
}) {
  const shown = shownConnections(connections, offered);
  const here = remotePlace(path)?.id ?? null;
  const ref = useRef<HTMLDivElement>(null);
  // « / » and what is typed after it: the cursor goes to the first connection whose name starts so
  const [typed, setTyped] = useState<string | null>(null);
  // Suppr: Rust's question for a connection, while its window is open
  const [asking, setAsking] = useState<{ id: string; question: string; forget: string | null } | null>(null);
  // where the keyboard goes once a connection removed has left the list
  const after = useRef<{ id: string; index: number } | null>(null);
  const letterOf = (d: DriveView) => d.root.slice(0, 2).toUpperCase();
  const isCurrent = (d: DriveView) =>
    here === null && (d.kind === "wsl" ? /^\\\\wsl(\.localhost|\$)(\\|$)/i.test(current) : letterOf(d) === current.toUpperCase());
  const items = () => [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
  const rows = () => [...(ref.current?.querySelectorAll<HTMLElement>(".hold-connection") ?? [])];
  useEffect(() => {
    const all = items();
    (all.find((i) => i.getAttribute("aria-current") === "true") ?? all[0])?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  // a connection removed: the next one has the keyboard, the previous one if it was the last, the last drive if none is left
  const ids = shown.map((c) => c.id).join(" ");
  useEffect(() => {
    const gone = after.current;
    if (!gone || shown.some((c) => c.id === gone.id)) return;
    after.current = null;
    const left = rows();
    const drivesShown = items().filter((i) => i.classList.contains("hold-drive") && !i.classList.contains("hold-connection"));
    (left[Math.min(gone.index, left.length - 1)] ?? drivesShown[drivesShown.length - 1])?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids]);
  const open = (d: DriveView) => {
    send("drive_open", intents.driveOpen(tab, d.root));
    onClose();
  };
  const connect = (c: ConnectionView) => {
    send("connection_open", intents.connectionOpen(tab, c.id));
    onClose();
  };
  // N, G, F4: Paramètres opens on Connexions, and the popup closes
  const manageAt = (to: ConnectionsGo) => {
    send("settings_go_connections", intents.settingsGoConnections(to));
    onClose();
  };
  const ask = async (c: ConnectionView) => {
    const [question, forget] = await Promise.all([intents.connectionDeleteQuestion(c.id), intents.connectionDeleteForget(c.id)]);
    if (question !== null) setAsking({ id: c.id, question, forget });
  };
  const answered = (remove: boolean, forget = false) => {
    const asked = asking;
    setAsking(null);
    const row = rows().find((r) => r.dataset.connection === asked?.id);
    if (!asked || !remove) {
      row?.focus();
      return;
    }
    after.current = { id: asked.id, index: rows().indexOf(row as HTMLElement) };
    send("connection_delete", intents.connectionDelete(asked.id, forget));
  };
  // what is typed after « / »: the cursor on the first connection, in the order shown, whose name starts so
  const search = (text: string) => {
    setTyped(text);
    const hit = shown.findIndex((c) => folded(c.name).startsWith(folded(text)));
    if (hit >= 0) rows()[hit]?.focus();
  };
  const hit = typed === null ? null : shown.find((c) => folded(c.name).startsWith(folded(typed)));
  const focusedConnection = () => shown.find((c) => c.id === (document.activeElement as HTMLElement | null)?.dataset.connection);
  const onKeyDown = (event: React.KeyboardEvent) => {
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLElement);
    const plain = !event.ctrlKey && !event.altKey && !event.metaKey;
    if (typed !== null && plain && event.key.length === 1 && event.key !== " ") search(typed + event.key);
    else if (typed !== null && event.key === "Backspace") search(typed.slice(0, -1));
    else if (typed !== null && event.key === "Escape") setTyped(null);
    else if (event.key === "Escape") onClose();
    else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      setTyped(null);
      all[event.key === "ArrowDown" ? (at + 1) % all.length : (at + all.length - 1) % all.length]?.focus();
    } else if (event.key === "Enter" || event.key === " ") return;
    else if (event.key === "/" && shown.length > 0) setTyped("");
    else if (event.key === "Delete" && plain) {
      const c = focusedConnection();
      if (!c) return;
      // (a question Rust could not give leaves the window as it is)
      ask(c).catch(() => undefined);
    } else if (event.key === "F4" && plain && manage) {
      const c = focusedConnection();
      if (!c) return;
      manageAt({ kind: "connection", id: c.id });
    } else if (/^[a-z]$/i.test(event.key) && plain) {
      const d = drives.find((x) => x.root[0]?.toUpperCase() === event.key.toUpperCase());
      const key = event.key.toUpperCase();
      if (d) open(d);
      else if (manage && key === "N") manageAt({ kind: "new" });
      else if (manage && key === "G") manageAt({ kind: "list" });
    } else if (digitOf(event) !== null && plain) {
      const c = shown[(digitOf(event) as number) - 1];
      if (c) connect(c);
    } else if (event.key !== "Tab") return;
    event.preventDefault();
  };
  // the connections, each group under its title (decision 38: those without a group first, without a title)
  let group: string | null = null;
  const wide = shown.length > 0 || manage;
  // a drive's letter wins over N and G (design-ux, PR 5): the line then promises no key
  const hasDrive = (letter: string) => drives.some((d) => d.root[0]?.toUpperCase() === letter);
  const keyed = (letter: string, rest: string) =>
    hasDrive(letter) ? (
      <span>{letter + rest}</span>
    ) : (
      <span>
        <u>{letter}</u>
        {rest}
      </span>
    );
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={shown.length > 0 ? `Lecteurs et connexions, ${pane}` : `Lecteurs, ${pane}`}
      className={`hold-menu hold-drives${wide ? " has-connections" : ""}`}
      style={{ left: `${left}px` }}
      onKeyDown={onKeyDown}
    >
      <div className="hold-drives-scroll">
        <div className="hold-drives-part">
          <div className="hold-menu-title">LECTEURS</div>
          {drives.map((d) => {
            const { label, letter } = splitDriveName(d.name);
            const here = isCurrent(d);
            return (
              <button
                key={d.root}
                type="button"
                role="menuitem"
                className={`hold-drive${here ? " is-current" : ""}`}
                aria-current={here ? "true" : undefined}
                onClick={() => open(d)}
              >
                <span aria-hidden="true" className={`hold-drive-key${d.kind === "wsl" ? " is-none" : ""}`}>
                  {d.kind === "wsl" ? "" : d.root[0]?.toUpperCase()}
                </span>
                <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="hold-drive-icon">
                  {ICONS[d.kind]}
                </svg>
                <span className="hold-drive-text">
                  <span className="hold-drive-line">
                    <span className="hold-drive-name">
                      <span className="hold-drive-label">{label}</span>
                      {letter && <span className="hold-drive-letter">{`\u00a0${letter}`}</span>}
                    </span>
                    {here && (
                      <svg role="img" aria-label="Lecteur du volet" width="14" height="14" viewBox="0 0 24 24" className="hold-drive-check">
                        <path d="M5 12.5l4.5 4.5L19 7.5" />
                      </svg>
                    )}
                  </span>
                  <span className="hold-drive-space">
                    {d.kind !== "wsl" && (
                      <span className="hold-gauge">
                        <span style={{ width: `${Math.round(Math.min(1, Math.max(0, d.used)) * 100)}%` }} />
                      </span>
                    )}
                    <span className="hold-drive-free">{d.kind === "wsl" ? d.root : (d.free ?? "")}</span>
                  </span>
                </span>
              </button>
            );
          })}
        </div>
        {shown.length > 0 && (
          <>
            <div className="hold-menu-sep" />
            <div className="hold-drives-part">
              <div className="hold-menu-title">
                CONNEXIONS
                {typed !== null && (
                  <>
                    <span className={`hold-connection-typed${hit ? "" : " is-miss"}`}>{`/${typed}`}</span>
                    {!hit && <span className="hold-connection-miss">aucune</span>}
                  </>
                )}
              </div>
              {shown.map((c, n) => {
                const mine = c.id === here;
                const title = c.group !== group && c.group !== null ? c.group : null;
                group = c.group;
                const found = hit?.id === c.id && typed ? typed.length : 0;
                return (
                  <Fragment key={c.id}>
                    {title !== null && (
                      <div className="hold-connection-group" title={title}>
                        {title}
                      </div>
                    )}
                    <button
                      type="button"
                      role="menuitem"
                      data-connection={c.id}
                      className={`hold-drive hold-connection${mine ? " is-current" : ""}`}
                      aria-current={mine ? "true" : undefined}
                      title={`${c.name} · ${c.address}`}
                      onClick={() => connect(c)}
                    >
                      <span aria-hidden="true" className={`hold-drive-key${n < 9 ? "" : " is-none"}`}>
                        {n < 9 ? String(n + 1) : ""}
                      </span>
                      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="hold-drive-icon">
                        {KIND_ICONS[c.kind]}
                      </svg>
                      <span className="hold-drive-text hold-connection-text">
                        <span className="hold-drive-line">
                          <span className="hold-drive-name">
                            <span className="hold-drive-label">
                              {found > 0 && <b className="hold-connection-found">{c.name.slice(0, found)}</b>}
                              {c.name.slice(found)}
                            </span>
                          </span>
                          <span className="hold-connection-kind">{KIND_NAMES[c.kind]}</span>
                          <span className="hold-connection-gap" />
                          {liveWords(connections, c.id) !== null && <span className="hold-connection-live">{liveWords(connections, c.id)}</span>}
                          {mine && (
                            <svg role="img" aria-label="Connexion du volet" width="14" height="14" viewBox="0 0 24 24" className="hold-drive-check">
                              <path d="M5 12.5l4.5 4.5L19 7.5" />
                            </svg>
                          )}
                        </span>
                        <span className="hold-connection-address">{c.address}</span>
                      </span>
                    </button>
                  </Fragment>
                );
              })}
            </div>
          </>
        )}
      </div>
      {manage && (
        <>
          <div className="hold-menu-sep" />
          <button type="button" role="menuitem" className="hold-drives-act" onClick={() => manageAt({ kind: "new" })}>
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <path d="M12 5v14M5 12h14" />
            </svg>
            {keyed("N", "ouvelle connexion…")}
          </button>
          <button type="button" role="menuitem" className="hold-drives-act" onClick={() => manageAt({ kind: "list" })}>
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <circle cx="12" cy="12" r="3" />
              <path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1" />
            </svg>
            {keyed("G", "érer les connexions…")}
          </button>
        </>
      )}
      {asking && (
        <ConnectionDeleteDialog
          question={asking.question}
          forget={asking.forget}
          onCancel={() => answered(false)}
          onDelete={(forget) => answered(true, forget)}
        />
      )}
    </div>
  );
}

/**
 * A name as « / » compares it: without case nor accents.
 * @param text - `Écritures`.
 * @returns `ecritures`.
 */
function folded(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}
