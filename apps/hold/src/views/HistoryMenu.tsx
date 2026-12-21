import { useEffect, useRef } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { HistoryPlace, TabView } from "../lib/snapshot";

/** A folder, as the favourites menu draws a favourite. */
const FOLDER = "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";

/**
 * The history popup of a pane, under its path line (Alt ↓), in the favourites menu's style:
 * « HISTORIQUE », then the tab's last 20 distinct folders, the most recent at the top, each with
 * its name and its path; the open folder has a check, and the keyboard starts on it. ↑ ↓ move,
 * Entrée or a click goes there (the tab's history moves as Alt ← or Alt → would; a locked tab
 * opens it in a new tab); Échap, the key that opens it or a click elsewhere closes it.
 * @param props - `tab` (the pane's active tab and its history), `name` (« Volet gauche », « Volet
 * droit »), `closes` (whether a key is the popup's own, Alt ↓ by default), `onClose`.
 * @returns The popup.
 */
export function HistoryMenu({
  tab,
  name,
  closes = (event) => event.altKey && !event.ctrlKey && event.key === "ArrowDown",
  onClose,
}: {
  tab: TabView;
  name: string;
  closes?: ((event: KeyboardEvent) => boolean) | undefined;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    (items.find((i) => i.getAttribute("aria-current") === "true") ?? items[0])?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const go = (place: HistoryPlace) => {
    if (place.step !== 0) send("history_go", intents.historyGo(tab.id, place.step));
    onClose();
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    event.preventDefault();
    if (closes(event.nativeEvent)) return onClose();
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    switch (event.key) {
      case "Escape":
        return onClose();
      case "ArrowDown":
        return items[(at + 1) % items.length]?.focus();
      case "ArrowUp":
        return items[(at + items.length - 1) % items.length]?.focus();
      case "Enter": {
        const place = tab.history[at];
        if (place) go(place);
        return;
      }
    }
  };
  return (
    <div ref={ref} role="menu" aria-label={`Historique, ${name}`} className="hold-menu hold-history" onKeyDown={onKeyDown}>
      <div className="hold-menu-title">HISTORIQUE</div>
      {tab.history.map((place) => {
        const here = place.step === 0;
        return (
          <button
            key={place.step}
            type="button"
            role="menuitem"
            tabIndex={-1}
            className="hold-menu-item hold-fav"
            title={place.path}
            aria-current={here ? "true" : undefined}
            onClick={() => go(place)}
          >
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" className="hold-fav-icon">
              <path d={FOLDER} />
            </svg>
            <span className="hold-history-name">{place.name}</span>
            <span className="hold-history-path">{place.path}</span>
            {here && (
              <svg role="img" aria-label="Dossier ouvert" width="14" height="14" viewBox="0 0 24 24" className="hold-fav-check">
                <path d="M5 12.5l4.5 4.5L19 7.5" />
              </svg>
            )}
          </button>
        );
      })}
    </div>
  );
}
