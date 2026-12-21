import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { Action, PaneView } from "../lib/snapshot";

/**
 * The pane's tab bar, the « classique » style of the mockup: the active tab on the pane's
 * colour with the coral line on top, the others in secondary ink; a padlock before a locked
 * tab's title; « + » opens a new tab.
 * @param props - `pane` (its tabs), `active` (the pane is the active one), `act` (runs an action).
 * @returns The tab bar.
 */
export function TabBar({ pane, active, act }: { pane: PaneView; active: boolean; act: (action: Action) => void }) {
  return (
    <div role="tablist" aria-label="Onglets" className="hold-tabbar">
      {pane.tabs.map((t, n) => (
        <button
          key={t.id}
          type="button"
          role="tab"
          aria-selected={n === pane.activeTab}
          className={`hold-tab${n === pane.activeTab ? (active ? " is-active" : " is-shown") : ""}`}
          title={t.title}
          onClick={() => send("tab_select", intents.tabSelect(t.id))}
        >
          {t.locked && (
            <svg role="img" aria-label="Verrouillé" width="12" height="12" viewBox="0 0 24 24" className="hold-tab-lock">
              <rect x="5" y="11" width="14" height="10" rx="2" />
              <path d="M8 11V7a4 4 0 0 1 8 0v4" />
            </svg>
          )}
          <span className="hold-ellipsis">{t.title}</span>
        </button>
      ))}
      <button type="button" className="hold-tab-new" aria-label="Nouvel onglet (Ctrl T)" title="Nouvel onglet (Ctrl T)" onClick={() => act("tabNew")}>
        +
      </button>
    </div>
  );
}
