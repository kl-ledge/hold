import { useState } from "react";
import type { Alert } from "../lib/snapshot";

/**
 * The alert line above the list, until the next action: the sentence, its path or name in
 * Geist Mono.
 * A remote source's line ends with its button: « Réessayer », « Reconnecter » (sources distantes).
 * @param props - `alert`, from the active tab's view; `quiet`: the same line is said elsewhere
 * (the viewer is over the pane), so this one is not announced, then or once it is alone; `button`, its words and what it does.
 * @returns The line.
 */
export function AlertLine({
  alert,
  quiet = false,
  button = null,
}: {
  alert: Alert;
  quiet?: boolean;
  button?: { label: string; run: () => void } | null;
}) {
  const [said, setSaid] = useState(quiet);
  if (quiet && !said) setSaid(true);
  return (
    <div role={quiet || said ? undefined : "alert"} className="hold-alert">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="9" />
        <path d="M12 7v6M12 16.5v.5" />
      </svg>
      <span className="hold-alert-text">
        {alert.before}
        <span className="hold-mono">{alert.subject}</span>
        {alert.after}
      </span>
      {button && (
        <button type="button" className="hold-alert-button" onClick={button.run}>
          {button.label}
        </button>
      )}
    </div>
  );
}
