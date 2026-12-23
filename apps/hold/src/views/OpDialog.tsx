import { useEffect, useRef, useState } from "react";
import { answerRoom, dialogCancel, dialogEdited, dialogSubmit, passwordSubmit, type RoomChoice } from "../lib/ipc";
import { matchKey, pressOf } from "../lib/keyboard";
import { send } from "../lib/send";
import type { DialogView, KeyBinding, OnConflict, QuestionView } from "../lib/snapshot";
import { focusField, modalKey } from "./modalKeys";

/** « Si un fichier existe : »'s choices, in the spec's order. */
const ON_CONFLICT: readonly [OnConflict, string][] = [
  ["ask", "demander"],
  ["replace", "remplacer"],
  ["skip", "ignorer"],
  ["keepBoth", "garder les deux"],
];

/** How long a destination is looked at before the window says so: an answer in no time never flashes it. */
export const LOOKING_DELAY = 300;

/**
 * An operation window (Copier, Déplacer, Dupliquer, Nouveau dossier, Nouveau fichier texte,
 * Supprimer, Supprimer définitivement, Des copies sont en cours): the prototype's 460 px modal
 * over the window, whose texts, field and buttons the snapshot gives (`dialog`, held by Rust).
 * The field keeps what is typed until the window closes (a refusal, written under it in coral,
 * leaves it open); the Copy and Move windows add « Si un fichier existe : » and « File
 * d'attente » (F2). Entrée is the main button (from a button, the one that has the focus),
 * Échap « Annuler ». Without a field the main button has the focus; « Des copies sont en
 * cours » gives it to « Continuer les copies », the default there. « Mot de passe » is the same
 * window with its field masked: what is typed there goes with its own command and is forgotten
 * here at once; while it is tried the window says « Vérification… » and only gives up. Another
 * destination proposed by the snapshot takes the place of the one before, all selected, but never
 * of what was typed since. The text or the choice changed after the main button drops what it asked
 * while the destination is looked at: only what is shown at the next press starts.
 * @param props - `dialog`, the snapshot's; `keymap`, for F2 (« File d'attente », context
 * `copyDialog`); `behind`, a question is drawn over it: the keyboard is the question's, and comes
 * back after.
 * @returns The window over the panes.
 */
