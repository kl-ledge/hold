import { useEffect, useRef, useState } from "react";
import { keepFocus, keepRun, modalKey, tabWithin } from "./modalKeys";

/**
 * Rust's question before removing a connection (decision 42), cut for Hold's usual window: the
 * question for its title (« Supprimer vps-prod ? »), the rest of the sentence under it.
 * @param question - « Supprimer vps-prod ? 2 onglets y sont ouverts, 1 copie est en cours. Son mot de passe retenu est effacé. »
 * @returns The title and the text (`""` when the question has no more).
 */
export function splitQuestion(question: string): { title: string; text: string } {
  const at = question.indexOf("?");
  if (at < 0) return { title: question, text: "" };
  return { title: question.slice(0, at + 1).trim(), text: question.slice(at + 1).trim() };
}

/**
 * Suppr on a connection of the drives' window, and « Supprimer… » in Paramètres › Connexions (review-qa m-j): Hold's
 * usual window (`.hold-modal`), over the window it was asked in, which stays open under the veil (design-ux, complement of the scene
 * « connexions », 2026-12-26). « Annuler » has the keyboard (Entrée, Échap); « Supprimer » in red.
 * An SMB connection has a box, unticked, between the text and the buttons: « Oublier aussi le
 * mot de passe de nas retenu par Windows ».
 * @param props - `question` (Rust's, whole), `forget` (the box's words, `null` for none), `onCancel`, `onDelete` (with the box ticked or not).
 * @returns The window.
 */
export function ConnectionDeleteDialog({
  question,
  forget = null,
  onCancel,
  onDelete,
}: {
  question: string;
  forget?: string | null;
  onCancel: () => void;
  onDelete: (forget: boolean) => void;
}) {
  const { title, text } = splitQuestion(question);
  const [ticked, setTicked] = useState(false);
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => cancel.current?.focus(), []);
  const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    // (the window under it hears nothing, and Tab stays in it: review-qa m-j)
    event.stopPropagation();
    if (tabWithin(event.currentTarget, event)) return;
    modalKey(event, onCancel);
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div role="alertdialog" aria-modal="true" aria-label={title} className="hold-modal" onKeyDown={onKeyDown}>
        <div className="hold-modal-title">{title}</div>
        {text && <div className="hold-modal-text">{text}</div>}
        {forget !== null && (
          <label className="hold-modal-check">
            <input type="checkbox" checked={ticked} onChange={(e) => setTicked(e.target.checked)} />
            <span>{forget}</span>
          </label>
        )}
        <div className="hold-modal-buttons">
          <button ref={cancel} type="button" className="hold-modal-button" onClick={onCancel}>
            Annuler
          </button>
          <button type="button" className="hold-modal-button is-danger" onClick={() => onDelete(ticked)}>
            Supprimer
          </button>
        </div>
      </div>
    </div>
  );
}
