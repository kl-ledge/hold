import type { ConnectionView, ConnectionsView, RemoteKind } from "./snapshot";

/** Where a remote folder is, read from its path in a tab (`<sftp c1>/var/www`, decision 162). */
export interface RemotePlace {
  kind: RemoteKind;
  /** The connection (`c1`, `t1`). */
  id: string;
  /** The path on the server, `/` separated, starting with `/`. */
  path: string;
}

// (`ftps` is only typed: a tab path names `ftp`, as Rust reads it back)
const SCHEMES: Record<string, RemoteKind> = { sftp: "sftp", ftp: "ftp", s3: "s3" };

/**
 * The remote place of a tab's path, as Rust writes it.
 * @param path - The tab's path (`<sftp c1>/var/www`, `D:\Projets`).
 * @returns The place, or `null` for any other path (a disk, a UNC share, results).
 */
export function remotePlace(path: string): RemotePlace | null {
  const m = /^<([a-z0-9]+) ([ct]\d+)>(\/.*)$/.exec(path);
  const kind = m ? SCHEMES[m[1]!] : undefined;
  return m && kind ? { kind, id: m[2]!, path: m[3]! } : null;
}

/** The kind's name, as the drives' window shows it after a connection's name. */
export const KIND_NAMES: Record<RemoteKind, string> = { smb: "SMB", sftp: "SFTP", ftp: "FTP", s3: "S3" };

/**
 * The connections the drives' window and the sidebar list: those of a kind offered, in the order Rust gives
 * (without a folder first, then each folder's, depth first, decision 38), but an SMB share whose letter Windows
 * has: that one is a drive of LECTEURS only (spec l. 82, design-ux, PR 6).
 * @param connections - The snapshot's connections.
 * @param offered - The kinds offered (`offeredKinds`).
 * @returns The connections shown.
 */
export function shownConnections(connections: ConnectionsView, offered: readonly RemoteKind[]): ConnectionView[] {
  return connections.list.filter((c) => offered.includes(c.kind) && !c.inDrives);
}

/**
 * A connection's kind as its line shows it: « SMB · Z: » for an SMB share with a letter, « FTPS » for an FTP that
 * encrypts (design-ux, PR 6).
 * @param c - The connection.
 * @returns The kind's words.
 */
export function kindWords(c: ConnectionView): string {
  // (spec l.169, design-ux, PR 6: « FTPS » when it encrypts)
  const kind = c.ftps ? "FTPS" : KIND_NAMES[c.kind];
  return c.letter === null ? kind : `${kind} · ${c.letter}`;
}

/**
 * Whether connection `id` has a session that answers: « connectée » in the drives' window.
 * @param connections - The snapshot's connections.
 * @param id - The connection.
 * @returns `true` for a session open or slow.
 */
export function isConnected(connections: ConnectionsView, id: string): boolean {
  const s = connections.sessions.find((x) => x.id === id);
  return s !== undefined && (s.state.kind === "open" || s.state.kind === "slow");
}

/**
 * What the drives' window says of connection `id` at the right of its name: « connectée », or « connectée · anciens
 * réglages » when its open session keeps the settings it started with (spec, « Appliquer sur une connexion ouverte »).
 * @param connections - The snapshot's connections.
 * @param id - The connection.
 * @returns The words, or `null` when no session answers.
 */
export function liveWords(connections: ConnectionsView, id: string): string | null {
  if (!isConnected(connections, id)) return null;
  const old = connections.sessions.find((x) => x.id === id)?.oldSettings === true;
  return old ? "connectée · anciens réglages" : "connectée";
}

/**
 * Whether connection `id`'s session is lost: a coral dot on the pane's chip (« Connexion perdue »).
 * @param connections - The snapshot's connections.
 * @param id - The connection.
 * @returns `true` while Hold tries again, or waits for « Reconnecter ».
 */
export function isLost(connections: ConnectionsView, id: string): boolean {
  return connections.sessions.some((x) => x.id === id && x.state.kind === "lost");
}
