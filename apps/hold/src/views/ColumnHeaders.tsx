import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { SortKey, TabView } from "../lib/snapshot";

const COLUMNS: { key: SortKey; name: string; align: "left" | "right" }[] = [
  { key: "name", name: "Nom", align: "left" },
  { key: "ext", name: "Ext.", align: "left" },
  { key: "size", name: "Taille", align: "right" },
  { key: "modified", name: "Modifié", align: "left" },
];
/** A search's results tab: « Dossier » after the name (lot 5). */
const RESULTS_COLUMNS = [COLUMNS[0]!, { key: "folder" as const, name: "Dossier", align: "left" as const }, ...COLUMNS.slice(1)];

/**
 * The column headers of Détails: Nom, Ext., Taille, Modifié; in a search's results tab, Dossier
 * after Nom. A click sorts by that column, a
 * second click the other way; the sorted column is in full ink with ↑ or ↓ after its name.
 * @param props - `tab`, the active tab's view.
 * @returns The headers.
 */
export function ColumnHeaders({ tab }: { tab: TabView }) {
  return (
    <div className="hold-columns">
      {(tab.results ? RESULTS_COLUMNS : COLUMNS).map((c) => {
        const sorted = tab.sort.key === c.key;
        return (
          <button
            key={c.key}
            type="button"
            className={`hold-column${sorted ? " is-sorted" : ""}`}
            style={{ textAlign: c.align }}
            onClick={() => send("sort_by", intents.sortBy(tab.id, c.key))}
          >
            {sorted ? `${c.name} ${tab.sort.dir === "asc" ? "↑" : "↓"}` : c.name}
          </button>
        );
      })}
    </div>
  );
}
