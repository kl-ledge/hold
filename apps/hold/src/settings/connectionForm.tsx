import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { intents } from "../lib/ipc";
import type { FormField } from "../lib/snapshot";
import { cleanPath, shownPath, spelledPath } from "../lib/folders";
import { Combo } from "./combo";
import { Check, Segmented, Select, type Choice } from "./controls";
import { FormCard, FormRow, HostKeyRow, isHostKey, KEPT_DOTS, Mono, SignInRows } from "./formParts";
import {
  type Draft,
  smbServer,
  s3Bucket,
  S3_REGIONS,
  sftpKeepsOne,
  sftpKeptFor,
  sftpMoved,
  ftpTls,
  type FtpTls,
  ftpParse,
  ftpAccountOf,
  ftpRewrite,
  ftpDefaultPort,
} from "./connectionDraft";

/** The name of the row being made, in italics. */
export const NEW_NAME = "Nouvelle connexion";
/** Under « Adresse » of an SMB connection (mockup, scene `smb`). */
const SMB_HINT = "Un serveur seul (\\\\nas) montre ses partages. Sans connexion enregistrée, taper l’adresse dans la ligne du chemin suffit.";

/** Under an SFTP connection's address (mockup `Reglages.dc.html`, scene sftp). */
const SFTP_HINT = "Le type, l’hôte, le port, l’utilisateur et le dossier de départ se lisent dans l’adresse. Un nom de ~/.ssh/config marche aussi.";
/** The example in a new SFTP connection's empty address (design-ux, qitem-20261227185846-47acd491, 5). */
const SFTP_EXAMPLE = "sftp://utilisateur@serveur/dossier";
/** Its help on a new connection, before Rust has one to give (design-ux, 3; Rust's `hostKey.help` says the same). */
const VERIFY_LATER = "Vous la vérifierez à la première ouverture dans le volet.";

/** Under an FTP connection's address (mockup `Reglages.dc.html`, scene ftp). */
const FTP_HINT = "ftps:// choisit le chiffrement ; ftp:// sans chiffrement est accepté mais signalé.";
/** The example in a new FTP connection's empty address (design-ux, qitem-20261228102207-5097d8e6, c). */
const FTP_EXAMPLE = "ftps://utilisateur@serveur/dossier";
/** Under « Chiffrement » in implicit FTPS only (mockup ftps-implicite-port, rule 3). */
const FTP_IMPLICIT_HINT = "Le FTPS implicite utilise en général le port 990.";
/** Under « Chiffrement » without any, in coral, in the 990 hint's place (spec l.161; design-ux, 5097d8e6, b). */
const FTP_CLEAR_WARNING = "Sans chiffrement, le mot de passe et les fichiers passent en clair sur le réseau.";

/** Under « Dossier » (spec « Dossier »). */
const FOLDER_HINT = "Un dossier qui n’existe pas est créé. « / » fait un sous-dossier : Travail/Documents/Production.";

/**
 * « Dossier »: free text, the known folders suggested as « Travail / Prod ». The draft holds the path as it is sent, a
 * known folder in its own spelling; the field keeps what is typed until it is left.
 * @param props - `value`, the draft's folder; `saved`, the connection's as saved; `folders`, Rust's paths; `locked`;
 * `refusal`, Rust's under `group`; `onSet`.
 * @returns The line of the form.
 */
