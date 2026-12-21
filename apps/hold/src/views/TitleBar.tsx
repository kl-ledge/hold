import { getCurrentWindow } from "@tauri-apps/api/window";
import { intents } from "../lib/ipc";
import type { UpdateView } from "../lib/snapshot";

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
 * The 40 px title bar Hold draws: the coral folder, « Fichiers », the active tab's path, the
 * update's pill when there is one, then « Deux volets » (Ctrl F11), Réduire, Agrandir and Fermer.
 * The grip (everything left of the pill and the buttons) drags the window and maximises it on a double click; its children
 * let the press through to it.
 * @param props - `path`, the active tab's folder; `update`, where Hold's own update stands;
 * `split`, two panes shown; `onSplit`, shows or hides the second pane.
 * @returns The title bar.
 */
export function TitleBar({ path, update, split, onSplit }: { path: string; update: UpdateView; split: boolean; onSplit: () => void }) {
  const win = getCurrentWindow();
  return (
    <header className="hold-titlebar">
      <div className="hold-titlebar-grip" data-tauri-drag-region>
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="hold-titlebar-icon">
          <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
        </svg>
        <span className="hold-titlebar-name">Fichiers</span>
        <span className="hold-titlebar-path">{path}</span>
      </div>
      <UpdatePill update={update} />
      <button type="button" className="hold-titlebtn" aria-label="Deux volets" title="Deux volets" aria-pressed={split} onClick={onSplit}>
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
          <rect x="3" y="4" width="18" height="16" rx="2" />
          <path d="M12 4v16" />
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
