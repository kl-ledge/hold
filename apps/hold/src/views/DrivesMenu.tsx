import { useEffect, useRef } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { DriveView, TabId } from "../lib/snapshot";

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

/** The 16 px icons of the drives: a disk, a USB key, a network drive, a terminal prompt for Linux. */
const ICONS = {
  disk: (
    <>
      <rect x="3" y="7" width="18" height="10" rx="2" />
      <path d="M7 12h.01M11 12h6" />
    </>
  ),
  usb: (
    <>
      <rect x="7" y="9" width="10" height="12" rx="2" />
      <path d="M9 9V4h6v5M11 6.5h.01M13 6.5h.01" />
    </>
  ),
  net: (
    <>
      <rect x="3" y="4" width="18" height="9" rx="2" />
      <path d="M7 8.5h.01M12 13v4M4 20h16M12 17v3" />
    </>
  ),
  wsl: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M7 9l3 3-3 3M12.5 15H17" />
    </>
  ),
};

/**
 * The drives popup, under the drive's chip of the path line (Alt F1, Alt F2, or a click on the
 * chip): « LECTEURS », then a row per drive with the letter that picks it, its icon, its name
 * with its letter, a gauge and « 612,0 Go libres sur 1,8 To »; last, « Linux (WSL) », without a
 * letter nor a gauge, when Windows has a distribution. The pane's drive has a check,
 * and the keyboard starts on it. A letter, or ↑ ↓ and Entrée, opens a drive's root in the
 * pane (a locked tab opens it in a new tab); Échap or a click elsewhere closes the popup.
 * @param props - `drives`, `current` (the pane's drive, `D:`), `tab` (the pane's active tab,
 * where a drive opens), `pane` (« Volet gauche », « Volet droit »), `left` (its place in the
 * pane, in pixels), `onClose`.
 * @returns The popup.
 */
export function DrivesMenu({
  drives,
  current,
  tab,
  pane,
  left,
  onClose,
}: {
  drives: DriveView[];
  current: string;
  tab: TabId;
  pane: string;
  left: number;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const letterOf = (d: DriveView) => d.root.slice(0, 2).toUpperCase();
  const isCurrent = (d: DriveView) => (d.kind === "wsl" ? /^\\\\wsl(\.localhost|\$)(\\|$)/i.test(current) : letterOf(d) === current.toUpperCase());
  useEffect(() => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    (items.find((i) => i.getAttribute("aria-current") === "true") ?? items[0])?.focus();
    const away = (event: MouseEvent) => {
      if (!(event.target instanceof Node) || !ref.current?.contains(event.target)) onClose();
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const open = (d: DriveView) => {
    send("drive_open", intents.driveOpen(tab, d.root));
    onClose();
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") onClose();
    else if (event.key === "ArrowDown") items[(at + 1) % items.length]?.focus();
    else if (event.key === "ArrowUp") items[(at + items.length - 1) % items.length]?.focus();
    else if (event.key === "Enter" || event.key === " ") return;
    else if (/^[a-z]$/i.test(event.key) && !event.ctrlKey && !event.altKey) {
      const d = drives.find((x) => x.root[0]?.toUpperCase() === event.key.toUpperCase());
      if (d) open(d);
    } else if (event.key !== "Tab") return;
    event.preventDefault();
  };
  return (
    <div ref={ref} role="menu" aria-label={`Lecteurs, ${pane}`} className="hold-menu hold-drives" style={{ left: `${left}px` }} onKeyDown={onKeyDown}>
      <div className="hold-menu-title">LECTEURS</div>
      {drives.map((d) => {
        const { label, letter } = splitDriveName(d.name);
        const here = isCurrent(d);
        return (
          <button
            key={d.root}
            type="button"
            role="menuitem"
            className={`hold-drive${here ? " is-current" : ""}`}
            aria-current={here ? "true" : undefined}
            onClick={() => open(d)}
          >
            <span aria-hidden="true" className={`hold-drive-key${d.kind === "wsl" ? " is-none" : ""}`}>
              {d.kind === "wsl" ? "" : d.root[0]?.toUpperCase()}
            </span>
            <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" className="hold-drive-icon">
              {ICONS[d.kind]}
            </svg>
            <span className="hold-drive-text">
              <span className="hold-drive-line">
                <span className="hold-drive-name">
                  <span className="hold-drive-label">{label}</span>
                  {letter && <span className="hold-drive-letter">{`\u00a0${letter}`}</span>}
                </span>
                {here && (
                  <svg role="img" aria-label="Lecteur du volet" width="14" height="14" viewBox="0 0 24 24" className="hold-drive-check">
                    <path d="M5 12.5l4.5 4.5L19 7.5" />
                  </svg>
                )}
              </span>
              <span className="hold-drive-space">
                {d.kind !== "wsl" && (
                  <span className="hold-gauge">
                    <span style={{ width: `${Math.round(Math.min(1, Math.max(0, d.used)) * 100)}%` }} />
                  </span>
                )}
                <span className="hold-drive-free">{d.kind === "wsl" ? d.root : (d.free ?? "")}</span>
              </span>
            </span>
          </button>
        );
      })}
    </div>
  );
}
