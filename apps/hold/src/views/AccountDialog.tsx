import { useEffect, useRef, useState } from "react";
import { accountConflictAccept, accountSubmit, dialogCancel } from "../lib/ipc";
import { send } from "../lib/send";
import type { DialogView } from "../lib/snapshot";
import { keepFocus, modalKey } from "./modalKeys";

/**
 * « Se connecter à nas » (mockup `SmbIdentifiants`): the server refused the Windows account, and
 * Windows is given another one. The user is the last one that server took, the keyboard then on
 * the password. Entrée is « Se connecter », Échap « Annuler ». What is typed as a password goes
 * with its command and is forgotten here at once; while Windows connects, the window says so and
 * only gives up. A refusal is written under the fields, in coral, and asks for the password again. When Windows already
 * holds another account on that server, the window's text and button are the conflict's (the core writes them): the
 * button sends `account_conflict_accept` with the password field, the user stays as it is.
 * @param props - `dialog`, the snapshot's, with its `account`; `behind`, a question is drawn over
 * it: the keyboard is the question's, and comes back after.
 * @returns The window over the panes.
 */
export function AccountDialog({
  dialog,
  behind = false,
}: {
  dialog: DialogView & { account: NonNullable<DialogView["account"]> };
  behind?: boolean;
}) {
  const [user, setUser] = useState(dialog.account.user);
  const [password, setPassword] = useState("");
  const [remember, setRemember] = useState(dialog.account.remember);
  const userField = useRef<HTMLInputElement>(null);
  const passwordField = useRef<HTMLInputElement>(null);
  const trying = dialog.busy !== null;
  const conflict = dialog.account.conflict;
  // the server's address, `\\\\nas`, stands out in the text
  const [before, address, after] = dialog.text.split(/(\\\\\S+)/);
  useEffect(() => {
    if (behind) return;
    (userField.current?.value ? passwordField : userField).current?.focus();
  }, [behind, dialog.refusal]);
  const submit = () => {
    if (trying) return;
    if (conflict !== null) send("account_conflict_accept", accountConflictAccept(dialog.shown, password));
    else send("account_submit", accountSubmit(dialog.shown, user, password, remember));
    setPassword("");
  };
  const cancel = () => send("dialog_cancel", dialogCancel(dialog.shown));
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={dialog.title}
        className="hold-modal is-account"
        onKeyDown={(event) => modalKey(event, cancel, submit)}
      >
        <div className="hold-modal-title">{dialog.title}</div>
        <div className="hold-modal-text">
          {before}
          <span className="hold-modal-address">{address}</span>
          {after}
        </div>
        <label className="hold-modal-line">
          <span>Utilisateur</span>
          <input
            ref={userField}
            type="text"
            autoComplete="off"
            className="hold-modal-field"
            placeholder="DOMAINE\utilisateur"
            value={user}
            readOnly={trying || conflict !== null}
            spellCheck={false}
            onChange={(e) => setUser(e.target.value)}
          />
        </label>
        <label className="hold-modal-line">
          <span>Mot de passe</span>
          <input
            ref={passwordField}
            type="password"
            autoComplete="off"
            className="hold-modal-field"
            value={password}
            readOnly={trying}
            onChange={(e) => setPassword(e.target.value)}
          />
        </label>
        {dialog.refusal !== null && (
          <div role="alert" className="hold-modal-refusal">
            {dialog.refusal}
          </div>
        )}
        {trying && (
          <div role="status" className="hold-modal-busy">
            {dialog.busy}
          </div>
        )}
        <label className="hold-modal-check">
          <input type="checkbox" checked={remember} disabled={trying} onChange={(e) => setRemember(e.target.checked)} />
          <span>Retenir dans le Gestionnaire d&apos;identification de Windows</span>
        </label>
        {dialog.note !== null && <div className="hold-modal-text">{dialog.note}</div>}
        <div className="hold-modal-buttons">
          <button type="button" className="hold-modal-button" onClick={cancel}>
            {dialog.cancel}
          </button>
          <button type="button" className="hold-modal-button is-primary" aria-disabled={trying ? "true" : undefined} onClick={submit}>
            {dialog.button}
          </button>
        </div>
      </div>
    </div>
  );
}
