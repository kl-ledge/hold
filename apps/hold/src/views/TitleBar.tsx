import { getCurrentWindow } from "@tauri-apps/api/window";
import { intents } from "../lib/ipc";
import type { Ref } from "react";
import type { AgentsView, Indicator, SearchView, UpdateView } from "../lib/snapshot";
import { AgentsIndicator } from "./AgentsIndicator";
import { CopiesIndicator } from "./CopiesIndicator";
import { GEAR } from "../settings/gear";
import { Logo } from "./Logo";
import { SearchField, type SearchFieldHandle } from "./SearchField";

/**
 * Runs a window call without waiting; a failure is logged.
 * @param name - The call, for the log.
 * @param call - Its pending result.
 */
function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}

/**
 * Hold's own update in the title bar (ADR 0006, mockup `docs/mockups/lot-1/MiseAJour.dc.html`):
 * « Mise à jour prête · 0.2.0 » once it is downloaded, a click installs it; « Installation de
 * 0.2.0… » while Hold closes to install. Only the version under 800 px (`hold.css`). Nothing in any
 * other state.
 * @param props - `update`, where the update stands.
 * @returns The pill, or nothing.
 */
function UpdatePill({ update }: { update: UpdateView }) {
  if (update.state === "installing") {
    return (
      <span className="hold-update hold-update-installing">
        {/* (one box, or the pill's gap would be added to the space) */}
        <span>
          <span className="hold-update-words">Installation de </span>
          {update.version}…
        </span>
      </span>
    );
  }
  if (update.state !== "ready") return null;
  return (
    <button
      type="button"
      className="hold-update hold-update-ready"
      aria-label={`Mise à jour prête · ${update.version}`}
      title={`Installer Hold ${update.version} : Hold se ferme, s'installe et se rouvre`}
      onClick={() => send("installUpdate", intents.installUpdate())}
    >
      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
        <path d="M12 4v11M7 10l5 5 5-5M5 20h14" />
      </svg>
      <span>
        <span className="hold-update-words">Mise à jour prête · </span>
        {update.version}
      </span>
    </button>
  );
}

/**
 * The 40 px title bar Hold draws: Hold's coral mark and « Fichiers » on the left, Ctrl F's field
 * (lot 5) in the middle of the window, and on the right the update's pill when there is one, the
 * copies' indicator while the copies window is tucked away, the agents' once one came, then « Barre latérale » (Ctrl Maj B),
 * « Deux volets » (Ctrl F11), the
 * gear of Paramètres (Ctrl ,, lot 6, mockup `canvas/Main.dc.html`), Réduire, Agrandir and Fermer.
 * The active folder's path is not here: each pane's path line has it (the owner's choice,
 * 2026-12-24). The grips (all that is neither the field nor a button) drag the window and
 * maximise it on a double click; their children let the press through to them.
 * @param props - `update`, where Hold's own update stands;
 * `split`, two panes shown; `onSplit`, shows or hides the second pane; `onSettings`, opens
 * Paramètres (or brings it to the front); `indicator`, the copies'
 * indicator or `null`; `agents`, the agents' or `null`; `agentsOpen`, their panel shows; `onAgents`,
 * opens or closes it; `search`, « Rechercher partout » or `null`; `indexTip`, its tooltip;
 * `searchRef`, its handle (Ctrl F); `sidebar`, the sidebar's button: drawn (`shown`), on which side, and what a click does.
 * @returns The title bar.
 */
export function TitleBar({
  update,
  split,
  onSplit,
  onSettings = () => {},
  indicator = null,
  agents = null,
  agentsOpen = false,
  onAgents = () => {},
  search = null,
  indexTip = "",
  searchRef,
  sidebar = null,
}: {
  update: UpdateView;
  split: boolean;
  onSplit: () => void;
  onSettings?: () => void;
  indicator?: Indicator | null;
  agents?: AgentsView | null;
  agentsOpen?: boolean;
  onAgents?: () => void;
  search?: SearchView | null;
  indexTip?: string;
  searchRef?: Ref<SearchFieldHandle>;
  sidebar?: { shown: boolean; right: boolean; onToggle: () => void } | null;
}) {
  const win = getCurrentWindow();
  return (
    <header className="hold-titlebar">
      <div className="hold-titlebar-grip" data-tauri-drag-region>
        <Logo size={16} className="hold-titlebar-icon" />
        <span className="hold-titlebar-name">Fichiers</span>
      </div>
      <div className="hold-titlebar-grip" data-tauri-drag-region>
        <SearchField ref={searchRef} view={search} tip={indexTip} />
      </div>
      <div className="hold-titlebar-end">
        <div className="hold-titlebar-grip" data-tauri-drag-region />
        <UpdatePill update={update} />
        {indicator && <CopiesIndicator indicator={indicator} />}
        {agents && <AgentsIndicator view={agents} open={agentsOpen} onToggle={onAgents} />}
        {sidebar && (
          <button
            type="button"
            className="hold-titlebtn"
            aria-label="Barre latérale"
            title="Barre latérale"
            aria-pressed={sidebar.shown}
            data-side-toggle
            onClick={sidebar.onToggle}
          >
            <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
              <rect x="3" y="4" width="18" height="16" rx="2" />
              <path d={`M${sidebar.right ? 15 : 9} 4v16`} />
              <rect className="is-fill" x={sidebar.right ? 15 : 4} y="5" width="5" height="14" />
            </svg>
          </button>
        )}
        <button type="button" className="hold-titlebtn" aria-label="Deux volets" title="Deux volets" aria-pressed={split} onClick={onSplit}>
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <path d="M12 4v16" />
          </svg>
        </button>
        <button type="button" className="hold-titlebtn" aria-label="Paramètres" title="Paramètres" onClick={onSettings}>
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" strokeLinecap="round" strokeLinejoin="round">
            <circle cx="12" cy="12" r="3" />
            <path d={GEAR} />
          </svg>
        </button>
        <button type="button" className="hold-winbtn" aria-label="Réduire" onClick={() => send("minimize", win.minimize())}>
          <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
            <path d="M0 5h10" />
          </svg>
        </button>
        <button type="button" className="hold-winbtn" aria-label="Agrandir" onClick={() => send("toggleMaximize", win.toggleMaximize())}>
          <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
            <rect x="0.5" y="0.5" width="9" height="9" />
          </svg>
        </button>
        <button type="button" className="hold-winbtn hold-winbtn-close" aria-label="Fermer" onClick={() => send("close", win.close())}>
          <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
            <path d="M0 0l10 10M10 0L0 10" />
          </svg>
        </button>
      </div>
    </header>
  );
}
