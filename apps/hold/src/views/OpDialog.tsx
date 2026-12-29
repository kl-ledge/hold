import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  agentLater,
  answerRoom,
  answerStreams,
  dialogCancel,
  dialogEdited,
  dialogFormat,
  dialogKeep,
  dialogSubmit,
  passwordSubmit,
  type RoomChoice,
} from "../lib/ipc";
import { matchKey, pressOf } from "../lib/keyboard";
import { formatOf } from "../lib/packFormats";
import { send } from "../lib/send";
import { useArmed } from "./useArmed";
import { flatPlace } from "../lib/flat";
import type { DialogView, KeyBinding, OnConflict, PackFormat, QuestionView } from "../lib/snapshot";
import { AskerLine, type Asker } from "./AskerLine";
import { focusField, keepFocus, keepRun, modalKey } from "./modalKeys";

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
 * Supprimer, Supprimer définitivement, Compresser, Extraire, Des copies sont en cours): the prototype's 460 px modal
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
 * while the destination is looked at: only what is shown at the next press starts. « Compresser »
 * adds « Format : »: another one changes the extension of the name in the field (Rust's rule,
 * `dialog_format`), of a name typed meanwhile too if it still has the old one, and keeps the keyboard; an extension typed
 * is the format shown, and nothing but a choice ever writes in the field.
 * From a flat view (Ctrl B) Copy and Move list where each file goes, as the field is typed, and add « Garder les
 * sous-dossiers ».
 * @param props - `dialog`, the snapshot's; `keymap`, for F2 (« File d'attente », context
 * `copyDialog`); `behind`, a question is drawn over it: the keyboard is the question's, and comes
 * back after.
 * @returns The window over the panes.
 */
