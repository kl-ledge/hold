import type { Action, FunctionKey } from "../lib/snapshot";

/** The labels of the bar's actions (the spec's « Libellés »). */
const LABELS: Partial<Record<string, string>> = {
  view: "Voir",
  edit: "Modifier",
  copyToOther: "Copier",
  moveToOther: "Déplacer",
  newFolder: "Nouveau dossier",
  delete: "Supprimer",
  quit: "Quitter",
};

/**
 * The function key bar at the bottom of the window: seven buttons in equal parts, each its key
 * in coral (the key in use, read from the key table) and its label. It is also the reminder of
 * the keys: F3 to F8 show from lot 2, greyed (`aria-disabled`) and without effect until their
 * lot; a click on an active button does its key's action. A click never takes the keyboard from
 * the list.
 * @param props - `keys`, the snapshot's `functionKeys`; `act` runs an action.
 * @returns The bar.
 */
export function FunctionBar({ keys, act }: { keys: readonly FunctionKey[]; act: (action: Action) => void }) {
  return (
    <div role="group" aria-label="Touches de fonction" className="hold-fkeys">
      {keys.map((k) => (
        <button
          key={typeof k.action === "string" ? k.action : "tabGo"}
          type="button"
          className="hold-fkey"
          aria-disabled={k.enabled ? undefined : "true"}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => {
            if (k.enabled) act(k.action);
          }}
        >
          {k.key !== null && (
            <>
              <span className="hold-fkey-key">{k.key}</span>{" "}
            </>
          )}
          {typeof k.action === "string" ? (LABELS[k.action] ?? "") : ""}
        </button>
      ))}
    </div>
  );
}
