import { getCurrentWindow } from "@tauri-apps/api/window";
import { intents } from "../lib/ipc";
import type { Ref } from "react";
import { middle } from "../lib/middle";
import { useWindowWidth } from "../lib/windowWidth";
import type { Indicator, SearchView, TabView, UpdateView } from "../lib/snapshot";
import { CopiesIndicator } from "./CopiesIndicator";
import { GEAR } from "../settings/gear";
import { Logo } from "./Logo";
import { SearchField, type SearchFieldHandle } from "./SearchField";

/** The path's room beside the open 480 px field: 56 characters at 1280 px (the mockup's)… */
const PATH_AT_1280 = 56;
/** …give or take one for each 7 px of window. */
const PATH_CHAR_PX = 7;
/** Under this, the path would say nothing. */
const PATH_LEAST = 12;

/**
 * How many characters of the path fit beside the open field, so that it is cut by the middle
 * rather than lose its last folder to the ellipsis.
 * @param width - The window's width.
 * @returns The most characters.
 */
export function pathBesideSearch(width: number): number {
  return Math.max(PATH_LEAST, PATH_AT_1280 + Math.floor((width - 1280) / PATH_CHAR_PX));
}

/**
 * The path the bar shows for a tab: its folder, or « Résultats : » and the query of a results tab
 * (mockup `Recherche.dc.html`, `titlePath`).
 * @param tab - The active tab.
 * @returns The path.
 */
export function titlePath(tab: Pick<TabView, "path" | "results">): string {
  return tab.results ? `Résultats : ${tab.results.line}` : tab.path;
}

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
 * 0.2.0… » while Hold closes to install. Nothing in any other state.
 * @param props - `update`, where the update stands.
 * @returns The pill, or nothing.
 */
function UpdatePill({ update }: { update: UpdateView }) {
  if (update.state === "installing") {
    return <span className="hold-update hold-update-installing">Installation de {update.version}…</span>;
  }
  if (update.state !== "ready") return null;
  return (
    <button
      type="button"
      className="hold-update hold-update-ready"
      title={`Installer Hold ${update.version} : Hold se ferme, s'installe et se rouvre`}
      onClick={() => send("installUpdate", intents.installUpdate())}
    >
      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
        <path d="M12 4v11M7 10l5 5 5-5M5 20h14" />
      </svg>
      Mise à jour prête · {update.version}
    </button>
  );
}

/**
 * The 40 px title bar Hold draws: Hold's coral mark, « Fichiers », « Rechercher partout » (Ctrl F,
 * lot 5), the active tab's path (cut by … to make room, by the middle while the search is open), the update's pill when there is one, the copies' indicator while the copies
 * window is tucked away, then « Deux volets » (Ctrl F11), the gear of Paramètres (Ctrl ,, lot 6, mockup `canvas/Main.dc.html`), Réduire, Agrandir and Fermer. The grip (everything left of the pill and the buttons) drags the window and maximises
 * it on a double click; its children
 * let the press through to it.
 * @param props - `path`, the active tab's folder; `update`, where Hold's own update stands;
 * `split`, two panes shown; `onSplit`, shows or hides the second pane; `onSettings`, opens Paramètres (or brings it
 * to the front); `indicator`, the copies'
 * indicator or `null`; `search`, « Rechercher partout » or `null`; `indexTip`, its tooltip;
 * `searchRef`, its handle (Ctrl F).
 * @returns The title bar.
 */
export function TitleBar({
  path,
  update,
  split,
  onSplit,
  onSettings = () => {},
  indicator = null,
  search = null,
  indexTip = "",
  searchRef,
}: {
  path: string;
  update: UpdateView;
  split: boolean;
  onSplit: () => void;
  onSettings?: () => void;
  indicator?: Indicator | null;
  search?: SearchView | null;
  indexTip?: string;
  searchRef?: Ref<SearchFieldHandle>;
}) {
  const win = getCurrentWindow();
  const width = useWindowWidth();
  return (
    <header className="hold-titlebar">
      <div className="hold-titlebar-grip" data-tauri-drag-region>
        <Logo size={16} className="hold-titlebar-icon" />
        <span className="hold-titlebar-name">Fichiers</span>
        <SearchField ref={searchRef} view={search} tip={indexTip} />
        <span className="hold-titlebar-path">{search?.open ? middle(path, pathBesideSearch(width)) : path}</span>
      </div>
      <UpdatePill update={update} />
      {indicator && <CopiesIndicator indicator={indicator} />}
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
    </header>
  );
}
