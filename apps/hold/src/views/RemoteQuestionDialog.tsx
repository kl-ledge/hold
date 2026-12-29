import { useEffect, useId, useRef, useState } from "react";
import { intents, remoteSubmit } from "../lib/ipc";
import { send } from "../lib/send";
import type { RemoteQuestion } from "../lib/snapshot";
import { keepFocus, modalKey } from "./modalKeys";

/** The coral triangle before the title of a key that changed (mockup `Empreinte`). */
export function Warn() {
  return (
    <svg
      aria-hidden="true"
      className="hold-modal-warn"
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M12 3l10 18H2z" />
      <path d="M12 10v5M12 18v.5" />
    </svg>
  );
}

/**
 * What a remote session asks (sources distantes, PR 9; mockups `MotDePasse`, `HoteInconnu`, `Empreinte`, `EmpreinteClair`),
 * as the core words it: the secret (« Se connecter à vps-prod », its field, the refusal in coral, « Retenir … »), a new
 * host's key (« Première connexion à vps-prod »), a key that changed (« L'empreinte de vps-prod a changé », then « Remplacer »
 * in red to confirm), and `Ctrl Maj F` with copies under way. The answering button sends `remote_submit` (the secret, forgotten
 * here at once), `remote_trust` or `remote_leave`; the other one, Échap and the backdrop `remote_cancel`. When `cancelDefault`,
 * the answering button is the quiet one on the left and Entrée gives up too; else Entrée answers. While the secret is tried,
 * the window says « Connexion à vps-prod… » and only gives up. When the answering button turns into « Remplacer », the keyboard
 * stays on « Ne pas se connecter » (design-ux, 2026-12-27): Entrée never replaces a key. The buttons never wrap; the window
 * grows to 520 px for them, and a long title ends with « … », whole in its tooltip.
 * The test of a bastion asks in the same window, over Paramètres: it gives what the buttons send.
 * @param props - `id`, the connection (none for a bastion's test); `question`, its session's; `onSubmit`, `onTrust` and
 * `onCancel`, in place of `remote_submit`, `remote_trust` and `remote_cancel`.
 * @returns The window over the panes.
 */
export function RemoteQuestionDialog({
  id = "",
  question,
  onSubmit = (secret, remember) => send("remote_submit", remoteSubmit(id, question.attempt, secret, remember)),
  onTrust = () => send("remote_trust", intents.remoteTrust(id, question.attempt)),
  onCancel = () => send("remote_cancel", intents.remoteCancel(id)),
}: {
  id?: string;
  question: RemoteQuestion;
  onSubmit?: (secret: string, remember: boolean) => void;
  onTrust?: () => void;
  onCancel?: () => void;
}) {
  const [secret, setSecret] = useState("");
  const [remember, setRemember] = useState(question.remember?.checked ?? false);
  const field = useRef<HTMLInputElement>(null);
  const textId = useId();
  const cancelButton = useRef<HTMLButtonElement>(null);
  const answerButton = useRef<HTMLButtonElement>(null);
  const trying = question.busy !== null;
  useEffect(() => {
    if (question.field) field.current?.focus();
    else (question.cancelDefault ? cancelButton : answerButton).current?.focus();
  }, [question.field, question.cancelDefault, question.refusal, question.confirm]);
  const answer = () => {
    if (trying) return;
    if (question.kind === "secret") {
      onSubmit(secret, remember);
      setSecret("");
    } else if (question.kind === "leave") send("remote_leave", intents.remoteLeave(id, question.attempt));
    else onTrust();
  };
  const cancel = onCancel;
  const answerClass =
    (question.danger ? " is-danger" : question.cancelDefault ? " is-quiet" : " is-primary") + (question.cancelDefault ? " is-left" : "");
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={question.title}
        className={`hold-modal is-remote${question.keys.length > 0 ? " has-keys" : ""}`}
        onKeyDown={(event) => modalKey(event, cancel, question.cancelDefault ? cancel : answer)}
      >
        <div className="hold-modal-title">
          {question.warn && <Warn />}
          <span className="hold-modal-title-text" title={question.title}>
            {question.title}
          </span>
        </div>
        <div id={textId} className="hold-modal-text">
          {question.text.before}
          {question.text.subject !== "" && <span className="hold-modal-address">{question.text.subject}</span>}
          {question.text.after}
        </div>
        {question.field && (
          <input
            ref={field}
            type="password"
            autoComplete="off"
            aria-labelledby={textId}
            className="hold-modal-field"
            value={secret}
            readOnly={trying}
            onChange={(e) => setSecret(e.target.value)}
          />
        )}
        {question.keys.length > 0 && (
          <div className="hold-modal-keys">
            {question.keys.map((k) => (
              <div key={k.label} className="hold-modal-key">
                <span>{k.label}</span>
                {/* « Noms illisibles »: not the certificate's data, the normal font and the secondary ink (owner, 07:32Z) */}
                <span className={k.muted ? "is-muted" : k.coral ? "is-coral" : undefined}>{k.value}</span>
              </div>
            ))}
          </div>
        )}
        {question.refusal !== null && !trying && (
          <div role="alert" className="hold-modal-refusal">
            {question.refusal}
          </div>
        )}
        {trying && (
          <div role="status" className="hold-modal-busy">
            {question.busy}
          </div>
        )}
        {question.remember !== null && (
          <label className="hold-modal-check">
            <input type="checkbox" checked={remember} disabled={trying} onChange={(e) => setRemember(e.target.checked)} />
            <span>{question.remember.label}</span>
          </label>
        )}
        {question.note !== null && (
          <div className="hold-modal-text">
            {question.note.before}
            {question.note.subject !== "" && <span className="hold-modal-address">{question.note.subject}</span>}
            {question.note.after}
          </div>
        )}
        {/* (the answering button that turns into « Remplacer » is told; the keyboard stays on « Ne pas se connecter ») */}
        <div className="hold-modal-buttons" aria-live="polite">
          {question.cancelDefault ? (
            <>
              <button ref={answerButton} type="button" className={`hold-modal-button${answerClass}`} onClick={answer}>
                {question.confirm}
              </button>
              <button ref={cancelButton} type="button" className="hold-modal-button is-primary" onClick={cancel}>
                {question.cancel}
              </button>
            </>
          ) : (
            <>
              <button type="button" className="hold-modal-button" onClick={cancel}>
                {question.cancel}
              </button>
              <button
                ref={answerButton}
                type="button"
                className={`hold-modal-button${answerClass}`}
                aria-disabled={trying ? "true" : undefined}
                onClick={answer}
              >
                {question.confirm}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
