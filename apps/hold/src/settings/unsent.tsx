import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { answerUnsentAbandon, unsentAbandon, unsentOpen, unsentOpenFolder, unsentSend } from "../lib/ipc";
import type { QuestionView, UnsentView } from "../lib/snapshot";
import { keepFocus, keepRun, modalKey, tabWithin } from "../views/modalKeys";

/** The section's bottom line (non-renvoyes-etats, README: « La ligne du bas de la rubrique devient… »). */
export const UNSENT_FOOT =
  "↑ ↓ choisit · Entrée renvoie, ou ouvre la copie si la connexion a disparu, ou le dossier si la copie manque · Suppr abandonne, ou supprime le dossier";

/** The line under the frame, the send back may have happened (Rust's `MAYBE_SENT`). */
export const MAYBE_SENT = "Le renvoi a peut-être eu lieu : Hold compare avec le serveur avant de renvoyer.";

/** The line under the frame, the connection was deleted (non-renvoyes-etats 2). */
export const CONNECTION_GONE = "Sa connexion a été supprimée : Hold ne sait plus vers quel serveur le renvoyer.";

/** The line under the frame, the copy is missing from its folder (non-renvoyes-etats 3). */
export const COPY_MISSING = "La copie n’est plus dans son dossier : il n’y a rien à renvoyer.";

type Edition = Extract<UnsentView, { kind: "edition" }>;

/** What an item does: its buttons, left to right, and what Entrée and Suppr do. */
interface Actions {
  /** The buttons, left to right; the first is the quiet one. */
  buttons: { label: string; quiet?: boolean; off?: boolean; run: () => void }[];
  /** Entrée. */
  enter: (() => void) | null;
  /** Suppr. */
  remove: (() => void) | null;
}

/**
 * « modifié à 10:12 » (today) or « modifié le 26/12/2026 à 09:41 », from Rust's `09:41` or `26/12/2026 09:41`.
 * @param modified - Rust's text.
 * @returns The line next to the name.
 */
export function modifiedText(modified: string): string {
  const [day, hour] = modified.split(" ");
  return hour === undefined ? `modifié à ${day}` : `modifié le ${day} à ${hour}`;
}

/**
 * The connection's name in `sftp://vps-prod/etc/nginx/nginx.conf`: `vps-prod` (« Renvoi à vps-prod… »).
 * @param to - The address the edition goes back to.
 * @returns The name, or the address itself if it has no `://`.
 */
export function serverOf(to: string): string {
  const at = to.indexOf("://");
  if (at < 0) return to;
  const host = to.slice(at + 3).split("/")[0] ?? "";
  return host.slice(host.lastIndexOf("@") + 1);
}

/**
 * The buttons and keys of an item (rubriques-f4, non-renvoyes-etats 1 to 3).
 * @param item - The item.
 * @returns Its actions.
 */
export function actionsOf(item: UnsentView): Actions {
  const { id } = item;
  const abandon = () => send("unsent_abandon", unsentAbandon(id));
  const open = () => send("unsent_open", unsentOpen(id));
  if (item.kind === "orphan") {
    return {
      buttons: [
        { label: "Supprimer le dossier…", quiet: true, run: abandon },
        { label: "Ouvrir le dossier", run: open },
      ],
      enter: open,
      remove: abandon,
    };
  }
  const folder = () => send("unsent_open_folder", unsentOpenFolder(id));
  if (item.copyMissing) {
    return {
      buttons: [
        { label: "Supprimer le dossier…", quiet: true, run: abandon },
        { label: "Ouvrir le dossier", run: folder },
      ],
      enter: folder,
      remove: abandon,
    };
  }
  if (item.connectionGone) {
    return {
      buttons: [
        { label: "Abandonner…", quiet: true, run: abandon },
        { label: "Ouvrir le dossier", run: folder },
        { label: "Ouvrir la copie", run: open },
      ],
      enter: open,
      remove: abandon,
    };
  }
  const sendBack = () => send("unsent_send", unsentSend(id));
  // (while it goes, « Abandonner… » and « Renvoyer… » are greyed, not hidden: the back refuses to abandon it)
  return {
    buttons: [
      { label: "Abandonner…", quiet: true, off: item.sending, run: abandon },
      { label: "Ouvrir la copie", run: open },
      { label: "Renvoyer…", off: item.sending, run: sendBack },
    ],
    enter: item.sending ? null : sendBack,
    remove: item.sending ? null : abandon,
  };
}