export function OpDialog({ dialog, keymap, behind = false }: { dialog: DialogView; keymap: readonly KeyBinding[]; behind?: boolean }) {
  const [text, setText] = useState(dialog.field?.value ?? "");
  const [onConflict, setOnConflict] = useState<OnConflict>(dialog.onConflict ?? "ask");
  const field = useRef<HTMLInputElement>(null);
  const main = useRef<HTMLButtonElement>(null);
  const stay = useRef<HTMLButtonElement>(null);
  const quit = dialog.kind === "quit";
  const transfer = dialog.kind === "copy" || dialog.kind === "move";
  // their destination is looked at before they start
  const looked = transfer || dialog.kind === "compress" || dialog.kind === "unpack";
  const select = dialog.field?.select;
  const proposed = dialog.field?.value ?? "";
  const [shownValue, setShownValue] = useState(proposed);
  if (shownValue !== proposed) {
    setShownValue(proposed);
    if (text === shownValue) setText(proposed);
  }
  // the text the field was last selected for
  const selected = useRef<string | null>(null);
  useEffect(() => {
    if (behind) return;
    if (!select) (quit ? stay : main).current?.focus();
    else if (selected.current === proposed || text !== proposed) field.current?.focus();
    else focusField(field.current, select);
    selected.current = proposed;
    // (as the window opens, or proposes something else: a refusal leaves the caret where it is)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [behind, proposed]);
  const trying = dialog.secret && dialog.busy !== null;
  const looking = !dialog.secret && dialog.busy !== null;
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!looking) return;
    const timer = setTimeout(() => setLate(true), LOOKING_DELAY);
    return () => {
      clearTimeout(timer);
      setLate(false);
    };
  }, [looking]);
  // the last press of the main button, until something changes
  const asked = useRef<Promise<unknown> | null>(null);
  // the last change told to Rust: a press after it waits for it, or it could come first
  const told = useRef<Promise<unknown> | null>(null);
  const edited = () => {
    const press = asked.current;
    if (!press) return;
    asked.current = null;
    const tell = () => dialogEdited(dialog.shown);
    const call = press.then(tell, tell);
    const over = () => {
      if (told.current === call) told.current = null;
    };
    call.then(over, over);
    told.current = call;
    send("dialog_edited", call);
  };
  const submit = (queued: boolean) => {
    if (trying) return;
    if (dialog.secret) {
      send("password_submit", passwordSubmit(dialog.shown, text));
      setText("");
      field.current?.focus();
      return;
    }
    const press = () => dialogSubmit(text, onConflict, queued, dialog.shown);
    const call = told.current ? told.current.then(press, press) : press();
    if (looked) asked.current = call;
    send("dialog_submit", call);
  };
  const cancel = () => send("dialog_cancel", dialogCancel(dialog.shown));
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (modalKey(event, cancel, () => submit(false))) return;
    if (transfer && matchKey(keymap, pressOf(event.nativeEvent), "copyDialog") === "queue") {
      event.preventDefault();
      submit(true);
    }
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && e.preventDefault()}>
      <div role="dialog" aria-modal="true" aria-label={dialog.title} className="hold-modal" onKeyDown={onKeyDown}>
        <div className="hold-modal-title">{dialog.title}</div>
        <div className="hold-modal-text">{dialog.text}</div>
        {dialog.field && (
          <input
            ref={field}
            type={dialog.secret ? "password" : "text"}
            autoComplete="off"
            aria-label={dialog.text}
            className="hold-modal-field"
            value={text}
            readOnly={trying}
            aria-disabled={trying ? "true" : undefined}
            spellCheck={false}
            onChange={(e) => {
              setText(e.target.value);
              edited();
            }}
          />
        )}
        {dialog.refusal !== null && <div className="hold-modal-refusal">{dialog.refusal}</div>}
        {(trying || (looking && late)) && (
          <div role="status" className="hold-modal-busy">
            {dialog.busy}
          </div>
        )}
        {dialog.onConflict !== null && (
          <label className="hold-modal-choice">
            <span>Si un fichier existe :</span>
            <select
              className="hold-modal-select"
              value={onConflict}
              onChange={(e) => {
                setOnConflict(e.target.value as OnConflict);
                edited();
              }}
            >
              {ON_CONFLICT.map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </label>
        )}
        {dialog.note !== null && (
          <div className="hold-modal-note">
            <div className="hold-modal-text">{dialog.note}</div>
            {dialog.names.length > 0 && (
              <ul aria-label="Supprimés définitivement" className="hold-modal-names">
                {dialog.names.map((name) => (
                  <li key={name}>{name}</li>
                ))}
              </ul>
            )}
          </div>
        )}
        <div className="hold-modal-buttons">
          <button ref={stay} type="button" className={`hold-modal-button${quit ? " is-primary" : ""}`} onClick={cancel}>
            {dialog.cancel}
          </button>
          {transfer && (
            <button type="button" className="hold-modal-button" onClick={() => submit(true)}>
              File d&apos;attente
            </button>
          )}
          <button
            ref={main}
            type="button"
            className={`hold-modal-button${dialog.danger ? " is-danger" : quit ? "" : " is-primary"}`}
            aria-disabled={trying ? "true" : undefined}
            onClick={() => submit(false)}
          >
            {dialog.button}
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * « Pas assez de place »: the room an operation needs and what is free, before it writes; the
 * same modal, with « Annuler la copie » (Échap), « Copier quand même » and « Réessayer » (the
 * focus, in coral).
 * @param props - `question`, the snapshot's room question.
 * @returns The window over the panes.
 */
export function RoomDialog({ question }: { question: Extract<QuestionView, { kind: "room" }> }) {
  const retry = useRef<HTMLButtonElement>(null);
  useEffect(() => retry.current?.focus(), []);
  const answer = (choice: RoomChoice | null) => send("answer_room", answerRoom(question.op, choice));
  return (
    <div className="hold-modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && e.preventDefault()}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Pas assez de place"
        className="hold-modal"
        onKeyDown={(event) => modalKey(event, () => answer(null))}
      >
        <div className="hold-modal-title">Pas assez de place</div>
        <div className="hold-modal-text">{question.text}</div>
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button is-left" onClick={() => answer(null)}>
            Annuler la copie
          </button>
          <button type="button" className="hold-modal-button" onClick={() => answer("anyway")}>
            Copier quand même
          </button>
          <button ref={retry} type="button" className="hold-modal-button is-primary" onClick={() => answer("retry")}>
            Réessayer
          </button>
        </div>
      </div>
    </div>
  );
}
