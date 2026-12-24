import type { Action, FunctionKey } from "../lib/snapshot";
import { useMedia } from "../lib/useNarrow";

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

/** A label's short form, under 1080 px (spec 0.8.1 « La barre des touches F »): only F7's changes. */
const SHORT: Partial<Record<string, string>> = { newFolder: "Dossier" };

/** Under it the bar shows short labels (then, under 700 px, the keys alone: `hold.css`). */
const SHORTER = "(width < 1080px)";

/**
 * The function key bar at the bottom of the window: seven buttons in equal parts, each its key
 * in coral (the key in use, read from the key table) and its label. It is also the reminder of
 * the keys: a key that does not work is greyed (`aria-disabled`) and without effect; a click on
 * an active button does its key's action. A click never takes the keyboard from
 * the list. Under 1080 px a label is short (« F7 Dossier »), under 700 px the key alone; the tooltip then gives the
 * whole label, and the accessible name always does.
 * @param props - `keys`, the snapshot's `functionKeys`; `act` runs an action.
 * @returns The bar.
 */
export function FunctionBar({ keys, act }: { keys: readonly FunctionKey[]; act: (action: Action) => void }) {
  const short = useMedia(SHORTER);
  return (
    <div role="group" aria-label="Touches de fonction" className="hold-fkeys">
      {keys.map((k) => {
        const label = typeof k.action === "string" ? (LABELS[k.action] ?? "") : "";
        const whole = k.key !== null ? `${k.key} ${label}` : label;
        return (
          <button
            key={typeof k.action === "string" ? k.action : "tabGo"}
            type="button"
            className="hold-fkey"
            aria-disabled={k.enabled ? undefined : "true"}
            aria-label={whole}
            title={short ? whole : undefined}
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
            <span className="hold-fkey-label">{label}</span>
            {typeof k.action === "string" && SHORT[k.action] && (
              <span className="hold-fkey-short" aria-hidden="true">
                {SHORT[k.action]}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
