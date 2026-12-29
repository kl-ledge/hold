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