export function OpDialog({ dialog, keymap, behind = false }: { dialog: DialogView; keymap: readonly KeyBinding[]; behind?: boolean }) {
  const [text, setText] = useState(dialog.field?.value ?? "");
  // Copy's and Move's note goes under « Si un fichier existe » : `Sur vps-prod, un fichier remplacé ne va pas à la corbeille : il est perdu.`
  const under = dialog.note !== null && (dialog.kind === "copy" || dialog.kind === "move");
  // from a flat view (Ctrl B): « Garder les sous-dossiers », unchecked at each opening
  const flat = dialog.flat;
  const [keep, setKeep] = useState(flat?.keep ?? false);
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
  // (a proposal of the same window is the format's change, whose answer writes the field itself)
  const [seen, setSeen] = useState({ value: proposed, shown: dialog.shown });
  if (seen.value !== proposed || seen.shown !== dialog.shown) {
    setSeen({ value: proposed, shown: dialog.shown });
    if (seen.shown !== dialog.shown && text === seen.value) setText(proposed);
  }
  // the text the field was last selected for
  const selected = useRef<string | null>(null);
  // the window that has the keyboard, by its `shown`
  const focused = useRef<number | null>(null);
  useEffect(() => {
    if (behind) {
      focused.current = null;
      return;
    }
    // (another format: the keyboard stays on the choice)
    if (focused.current === dialog.shown) return;
    focused.current = dialog.shown;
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
  const tell = (name: string, command: () => Promise<unknown>) => {
    const before = asked.current ?? told.current;
    asked.current = null;
    const call = before ? before.then(command, command) : command();
    const over = () => {
      if (told.current === call) told.current = null;
    };
    call.then(over, over);
    told.current = call;
    send(name, call);
  };
  const edited = () => {
    if (asked.current) tell("dialog_edited", () => dialogEdited(dialog.shown));
  };
  const [format, setFormat] = useState(dialog.format);
  // the format chosen whose name is not in the field yet, and the one the field said then
  const naming = useRef<{ format: PackFormat; from: PackFormat | null } | null>(null);
  // the field as it is now, for an answer that comes later
  const latest = useRef(text);
  // where the caret goes once a new name is drawn
  const caret = useRef<[number, number] | null>(null);
  useLayoutEffect(() => {
    latest.current = text;
    if (caret.current) field.current?.setSelectionRange(...caret.current);
    caret.current = null;
  }, [text]);
  const choose = (chosen: PackFormat) => {
    const turn = { format: chosen, from: formatOf(latest.current, dialog.formats) };
    naming.current = turn;
    setFormat(chosen);
    tell("dialog_format", async () => {
      // what is typed before the answer is named in its turn
      while (naming.current === turn) {
        const asking = latest.current;
        const named = await dialogFormat(dialog.shown, asking, chosen);
        if (naming.current !== turn || latest.current !== asking) continue;
        naming.current = null;
        const { selectionStart, selectionEnd } = field.current ?? {};
        if (named !== asking) caret.current = [selectionStart ?? named.length, selectionEnd ?? named.length];
        setText(named);
      }
    });
  };
  const type = (value: string) => {
    setText(value);
    latest.current = value;
    const said = formatOf(value, dialog.formats);
    // (the extension a format just chosen is about to change)
    if (said !== null && naming.current?.from === said) {
      edited();
      return;
    }
    const now = said ?? format;
    if (now === null || (now === format && !naming.current)) {
      edited();
      return;
    }
    naming.current = null;
    setFormat(now);
    tell("dialog_format", () => dialogFormat(dialog.shown, value, now));
  };
  const submit = (queued: boolean) => {
    if (trying) return;
    if (dialog.secret) {
      send("password_submit", passwordSubmit(dialog.shown, text));
      setText("");
      field.current?.focus();
      return;
    }
    // (a format just chosen: under its name, even if the field does not show it yet)
    const chosen = naming.current?.format;
    const press = async () => {
      const value = chosen ? await dialogFormat(dialog.shown, text, chosen) : text;
      return dialogSubmit(value, onConflict, queued, dialog.shown);
    };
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
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div role="dialog" aria-modal="true" aria-label={dialog.title} className={`hold-modal${flat ? " is-flat" : ""}`} onKeyDown={onKeyDown}>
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
            onChange={(e) => type(e.target.value)}
          />
        )}
        {dialog.refusal !== null && <div className="hold-modal-refusal">{dialog.refusal}</div>}
        {(trying || (looking && late)) && (
          <div role="status" className="hold-modal-busy">
            {dialog.busy}
          </div>
        )}
        {dialog.note !== null && !under && (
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
        {format !== null && (
          <label className="hold-modal-choice">
            <span>Format :</span>
            <select className="hold-modal-select" value={format} onChange={(e) => choose(e.target.value as PackFormat)}>
              {dialog.formats.map((f) => (
                <option key={f.format} value={f.format}>
                  {f.label}
                </option>
              ))}
            </select>
          </label>
        )}
        {flat && (
          <>
            <ul aria-label="Où va chaque fichier" className="hold-flat-dest">
              {flat.files.map((f, i) => (
                <li key={i}>
                  {f.name} → <b>{flatPlace(text, f.folder, keep, flat.files.length > 1)}</b>
                </li>
              ))}
              {flat.more !== null && <li>{flat.more}</li>}
            </ul>
            <label className="hold-flat-check">
              <input
                type="checkbox"
                aria-label="Garder les sous-dossiers"
                aria-describedby="hold-flat-help"
                checked={keep}
                onChange={(e) => {
                  const kept = e.target.checked;
                  setKeep(kept);
                  tell("dialog_keep", () => dialogKeep(dialog.shown, kept));
                }}
              />
              <span>
                Garder les sous-dossiers
                <small id="hold-flat-help">{flat.help}</small>
              </span>
            </label>
          </>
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
        {under && <div className="hold-modal-after">{dialog.note}</div>}
        {flat && <div className="hold-modal-after">{(!keep && onConflict === "ask" && flat.twins) || flat.undo}</div>}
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
 * An agent's says who waits, and has « Plus tard » (Échap): nothing is decided.
 * @param props - `question`, the snapshot's room question; `agent`, whose it is, `null` for the person's own.
 * @returns The window over the panes.
 */
export function RoomDialog({ question, agent = null }: { question: Extract<QuestionView, { kind: "room" }>; agent?: Asker | null }) {
  const retry = useRef<HTMLButtonElement>(null);
  useEffect(() => retry.current?.focus(), []);
  const answer = (choice: RoomChoice | null) => send("answer_room", answerRoom(question.op, choice));
  const later = () => send("agent_later", agentLater());
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Pas assez de place"
        className={`hold-modal${agent ? " is-wide" : ""}`}
        onKeyDown={(event) => {
          // (held down since « Répondre », Entrée would answer unread)
          if (agent && event.repeat && event.key === "Enter") event.preventDefault();
          else modalKey(event, agent ? later : () => answer(null));
        }}
      >
        <div className="hold-modal-title">Pas assez de place</div>
        <AskerLine agent={agent} />
        <div className="hold-modal-text">{question.text}</div>
        <div className="hold-modal-buttons">
          {agent && (
            <button type="button" className="hold-modal-button" onClick={later}>
              Plus tard
            </button>
          )}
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

/**
 * « Données annexes perdues »: a move to a disk that cannot keep what other programs added to the
 * files; « Annuler » (Échap, and the focus: what is lost does not come back) and « Déplacer quand
 * même ». An agent is never asked: its move is refused.
 * @param props - `question`, the snapshot's question.
 * @returns The window over the panes.
 */
export function StreamsDialog({ question }: { question: Extract<QuestionView, { kind: "streams" }> }) {
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => cancel.current?.focus(), []);
  const armed = useArmed(String(question.op));
  const answer = (anyway: boolean) => send("answer_streams", answerStreams(question.op, anyway));
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Données annexes perdues"
        className="hold-modal"
        onKeyDown={(event) => {
          // (held down since the last window, Entrée would answer unread)
          if (event.repeat && event.key === "Enter") event.preventDefault();
          else modalKey(event, () => answer(false));
        }}
      >
        <div className="hold-modal-title">Données annexes perdues</div>
        <div className="hold-modal-text">{question.text}</div>
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button" onClick={(click) => (click.detail === 0 || armed(click)) && answer(true)}>
            Déplacer quand même
          </button>
          <button ref={cancel} type="button" className="hold-modal-button is-primary" onClick={() => answer(false)}>
            Annuler
          </button>
        </div>
      </div>
    </div>
  );
}
