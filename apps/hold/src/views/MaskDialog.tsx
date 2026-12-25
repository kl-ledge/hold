import { useEffect, useRef, useState } from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type { TabId } from "../lib/snapshot";
import { keepFocus } from "./modalKeys";

/**
 * The mask dialog (Num+, Num-): the prototype's 460 px modal, titled « Marquer » or « Démarquer »,
 * with « Fichiers dont le nom correspond à : » and a Geist Mono field holding `*.*`, all selected.
 * Entrée or the button marks (unmarks) the entries of tab `tab` that match (`*.rs;*.toml`, `src\`:
 * see `crates/hold-core/src/mask.rs`); Échap or « Annuler » closes it.
 * @param props - `tab` (the active tab), `mark` (« Marquer », or « Démarquer » when `false`), `onClose`.
 * @returns The dialog over the window.
 */
export function MaskDialog({ tab, mark, onClose }: { tab: TabId; mark: boolean; onClose: () => void }) {
  const title = mark ? "Marquer" : "Démarquer";
  const [mask, setMask] = useState("*.*");
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);
  const confirm = () => {
    send("mark_mask", intents.markMask(tab, mask, mark));
    onClose();
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Enter") confirm();
    else if (event.key === "Escape") onClose();
    else return;
    event.preventDefault();
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div role="dialog" aria-modal="true" aria-label={title} className="hold-modal" onKeyDown={onKeyDown}>
        <div className="hold-modal-title">{title}</div>
        <div className="hold-modal-text">Fichiers dont le nom correspond à :</div>
        <input
          ref={field}
          aria-label={title}
          className="hold-modal-field"
          value={mask}
          spellCheck={false}
          onChange={(e) => setMask(e.target.value)}
        />
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button" onClick={onClose}>
            Annuler
          </button>
          <button type="button" className="hold-modal-button is-primary" onClick={confirm}>
            {title}
          </button>
        </div>
      </div>
    </div>
  );
}
