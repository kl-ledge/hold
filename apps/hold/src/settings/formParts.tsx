import { useId, type ReactNode } from "react";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import type { Alert, SshAuth } from "../lib/snapshot";
import { Check, Segmented } from "./controls";

/** « Mot de passe » while Windows keeps one for the account (mockup `Reglages.dc.html`, scene smb; design-ux m-l). */
export const KEPT_DOTS = "••••••••••";
/** The host key's field while Hold has not checked it (design-ux, 3). */
const NOT_VERIFIED = "Pas encore vérifiée";

/** An SFTP server's or a bastion's host key, as Rust gives it with the form (dev-back2, qitem-20261227185918-aee5c62d5cc93f38). */
export interface HostKey {
  /** `ED25519 SHA256:…`; `null`: not checked yet. */
  key: string | null;
  /** The line under the field, composed by Rust. */
  help: string;
}

export type { SshAuth };

/**
 * An alert line as text.
 * @param line - The line.
 * @returns Its words.
 */
export const alertText = (line: Alert) => `${line.before}${line.subject}${line.after}`;

/**
 * Whether Rust's `hostKey` has its shape.
 * @param value - The form's field.
 * @returns It is one.
 */
export function isHostKey(value: unknown): value is HostKey {
  if (typeof value !== "object" || value === null) return false;
  const v = value as Record<string, unknown>;
  return (v.key === null || typeof v.key === "string") && typeof v.help === "string";
}

/**
 * A server, an account or a letter in a hint or a status line: Geist Mono (design-ux, PR 5: in the help and state
 * sentences of the SMB form; never in a control's label).
 * @param props - `children`.
 * @returns The span.
 */
export function Mono({ children }: { children: ReactNode }) {
  return <span className="hold-conn-mono">{children}</span>;
}

/**
 * A line of the form: its label at left, its control, the hint under it (in coral for a refusal). In a `FormCard` it is a
 * row of the card; in a `hold-conn-grid`, two cells of the grid.
 * @param props - `label`; `hint`; `refused`; `labelId` and `hintId`, for a control named or described by them; `children`.
 * @returns The line.
 */
export function FormRow({
  label,
  hint,
  refused,
  labelId,
  hintId,
  children,
}: {
  label: string;
  hint?: ReactNode;
  refused?: boolean;
  labelId?: string;
  hintId?: string;
  children: ReactNode;
}) {
  return (
    <div className="hold-conn-line">
      <span id={labelId} className="hold-conn-label">
        {label}
      </span>
      <div className="hold-conn-cell">
        <div className="hold-conn-controls">{children}</div>
        {hint && (
          <span id={hintId} className="hold-conn-hint" data-refused={refused || undefined}>
            {hint}
          </span>
        )}
      </div>
    </div>
  );
}

/**
 * A card of a connection's page: its title, then its lines.
 * @param props - `title`; `children`, `FormRow`s.
 * @returns The card.
 */
export function FormCard({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section className="hold-form-card" aria-labelledby={id}>
      <h2 id={id}>{title}</h2>
      <div className="hold-form-box">{children}</div>
    </section>
  );
}

/**
 * How SSH signs in: « Agent SSH », « Clé » with « Parcourir… », or « Mot de passe » with « Retenir … ».
 * @param props - `auth`, `keyPath` and `remember`, the form's; `keepsPassphrase`, « Retenir … » is there for a key's
 * passphrase too (a bastion's); `password`, the one typed; `kept`, Windows keeps one for this account: dots; `locked`;
 * `onSet`, with what changed; `onPassword`.
 * @returns The lines.
 */
export function SignInRows({
  auth,
  keyPath,
  remember,
  keepsPassphrase = false,
  password,
  kept,
  locked,
  onSet,
  onPassword,
}: {
  auth: SshAuth;
  keyPath: string;
  remember: boolean;
  keepsPassphrase?: boolean;
  password: string;
  kept: boolean;
  locked: boolean;
  onSet: (patch: { auth?: SshAuth; key?: string; remember?: boolean }) => void;
  onPassword: (password: string) => void;
}) {
  const browse = () =>
    openFile(keyPath ? { directory: false, defaultPath: keyPath } : { directory: false }).then(
      (picked) => {
        if (typeof picked === "string") onSet({ key: picked });
      },
      (error: unknown) => console.error("Parcourir…", error),
    );
  const retained = auth === "password" ? "le mot de passe" : auth === "key" && keepsPassphrase ? "la phrase de passe" : null;
  return (
    <>
      <FormRow label="Authentification">
        <Segmented
          label="Authentification"
          options={[
            ["agent", "Agent SSH"],
            ["key", "Clé"],
            ["password", "Mot de passe"],
          ]}
          value={auth}
          disabled={locked}
          onPick={(a) => onSet({ auth: a })}
        />
      </FormRow>
      {auth === "key" && (
        <FormRow label="Clé">
          <input
            className="hold-set-input hold-conn-input"
            data-mono
            aria-label="Clé"
            value={keyPath}
            disabled={locked}
            onChange={(e) => onSet({ key: e.target.value })}
          />
          <button type="button" className="hold-conn-button" disabled={locked} onClick={() => void browse()}>
            Parcourir…
          </button>
        </FormRow>
      )}
      {auth === "password" && (
        <FormRow label="Mot de passe">
          <input
            className="hold-set-input hold-conn-input"
            data-mono
            type="password"
            autoComplete="off"
            aria-label="Mot de passe"
            placeholder={kept ? KEPT_DOTS : undefined}
            data-kept={kept || undefined}
            value={password}
            disabled={locked}
            onChange={(e) => onPassword(e.target.value)}
          />
        </FormRow>
      )}
      {retained && (
        <FormRow label="">
          <Check
            text={`Retenir ${retained} dans le Gestionnaire d’identification de Windows`}
            on={remember}
            disabled={locked}
            onFlip={(on) => onSet({ remember: on })}
          />
        </FormRow>
      )}
    </>
  );
}

/**
 * The host key Hold checked, read only.
 * @param props - `hostKey`, Rust's; `null`: not checked yet; `help`, the line under it without one.
 * @returns The line.
 */
export function HostKeyRow({ hostKey, help }: { hostKey: HostKey | null; help?: string }) {
  return (
    <FormRow label="Empreinte de l’hôte" hint={hostKey?.help ?? help}>
      <input
        className="hold-set-input hold-conn-input"
        data-mono={hostKey?.key ? true : undefined}
        data-readonly
        aria-label="Empreinte de l’hôte"
        value={hostKey?.key ?? NOT_VERIFIED}
        readOnly
      />
    </FormRow>
  );
}

/** A bastion's icon (mockup): a shield, and the way through it. */
export function BastionIcon() {
  return (
    <svg aria-hidden="true" className="hold-bast-icon" width="16" height="16" viewBox="0 0 24 24">
      <path d="M12 3l8 3v6c0 4.5-3.2 7.8-8 9-4.8-1.2-8-4.5-8-9V6z" />
      <path d="M8.5 12h7M13 9.5l2.5 2.5-2.5 2.5" />
    </svg>
  );
}

/** The chevron of a title that folds, and of a field that opens. */
export function Chevron() {
  return (
    <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
      <path d="M2 3.5l3 3 3-3" />
    </svg>
  );
}
