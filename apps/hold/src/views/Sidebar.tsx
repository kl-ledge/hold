import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { DriveView } from "../lib/snapshot";

/**
 * The 210 px sidebar: « LECTEURS », then a button per drive with its name, its free space and
 * a gauge of the space used. A click opens the drive's root in the active tab.
 * @param props - `drives`, from the snapshot.
 * @returns The sidebar.
 */
export function Sidebar({ drives }: { drives: DriveView[] }) {
  return (
    <nav aria-label="Lecteurs" className="hold-sidebar">
      <div className="hold-sidebar-title">LECTEURS</div>
      {drives.map((d) => (
        <button
          key={d.root}
          type="button"
          className={`hold-drive${d.current ? " is-current" : ""}`}
          aria-current={d.current ? "true" : undefined}
          onClick={() => send("drive_open", intents.driveOpen(d.root))}
        >
          <span className="hold-drive-line">
            <span className="hold-ellipsis">{d.name}</span>
            {d.free !== null && <span className="hold-drive-free">{d.free}</span>}
          </span>
          <span className="hold-gauge">
            <span style={{ width: `${Math.round(Math.min(1, Math.max(0, d.used)) * 100)}%` }} />
          </span>
        </button>
      ))}
    </nav>
  );
}
