import { KIND_NAMES } from "../lib/remote";
import { KIND_ICONS } from "./DrivesMenu";
import { useCallback, useState } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { Action, PaneView, TabId } from "../lib/snapshot";
import { TabMenu } from "./TabMenu";

/** A search's results tab is titled so (a folder's name never has « : »). */
const RESULTS_TITLE = "Recherche : ";

/**
 * A tab of search results: the open one says so by its `results`; the others have only their
 * title, which Rust writes « Recherche : … » (a folder's name cannot hold « : »).
 * @param pane - The pane.
 * @param n - The tab's index.
 * @returns The tab shows a search's results.
 */
function isResults(pane: PaneView, n: number): boolean {
  return n === pane.activeTab ? pane.tab.results !== null : pane.tabs[n]!.title.startsWith(RESULTS_TITLE);
}

/**
 * The pane's tab bar, « A · Pastilles » (`docs/mockups/lot-1/Onglets.dc.html`): pills on the
 * pane's colour, the active one filled, the others in secondary ink, no coral; a padlock
 * before a locked tab's title; a cross on the active or hovered tab, never on a locked one
 * nor on the only tab of the only pane;
 * « + » opens a new tab. A search's results tab has a magnifier before its title (lot 5). A middle click closes a tab, a right click opens its menu.
 * @param props - `pane` (its tabs), `twoPanes` (two panes shown: closing its only tab closes the pane), `act` (runs an action).
 * @returns The tab bar.
 */
export function TabBar({ pane, twoPanes = false, act }: { pane: PaneView; twoPanes?: boolean; act: (action: Action) => void }) {
  const only = pane.tabs.length === 1 && !twoPanes;
  const [menu, setMenu] = useState<{ id: TabId; left: number } | null>(null);
  const close = useCallback(() => setMenu(null), []);
  const menuTab = menu && pane.tabs.find((t) => t.id === menu.id);
  return (
    <>
      <div role="tablist" aria-label="Onglets" className="hold-tabbar">
        {pane.tabs.map((t, n) => (
          <button
            key={t.id}
            type="button"
            role="tab"
            aria-selected={n === pane.activeTab}
            className={`hold-tab${n === pane.activeTab ? " is-active" : ""}`}
            data-tab={t.id}
            title={t.title}
            onClick={() => send("tab_select", intents.tabSelect(t.id))}
            onAuxClick={(e) => {
              if (e.button === 1) send("tab_close", intents.tabClose(t.id));
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              setMenu({ id: t.id, left: e.currentTarget.offsetLeft + 4 });
            }}
          >
            {t.locked && (
              <svg role="img" aria-label="Verrouillé" width="12" height="12" viewBox="0 0 24 24" className="hold-tab-lock">
                <rect x="5" y="11" width="14" height="10" rx="2" />
                <path d="M8 11V7a4 4 0 0 1 8 0v4" />
              </svg>
            )}
            {t.kind !== null && (
              <svg role="img" aria-label={KIND_NAMES[t.kind]} width="12" height="12" viewBox="0 0 24 24" className="hold-tab-kind">
                {KIND_ICONS[t.kind]}
              </svg>
            )}
            {isResults(pane, n) && (
              <svg role="img" aria-label="Résultats de recherche" width="12" height="12" viewBox="0 0 24 24" className="hold-tab-search">
                <circle cx="11" cy="11" r="7" />
                <path d="M20 20l-3.5-3.5" />
              </svg>
            )}
            <span className="hold-ellipsis">{t.title}</span>
            {!t.locked && !only && (
              <span
                role="button"
                aria-label="Fermer l'onglet"
                title="Fermer l'onglet"
                className="hold-tab-close"
                onClick={(e) => {
                  e.stopPropagation();
                  send("tab_close", intents.tabClose(t.id));
                }}
              >
                <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
                  <path d="M1 1l8 8M9 1L1 9" />
                </svg>
              </span>
            )}
          </button>
        ))}
        <button type="button" className="hold-tab-new" aria-label="Nouvel onglet" title="Nouvel onglet" onClick={() => act("tabNew")}>
          +
        </button>
      </div>
      {menu && menuTab && <TabMenu tab={menuTab} only={only} left={menu.left} onClose={close} />}
    </>
  );
}
