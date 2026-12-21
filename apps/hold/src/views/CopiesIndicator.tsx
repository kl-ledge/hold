import { opsWindow } from "../lib/ipc";
import { send } from "../lib/send";
import type { Indicator } from "../lib/snapshot";

/**
 * The copies' indicator in the title bar (`canvas/Main.dc.html`), while the copies window is
 * tucked away: the coral copy icon, the percent of every operation running together, a 64 × 4
 * mini bar, the time left (or « en pause ») in secondary ink, and « +2 » while operations wait.
 * Its label and tip are the snapshot's (« Copies en cours : 62 %, 2 en attente »); a click
 * opens the window again.
 * @param props - `indicator`, the snapshot's.
 * @returns The button.
 */
export function CopiesIndicator({ indicator }: { indicator: Indicator }) {
  return (
    <button
      type="button"
      className="hold-chip"
      aria-label={indicator.label}
      title={indicator.label}
      onClick={() => send("ops_window", opsWindow("open"))}
    >
      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
        <rect x="8" y="8" width="12" height="12" rx="2" />
        <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" />
      </svg>
      <span className="hold-chip-percent">{indicator.percentText}</span>
      <span className="hold-chip-bar">
        <span style={{ width: `${indicator.percent}%` }} />
      </span>
      {indicator.time !== null && <span className="hold-chip-time">{indicator.time}</span>}
      {indicator.more !== null && <span className="hold-chip-more">{indicator.more}</span>}
    </button>
  );
}
