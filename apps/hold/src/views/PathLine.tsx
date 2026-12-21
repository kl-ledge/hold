import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { Action, TabView } from "../lib/snapshot";

/** The 14 px stroke icons of the path line. */
const ICONS = {
  back: <path d="M15 18l-6-6 6-6" />,
  forward: <path d="M9 18l6-6-6-6" />,
  parent: <path d="M12 19V5M5 12l7-7 7 7" />,
};

/**
 * A 26 px navigation button, greyed when it leads nowhere.
 * @param props - `label` (name and key), `icon`, `enabled`, `onClick`.
 * @returns The button.
 */
function NavButton({ label, icon, enabled, onClick }: { label: string; icon: keyof typeof ICONS; enabled: boolean; onClick: () => void }) {
  return (
    <button type="button" className="hold-nav" aria-label={label} title={label} disabled={!enabled} onClick={onClick}>
      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
        {ICONS[icon]}
      </svg>
    </button>
  );
}

/**
 * The pane's path line, 38 px, left to right: Précédent, Suivant, Parent, the drive's chip,
 * the path in Geist Mono with each segment a link to its folder (the last one in full ink) and
 * `*.*`, the free space, and the view switch (Détails, Icônes).
 * @param props - `tab` (the active tab's view), `act` (runs an action on the active pane).
 * @returns The path line.
 */
export function PathLine({ tab, act }: { tab: TabView; act: (action: Action) => void }) {
  const last = tab.crumbs.length - 1;
  return (
    <div className="hold-pathline">
      <div role="group" aria-label="Navigation" className="hold-navs">
        <NavButton label="Précédent (Alt ←)" icon="back" enabled={tab.canBack} onClick={() => act("back")} />
        <NavButton label="Suivant (Alt →)" icon="forward" enabled={tab.canForward} onClick={() => act("forward")} />
        <NavButton label="Dossier parent (Retour arrière)" icon="parent" enabled={tab.canParent} onClick={() => act("parent")} />
      </div>
      <span className="hold-chip">{tab.drive}</span>
      <span className="hold-crumbs">
        {tab.crumbs.map((c, n) => (
          <span key={c.path} className="hold-crumb-wrap">
            <button
              type="button"
              className={`hold-crumb${n === last ? " is-last" : ""}`}
              title={`Aller à ${c.path} · Ctrl L pour taper un chemin`}
              onClick={() => send("navigate", intents.navigate(tab.id, c.path))}
            >
              {c.name}
            </button>
            <span className="hold-crumb-sep">\</span>
          </span>
        ))}
        <span className="hold-crumb-sep">*.*</span>
      </span>
      {tab.free !== null && <span className="hold-free">{tab.free}</span>}
      <div role="group" aria-label="Affichage" className="hold-views">
        <button
          type="button"
          className="hold-view"
          aria-pressed={tab.view === "details"}
          aria-label="Vue détails (Ctrl F2)"
          title="Détails (Ctrl F2)"
          onClick={() => act("viewDetails")}
        >
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" strokeLinecap="round">
            <path d="M9 6h12M9 12h12M9 18h12" />
            <path d="M4 6h.01M4 12h.01M4 18h.01" strokeWidth="3" />
          </svg>
        </button>
        <button
          type="button"
          className="hold-view"
          aria-pressed={tab.view === "icons"}
          aria-label="Vue icônes (Ctrl F1)"
          title="Icônes (Ctrl F1)"
          onClick={() => act("viewIcons")}
        >
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" strokeLinejoin="round">
            <rect x="3" y="3" width="7" height="7" rx="1.5" />
            <rect x="14" y="3" width="7" height="7" rx="1.5" />
            <rect x="3" y="14" width="7" height="7" rx="1.5" />
            <rect x="14" y="14" width="7" height="7" rx="1.5" />
          </svg>
        </button>
      </div>
    </div>
  );
}