/**
 * The line under an edition's frame, if any.
 * @param item - The edition.
 * @returns The line.
 */
function sayOf(item: Edition): ReactNode {
  if (item.copyMissing)
    return (
      <span className="hold-f4-say" data-warn>
        {COPY_MISSING}
      </span>
    );
  if (item.connectionGone)
    return (
      <span className="hold-f4-say" data-warn>
        {CONNECTION_GONE}
      </span>
    );
  if (item.sending)
    return (
      <span className="hold-f4-say" data-busy>
        <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" className="hold-connecting-spin">
          <circle className="hold-connecting-ring" cx="12" cy="12" r="9" />
          <path className="hold-connecting-arc" d="M12 3a9 9 0 0 1 9 9" />
        </svg>
        Renvoi à {serverOf(item.to)}…
      </span>
    );
  if (item.maybeSent) return <span className="hold-f4-say">{MAYBE_SENT}</span>;
  return null;
}

/** An edition: a file. */
const FILE_ICON = (
  <svg aria-hidden="true" className="hold-f4-icon" width="16" height="16" viewBox="0 0 24 24">
    <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" />
    <path d="M14 3v5h5M9 14l2 2 4-4" />
  </svg>
);

/** A folder without a journal, a connection gone, a copy missing: the coral folder. */
const ORPHAN_ICON = (
  <svg aria-hidden="true" className="hold-f4-icon" data-warn width="16" height="16" viewBox="0 0 24 24">
    <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    <path d="M12 10.5v3M12 16v.5" />
  </svg>
);

/**
 * One card.
 * @param props - The item, whether it is chosen, and the section greyed.
 * @returns The card.
 */
function Card({ item, chosen, locked, choose }: { item: UnsentView; chosen: boolean; locked: boolean; choose: () => void }) {
  const actions = actionsOf(item);
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget || locked) return;
    const run = e.key === "Enter" ? actions.enter : e.key === "Delete" ? actions.remove : null;
    if (run) {
      e.preventDefault();
      run();
    }
  };
  const head =
    item.kind === "orphan" ? (
      <div className="hold-f4-line">
        <span className="hold-f4-name">Copie d’édition sans journal</span>
        <span className="hold-f4-when">Hold ne sait pas vers quel serveur la renvoyer</span>
      </div>
    ) : (
      <div className="hold-f4-line">
        <span className="hold-f4-name">{item.file}</span>
        <span className="hold-f4-when">{modifiedText(item.modified)}</span>
      </div>
    );
  const rows =
    item.kind === "orphan" ? (
      <div className="hold-f4-kv">
        <span>Dossier</span>
        <span className="hold-f4-mono" data-dim title={item.folder}>
          {item.folder}
        </span>
        {item.files.map((f, i) => (
          <Pair key={f} label={i === 0 ? "Fichiers" : ""} value={f} />
        ))}
        {item.more && <Pair label="" value={item.more} dim />}
      </div>
    ) : (
      <div className="hold-f4-kv">
        <span>Vers</span>
        <span className="hold-f4-mono" title={item.to}>
          {item.to}
        </span>
        <span>Copie</span>
        <span className="hold-f4-mono" data-dim title={item.copy}>
          {item.copyMissing ? `${item.copy} · absente` : item.copy}
        </span>
      </div>
    );
  const warn = item.kind === "orphan" || item.connectionGone || item.copyMissing;
  return (
    <div
      className="hold-f4-card"
      role="listitem"
      tabIndex={0}
      aria-current={chosen ? true : undefined}
      data-id={item.id}
      onFocus={choose}
      onMouseDown={choose}
      onKeyDown={key}
    >
      {warn ? ORPHAN_ICON : FILE_ICON}
      <div className="hold-f4-text">
        {head}
        {rows}
        {item.kind === "edition" && sayOf(item)}
      </div>
      <div className="hold-f4-acts">
        {actions.buttons.map((b) => (
          <button
            key={b.label}
            type="button"
            className="hold-f4-button"
            data-quiet={b.quiet ? true : undefined}
            disabled={locked || b.off}
            onClick={b.run}
          >
            {b.label}
          </button>
        ))}
      </div>
    </div>
  );
}

/**
 * A label and its value in a card.
 * @param props - The label (empty under the first), the value, and whether it is dim.
 * @returns The two cells.
 */
