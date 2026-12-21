import type { Alert } from "../lib/snapshot";

/**
 * The alert line above the list, until the next action: the sentence, its path or name in
 * Geist Mono.
 * @param props - `alert`, from the active tab's view.
 * @returns The line.
 */
export function AlertLine({ alert }: { alert: Alert }) {
  return (
    <div role="alert" className="hold-alert">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="9" />
        <path d="M12 7v6M12 16.5v.5" />
      </svg>
      <span>
        {alert.before}
        <span className="hold-mono">{alert.subject}</span>
        {alert.after}
      </span>
    </div>
  );
}