function FolderRow({
  value,
  saved,
  folders,
  locked,
  refusal,
  onSet,
}: {
  value: string | null;
  saved: string | null;
  folders: readonly string[];
  locked: boolean;
  refusal: string | undefined;
  onSet: (group: string | null) => void;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const hintId = useId();
  /** The folder a text stands for. */
  const pathOf = (text: string) => {
    const path = cleanPath(text);
    return path === null ? null : spelledPath(path, folders);
  };
  // (the draft moved since: what was typed is no longer its folder)
  const live = typed !== null && pathOf(typed) === value ? typed : null;
  const query = live === null ? null : cleanPath(live);
  // every folder while nothing is typed, or the text is the saved folder's; else those it is part of
  const all = query === null || value === saved;
  const options = folders
    .filter((path) => all || path.toLowerCase().includes(query.toLowerCase()))
    .map((path) => ({ value: path, text: shownPath(path) }));
  return (
    <FormRow label="Dossier" hint={refusal ?? FOLDER_HINT} hintId={hintId} refused={Boolean(refusal)}>
      <Combo
        label="Dossier"
        text={live ?? shownPath(value ?? "")}
        options={options}
        selected={value}
        disabled={locked}
        refused={Boolean(refusal)}
        describedBy={hintId}
        onText={(text) => {
          setTyped(text);
          const next = pathOf(text);
          if (next !== value) onSet(next);
        }}
        onPick={(path) => {
          setTyped(null);
          if (path !== value) onSet(path);
        }}
        onLeave={() => setTyped(null)}
      />
    </FormRow>
  );
}

/**
 * The page of a connection: its name as the title (« Nouvelle connexion » in grey without one), « Dupliquer » and
 * « Supprimer… », then two cards: « Serveur » (Nom, the address and what goes with it for its kind, Dossier) and
 * « Identification ».
 * @param props - The form, its state and what it sends.
 * @returns The fields.
 */
export function ConnectionForm({
  draft,
  via,
  isNew,
  groups,
  savedGroup,
  password,
  keeps,
  sftpSaved,
  savedAccount,
  savedS3,
  s3Line,
  kept,
  forgetServer,
  onForgetServer,
  locked,
  refusal,
  onSet,
  onName,
  onPassword,
  onDuplicate,
  onRemove,
}: {
  draft: Draft;
  /** The line of « Bastion », every kind's but SMB's. */
  via: ReactNode;
  isNew: boolean;
  groups: readonly string[];
  /** The folder of the connection as saved; `null` without one, or for a new connection. */
  savedGroup: string | null;
  password: string;
  /** Windows keeps a password for this « Un autre compte » (m-l): « Mot de passe » shows dots while none is typed. */
  keeps: boolean;
  /** `sftpKeptFor` of an SFTP connection as saved: its kept password is for that account and way only (review-qa m1). */
  sftpSaved: string | null;
  /** An FTP connection's account as saved (`user@host:port`): its kept password is for that one only. */
  savedAccount: string | null;
  /** An S3 connection as saved: its kept secret key is for that key and that endpoint only. */
  savedS3: Draft | null;
  /** Rust's line when the S3 component does not answer, in coral under an S3 address (design-ux, composant S3). */
  s3Line: string | null;
  kept: string | null;
  forgetServer: boolean;
  onForgetServer: (on: boolean) => void;
  locked: boolean;
  refusal: (field: FormField) => string | undefined;
  onSet: (patch: Draft) => void;
  onName: (name: string) => void;
  onPassword: (password: string) => void;
  onDuplicate: () => void;
  onRemove: () => void;
}) {
  const text = (k: string) => (typeof draft[k] === "string" ? (draft[k] as string) : "");
  const letters: Choice<string>[] = [{ value: "", text: "Aucune" }, ..."DEFGHIJKLMNOPQRSTUVWXYZ".split("").map((l) => ({ value: l, text: `${l}:` }))];
  const other = draft.account === "other";
  const name = text("name");
  const nameRow = (
    <FormRow label="Nom" hint={refusal("name") ?? (isNew ? "Proposé d’après l’adresse ; modifiable." : undefined)} refused={Boolean(refusal("name"))}>
      <input className="hold-set-input hold-conn-input" aria-label="Nom" value={name} disabled={locked} onChange={(e) => onName(e.target.value)} />
    </FormRow>
  );
  const folderRow = (
    <FolderRow
      value={text("group") || null}
      saved={savedGroup}
      folders={groups}
      locked={locked}
      refusal={refusal("group")}
      onSet={(group) => onSet({ group })}
    />
  );
  const shared = { nameRow, folderRow, isNew, password, locked, refusal, onSet, onPassword };
  return (
    <>
      <div className="hold-conn-head">
        <h1 className="hold-conn-title" data-new={!name || undefined}>
          {name || NEW_NAME}
        </h1>
        {!isNew && (
          <>
            <button type="button" className="hold-conn-button" disabled={locked} onClick={onDuplicate}>
              Dupliquer
            </button>
            <button type="button" className="hold-conn-button" data-quiet disabled={locked} onClick={onRemove}>
              Supprimer…
            </button>
          </>
        )}
      </div>
      {draft.kind === "smb" ? (
        <>
          <FormCard title="Serveur">
            {nameRow}
            <FormRow label="Adresse" hint={refusal("share") ?? SMB_HINT} refused={Boolean(refusal("share"))}>
              <input
                className="hold-set-input hold-conn-input"
                data-mono
                aria-label="Adresse"
                value={text("share")}
                disabled={locked}
                onChange={(e) => onSet({ share: e.target.value })}
              />
            </FormRow>
            <FormRow label="Lettre de lecteur">
              <Select
                label="Lettre de lecteur"
                choices={letters}
                value={text("letter")}
                width={160}
                disabled={locked}
                onPick={(l) => onSet({ letter: l || null })}
              />
            </FormRow>
            {folderRow}
          </FormCard>
          <FormCard title="Identification">
            <FormRow label="Compte">
              <Segmented
                label="Compte"
                options={[
                  ["windows", "Mon compte Windows"],
                  ["other", "Un autre compte"],
                ]}
                value={other ? "other" : "windows"}
                disabled={locked}
                onPick={(account) => onSet({ account })}
              />
            </FormRow>
            {!other && kept && smbServer(text("share")) && (
              <FormRow
                label=""
                hint={
                  <>
                    Windows l’a retenu pour <Mono>{kept}</Mono> : tant qu’il est là, Hold et l’Explorateur se connectent à{" "}
                    <Mono>{smbServer(text("share"))}</Mono> avec ce compte, pas avec le vôtre.
                  </>
                }
              >
                <Check
                  text={`Oublier le mot de passe de ${smbServer(text("share"))} retenu par Windows`}
                  on={forgetServer}
                  disabled={locked}
                  onFlip={onForgetServer}
                />
              </FormRow>
            )}
            {other && (
              <>
                <FormRow label="Utilisateur">
                  <input
                    className="hold-set-input hold-conn-input"
                    data-mono
                    aria-label="Utilisateur"
                    value={text("user")}
                    disabled={locked}
                    onChange={(e) => onSet({ user: e.target.value })}
                  />
                </FormRow>
                <FormRow label="Mot de passe">
                  <input
                    className="hold-set-input hold-conn-input"
                    data-mono
                    type="password"
                    aria-label="Mot de passe"
                    placeholder={keeps ? KEPT_DOTS : undefined}
                    data-kept={keeps || undefined}
                    value={password}
                    disabled={locked}
                    onChange={(e) => onPassword(e.target.value)}
                  />
                </FormRow>
                <FormRow
                  label=""
                  hint={
                    smbServer(text("share")) ? (
                      <>
                        C’est l’identifiant de <Mono>{smbServer(text("share"))}</Mono> que l’Explorateur utilise aussi.
                      </>
                    ) : undefined
                  }
                >
                  <Check
                    text="Retenir pour ce serveur dans le Gestionnaire d’identification de Windows"
                    on={draft.remember !== false}
                    disabled={locked}
                    onFlip={(remember) => onSet({ remember })}
                  />
                </FormRow>
              </>
            )}
          </FormCard>
        </>
      ) : draft.kind === "sftp" ? (
        <SftpFields {...shared} draft={draft} via={via} savedFor={sftpSaved} />
      ) : draft.kind === "ftp" ? (
        <FtpFields {...shared} draft={draft} via={via} savedAccount={savedAccount} />
      ) : draft.kind === "s3" ? (
        <S3Fields {...shared} draft={draft} via={via} saved={savedS3} componentLine={s3Line} />
      ) : (
        <FormCard title="Serveur">
          {nameRow}
          <FormRow label="Adresse">
            <span className="hold-conn-readonly">{String(draft.host ?? draft.bucket ?? "")}</span>
          </FormRow>
          {folderRow}
        </FormCard>
      )}
    </>
  );
}

/** What the fields of every kind take: the page's « Nom » and « Dossier » rows, which its « Serveur » card holds, and the form. */
interface KindProps {
  nameRow: ReactNode;
  folderRow: ReactNode;
  draft: Draft;
  isNew: boolean;
  password: string;
  locked: boolean;
  refusal: (field: FormField) => string | undefined;
  onSet: (patch: Draft) => void;
  onPassword: (password: string) => void;
}

/** Under an S3 connection's address, « Amazon S3 » only: a compatible service has none (mockup `Reglages.dc.html`, scene
 * nouvelle; design-ux 13:06Z). */
const S3_HINT = "Une adresse s3:// collée remplit le bucket et la région.";
/** Under « Point d’accès » (mockup `Distant.dc.html`, scene nouvelle-s3-compatible). */
const S3_ENDPOINT_HINT = "L’adresse que donne le fournisseur (MinIO, Wasabi, Scaleway, R2…).";
/** Under « Profil » (mockup `Reglages.dc.html`, scene nouvelle). */
const S3_PROFILE_HINT = "Lu dans %USERPROFILE%\\.aws : Hold ne copie pas ses clés.";
/** Under « Mode » when the way lets only the passive one through. */
const FTP_PASSIVE_ONLY = "Avec un bastion ou un proxy, seul le mode passif est possible.";
/** Under « Proxy », « Celui du PC » chosen. */
const FTP_PROXY_HINT = "Celui de HTTPS_PROXY, sauf pour les hôtes de NO_PROXY. Il doit aussi laisser passer les ports des transferts.";

/**
 * An S3 connection's cards (mockup `Reglages.dc.html`, scene nouvelle; the compatible service's and the keys' lines as in
 * `Distant.dc.html`, scenes nouvelle-s3 and nouvelle-s3-compatible, asked of design-ux). « Serveur »: Adresse (its
 * bucket), Service, Point d’accès and the path style for a compatible one, Région, « Bastion ». « Identification »: Accès, then Profil or
 * Clé d’accès, Clé secrète and « Retenir … ». The secret key is never in the form: typed, it goes as the password (dev-back2's contract).
 * @param props - `KindProps`, `via` (the line of « Bastion »), `saved` (the connection as saved), `componentLine` (Rust's line when hold-s3 does not
 * answer).
 * @returns The two cards.
 */
function S3Fields({
  nameRow,
  folderRow,
  draft,
  via,
  saved,
  componentLine,
  isNew,
  password,
  locked,
  refusal,
  onSet,
  onPassword,
}: KindProps & { via: ReactNode; saved: Draft | null; componentLine: string | null }) {
  const text = (k: string) => (typeof draft[k] === "string" ? (draft[k] as string) : "");
  const compatible = draft.service === "compatible";
  const keys = draft.access === "keys";
  // each profile with its region, when Rust gives it (design-ux 4: the list shows the region hold-s3 will take)
  const [profiles, setProfiles] = useState<{ name: string; region: string | null }[] | null>(null);
  useEffect(() => {
    let live = true;
    intents
      .s3Profiles()
      .then((given) => {
        if (!live) return;
        const read = given.map((p) => (typeof p === "string" ? { name: p, region: null } : p));
        const names = read.map((p) => p.name);
        setProfiles(read);
        // a new connection takes the first profile, `default` (dev-back2: first in the list)
        // (none: « Clés d’accès », since « Profil AWS » would lead nowhere; design-ux 5)
        if (isNew && !text("profile")) onSet(names[0] ? { profile: names[0] } : { access: "keys" });
      })
      .catch((error: unknown) => {
        console.error("s3_profiles failed", error);
        if (live) setProfiles([]);
      });
    return () => {
      live = false;
    };
    // (read once, when the form opens)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // design-ux (b'): an address of « Amazon S3 » typed or pasted, Hold asks Amazon its bucket's region, 400 ms after the
  // last key; the list takes it as if picked. Nothing shown meanwhile, nothing said without an answer (or without the
  // command: the region stays). A region picked by hand since, or another bucket meanwhile, keeps the late answer out.
  const address = text("address");
  const seen = useRef(address);
  const byHand = useRef(false);
  useEffect(() => {
    if (address === seen.current) return;
    seen.current = address;
    byHand.current = false;
    const bucket = s3Bucket(address);
    if (compatible || !bucket) return;
    let live = true;
    const timer = setTimeout(() => {
      intents
        .s3BucketRegion(bucket)
        .then((region) => {
          if (live && !byHand.current && region && seen.current === address) onSet({ region });
        })
        .catch(() => {});
    }, 400);
    return () => {
      live = false;
      clearTimeout(timer);
    };
    // (only the address and the service start a question)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [address, compatible]);
  // the profile written stays a choice even when .aws no longer has it
  const names = (profiles ?? []).map((p) => p.name);
  const profileChoices: Choice<string>[] = (names.includes(text("profile")) || !text("profile") ? names : [text("profile"), ...names]).map((n) => ({
    value: n,
    text: n,
  }));
  // the region written, else the chosen profile's, else Amazon's default: the one that will serve (design-ux 4, 13:04Z).
  // Empty is not written: hold-s3 takes the profile's, so another profile shows its own until one is picked by hand
  const chosenProfile = text("profile") || names[0] || "";
  const profileRegion = profiles?.find((p) => p.name === chosenProfile)?.region ?? "";
  const regionChoices: Choice<string>[] = [
    ...S3_REGIONS.map(([code, city]) => ({ value: code, text: `${code} · ${city}` })),
    ...[text("region"), profileRegion]
      .filter((r, i, all) => r && all.indexOf(r) === i && !S3_REGIONS.some(([code]) => code === r))
      .map((r) => ({ value: r, text: r })),
  ];
  // dots while Hold keeps a secret key for this key and this endpoint (Rust's `keeps.secretKey`): Rust forgets it when
  // either changes, or « Retenir … » is off, or the access is « Profil AWS »
  const keepsOne = typeof draft.keeps === "object" && draft.keeps !== null && (draft.keeps as { secretKey?: unknown }).secretKey === true;
  // (the secret carries the key, the service, the endpoint and the region: decision 159, design-ux 2)
  const kept =
    keepsOne && saved !== null && (["accessKeyId", "service", "endpoint", "region"] as const).every((k) => (saved[k] ?? "") === (draft[k] ?? ""));
  return (
    <>
      <FormCard title="Serveur">
        {nameRow}
        <FormRow
          label="Adresse"
          hint={refusal("address") ?? componentLine ?? (compatible ? undefined : S3_HINT)}
          refused={Boolean(refusal("address") ?? componentLine)}
        >
          <input
            className="hold-set-input hold-conn-input"
            data-mono
            aria-label="Adresse"
            placeholder={isNew ? "s3://bucket" : undefined}
            autoFocus={isNew}
            value={text("address")}
            disabled={locked}
            onChange={(e) => onSet({ address: e.target.value })}
          />
        </FormRow>
        <FormRow label="Service">
          <Segmented
            label="Service"
            options={[
              ["amazon", "Amazon S3"],
              ["compatible", "Autre service compatible S3"],
            ]}
            value={compatible ? "compatible" : "amazon"}
            disabled={locked}
            onPick={(service) => onSet({ service })}
          />
        </FormRow>
        {compatible ? (
          <>
            <FormRow label="Point d’accès" hint={S3_ENDPOINT_HINT}>
              <input
                className="hold-set-input hold-conn-input"
                data-mono
                aria-label="Point d’accès"
                value={text("endpoint")}
                disabled={locked}
                onChange={(e) => onSet({ endpoint: e.target.value })}
              />
            </FormRow>
            <FormRow label="Région">
              <input
                className="hold-set-input hold-conn-input hold-conn-region"
                data-mono
                aria-label="Région"
                value={text("region")}
                disabled={locked}
                onChange={(e) => {
                  byHand.current = true;
                  onSet({ region: e.target.value });
                }}
              />
              <Check
                text="Adresse avec le bucket dans le chemin"
                on={draft.pathStyle === true}
                disabled={locked}
                onFlip={(pathStyle) => onSet({ pathStyle })}
              />
            </FormRow>
          </>
        ) : (
          <FormRow label="Région">
            <Select
              label="Région"
              className="hold-conn-wide"
              choices={regionChoices}
              value={text("region") || (keys ? "" : profileRegion) || "us-east-1"}
              disabled={locked}
              onPick={(region) => {
                byHand.current = true;
                onSet({ region });
              }}
            />
          </FormRow>
        )}
        {via}
        {folderRow}
      </FormCard>
      <FormCard title="Identification">
        <FormRow label="Accès">
          <Segmented
            label="Accès"
            options={[
              ["profile", "Profil AWS"],
              ["keys", "Clés d’accès"],
            ]}
            value={keys ? "keys" : "profile"}
            disabled={locked}
            onPick={(access) => onSet({ access })}
          />
        </FormRow>
        {keys ? (
          <>
            <FormRow label="Clé d’accès">
              <input
                className="hold-set-input hold-conn-input"
                data-mono
                aria-label="Clé d’accès"
                value={text("accessKeyId")}
                disabled={locked}
                onChange={(e) => onSet({ accessKeyId: e.target.value })}
              />
            </FormRow>
            <FormRow label="Clé secrète">
              <input
                className="hold-set-input hold-conn-input"
                data-mono
                type="password"
                aria-label="Clé secrète"
                placeholder={kept ? KEPT_DOTS : undefined}
                data-kept={kept || undefined}
                value={password}
                disabled={locked}
                onChange={(e) => onPassword(e.target.value)}
              />
            </FormRow>
            <FormRow label="">
              <Check
                text="Retenir la clé secrète dans le Gestionnaire d’identification de Windows"
                on={draft.remember !== false}
                disabled={locked}
                onFlip={(remember) => onSet({ remember })}
              />
            </FormRow>
          </>
        ) : (
          <FormRow label="Profil" hint={S3_PROFILE_HINT}>
            {profileChoices.length > 0 ? (
              <Select
                label="Profil"
                className="hold-conn-wide"
                choices={profileChoices}
                value={text("profile") || (profileChoices[0]?.value ?? "")}
                disabled={locked}
                onPick={(profile) => onSet({ profile })}
              />
            ) : (
              <Select label="Profil" className="hold-conn-wide" choices={[{ value: "", text: "Aucun profil" }]} value="" disabled onPick={() => {}} />
            )}
          </FormRow>
        )}
      </FormCard>
    </>
  );
}

/**
 * An SFTP connection's cards (mockup `Reglages.dc.html`, scene sftp; design-ux qitem-20261227185846-47acd491).
 * « Serveur »: Adresse, « Bastion ». « Identification »: Authentification (« Agent SSH », « Clé », « Mot de passe »), the
 * key and « Parcourir… » or the password and « Retenir … », the host key read only.
 * @param props - `KindProps`, `via` (the line of « Bastion »), `savedFor` (`sftpKeptFor` of it as saved).
 * @returns The two cards.
 */
function SftpFields({
  nameRow,
  folderRow,
  draft,
  via,
  savedFor,
  isNew,
  password,
  locked,
  refusal,
  onSet,
  onPassword,
}: KindProps & { via: ReactNode; savedFor: string | null }) {
  const text = (k: string) => (typeof draft[k] === "string" ? (draft[k] as string) : "");
  const auth = draft.auth === "key" || draft.auth === "password" ? draft.auth : "agent";
  const hostKey = isHostKey(draft.hostKey) ? draft.hostKey : null;
  // dots while Hold keeps a password for it (Rust's `keeps`, design-ux m1): typing replaces them; nothing is forgotten
  // before « Appliquer », which forgets it when « Retenir… » is off or the authentication is no longer « Mot de passe »
  // (only for the account and the way as saved: another host, user or bastion is another one, as SMB's dots, review-qa m1)
  const kept = sftpKeepsOne(draft) && sftpKeptFor(draft) === savedFor;
  // (an SFTP address holds Rust's host and port: their refusals show under it, as FTP's; recette 1.6)
  const addressRefusal = refusal("address") ?? refusal("host") ?? refusal("port");
  return (
    <>
      <FormCard title="Serveur">
        {nameRow}
        <FormRow label="Adresse" hint={addressRefusal ?? SFTP_HINT} refused={Boolean(addressRefusal)}>
          <input
            className="hold-set-input hold-conn-input"
            data-mono
            aria-label="Adresse"
            placeholder={isNew ? SFTP_EXAMPLE : undefined}
            autoFocus={isNew}
            value={text("address")}
            disabled={locked}
            onChange={(e) => onSet(sftpMoved(draft, savedFor, { address: e.target.value }))}
          />
        </FormRow>
        {via}
        {folderRow}
      </FormCard>
      <FormCard title="Identification">
        <SignInRows
          auth={auth}
          keyPath={text("key")}
          remember={draft.remember !== false}
          password={password}
          kept={kept}
          locked={locked}
          onSet={onSet}
          onPassword={onPassword}
        />
        <HostKeyRow hostKey={hostKey} help={VERIFY_LATER} />
      </FormCard>
    </>
  );
}

/**
 * An FTP address with `user` in place of the one written (none for an empty `user`), its other parts as typed.
 * @param address - The address.
 * @param user - The user.
 * @returns The address; an empty one stays empty.
 */
function ftpWithUser(address: string, user: string): string {
  const trimmed = address.trim();
  if (trimmed === "") return address;
  const m = /^(ftps?:\/\/)?(?:[^@/]*@)?(.*)$/i.exec(trimmed);
  return `${m?.[1] ?? ""}${user ? `${user}@` : ""}${m?.[2] ?? trimmed}`;
}

/**
 * An FTP connection's cards (mockup `Reglages.dc.html`, scene ftp; ftps-implicite-port; design-ux
 * qitem-20261228102207-5097d8e6). « Serveur »: Adresse, Chiffrement and its hint or warning, « Bastion », Proxy
 * and Mode, passive alone with either. « Identification »:
 * « Anonyme », Mot de passe and « Retenir … ». The address and « Chiffrement » follow each other (`ftp://` ↔ « Aucun : FTP simple »); the port shown follows the
 * encryption (21 ↔ 990) until it is changed by hand (rules 1, 2 and 4); « Anonyme » takes the user out of the address and
 * gives it back.
 * @param props - `KindProps`, `via` (the line of « Bastion »), `savedAccount` (its account as saved).
 * @returns The two cards.
 */
function FtpFields({
  nameRow,
  folderRow,
  draft,
  via,
  savedAccount,
  isNew,
  password,
  locked,
  refusal,
  onSet,
  onPassword,
}: KindProps & { via: ReactNode; savedAccount: string | null }) {
  const addressRef = useRef<HTMLInputElement>(null);
  const address = typeof draft.address === "string" ? draft.address : "";
  const tls = ftpTls(draft);
  const anonymous = draft.anonymous === true;
  const wanted = draft.portWanted === true;
  const bastion = typeof draft.bastion === "string";
  const proxy = draft.proxy === true;
  // the account an address signs in as: its user (none when anonymous), host, and the port it uses
  const accountOf = (a: string, t: FtpTls, anon: boolean) => {
    const { host, user, port } = ftpParse(a);
    return ftpAccountOf({ host, user, port, tls: t, anonymous: anon, bastion: draft.bastion });
  };
  const isSaved = (a: string, t: FtpTls, anon: boolean) => savedAccount !== null && !anon && accountOf(a, t, anon) === savedAccount;
  // dots while Hold keeps a password for the account as saved (Rust's `keeps`, as SFTP's): another one, none
  const keepsOne = typeof draft.keeps === "object" && draft.keeps !== null && (draft.keeps as { password?: unknown }).password === true;
  const kept = keepsOne && isSaved(address, tls, anonymous);
  // another account: « Retenir… » off; back to the one saved, on again (as SFTP's, review-qa m1)
  const withRemember = (patch: Draft, a: string, t: FtpTls, anon: boolean): Draft =>
    keepsOne && isSaved(a, t, anon) !== isSaved(address, tls, anonymous) ? { ...patch, remember: isSaved(a, t, anon) } : patch;

  const onAddress = (next: string) => {
    const before = ftpParse(address);
    const parts = ftpParse(next);
    // a port typed or changed is wanted, `:21` included (rules 2 and 4); none written is none (rule 5)
    const nowWanted = parts.port === undefined ? false : parts.port !== before.port ? true : wanted;
    // `ftp://` typed is « Aucun : FTP simple »; `ftps://` typed leaves an FTPS as chosen
    const nextTls: FtpTls = parts.scheme === "ftp" ? "none" : parts.scheme === "ftps" && tls === "none" ? "explicit" : tls;
    let a = next;
    if (nextTls !== tls && !nowWanted && parts.port !== undefined) a = ftpRewrite(next, nextTls === "none" ? "ftp" : "ftps", ftpDefaultPort(nextTls));
    // `utilisateur@` typed unticks « Anonyme » (design-ux, a)
    const anon = anonymous && parts.user === "";
    const patch: Draft = { address: a, portWanted: nowWanted };
    if (nextTls !== tls) patch.tls = nextTls;
    if (anon !== anonymous) patch.anonymous = anon;
    onSet(withRemember(patch, a, nextTls, anon));
  };
  const onTls = (t: FtpTls) => {
    const { port } = ftpParse(address);
    // the scheme follows; the port too, while not wanted and shown (rules 1 and 5)
    const a = ftpRewrite(address, t === "none" ? "ftp" : "ftps", !wanted && port !== undefined ? ftpDefaultPort(t) : undefined);
    onSet(withRemember({ tls: t, address: a }, a, t, anonymous));
  };
  const onAnonymous = (on: boolean) => {
    if (on) {
      // the user leaves the address, kept to come back (design-ux, a)
      const a = ftpWithUser(address, "");
      // (« Retenir… » hidden is left as it is: nothing kept is used while anonymous)
      onSet({ anonymous: true, address: a, userBefore: ftpParse(address).user });
    } else {
      const before = typeof draft.userBefore === "string" ? draft.userBefore : "";
      const a = before ? ftpWithUser(address, before) : address;
      onSet(withRemember({ anonymous: false, address: a }, a, tls, false));
      addressRef.current?.focus();
    }
  };
  const addressRefusal = refusal("address") ?? refusal("host") ?? refusal("port") ?? refusal("user");
  return (
    <>
      <FormCard title="Serveur">
        {nameRow}
        <FormRow label="Adresse" hint={addressRefusal ?? FTP_HINT} refused={Boolean(addressRefusal)}>
          <input
            ref={addressRef}
            className="hold-set-input hold-conn-input"
            data-mono
            aria-label="Adresse"
            placeholder={isNew ? FTP_EXAMPLE : undefined}
            autoFocus={isNew}
            value={address}
            disabled={locked}
            onChange={(e) => onAddress(e.target.value)}
          />
        </FormRow>
        {/* the 990 hint in implicit FTPS, the warning in coral without encryption: one place, never both (design-ux, b) */}
        <FormRow
          label="Chiffrement"
          hint={tls === "implicit" ? FTP_IMPLICIT_HINT : tls === "none" ? FTP_CLEAR_WARNING : undefined}
          refused={tls === "none"}
        >
          <Segmented
            label="Chiffrement"
            options={[
              ["explicit", "FTPS explicite"],
              ["implicit", "FTPS implicite"],
              ["none", "Aucun : FTP simple"],
            ]}
            value={tls}
            disabled={locked}
            onPick={(t) => onTls(t)}
          />
        </FormRow>
        {via}
        {/* (a bastion chosen is the way: the proxy is not asked) */}
        {!bastion && (
          <FormRow label="Proxy" hint={proxy ? FTP_PROXY_HINT : undefined}>
            <Segmented
              label="Proxy"
              options={[
                ["none", "Aucun"],
                ["pc", "Celui du PC"],
              ]}
              value={proxy ? "pc" : "none"}
              disabled={locked}
              onPick={(p) => onSet(p === "pc" ? { proxy: true, passive: true } : { proxy: undefined })}
            />
          </FormRow>
        )}
        <FormRow label="Mode" hint={bastion || proxy ? FTP_PASSIVE_ONLY : undefined}>
          <Segmented
            label="Mode"
            options={[
              ["passive", "Passif"],
              ["active", "Actif"],
            ]}
            value={draft.passive === false ? "active" : "passive"}
            disabled={locked || ((bastion || proxy) && draft.passive !== false)}
            onPick={(m) => onSet({ passive: m === "passive" })}
          />
        </FormRow>
        {folderRow}
      </FormCard>
      <FormCard title="Identification">
        <FormRow label="">
          <Check text="Anonyme" on={anonymous} disabled={locked} onFlip={onAnonymous} />
        </FormRow>
        {!anonymous && (
          <>
            <FormRow label="Mot de passe">
              <input
                className="hold-set-input hold-conn-input"
                data-mono
                type="password"
                aria-label="Mot de passe"
                placeholder={kept ? KEPT_DOTS : undefined}
                data-kept={kept || undefined}
                value={password}
                disabled={locked}
                onChange={(e) => onPassword(e.target.value)}
              />
            </FormRow>
            <FormRow label="">
              <Check
                text="Retenir le mot de passe dans le Gestionnaire d’identification de Windows"
                on={draft.remember !== false}
                disabled={locked}
                onFlip={(remember) => onSet({ remember })}
              />
            </FormRow>
          </>
        )}
      </FormCard>
    </>
  );
}