function Pair({ label, value, dim }: { label: string; value: string; dim?: boolean }) {
  return (
    <>
      <span>{label}</span>
      <span data-dim={dim ? true : undefined}>{value}</span>
    </>
  );
}

/**
 * « Modifications non renvoyées » in Paramètres (rubriques-f4, non-renvoyes-etats): what F4 left to send back, one
 * card each, editions first then folders without a journal (Rust's order). ↑ ↓ choose, Entrée and Suppr act.
 * @param props - `items`, `Snapshot.unsent`; `locked`, while settings.json does not read.
 * @returns The section's list, or its empty state.
 */
export function UnsentSection({ items, locked, question = null }: { items: readonly UnsentView[]; locked: boolean; question?: QuestionView | null }) {
  const [chosenId, setChosenId] = useState<string | null>(null);
  const asked = question?.kind === "unsentAbandon" ? <UnsentAbandonDialog key={question.id} question={question} /> : null;
  if (items.length === 0) {
    return (
      <>
        <div className="hold-f4-empty">
          <b>Aucune modification non renvoyée.</b>
          <span>Un fichier modifié par F4 que Hold n’a pas pu renvoyer apparaîtra ici.</span>
        </div>
        {asked}
      </>
    );
  }
  // (the chosen card, or the first one once it has left the list)
  const chosen = items.find((i) => i.id === chosenId) ?? items[0]!;
  const move = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const at = items.indexOf(chosen) + (e.key === "ArrowDown" ? 1 : -1);
    const next = items[Math.max(0, Math.min(items.length - 1, at))]!;
    setChosenId(next.id);
    e.currentTarget.querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus();
  };
  return (
    <>
      <div className="hold-f4-list" role="list" aria-label="Modifications non renvoyées" onKeyDown={move}>
        {items.map((item) => (
          <Card key={item.id} item={item} chosen={item === chosen} locked={locked} choose={() => setChosenId(item.id)} />
        ))}
      </div>
      {asked}
    </>
  );
}

/**
 * The text with its address in Geist Mono (`mono`, as Rust gives it), the rest as it is.
 * @param text - « La copie modifiée va à la corbeille ; sftp://vps-prod/etc/nginx/nginx.conf ne change pas. »
 * @param mono - The address in it, or `null`.
 * @returns The text drawn.
 */
function withMono(text: string, mono: string | null): ReactNode {
  const at = mono ? text.indexOf(mono) : -1;
  if (!mono || at < 0) return text;
  return (
    <>
      {text.slice(0, at)}
      <span className="hold-modal-address">{mono}</span>
      {text.slice(at + mono.length)}
    </>
  );
}

/**
 * « Abandonner les modifications de nginx.conf ? », « Supprimer ce dossier d'édition ? »: the window « Supprimer
 * définitivement »'s, over Paramètres where it was asked. « Annuler » has the keyboard (Entrée, Échap), the confirmation
 * in red; a question drawn once is answered once.
 * @param props - `question`, the snapshot's.
 * @returns The window.
 */
export function UnsentAbandonDialog({ question }: { question: Extract<QuestionView, { kind: "unsentAbandon" }> }) {
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => cancel.current?.focus(), []);
  const answered = useRef(false);
  const answer = (confirmed: boolean) => {
    if (answered.current) return;
    answered.current = true;
    const call = answerUnsentAbandon(question.id, confirmed);
    send("answer_unsent_abandon", call);
    // (an answer that did not reach Hold is given again)
    call.catch(() => (answered.current = false));
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // (the section under it hears nothing, and Tab stays in it)
    event.stopPropagation();
    if (tabWithin(event.currentTarget, event)) return;
    modalKey(event, () => answer(false));
  };
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div role="alertdialog" aria-modal="true" aria-label={question.title} className="hold-modal" onKeyDown={onKeyDown}>
        <div className="hold-modal-title">{question.title}</div>
        <div className="hold-modal-text">{withMono(question.text, question.mono)}</div>
        <div className="hold-modal-buttons">
          <button ref={cancel} type="button" className="hold-modal-button" onClick={() => answer(false)}>
            Annuler
          </button>
          <button type="button" className="hold-modal-button is-danger" onClick={() => answer(true)}>
            {question.confirm}
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * Runs a call without waiting; a failure is logged.
 * @param name - The call, for the log.
 * @param call - Its pending result.
 */
function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}
