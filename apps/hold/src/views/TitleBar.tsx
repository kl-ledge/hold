import { getCurrentWindow } from "@tauri-apps/api/window";

/**
 * Runs a window call without waiting; a failure is logged.
 * @param name - The call, for the log.
 * @param call - Its pending result.
 */
function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}

/**
 * The 40 px title bar Hold draws: the coral folder, « Fichiers », the active tab's path,
 * then « Deux volets » (Ctrl F11), Réduire, Agrandir and Fermer. The grip (everything left of
 * the buttons) drags the window and maximises it on a double click; its children let the
 * press through to it.
 * @param props - `path` (the active tab's folder), `split` (two panes shown), `onSplit`
 * (shows or hides the second pane).
 * @returns The title bar.
 */
export function TitleBar({ path, split, onSplit }: { path: string; split: boolean; onSplit: () => void }) {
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
