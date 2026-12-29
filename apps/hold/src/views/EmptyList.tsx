import type { TabView } from "../lib/snapshot";

/**
 * What a list without a row says: « Ce dossier est vide. », or in a flat view (Ctrl B), once read, « Aucun fichier » and
 * which folders hold none; nothing while it reads.
 * @param props - `tab`, the active tab's view.
 * @returns The sentence, or nothing.
 */
export function EmptyList({ tab }: { tab: Pick<TabView, "empty" | "flat"> }) {
  if (tab.flat) {
    return tab.flat.empty ? (
      <p className="hold-flat-empty">
        <b>{tab.flat.empty.title}</b>
        {tab.flat.empty.text}
      </p>
    ) : null;
  }
  return tab.empty ? <div className="hold-empty">Ce dossier est vide.</div> : null;
}
