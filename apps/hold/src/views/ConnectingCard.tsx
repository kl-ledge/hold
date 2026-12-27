import { useEffect, useState } from "react";
import type { ConnectingView } from "../lib/snapshot";

/** How long a server is joined before the pane says so: one answering faster never flashes the card. */
export const CONNECTING_DELAY = 300;

/**
 * « Connexion à vps-prod… » in place of the list (mockup `Distant`, scene `connexion`; spec « dès 300 ms »): the
 * address in Geist Mono, the step, and « Annuler » when it can be given up.
 * @param props - `connecting`, the tab's; `onCancel`, what « Annuler » does (`null`: no button).
 * @returns The card, or nothing for its first {@link CONNECTING_DELAY} ms.
 */
export function ConnectingCard({ connecting, onCancel }: { connecting: ConnectingView; onCancel: (() => void) | null }) {
  const [late, setLate] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLate(true), CONNECTING_DELAY);
    return () => clearTimeout(timer);
  }, []);
  if (!late) return <div className="hold-connecting" />;
  return (
    <div role="status" className="hold-connecting">
      <svg aria-hidden="true" width="28" height="28" viewBox="0 0 24 24" className="hold-connecting-spin">
        <circle cx="12" cy="12" r="9" className="hold-connecting-ring" />
        <path d="M12 3a9 9 0 0 1 9 9" className="hold-connecting-arc" />
      </svg>
      <span className="hold-connecting-title">{connecting.title}</span>
      <span className="hold-mono hold-connecting-target">{connecting.target}</span>
      {connecting.step !== null && <span className="hold-connecting-step">{connecting.step}</span>}
      {onCancel !== null && (
        <button type="button" className="hold-connecting-cancel" onClick={onCancel}>
          Annuler
        </button>
      )}
    </div>
  );
}
