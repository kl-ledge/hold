// Connection folders as Rust writes them: paths, `/` separated (`Travail/Prod`).

/** A folder's own name: `Travail/Prod` → `Prod`. */
export const folderName = (path: string): string => path.slice(path.lastIndexOf("/") + 1);

/** The folder a folder is in, or `null` for one at the root: `Travail/Prod` → `Travail`. */
export const parentOf = (path: string): string | null => {
  const at = path.lastIndexOf("/");
  return at < 0 ? null : path.slice(0, at);
};

/** A path as a person reads it: `Travail / Prod`. */
export const shownPath = (path: string): string => path.replaceAll("/", " / ");

/** A path as typed (`Travail / Prod /`) as it is sent: no space around `/`, no empty name; `null`: no folder. */
export const cleanPath = (typed: string): string | null =>
  typed
    .split("/")
    .map((name) => name.trim())
    .filter(Boolean)
    .join("/") || null;

/**
 * A path in the spelling of the folders known, whatever its case, as Rust keeps it: `travail/Neuf` is `Travail/Neuf`.
 * @param path - A clean path.
 * @param folders - Rust's folders: every parent is in the list.
 * @returns Each of its parents, and itself, spelled as known; an unknown name as typed.
 */
export const spelledPath = (path: string, folders: readonly string[]): string =>
  path.split("/").reduce((kept, name) => {
    const wanted = kept ? `${kept}/${name}` : name;
    return folders.find((f) => f.toLowerCase() === wanted.toLowerCase()) ?? wanted;
  }, "");

/** Whether `path` is `folder` or inside it. */
export const isWithin = (path: string, folder: string): boolean => path === folder || path.startsWith(`${folder}/`);

/** The connections listed together: a folder's (`path`), or those without one (`null`). */
export interface FolderBlock<C> {
  path: string | null;
  rows: C[];
}

/**
 * The blocks of a list of connections shown folder by folder (spec « La liste des connexions »): those without a
 * folder first, only with rows; then one block for each folder that holds connections, and for each empty one
 * without a subfolder.
 * @param list - The connections.
 * @param folders - The folders, a parent before its children (Rust's `connections.groups`).
 * @returns The blocks, in `folders`' order.
 */
export function blocksOf<C extends { group: string | null }>(list: readonly C[], folders: readonly string[]): FolderBlock<C>[] {
  const root = list.filter((c) => c.group === null);
  const blocks: FolderBlock<C>[] = root.length ? [{ path: null, rows: root }] : [];
  for (const path of folders) {
    const rows = list.filter((c) => c.group === path);
    if (rows.length || !folders.some((f) => parentOf(f) === path)) blocks.push({ path, rows });
  }
  return blocks;
}

/**
 * The rank of a connection dropped in a folder, among all its connections: those a filter hides count too.
 * @param list - The connections, without the one dropped.
 * @param folder - The folder (`null`: those without one).
 * @param before - The connection it is dropped on; `null`: at the end.
 * @returns The rank.
 */
export function dropIndex<C extends { id: string; group: string | null }>(list: readonly C[], folder: string | null, before: string | null): number {
  const rows = list.filter((c) => c.group === folder);
  const at = rows.findIndex((c) => c.id === before);
  return at < 0 ? rows.length : at;
}

/** Whether the folder `path` can go into `into` (`null`: the root): not itself, nor one it holds, nor where it is. */
export const canDrop = (path: string, into: string | null): boolean => into !== parentOf(path) && (into === null || !isWithin(into, path));

/** `path` once the folder `from` is `to` (`null`: the root): itself when it is not inside `from`. */
export function rebased(path: string, from: string, to: string | null): string {
  if (!isWithin(path, from)) return path;
  const inside = path.slice(from.length);
  return to === null ? inside.slice(1) : to + inside;
}
