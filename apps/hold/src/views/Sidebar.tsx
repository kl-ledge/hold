import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { DriveView } from "../lib/snapshot";

/**
 * A drive's name cut before its letter: « work (\\bxlvdevfs01) » and « (W:) ». The label alone
 * is cut with an ellipsis when it is too long, so that the letter always shows.
 * @param name - `Système (C:)`, as Rust names the drive.
 * @returns The label and the letter in brackets (`""` for a name without one).
 */
export function splitDriveName(name: string): { label: string; letter: string } {
  const m = /^(.*?)\s*(\([A-Za-z]:\))$/.exec(name);
  return m ? { label: m[1]!, letter: m[2]! } : { label: name, letter: "" };
}

/**
 * The 210 px sidebar: « LECTEURS », then a button per drive with its name (its letter always
 * shown, the whole name as a tooltip), its free space and a gauge of the space used. A click opens the drive's root in the active tab.
 * @param props - `drives`, from the snapshot.
 * @returns The sidebar.
 */
export function Sidebar({ drives }: { drives: DriveView[] }) {
  return (
    <nav aria-label="Lecteurs" className="hold-sidebar">
      <div className="hold-sidebar-title">LECTEURS</div>
      {drives.map((d) => {
        const { label, letter } = splitDriveName(d.name);
        return (
          <button
            key={d.root}
            type="button"
            className={`hold-drive${d.current ? " is-current" : ""}`}
            aria-current={d.current ? "true" : undefined}
            onClick={() => send("drive_open", intents.driveOpen(d.root))}
          >
            <span className="hold-drive-line" title={d.name}>
              <span className="hold-drive-name">
                <span className="hold-drive-label">{label}</span>
                {letter && <span className="hold-drive-letter">{`\u00a0${letter}`}</span>}
              </span>
              {d.free !== null && <span className="hold-drive-free">{d.free}</span>}
            </span>
            <span className="hold-gauge">
              <span style={{ width: `${Math.round(Math.min(1, Math.max(0, d.used)) * 100)}%` }} />
            </span>
          </button>
        );
      })}
    </nav>
  );
}
