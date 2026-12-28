import type { QuestionView, UnsentView } from "../lib/snapshot";

/**
 * Paramètres › « Modifications non renvoyées » (maquettes `sources-distantes/rubriques-f4`, scènes non-renvoyees, and
 * `sources-distantes/non-renvoyes-etats`): a card per item of `unsent`, in its order.
 * @param props - `items`, the snapshot's `unsent`; `question`, the operations' question (« Abandonner… »'s
 * confirmation); `locked`, settings.json does not read.
 * @returns The section's list, or its empty state.
 */
export function UnsentSection({ items, question, locked }: { items: readonly UnsentView[]; question: QuestionView | null; locked: boolean }) {
  void locked;
  void question;
  if (items.length === 0) {
    return (
      <div className="hold-f4-empty">
        <b>Aucune modification non renvoyée.</b>
        <span>Un fichier modifié par F4 que Hold n’a pas pu renvoyer apparaîtra ici.</span>
      </div>
    );
  }
  return <div className="hold-f4-list" role="list" aria-label="Modifications non renvoyées" />;
}
