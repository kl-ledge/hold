import { useEffect, useRef } from "react";
import { linkCancel, linkConfirm, linkSetKind } from "../lib/ipc";
import { send } from "../lib/send";
import type { LinkKindView, LinkView } from "../lib/snapshot";
import { keepFocus, modalKey, tabWithin } from "./modalKeys";

/**
 * Ctrl Maj F5's window, « Créer un lien vers 2 éléments » (lot 8, mockup `docs/mockups/lot-8`, `linkHtml`): « Dans »,
 * the other pane's folder, shown and not typed in (decision 86); the four kinds, a greyed one saying why Windows refuses
 * it; the originals and their links' names, a name taken refused on its line; at the bottom what will happen, « Annuler »
 * and the button, greyed while Rust says nothing can be made. Every word comes from Rust; a kind chosen goes back to it.
 * @param props - `view`, the snapshot's `link`.
 * @returns The window over the panes.
 */
export function LinkDialog({ view }: { view: LinkView }) {
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    box.current?.querySelector<HTMLInputElement>("input[type=radio]:checked")?.focus();
    // (once, when the window opens: the keyboard is the kinds')
  }, []);

  const cancel = () => send("link_cancel", linkCancel(view.id));
  const confirm = () => view.canCreate && send("link_confirm", linkConfirm(view.id));
  /** A kind clicked: to Rust, unless greyed (a checked radio sends no change). */
  const choose = (kind: LinkKindView) => kind.refusal === null && send("link_set_kind", linkSetKind(view.id, kind.kind));

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (box.current && tabWithin(box.current, event)) return;
    modalKey(event, cancel, confirm);
  };

  const refused = view.lines.some((line) => line.refusal !== "");
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div ref={box} role="dialog" aria-modal="true" aria-labelledby="hold-link-title" className="hold-modal hold-link" onKeyDown={onKeyDown}>
        <div className="hold-modal-title" id="hold-link-title">
          {view.title}
        </div>
        <div className="hold-link-dest">
          <span>Dans</span>
          <span className="hold-link-path" title={view.dest}>
            {view.dest}
          </span>
        </div>
        <div className="hold-link-kinds" role="radiogroup" aria-label="Sorte de lien">
          {view.kinds.map((kind) => {
            // (a refusal, even an empty one while Windows has not answered yet, greys the kind; only a said one is shown)
            const off = kind.refusal !== null;
            return (
              <label key={kind.kind} className={off ? "hold-link-kind is-off" : "hold-link-kind"}>
                <input type="radio" name="hold-link-kind" checked={kind.kind === view.kind} disabled={off} onChange={() => choose(kind)} />
                <b>{kind.name}</b>
                <small>{kind.says}</small>
                {kind.refusal ? <small className="hold-link-why">{kind.refusal}</small> : null}
              </label>
            );
          })}
        </div>
        <div className="hold-mrename-names" role="table" aria-label="Liens créés">
          <div className="hold-mrename-head" role="row">
            <span role="columnheader">Original</span>
            <span />
            <span role="columnheader">Lien</span>
          </div>
          {view.lines.map((line, i) => (
            <div key={i} role="row" className={line.refusal ? "hold-mrename-line is-refused" : "hold-mrename-line"}>
              <span role="cell" className="is-same" title={line.from}>
                {line.from}
              </span>
              <span className="hold-mrename-arrow" aria-hidden="true">
                →
              </span>
              <span role="cell" className="is-new" title={line.to}>
                {line.to}
              </span>
              {line.refusal && <span className="hold-mrename-why">{line.refusal}</span>}
            </div>
          ))}
        </div>
        <div className="hold-mrename-foot">
          <span className={refused ? "hold-mrename-sum is-refused" : "hold-mrename-sum"} role="status">
            {view.summary}
          </span>
          <button type="button" className="hold-modal-button" onClick={cancel}>
            Annuler
          </button>
          <button type="button" className="hold-modal-button is-primary" aria-disabled={!view.canCreate || undefined} onClick={confirm}>
            {view.button}
          </button>
        </div>
      </div>
    </div>
  );
}
