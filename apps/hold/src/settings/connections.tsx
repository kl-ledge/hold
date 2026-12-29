import { useEffect, useLayoutEffect, useRef, useState, type DragEvent, type KeyboardEvent, type MutableRefObject, type ReactNode } from "react";
import { intents, settingsApply } from "../lib/ipc";
import { digitOf } from "../lib/keyboard";
import { ConnectionDeleteDialog } from "../views/ConnectionDeleteDialog";
import { keepFocus, tabWithin } from "../views/modalKeys";
import type { ConnectionsView, ConnectionView, FieldError, FormAnswer, FormField, RemoteKind, SettingsGo, Span } from "../lib/snapshot";
import { AddBastionDialog, BastionPane, BastionsSection, type BastionHandle } from "./bastions";
import { Check, Segmented, Select, type Choice } from "./controls";
import { alertText, FormRow, HostKeyRow, isHostKey, KEPT_DOTS, Mono, SignInRows } from "./formParts";
import { useRoute, ViaField } from "./via";

/** Section Connexions' lead (mockup `Reglages.dc.html`, without « Importer depuis Total Commander », abandoned on 2026-12-25). */
export const CONNECTIONS_LEAD =
  "Les serveurs que Hold ouvre comme des dossiers. Ils s’ouvrent sous la puce du lecteur (Alt F1, Alt F2) ; un partage \\\\serveur s’ouvre aussi sans connexion, en tapant son adresse.";

/** The same lead as shown: `\\serveur` in Geist Mono, as in the mockup (review-qa2 m4). */
export const CONNECTIONS_LEAD_SHOWN = (
  <>
    Les serveurs que Hold ouvre comme des dossiers. Ils s’ouvrent sous la puce du lecteur (Alt F1, Alt F2) ; un partage <Mono>{"\\\\serveur"}</Mono>{" "}
    s’ouvre aussi sans connexion, en tapant son adresse.
  </>
);

/** The kinds' cards at the type's step, in the spec's order: name, text, example (spec, « Créer une connexion »). */
const CARDS: readonly { kind: RemoteKind; name: string; text: string; ex: string }[] = [
  { kind: "smb", name: "Partage SMB", text: "Windows, NAS, Samba", ex: "\\\\nas\\photos" },
  { kind: "s3", name: "S3", text: "Amazon S3 ou service compatible", ex: "s3://photos-famille" },
  { kind: "sftp", name: "SFTP", text: "Fichiers par SSH", ex: "sftp://deploy@vps-prod.exemple.fr" },
  { kind: "ftp", name: "FTP", text: "FTP ou FTPS", ex: "ftps://ftp.exemple.fr" },
];

/**
 * The cards shown: only the kinds offered, numbered 1 to n in the spec's order (design-ux, qitem-20261227020706-bac8530d).
 * @param offered - The kinds offered.
 * @returns The cards with their key.
 */
export function cardsOf(offered: readonly RemoteKind[]) {
  return CARDS.filter((c) => offered.includes(c.kind)).map((c, i) => ({ ...c, key: String(i + 1) }));
}

/**
 * The bottom line at the type's step, following the keys shown (design-ux, qitem-20261227020706-bac8530d).
 * @param n - How many cards.
 * @returns « Choisissez un type : 1 ou un clic. », « … 1 ou 2, ou un clic. », « … 1, 2 ou 3, ou un clic. »…
 */
export function chooseText(n: number): string {
  const keys = Array.from({ length: n }, (_, i) => String(i + 1));
  if (keys.length <= 1) return `Choisissez un type : ${keys[0] ?? "1"} ou un clic.`;
  return `Choisissez un type : ${keys.slice(0, -1).join(", ")} ou ${keys[keys.length - 1]}, ou un clic.`;
}

/** The kind's word after the name in the list. */
const KIND_NAMES: Record<RemoteKind, string> = { smb: "SMB", sftp: "SFTP", ftp: "FTP", s3: "S3" };

/** The name of the row being made, in italics. */
const NEW_NAME = "Nouvelle connexion";
/** « Nouveau groupe », before Rust numbers it when taken. */
const NEW_GROUP = "Nouveau groupe";
/** The status before « Tester ». */
const NOT_TESTED = "Pas encore testée.";
/** Under the cards. */
/** Paramètres › Connexions without any connection, after « Annuler » (owner, mockup connexions-vide, B). */
const NONE_TITLE = "Aucune connexion";
const NONE_TEXT =
  "Une connexion garde un serveur, son compte et son dossier de départ. Elle s’ouvre ensuite sous la puce du lecteur (Alt F1, Alt F2).";
const NONE_LIST = "Aucune connexion enregistrée.";
const ONCE = "Pour ouvrir un serveur une seule fois, tapez son adresse dans la ligne du chemin du volet : rien n’est enregistré.";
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

/** An FTP connection's encryption, as Rust writes it (`tls`). */
type FtpTls = "explicit" | "implicit" | "none";

/** A connection as `settings.json` writes it (`Connection::write`), the form's fields. */
export type Draft = Record<string, unknown>;

/** What the right side shows. */
type Chosen = { kind: "saved"; id: string } | { kind: "bastion"; id: string } | { kind: "type" } | { kind: "new"; of: RemoteKind } | null;

/** A question over the window before leaving a form. */
interface Ask {
  title: string;
  /** « Appliquer » is offered (a saved connection changed). */
  apply: boolean;
  /** What to do once the form is left. */
  then: () => void;
}

/** What Paramètres asks of Connexions before leaving it: `true` when it asked first and will call `go` itself. */
export type LeaveGuard = (go: () => void) => boolean;

/**
 * The name proposed for a new SMB connection from its share (design-ux, qitem-20261227012431-ba2ca17b, 5):
 * `\\nas\photos` → « photos (nas) », `\\nas` → « nas »; nothing for an address that is not one.
 * @param share - The address typed.
 * @returns The name, or "".
 */
export function smbName(share: string): string {
  const m = /^\\\\([^\\]+)(?:\\([^\\]+))?\\?$/.exec(share.trim());
  if (!m?.[1]) return "";
  return m[2] ? `${m[2]} (${m[1]})` : m[1];
}

/**
 * The name proposed for a new SFTP connection: its host as written in the address, whole (design-ux, 5, as a one-day
 * connection's name, decision 165): `sftp://deploy@vps-prod.exemple.fr:22/var/www` → « vps-prod.exemple.fr »; a name of
 * `~/.ssh/config` → that name.
 * @param address - The address typed.
 * @returns The name, or "".
 */
export function sftpName(address: string): string {
  const rest = address.trim().replace(/^sftp:\/\//i, "");
  return /^(?:[^@/]*@)?(\[[^\]]*\]|[^:/@]*)/.exec(rest)?.[1] ?? "";
}

/**
 * An SFTP connection's address, composed from the fields Rust keeps (`host`, `port`, `user`, `start`): the form shows one
 * address and Rust keeps its parts (dev-back2: one place composes, the view).
 * @param d - The form as Rust gives it.
 * @returns `sftp://user@host:port/start`.
 */
export function sftpCompose(d: Draft): string {
  const text = (k: string) => (typeof d[k] === "string" ? (d[k] as string) : "");
  const user = text("user");
  const port = typeof d.port === "number" && d.port > 0 ? `:${d.port}` : "";
  // (« / » is the root, an empty start the home folder: kept as they are, a « / » added only if it is missing)
  const start = text("start");
  const host = text("host");
  // an IPv6 host goes in brackets, which Rust's parts never keep (review-qa m2)
  return `sftp://${user ? `${user}@` : ""}${host.includes(":") ? `[${host}]` : host}${port}${start && !start.startsWith("/") ? `/${start}` : start}`;
}

/**
 * An SFTP address's parts, as Rust keeps them; no port written is no port (Rust's default, 22).
 * @param address - The address typed, `sftp://` or not.
 * @returns `host`, `user`, `start`, and `port` when one is written.
 */
export function sftpParse(address: string): { host: string; user: string; start: string; port?: number } {
  const rest = address.trim().replace(/^sftp:\/\//i, "");
  const m = /^(?:([^@/]*)@)?(\[[^\]]*\]|[^:/@]*)(?::(\d+))?(\/.*)?$/.exec(rest);
  if (!m) return { host: rest, user: "", start: "" };
  // (an IPv6 host without its brackets, as Rust keeps it and resolves it: review-qa m2)
  const host = (m[2] ?? "").replace(/^\[(.*)\]$/, "$1");
  const parts: { host: string; user: string; start: string; port?: number } = { host, user: m[1] ?? "", start: m[4] ?? "" };
  if (m[3]) parts.port = Number(m[3]);
  return parts;
}

/** « Le port est un nombre de 1 à 65535. », Rust's `PORT` (connection.rs), word for word (recette 1.6). */
export const PORT_REFUSAL = "Le port est un nombre de 1 à 65535.";

/**
 * The refusal of a port typed in an SFTP or FTP address outside 1 to 65535 (`:70000`, `:0`): Rust would read it as no
 * port and use its default without a word (recette 1.6), so the view refuses it before sending, under « Adresse ».
 * @param d - The form shown.
 * @returns The refusal, or `null`.
 */
export function portRefusal(d: Draft): FieldError | null {
  if ((d.kind !== "sftp" && d.kind !== "ftp") || typeof d.address !== "string") return null;
  const { port } = d.kind === "ftp" ? ftpParse(d.address) : sftpParse(d.address);
  return port === undefined || (port >= 1 && port <= 65535) ? null : { field: "port", text: PORT_REFUSAL };
}

/**
 * An FTP connection's encryption, read from its form; « FTPS explicite » by default (spec l.159).
 * @param d - The form.
 * @returns `explicit`, `implicit` or `none`.
 */
export function ftpTls(d: Draft): FtpTls {
  return d.tls === "implicit" || d.tls === "none" ? d.tls : "explicit";
}

/**
 * The port an FTP connection uses when none is written: 990 in implicit FTPS, else 21 (mockup ftps-implicite-port,
 * rules 1 and 5; Rust's `FtpTls::port`).
 * @param tls - Its encryption.
 * @returns The port.
 */
export function ftpDefaultPort(tls: FtpTls): number {
  return tls === "implicit" ? 990 : 21;
}

/**
 * An FTP connection's address, composed from the fields Rust keeps, as SFTP's: `ftp://` without encryption, else
 * `ftps://`; `user@` unless anonymous; the port always shown (the mockup's `…:21/www`): the one written, else its
 * encryption's (dev-back, bec38ebc: Rust gives `port` only when one was wanted).
 * @param d - The form as Rust gives it.
 * @returns `ftps://user@host:port/start`.
 */
export function ftpCompose(d: Draft): string {
  const text = (k: string) => (typeof d[k] === "string" ? (d[k] as string) : "");
  const tls = ftpTls(d);
  const user = d.anonymous === true ? "" : text("user");
  const port = typeof d.port === "number" && d.port > 0 ? d.port : ftpDefaultPort(tls);
  const start = text("start");
  const host = text("host");
  return `${tls === "none" ? "ftp" : "ftps"}://${user ? `${user}@` : ""}${host.includes(":") ? `[${host}]` : host}:${port}${start && !start.startsWith("/") ? `/${start}` : start}`;
}

/**
 * An FTP address's parts, as SFTP's: `host`, `user`, `start`, `port` when one is written, and the scheme typed.
 * @param address - The address typed, `ftp://`, `ftps://` or neither.
 * @returns Its parts; `scheme` `null` when none is typed.
 */
export function ftpParse(address: string): { host: string; user: string; start: string; port?: number; scheme: "ftp" | "ftps" | null } {
  const trimmed = address.trim();
  const scheme = /^ftps:\/\//i.test(trimmed) ? "ftps" : /^ftp:\/\//i.test(trimmed) ? "ftp" : null;
  const { host, user, start, port } = sftpParse(trimmed.replace(/^ftps?:\/\//i, ""));
  return port === undefined ? { host, user, start, scheme } : { host, user, start, port, scheme };
}

/**
 * The name proposed for a new FTP connection: its host as written, whole (design-ux, 5097d8e6, c):
 * `ftps://moi@ftp.exemple.fr/www` → « ftp.exemple.fr ».
 * @param address - The address typed.
 * @returns The name, or "".
 */
export function ftpName(address: string): string {
  return sftpName(address.trim().replace(/^ftps?:\/\//i, ""));
}

/**
 * An FTP address with another scheme, encryption or port, its other parts as typed.
 * @param address - The address.
 * @param scheme - `ftp` or `ftps`.
 * @param port - The port to show in place of the one written; `undefined` keeps it.
 * @returns The address; an empty one stays empty.
 */
function ftpRewrite(address: string, scheme: "ftp" | "ftps", port?: number): string {
  if (address.trim() === "") return address;
  const rest = address.trim().replace(/^ftps?:\/\//i, "");
  const moved = port === undefined ? rest : rest.replace(/^((?:[^@/]*@)?(?:\[[^\]]*\]|[^:/@]*)):\d+/, `$1:${port}`);
  return `${scheme}://${moved}`;
}

/**
 * The account an FTP connection's kept password is for: its user (none when anonymous), host without case and port
 * used, as Rust's server (`ftp://user@host:port`), and the bastion on its way: another one, and Rust forgets it at
 * « Appliquer ».
 * @param parts - `host`, `user`, `port`, `tls`, `anonymous`, `bastion`.
 * @returns `user@host:port`, and the bastion's id.
 */
function ftpAccountOf(parts: Draft): string {
  const user = parts.anonymous === true || typeof parts.user !== "string" ? "" : parts.user;
  const host = typeof parts.host === "string" ? parts.host.toLowerCase() : "";
  const port = typeof parts.port === "number" && parts.port > 0 ? parts.port : ftpDefaultPort(ftpTls(parts));
  return `${user}@${host}:${port} ${typeof parts.bastion === "string" ? parts.bastion : ""}`;
}

/**
 * An FTP form's change of bastion: passive with one, and « Retenir… » off for another way than the one saved, on again
 * back to it (as `sftpMoved`).
 * @param d - The form before.
 * @param saved - `ftpAccountOf` of the connection as saved, `null` for a new one.
 * @param bastion - The bastion's id; none for « Aucun bastion ».
 * @returns The change.
 */
function ftpMoved(d: Draft, saved: string | null, bastion: string | undefined): Draft {
  const patch: Draft = bastion === undefined ? { bastion } : { bastion, passive: true };
  if (saved === null || d.anonymous === true || (d.keeps as { password?: unknown } | undefined)?.password !== true) return patch;
  const isSaved = (by: unknown) => ftpAccountOf({ ...ftpParse(String(d.address ?? "")), tls: d.tls, bastion: by }) === saved;
  return isSaved(d.bastion) === isSaved(bastion) ? patch : { ...patch, remember: isSaved(bastion) };
}

/**
 * An FTP form as sent: the address as the parts Rust keeps, `port` only when wanted (dev-back, bec38ebc: none sent, it
 * follows the encryption even saved), the user empty when anonymous; the view's own flags dropped.
 * @param d - The form shown.
 * @returns What Rust reads.
 */
function ftpSent(d: Draft): Draft {
  const rest = { ...d };
  const wanted = rest.portWanted === true;
  delete rest.portWanted;
  delete rest.userBefore;
  if (typeof rest.address !== "string") return rest;
  const { host, user, start, port } = ftpParse(rest.address);
  delete rest.address;
  delete rest.port;
  const parts: Draft = { host, user: rest.anonymous === true ? "" : user, start };
  if (wanted && port !== undefined && port > 0) parts.port = port;
  return { ...rest, ...parts };
}

/**
 * A form as Rust gives it, for the view: an SFTP or FTP connection's parts as one address.
 * @param form - Rust's.
 * @returns The form shown.
 */
function fromRust(form: Draft): Draft {
  if (form.kind === "ftp" && typeof form.address !== "string") {
    // (a port in Rust's form is one wanted, `:21` included: it no longer follows the encryption, rule 2)
    const shown: Draft = { ...form, address: ftpCompose(form), portWanted: typeof form.port === "number" && form.port > 0 };
    delete shown.host;
    delete shown.port;
    delete shown.user;
    delete shown.start;
    return shown;
  }
  // an S3 connection's bucket as its address, `s3://photos-famille` (mockup Reglages, scene nouvelle)
  if (form.kind === "s3" && typeof form.address !== "string") {
    const shown: Draft = { ...form, address: `s3://${typeof form.bucket === "string" ? form.bucket : ""}` };
    delete shown.bucket;
    return shown;
  }
  if (form.kind !== "sftp" || typeof form.address === "string") return form;
  const shown: Draft = { ...form, address: sftpCompose(form) };
  delete shown.host;
  delete shown.port;
  delete shown.user;
  delete shown.start;
  return shown;
}

/**
 * An S3 address's bucket: `s3://photos-famille/2024` → `photos-famille`; `s3://` alone, all the account's buckets.
 * @param address - The address typed, `s3://` or not.
 * @returns The bucket, or "".
 */
export function s3Bucket(address: string): string {
  return /^([^/]*)/.exec(address.trim().replace(/^s3:\/\//i, ""))?.[1] ?? "";
}

/** The AWS regions for « Région » (mockup Reglages, scene nouvelle: « eu-west-3 · Paris »), by code. */
export const S3_REGIONS: readonly (readonly [string, string])[] = [
  ["af-south-1", "Le Cap"],
  ["ap-east-1", "Hong Kong"],
  ["ap-northeast-1", "Tokyo"],
  ["ap-northeast-2", "Séoul"],
  ["ap-northeast-3", "Osaka"],
  ["ap-south-1", "Mumbai"],
  ["ap-south-2", "Hyderabad"],
  ["ap-southeast-1", "Singapour"],
  ["ap-southeast-2", "Sydney"],
  ["ap-southeast-3", "Jakarta"],
  ["ap-southeast-4", "Melbourne"],
  ["ca-central-1", "Canada (Centre)"],
  ["ca-west-1", "Calgary"],
  ["eu-central-1", "Francfort"],
  ["eu-central-2", "Zurich"],
  ["eu-north-1", "Stockholm"],
  ["eu-south-1", "Milan"],
  ["eu-south-2", "Espagne"],
  ["eu-west-1", "Irlande"],
  ["eu-west-2", "Londres"],
  ["eu-west-3", "Paris"],
  ["il-central-1", "Tel Aviv"],
  ["me-central-1", "Émirats arabes unis"],
  ["me-south-1", "Bahreïn"],
  ["sa-east-1", "São Paulo"],
  ["us-east-1", "Virginie du Nord"],
  ["us-east-2", "Ohio"],
  ["us-west-1", "Californie du Nord"],
  ["us-west-2", "Oregon"],
];

/**
 * Whom an SFTP address signs in as on which host and port (`sftp://deploy@vps-prod/var` → `deploy@vps-prod:22`, the host
 * without case): a kept password is that account's, not another's (review-qa m1).
 * @param address - The address.
 * @returns `user@host:port`.
 */
function sftpAccount(address: string): string {
  const { host, user, port } = sftpParse(address);
  // (no port written is 22, as Rust reads it; another port, Rust forgets the password too: dev-back2, ce1eff59)
  return `${user}@${host.toLowerCase()}:${port ?? 22}`;
}

/**
 * Whom an SFTP connection's kept password is for: its account, and the bastion on its way, another one maybe leading to
 * another machine of the same address (spec bastions, « Empreintes et secrets »).
 * @param d - The form as shown.
 * @returns `user@host:port`, and the bastion's id.
 */
function sftpKeptFor(d: Draft): string {
  const bastion = typeof d.bastion === "string" ? d.bastion : null;
  return JSON.stringify([sftpAccount(typeof d.address === "string" ? d.address : ""), bastion]);
}

/**
 * Whether Hold keeps an SFTP connection's password (Rust's `keeps`).
 * @param d - The form.
 * @returns It keeps one, for the connection as saved.
 */
function sftpKeepsOne(d: Draft): boolean {
  return typeof d.keeps === "object" && d.keeps !== null && (d.keeps as { password?: unknown }).password === true;
}

/**
 * An SFTP form's change of address or bastion: another account or way, « Retenir… » off; back to the one saved, on again
 * (pilot-lead, review-qa m1).
 * @param d - The form before.
 * @param savedFor - `sftpKeptFor` of the connection as saved, `null` for a new one.
 * @param patch - What changes.
 * @returns The change, « Retenir… » with it when it follows.
 */
function sftpMoved(d: Draft, savedFor: string | null, patch: Draft): Draft {
  if (savedFor === null || !sftpKeepsOne(d)) return patch;
  const back = sftpKeptFor({ ...d, ...patch }) === savedFor;
  return back === (sftpKeptFor(d) === savedFor) ? patch : { ...patch, remember: back };
}

/**
 * The server of an SMB share (`\\nas\photos` → `nas`), for « C’est l’identifiant de nas… ».
 * @param share - The address.
 * @returns The server, or "".
 */
function smbServer(share: string): string {
  return /^\\\\([^\\]+)/.exec(share.trim())?.[1] ?? "";
}

/**
 * A new connection's fields, as `settings.json` writes one.
 * @param of - Its kind.
 * @returns The empty form.
 */
function blank(of: RemoteKind): Draft {
  if (of === "smb") return { name: "", kind: "smb", group: null, remember: true, share: "", account: "windows", user: "", letter: null };
  // « Agent SSH » by default (spec)
  if (of === "sftp") return { name: "", kind: "sftp", group: null, remember: true, address: "", auth: "agent", key: "" };
  // « FTPS explicite », « Passif », « Anonyme » unticked, « Retenir… » ticked (spec l.159; design-ux, 5097d8e6, c)
  if (of === "ftp")
    return { name: "", kind: "ftp", group: null, remember: true, address: "", tls: "explicit", anonymous: false, passive: true, portWanted: false };
  // « Amazon S3 » and « Profil AWS » by default (mockup Reglages, scene nouvelle); the region empty, the profile's (dev-back2)
  if (of === "s3")
    return {
      name: "",
      kind: "s3",
      group: null,
      remember: true,
      address: "",
      service: "amazon",
      endpoint: "",
      region: "",
      pathStyle: false,
      access: "profile",
      profile: "",
      accessKeyId: "",
    };
  return { name: "", kind: of, group: null, remember: true };
}

/**
 * Whether a field of a new connection was filled (the questions « Abandonner … ? » are asked only then).
 * @param d - The form.
 * @param password - The password typed.
 * @returns A field holds something.
 */
function filled(d: Draft, password: string): boolean {
  return (
    password !== "" ||
    ["name", "share", "address", "key", "user", "host", "letter", "group", "endpoint", "region", "profile", "accessKeyId"].some(
      (k) => typeof d[k] === "string" && d[k] !== "",
    )
  );
}

/**
 * The form as sent: under « Mon compte Windows », the user typed for « Un autre compte » is not kept (design-ux, 3).
 * @param d - The form.
 * @returns What Rust reads.
 */
function sent(d: Draft): Draft {
  // (`windowsKeeps` and an SFTP `hostKey` are Rust's to read, never the form's to write: they would be kept as
  // unknown fields)
  const rest = { ...d };
  delete rest.windowsKeeps;
  delete rest.hostKey;
  delete rest.keeps;
  if (rest.bastion === undefined) delete rest.bastion; // (« Aucun bastion » writes none)
  if (rest.proxy === undefined) delete rest.proxy;
  if (rest.kind === "ftp") return ftpSent(rest);
  // an S3 address goes back as its bucket (empty: all the account's)
  if (rest.kind === "s3" && typeof rest.address === "string") {
    const bucket = s3Bucket(rest.address);
    delete rest.address;
    return { ...rest, bucket };
  }
  // an SFTP address goes back as the parts Rust keeps
  if (rest.kind === "sftp" && typeof rest.address === "string") {
    const parts = sftpParse(rest.address);
    delete rest.address;
    delete rest.port;
    return { ...rest, ...parts };
  }
  return rest.kind === "smb" && rest.account !== "other" ? { ...rest, user: "" } : rest;
}

/**
 * Paramètres › Connexions (spec « Paramètres › Connexions », « Créer une connexion : le type d'abord »; mockups
 * `ReglagesType`, `ReglagesNouvelle`, `ReglagesSmb`; design-ux qitem-20261227012431-ba2ca17b and
 * qitem-20261227020406-cc6dd0e1): at left the list, « Nouvelle connexion », « Filtrer », the groups with their menu, rows
 * dragged or moved with Alt ↑ ↓; at right the chosen connection's form, or the type's choice for a new one; under it
 * « Tester » and its line, « Ouvrir dans le volet », « Annuler », « Appliquer » or « Créer ». Leaving a form changed asks
 * first; `guard` lets the window ask too (another section, the cross, Échap).
 * @param props - `connections` and `offered`, from the snapshot; `go`, where the drives' window asks to go; `locked`,
 * settings.json does not read; `openIn`, opens a connection in the files window's active tab (`null` when there is none);
 * `guard`, set to what the window asks before leaving; `close`, closes the window.
 * @returns The section's list and form.
 */
export function ConnectionsSection({
  connections,
  offered,
  go,
  locked,
  openIn,
  guard,
  close,
}: {
  connections: ConnectionsView;
  offered: readonly RemoteKind[];
  go: SettingsGo | null;
  locked: boolean;
  openIn: ((id: string) => void) | null;
  guard: MutableRefObject<LeaveGuard | null>;
  close: () => void;
}) {
  // without any connection, the type's step opens by itself (owner, mockup connexions-vide, A)
  const [chosen, setChosen] = useState<Chosen>(() =>
    connections.list[0] ? { kind: "saved", id: connections.list[0].id } : locked ? null : { kind: "type" },
  );
  const [draft, setDraft] = useState<Draft | null>(null);
  const [base, setBase] = useState<string>("");
  const [password, setPassword] = useState("");
  // each « show » of a saved connection reads its form again, even the one already chosen (F4 on it, review-qa2 M1)
  const [formSeq, setFormSeq] = useState(0);
  // the connection Rust has just created or duplicated, maybe not yet in the snapshot: not a removed one (review-qa2 M2)
  const [fresh, setFresh] = useState<string | null>(null);
  // « Créer » or « Appliquer » sent and not answered: a second click sends nothing (review-qa2 d2)
  const busy = useRef(false);
  // « Mon compte Windows » while Windows keeps another account's password for the server (owner, e91df7b6, A): that
  // account, and the box that forgets it at « Créer » or « Appliquer », unticked
  const [kept, setKept] = useState<string | null>(null);
  const [forgetServer, setForgetServer] = useState(false);
  const [refusals, setRefusals] = useState<FieldError[]>([]);
  // the result line of « Créer » / « Appliquer »: its text, and its pieces when Rust gives them (owner, e91df7b6, B)
  const [line, setLine] = useState<{ text: string; spans: Span[] | null } | null>(null);
  const [nameTouched, setNameTouched] = useState(false);
  const [filter, setFilter] = useState("");
  const [ask, setAsk] = useState<Ask | null>(null);
  const [deleting, setDeleting] = useState<{ id: string; text: string; forget: string | null } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; group: string | null; full: boolean } | null>(null);
  const [editingGroup, setEditingGroup] = useState<string | null>(null);
  // the groups folded by a click on their title (the view's own: nothing is saved)
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const toggleGroup = (g: string) =>
    setFolded((f) => {
      const next = new Set(f);
      if (!next.delete(g)) next.add(g);
      return next;
    });
  const [hotCard, setHotCard] = useState<RemoteKind>(offered[0] ?? "smb");
  const cards = cardsOf(offered);
  const listRef = useRef<HTMLDivElement>(null);
  const cardsRef = useRef<HTMLDivElement>(null);
  const filterRef = useRef<HTMLInputElement>(null);

  const savedId = chosen?.kind === "saved" ? chosen.id : null;
  // the bastion at right, and what it holds when it is left; « Ajouter un bastion », and what asked for it
  const bastionId = chosen?.kind === "bastion" ? chosen.id : null;
  const bastion = connections.bastions.find((b) => b.id === bastionId) ?? null;
  const bastionForm = useRef<BastionHandle | null>(null);
  const [adding, setAdding] = useState<"field" | "section" | null>(null);
  const addBastionRef = useRef<HTMLButtonElement>(null);
  const focusAfter = useRef<string | null>(null);
  useEffect(() => {
    if (savedId === null || focusAfter.current !== savedId) return;
    focusAfter.current = null;
    listRef.current?.querySelector<HTMLElement>(`[data-id="${savedId}"]`)?.focus();
  }, [savedId]);
  const saved = savedId ? (connections.list.find((c) => c.id === savedId) ?? null) : null;
  const isNew = chosen?.kind === "new";
  const dirty = draft !== null && (isNew ? filled(draft, password) : shape(draft) !== base || password !== "" || forgetServer);
  // dots in « Mot de passe »: Windows keeps one for the account as saved (design-ux m-l), while share and user are those
  const saved0 = base && base !== "null" ? (JSON.parse(base) as Draft) : null;
  const keeps = draft?.windowsKeeps === true && saved0 !== null && draft.share === saved0.share && draft.user === saved0.user && password === "";
  // the account kept for the share's server, read again as the server changes; only under « Mon compte Windows »
  const keptFor = draft?.kind === "smb" && draft.account !== "other" ? smbServer(typeof draft.share === "string" ? draft.share : "") : "";
  useEffect(() => {
    let live = true;
    setKept(null);
    setForgetServer(false);
    if (keptFor && draft) {
      intents
        .connectionServerKept(sent(draft))
        .then((account) => live && setKept(account ?? null))
        .catch(() => undefined); // (none known: the box stays hidden)
    }
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- read again for another server only
  }, [keptFor, chosen]);

  // a saved connection's form, read from Rust each time it is chosen (never a secret)
  useEffect(() => {
    if (!savedId) return;
    let live = true;
    intents
      .connectionForm(savedId)
      .then((form) => {
        if (!live) return;
        const shown = form ? fromRust(form) : null;
        setDraft(shown);
        setBase(shown ? shape(shown) : "null");
      })
      .catch((error: unknown) => console.error("connection_form failed", error));
    return () => {
      live = false;
    };
  }, [savedId, formSeq]);
  if ((saved ?? bastion)?.id === fresh) setFresh(null);
  // a connection removed meanwhile (here, in the drives' window or in settings.json): its form goes, the first row is
  // chosen (review-qa m-e; what was typed in it could not be applied: Rust answers `gone`)
  const openId = savedId ?? bastionId;
  const removed = openId !== null && !saved && !bastion && fresh !== openId ? openId : null;
  const firstId = connections.list[0]?.id ?? null;
  useEffect(() => {
    // the last one removed: the page without any connection (mockup connexions-vide, B)
    if (removed !== null) show(firstId !== null ? { kind: "saved", id: firstId } : null);
  }, [removed, firstId]);

  /** Clears the form's state, then shows `next`. */
  const show = (next: Chosen) => {
    setChosen(next);
    setAdding(null);
    if (next?.kind === "saved") setFormSeq((n) => n + 1);
    setDraft(next?.kind === "new" ? blank(next.of) : null);
    setBase("");
    setPassword("");
    setRefusals([]);
    setLine(null);
    setNameTouched(false);
    send("connection_test_clear", intents.connectionTestClear());
  };

  /** Runs `then` once the form is left: asks first when it holds changes (spec, « Formulaire modifié et non appliqué »). */
  const leave = (then: () => void): boolean => {
    if (chosen?.kind === "new" && draft && filled(draft, password)) {
      setAsk({ title: "Abandonner la nouvelle connexion ?", apply: false, then });
      return true;
    }
    if (chosen?.kind === "saved" && dirty && saved) {
      setAsk({ title: `Les changements de ${saved.name} ne sont pas appliqués.`, apply: true, then });
      return true;
    }
    if (bastion && bastionForm.current?.dirty) {
      setAsk({ title: `Les changements de ${bastion.name} ne sont pas appliqués.`, apply: true, then });
      return true;
    }
    then();
    return false;
  };
  guard.current = (next) => leave(next);

  const startNew = () => leave(() => show({ kind: "type" }));
  const choose = (id: string) => {
    if (savedId === id) return;
    leave(() => show({ kind: "saved", id }));
  };

  const showFirst = () => show(connections.list[0] ? { kind: "saved", id: connections.list[0].id } : null);
  /** Shows connection `c`, the keyboard on its row, in sight even in a folded group or left out by « Filtrer ». */
  const showRow = (c: ConnectionView) => {
    focusAfter.current = c.id;
    setFilter("");
    if (c.group !== null && folded.has(c.group)) toggleGroup(c.group);
    show({ kind: "saved", id: c.id });
  };
  const foldBastions = (folded: boolean) => send("settings_apply", settingsApply({ key: "bastionsFolded", value: folded }));
  const openBastion = (id: string) => {
    if (bastionId === id) return;
    leave(() => {
      if (connections.bastionsFolded) foldBastions(false);
      show({ kind: "bastion", id });
    });
  };
  // « Passer par »: the bastion of a connection's form, SMB's apart, and the way it goes
  const via = typeof draft?.bastion === "string" ? draft.bastion : null;
  const route = useRoute(
    draft && draft.kind !== "smb" ? sent(draft) : null,
    connections.bastions.some((b) => b.id === via),
  );
  const manageBastions = () => {
    const first = connections.bastions.find((b) => b.id === via) ?? connections.bastions[0];
    if (first) openBastion(first.id);
    else {
      if (connections.bastionsFolded) foldBastions(false);
      addBastionRef.current?.focus();
    }
  };
  // another way than the one saved: the password kept is not for it (Rust forgets it at « Appliquer »)
  const sftpSaved = saved0?.kind === "sftp" ? sftpKeptFor({ ...saved0, address: sftpCompose(saved0) }) : null;
  // (S3: its key signs and is never sent, so it is kept whatever the way)
  const goBy = (id: string | undefined) => {
    if (!draft) return;
    if (draft.kind === "sftp") set(sftpMoved(draft, sftpSaved, { bastion: id }));
    else if (draft.kind === "ftp") set(ftpMoved(draft, saved0?.kind === "ftp" ? ftpAccountOf(saved0) : null, id));
    else set({ bastion: id });
  };
  const bastionAdded = (id: string) => {
    setAdding(null);
    if (adding === "field") goBy(id);
    else {
      setFresh(id);
      openBastion(id);
    }
  };

  // the drives' window: « Nouvelle connexion… » (N), « Gérer les connexions… » (G), F4 on a connection
  const goSeq = go?.seq ?? 0;
  useEffect(() => {
    if (!go) return;
    const to = go.to;
    const done = () => send("settings_went", intents.settingsWent(go.seq));
    if (to.kind === "new") leave(() => show({ kind: "type" }));
    else if (to.kind === "connection") leave(() => show({ kind: "saved", id: to.id }));
    done();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [goSeq]);

  // leaving the section (another section, Paramètres closed) closes the form, so its « Tester » line goes (decision 167,
  // review-qa M5): Rust keeps it until told
  useEffect(() => () => send("connection_test_clear", intents.connectionTestClear()), []);

  // at the type's step, the focus is on the cards (1 to 4 choose one, they do not go into « Filtrer »); without any
  // connection, on « Nouvelle connexion » (mockup connexions-vide, B)
  const none = chosen === null && connections.list.length === 0;
  const noneRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (chosen?.kind === "type") cardsRef.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
    else if (none) noneRef.current?.focus();
  }, [chosen?.kind, none]);

  const set = (patch: Draft) => {
    if (!draft) return;
    // from the draft as it is now, not as it was when `set` was made: a late answer (the bucket's region, the AWS
    // profiles) changes its own field and keeps what was typed meanwhile (review-qa M1, PR 11)
    const merged = (d: Draft): Draft => {
      const next = { ...d, ...patch };
      // « Nom » follows the address until it is typed in (design-ux, 5)
      if (isNew && !nameTouched && "share" in patch) next.name = smbName(String(patch.share));
      if (isNew && !nameTouched && "address" in patch)
        next.name = d.kind === "s3" ? s3Bucket(String(patch.address)) : (d.kind === "ftp" ? ftpName : sftpName)(String(patch.address));
      return next;
    };
    if ("access" in patch && patch.access !== "keys") setPassword(""); // (S3: only « Clés d’accès » sends a secret key)
    // a password typed is « Un autre compte »'s: « Mon compte Windows » sends none, so keeps none (review-qa2 d4)
    if ("account" in patch && patch.account !== "other") setPassword("");
    if ("auth" in patch && patch.auth !== "password") setPassword(""); // (SFTP: only « Mot de passe » sends one)
    if (patch.anonymous === true) setPassword(""); // (FTP: « Anonyme » sends none; unticked, the field comes back empty)
    setDraft((d) => d && merged(d));
    // (an FTP address holds Rust's host, port and user: its refusals go as it changes, « Indiquez un utilisateur. » as
    // « Anonyme » is ticked too)
    const fields: string[] = Object.keys(patch);
    if ((draft.kind === "ftp" || draft.kind === "sftp") && "address" in patch) fields.push("host", "port", "user");
    if ("anonymous" in patch) fields.push("user");
    setRefusals((r) => r.filter((e) => !fields.includes(e.field)));
    setLine(null);
    send("connection_test_clear", intents.connectionTestClear());
  };

  const passwordSent = () => {
    if (draft?.kind === "smb" && draft.account !== "other") return null;
    if (draft?.kind === "sftp" && draft.auth !== "password") return null;
    if (draft?.kind === "ftp" && draft.anonymous === true) return null; // (« Anonyme » sends none)
    if (draft?.kind === "s3" && draft.access !== "keys") return null;
    return password || null;
  };

  const answered = (answer: FormAnswer | null, then?: () => void) => {
    if (!answer) return;
    if (answer.gone) {
      showFirst();
      return;
    }
    if (answer.refusals.length > 0) {
      setRefusals(answer.refusals);
      return;
    }
    if (answer.id) {
      // created: its form, « Ouvrir dans le volet » active again (design-ux, 6)
      setFresh(answer.id);
      show({ kind: "saved", id: answer.id });
      // « Créé. », and what Windows keeps (decision of the owner, e91df7b6, B), when Rust says it
      setLine(answerLine(answer));
    } else if (draft) {
      setBase(shape(draft));
      setPassword("");
      if (forgetServer) {
        setForgetServer(false);
        setKept(null);
      }
      setLine(answerLine(answer));
    }
    then?.();
  };

  // a port out of range is refused here, nothing sent: Rust would keep its default in silence (recette 1.6)
  const portRefused = (d: Draft) => {
    const refused = portRefusal(d);
    if (refused) setRefusals([refused]);
    return refused !== null;
  };

  const submit = (then?: () => void) => {
    if (!draft || locked || busy.current) return;
    if (portRefused(draft)) return;
    const forget = forgetServer && kept !== null;
    const asked = isNew
      ? intents.connectionCreate(sent(draft), passwordSent(), forget)
      : savedId
        ? intents.connectionApply(savedId, sent(draft), passwordSent(), forget)
        : null;
    if (!asked) return;
    busy.current = true;
    asked
      .then((a) => answered(a, then))
      .catch((error: unknown) => console.error(isNew ? "connection_create failed" : "connection_apply failed", error))
      .finally(() => {
        busy.current = false;
      });
  };

  const cancel = () => {
    if (chosen?.kind === "type") {
      // Échap or Annuler at the type's step takes the new row away, without asking
      showFirst();
    } else if (isNew && draft) {
      const back = () => show({ kind: "type" });
      if (filled(draft, password)) setAsk({ title: "Abandonner les champs remplis ?", apply: false, then: back });
      else back();
    } else if (savedId) {
      // Annuler: the form as saved
      // (with what Rust gave to read only: the dots, the host key)
      const readOnly = draft ? { windowsKeeps: draft.windowsKeeps, hostKey: draft.hostKey, keeps: draft.keeps } : {};
      setDraft({ ...fromRust(JSON.parse(base) as Draft), ...readOnly });
      setPassword("");
      setForgetServer(false);
      setRefusals([]);
      setLine(null);
    }
  };

  const remove = async () => {
    if (!savedId) return;
    try {
      const [text, forget] = await Promise.all([intents.connectionDeleteQuestion(savedId), intents.connectionDeleteForget(savedId)]);
      if (text) setDeleting({ id: savedId, text, forget });
    } catch (error: unknown) {
      console.error("connection_delete_question failed", error);
    }
  };

  const duplicate = () => {
    if (!savedId) return;
    leave(() => {
      intents
        .connectionDuplicate(savedId)
        .then((id) => {
          if (!id) return;
          setFresh(id);
          show({ kind: "saved", id });
        })
        .catch((error: unknown) => console.error("connection_duplicate failed", error));
    });
  };

  const onRootKey = (e: KeyboardEvent<HTMLDivElement>) => {
    // (a key a control already took, such as Échap closing « Groupe »'s list, is not the form's: review-qa M4)
    if (ask || deleting || menu || adding || e.defaultPrevented) return;
    if (e.key === "Escape") {
      if (chosen?.kind === "type" || isNew) {
        e.preventDefault();
        cancel();
      } else if (dirty || (bastionId && bastionForm.current?.dirty)) {
        e.preventDefault();
        leave(close);
      }
    } else if (chosen?.kind === "type" && digitOf(e) !== null && !(e.target instanceof HTMLInputElement)) {
      // by the key's place, as the rest of Hold: AZERTY's top row gives & é " ' (review-qa M3)
      const card = cards.find((c) => c.key === String(digitOf(e)));
      if (card) {
        e.preventDefault();
        show({ kind: "new", of: card.kind });
      }
    }
  };

  // the list, filtered: those without a group first, then each group, empty ones included
  const q = fold(filter.trim());
  const shownRows = connections.list.filter((c) => !q || fold(`${c.name} ${c.address} ${KIND_NAMES[c.kind]}`).includes(q)); // name, address, type (spec)
  const ungrouped = shownRows.filter((c) => c.group === null);
  const groups = connections.groups.map((g) => ({ name: g, rows: shownRows.filter((c) => c.group === g) }));

  const onRowKey = (e: KeyboardEvent<HTMLElement>, c: ConnectionView) => {
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      // settings.json unreadable: nothing moves (review-qa m-i)
      if (locked) return;
      send("connection_move", intents.connectionMove(c.id, e.key === "ArrowUp" ? -1 : 1));
      return;
    }
    if (e.key === "Enter") {
      // (a bastion is at right: no connection is chosen, the first has the keyboard)
      e.preventDefault();
      choose(c.id);
    }
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      // the rows on screen, in their order: none of a folded group (review-qa2 m3)
      const onScreen = [...ungrouped, ...groups.flatMap((g) => (folded.has(g.name) ? [] : g.rows))];
      const i = onScreen.findIndex((r) => r.id === c.id);
      const next = onScreen[i + (e.key === "ArrowUp" ? -1 : 1)];
      if (next) {
        // the focus follows once the row is chosen: after the answer to « pas appliqués », not under « Rester » (review-qa m-k)
        focusAfter.current = next.id;
        choose(next.id);
      }
    }
  };

  const drop = (e: DragEvent, group: string | null, index: number) => {
    const id = e.dataTransfer.getData("text/x-hold-connection");
    if (!id || locked) return;
    e.preventDefault();
    // `index` counts the rows on screen; Rust counts all the group's, those a filter hides too (review-qa m-h)
    const all = connections.list.filter((c) => c.group === group);
    const onScreen = shownRows.filter((c) => c.group === group);
    const before = onScreen[index];
    const at = before ? all.findIndex((c) => c.id === before.id) : all.length;
    send("connection_place", intents.connectionPlace(id, group, at));
  };

  const addGroup = (after: string | null) => {
    setMenu(null);
    intents
      .connectionGroupAdd(NEW_GROUP, after)
      .then((name) => setEditingGroup(name))
      .catch((error: unknown) => console.error("connection_group_add failed", error));
  };

  const row = (c: ConnectionView, index: number) => (
    <div
      key={c.id}
      role="option"
      aria-selected={c.id === savedId}
      data-id={c.id}
      tabIndex={c.id === savedId || (!savedId && index === 0) ? 0 : -1}
      draggable={!locked}
      className="hold-conn-row"
      onClick={() => choose(c.id)}
      onKeyDown={(e) => onRowKey(e, c)}
      onDragStart={(e) => e.dataTransfer.setData("text/x-hold-connection", c.id)}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.stopPropagation(); // (its group would place it last)
        drop(e, c.group, index);
      }}
      onContextMenu={(e) => {
        if (c.group !== null) return;
        e.preventDefault();
        setMenu({ x: e.clientX, y: e.clientY, group: null, full: false });
      }}
    >
      <span aria-hidden="true" className="hold-conn-grip">
        ⋮⋮
      </span>
      <KindIcon kind={c.kind} />
      <span className="hold-conn-text">
        <span className="hold-conn-line">
          <span className="hold-conn-name">{c.name}</span>
          <span className="hold-conn-kind" title={c.via ?? undefined}>
            {c.via === null ? KIND_NAMES[c.kind] : `${KIND_NAMES[c.kind]} · par ${c.via}`}
          </span>
        </span>
        <span className="hold-conn-addr">{c.address}</span>
      </span>
    </div>
  );

  const newRow = chosen?.kind === "type" || isNew;
  const trial = connections.trial;
  const status = chosen?.kind === "type" ? chooseText(cards.length) : (line?.text ?? (trial?.line ? alertText(trial.line) : NOT_TESTED));
  const statusSpans = chosen?.kind === "type" ? null : line ? line.spans : trial?.line ? (trial.spans ?? null) : null;
  const statusFailed = chosen?.kind !== "type" && !line && Boolean(trial?.failed);
  const refusal = (field: FormField) => refusals.find((r) => r.field === field)?.text;

  return (
    <div className="hold-conn" onKeyDown={onRootKey}>
      <div className="hold-conn-list">
        <div className="hold-conn-tools">
          <button type="button" className="hold-conn-new" disabled={locked} onClick={startNew}>
            Nouvelle connexion
          </button>
          <label className="hold-conn-filter">
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <input
              ref={filterRef}
              type="search"
              placeholder="Filtrer"
              aria-label="Filtrer"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
          </label>
        </div>
        <div
          ref={listRef}
          role="listbox"
          aria-label="Connexions"
          className="hold-conn-rows"
          onContextMenu={(e) => {
            if (e.target !== e.currentTarget) return;
            e.preventDefault();
            setMenu({ x: e.clientX, y: e.clientY, group: null, full: false });
          }}
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => e.target === e.currentTarget && drop(e, null, ungrouped.length)}
        >
          {connections.list.length === 0 && !newRow && <span className="hold-conn-none">{NONE_LIST}</span>}
          {ungrouped.map((c, i) => row(c, i))}
          {groups.map((g) => (
            <div key={g.name} className="hold-conn-group" onDragOver={(e) => e.preventDefault()} onDrop={(e) => drop(e, g.name, g.rows.length)}>
              <div
                className="hold-conn-cap"
                role="button"
                tabIndex={-1}
                aria-expanded={!folded.has(g.name)}
                data-folded={folded.has(g.name) || undefined}
                onClick={() => editingGroup !== g.name && toggleGroup(g.name)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setMenu({ x: e.clientX, y: e.clientY, group: g.name, full: true });
                }}
              >
                <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
                  <path d="M2 3.5l3 3 3-3" />
                </svg>
                {editingGroup === g.name ? <GroupField name={g.name} onDone={() => setEditingGroup(null)} /> : g.name}
              </div>
              {!folded.has(g.name) && g.rows.map((c, i) => row(c, i))}
            </div>
          ))}
          {/* (the new row comes last, as in the mockup's ReglagesType) */}
          {newRow && (
            <div role="option" aria-selected="true" className="hold-conn-row" data-new>
              <span aria-hidden="true" className="hold-conn-grip" />
              {isNew && chosen.kind === "new" ? <KindIcon kind={chosen.of} /> : <span className="hold-conn-icon" />}
              <span className="hold-conn-text">
                <span className="hold-conn-line">
                  <span className="hold-conn-name">{NEW_NAME}</span>
                  {chosen.kind === "new" && <span className="hold-conn-kind">{KIND_NAMES[chosen.of]}</span>}
                </span>
                <span className="hold-conn-addr">{chosen.kind === "new" ? String(draft?.share ?? draft?.address ?? "") : "type à choisir"}</span>
              </span>
            </div>
          )}
        </div>
        <div className="hold-conn-foot">Glisser pour ranger, ou Alt ↑ Alt ↓. L’ordre est celui de la fenêtre des lecteurs.</div>
        <BastionsSection
          bastions={connections.bastions}
          folded={connections.bastionsFolded}
          selected={bastionId}
          locked={locked}
          onSelect={openBastion}
          addRef={addBastionRef}
          onAdd={() => {
            if (bastionId) bastionForm.current?.stopTest();
            setAdding("section");
          }}
          onFold={foldBastions}
        />
      </div>

      {bastionId ? (
        <div className="hold-conn-form">
          <BastionPane
            key={bastionId}
            id={bastionId}
            name={bastion?.name ?? ""}
            usedBy={connections.list.filter((c) => bastion?.usedBy.includes(c.id))}
            trial={adding ? null : connections.bastionTrial}
            locked={locked}
            handle={bastionForm}
            onOpen={(id) => {
              const c = connections.list.find((x) => x.id === id);
              if (c) leave(() => showRow(c));
            }}
            onGone={() => (connections.list[0] ? showRow(connections.list[0]) : show(null))}
          />
        </div>
      ) : (
        <div className="hold-conn-form">
          <div className="hold-conn-scroll">
            {chosen?.kind === "type" && (
              <>
                <div className="hold-conn-type-head">
                  <span className="hold-conn-type-title">Nouvelle connexion</span>
                  <span className="hold-conn-type-text">Quel serveur voulez-vous ouvrir ? Les champs suivent le type choisi.</span>
                </div>
                <div ref={cardsRef} role="radiogroup" aria-label="Type de connexion" className="hold-conn-cards">
                  {cards.map((c) => (
                    <button
                      key={c.kind}
                      type="button"
                      role="radio"
                      aria-checked={c.kind === hotCard}
                      tabIndex={c.kind === hotCard ? 0 : -1}
                      className="hold-conn-card"
                      onFocus={() => setHotCard(c.kind)}
                      data-kind={c.kind}
                      onClick={() => show({ kind: "new", of: c.kind })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          show({ kind: "new", of: c.kind });
                        } else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) {
                          // ← → move by one card, ↑ ↓ by a row of two (the grid's columns)
                          e.preventDefault();
                          const i = cards.findIndex((k) => k.kind === c.kind);
                          const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -2, ArrowDown: 2 }[e.key] ?? 0;
                          const next = cards[i + by];
                          if (next) cardsRef.current?.querySelector<HTMLElement>(`[data-kind="${next.kind}"]`)?.focus();
                        }
                      }}
                    >
                      <span className="hold-conn-card-key">{c.key}</span>
                      <span className="hold-conn-card-text">
                        <span className="hold-conn-card-name">{c.name}</span>
                        <span className="hold-conn-card-sub">{c.text}</span>
                        <span className="hold-conn-card-ex">{c.ex}</span>
                      </span>
                    </button>
                  ))}
                </div>
                <span className="hold-conn-once">{ONCE}</span>
              </>
            )}
            {none && (
              <div className="hold-conn-nothing">
                <span className="hold-conn-type-title">{NONE_TITLE}</span>
                <span className="hold-conn-type-text">{NONE_TEXT}</span>
                <span>
                  <button ref={noneRef} type="button" className="hold-conn-button" disabled={locked} onClick={startNew}>
                    {NEW_NAME}
                  </button>
                </span>
                <span className="hold-conn-once">{ONCE}</span>
              </div>
            )}
            {draft && (chosen?.kind === "saved" || isNew) && (
              <ConnectionForm
                keeps={keeps}
                sftpSaved={sftpSaved}
                savedAccount={saved0?.kind === "ftp" ? ftpAccountOf(saved0) : null}
                savedS3={saved0?.kind === "s3" ? saved0 : null}
                s3Line={connections.s3 && connections.s3.state !== "present" ? (connections.s3.line ?? connections.s3.short) : null}
                draft={draft}
                via={
                  <ViaField
                    value={via}
                    terminal={draft.kind === "sftp"}
                    route={route}
                    bastions={connections.bastions}
                    locked={locked}
                    onPick={(id) => goBy(id ?? undefined)}
                    onAdd={() => setAdding("field")}
                    onManage={manageBastions}
                  />
                }
                isNew={isNew}
                groups={connections.groups}
                password={password}
                kept={kept}
                forgetServer={forgetServer}
                onForgetServer={(on) => {
                  setForgetServer(on);
                  setLine(null);
                }}
                locked={locked}
                refusal={refusal}
                onSet={set}
                onName={(name) => {
                  setNameTouched(true);
                  set({ name });
                }}
                onPassword={(p) => {
                  setPassword(p);
                  send("connection_test_clear", intents.connectionTestClear());
                }}
                onDuplicate={duplicate}
                onRemove={() => void remove()}
              />
            )}
          </div>
          {/* (nothing to test or apply without any connection: no bar, mockup connexions-vide, B) */}
          {!none && (
            <div className="hold-conn-bar">
              {chosen?.kind !== "type" && draft && (
                <button
                  type="button"
                  className="hold-conn-button"
                  disabled={locked || Boolean(trial?.busy)}
                  onClick={() => portRefused(draft) || send("connection_test", intents.connectionTest(sent(draft), passwordSent()))}
                >
                  {trial?.button ?? "Tester"}
                </button>
              )}
              <span className="hold-conn-status" role="status" data-failed={statusFailed || undefined} title={status}>
                {statusSpans ? statusSpans.map((piece, i) => (piece.mono ? <Mono key={i}>{piece.text}</Mono> : piece.text)) : status}
              </span>
              {/* the buttons together: on a line of their own when the place lacks, in their order, on the right (design-ux, 18:40Z) */}
              <span className="hold-conn-actions">
                {chosen?.kind !== "type" && draft && (
                  <button
                    type="button"
                    className="hold-conn-button"
                    disabled={isNew || !openIn}
                    onClick={() => savedId && leave(() => openIn?.(savedId))}
                  >
                    Ouvrir dans le volet
                  </button>
                )}
                {(chosen?.kind === "type" || draft) && (
                  <>
                    <button type="button" className="hold-conn-button" onClick={cancel}>
                      Annuler
                    </button>
                    <button
                      type="button"
                      className="hold-conn-button"
                      data-primary
                      disabled={locked || (chosen?.kind === "saved" && !dirty)}
                      onClick={() => (chosen?.kind === "type" ? show({ kind: "new", of: hotCard }) : submit())}
                    >
                      {chosen?.kind === "type" ? "Continuer" : isNew ? "Créer" : "Appliquer"}
                    </button>
                  </>
                )}
              </span>
            </div>
          )}
        </div>
      )}

      {menu && !locked && (
        <GroupMenu
          at={menu}
          onClose={() => setMenu(null)}
          onNew={() => addGroup(menu.full ? menu.group : null)}
          onRename={() => {
            setMenu(null);
            setEditingGroup(menu.group);
          }}
          onRemove={() => {
            setMenu(null);
            if (menu.group) send("connection_group_remove", intents.connectionGroupRemove(menu.group));
          }}
        />
      )}
      {adding && <AddBastionDialog trial={connections.bastionTrial} onAdded={bastionAdded} onClose={() => setAdding(null)} />}
      {deleting && (
        <ConnectionDeleteDialog
          question={deleting.text}
          forget={deleting.forget}
          onCancel={() => setDeleting(null)}
          onDelete={(forget) => {
            setDeleting(null);
            send("connection_delete", intents.connectionDelete(deleting.id, forget));
            setDraft(null);
            const next = connections.list.find((c) => c.id !== deleting.id);
            show(next ? { kind: "saved", id: next.id } : null);
          }}
        />
      )}
      {/* (last, above « Ajouter un bastion » and its question: the title bar and the drives' window ask over them) */}
      {ask && (
        <Question
          title={ask.title}
          buttons={[
            ...(ask.apply ? [{ text: "Appliquer", act: () => (bastionId ? bastionForm.current?.submit(ask.then) : submit(ask.then)) }] : []),
            { text: "Abandonner", act: () => ask.then() },
          ]}
          onStay={() => setAsk(null)}
          onDone={() => setAsk(null)}
        />
      )}
    </div>
  );
}

/**
 * The form of a connection: its name (« Nouvelle connexion » in grey for a new one), « Dupliquer » and « Supprimer… »,
 * the address and its hint, the fields of its kind, « Groupe ». SMB only in this PR (decision 69); another kind shows its
 * address line and « Groupe ».
 * @param props - The form, its state and what it sends.
 * @returns The fields.
 */
function ConnectionForm({
  draft,
  via,
  isNew,
  groups,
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
  /** The line of « Passer par », every kind's but SMB's. */
  via: ReactNode;
  isNew: boolean;
  groups: readonly string[];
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
  const groupChoices: Choice<string>[] = [{ value: "", text: "Aucun" }, ...groups.map((g) => ({ value: g, text: g }))];
  const letters: Choice<string>[] = [{ value: "", text: "Aucune" }, ..."DEFGHIJKLMNOPQRSTUVWXYZ".split("").map((l) => ({ value: l, text: `${l}:` }))];
  const other = draft.account === "other";
  const name = text("name");
  return (
    <>
      <div className="hold-conn-head">
        {isNew ? (
          <span className="hold-conn-title" data-new>
            {NEW_NAME}
          </span>
        ) : (
          <input className="hold-conn-title" aria-label="Nom" value={name} disabled={locked} onChange={(e) => onName(e.target.value)} />
        )}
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
      {!isNew && refusal("name") && <span className="hold-conn-refusal">{refusal("name")}</span>}
      <div className="hold-conn-grid">
        {draft.kind === "smb" ? (
          <>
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
          </>
        ) : draft.kind === "sftp" ? (
          <SftpFields
            draft={draft}
            via={via}
            savedFor={sftpSaved}
            isNew={isNew}
            password={password}
            locked={locked}
            refusal={refusal}
            onSet={onSet}
            onPassword={onPassword}
          />
        ) : draft.kind === "ftp" ? (
          <FtpFields
            draft={draft}
            via={via}
            savedAccount={savedAccount}
            isNew={isNew}
            password={password}
            locked={locked}
            refusal={refusal}
            onSet={onSet}
            onPassword={onPassword}
          />
        ) : draft.kind === "s3" ? (
          <S3Fields
            draft={draft}
            via={via}
            saved={savedS3}
            componentLine={s3Line}
            isNew={isNew}
            password={password}
            locked={locked}
            refusal={refusal}
            onSet={onSet}
            onPassword={onPassword}
          />
        ) : (
          <FormRow label="Adresse">
            <span className="hold-conn-readonly">{String(draft.host ?? draft.bucket ?? "")}</span>
          </FormRow>
        )}
        {isNew && (
          <FormRow label="Nom" hint={refusal("name") ?? "Proposé d’après l’adresse ; modifiable."} refused={Boolean(refusal("name"))}>
            <input
              className="hold-set-input hold-conn-input"
              aria-label="Nom"
              value={name}
              disabled={locked}
              onChange={(e) => onName(e.target.value)}
            />
          </FormRow>
        )}
        <FormRow label="Groupe" hint={refusal("group")} refused={Boolean(refusal("group"))}>
          <Select
            label="Groupe"
            className="hold-conn-wide"
            choices={groupChoices}
            value={text("group")}
            disabled={locked}
            onPick={(g) => onSet({ group: g || null })}
          />
        </FormRow>
      </div>
    </>
  );
}

/**
 * A form as compared to the one saved: what Rust reads, « Aucun » group or none the same (Rust writes no `group` for
 * none, review-qa m-f).
 * @param d - The form.
 * @returns Its comparable text.
 */
function shape(d: Draft): string {
  const s = { ...sent(d) };
  if (s.group === null) delete s.group;
  return JSON.stringify(s);
}

/** Under « Mode » when the way lets only the passive one through. */
const FTP_PASSIVE_ONLY = "Avec un bastion ou un proxy, seul le mode passif est possible.";
/** Under « Proxy », « Celui du PC » chosen. */
const FTP_PROXY_HINT = "Celui de HTTPS_PROXY, sauf pour les hôtes de NO_PROXY. Il doit aussi laisser passer les ports des transferts.";

/** Under an S3 connection's address, « Amazon S3 » only: a compatible service has none (mockup `Reglages.dc.html`, scene
 * nouvelle; design-ux 13:06Z). */
const S3_HINT = "Une adresse s3:// collée remplit le bucket et la région.";
/** Under « Point d’accès » (mockup `Distant.dc.html`, scene nouvelle-s3-compatible). */
const S3_ENDPOINT_HINT = "L’adresse que donne le fournisseur (MinIO, Wasabi, Scaleway, R2…).";
/** Under « Profil » (mockup `Reglages.dc.html`, scene nouvelle). */
const S3_PROFILE_HINT = "Lu dans %USERPROFILE%\\.aws : Hold ne copie pas ses clés.";

/**
 * An S3 connection's fields (mockup `Reglages.dc.html`, scene nouvelle; the compatible service's and the keys' lines as in
 * `Distant.dc.html`, scenes nouvelle-s3 and nouvelle-s3-compatible, asked of design-ux): Adresse (its bucket), Service,
 * Point d’accès and the path style for a compatible one, Région, Accès, then Profil or Clé d’accès, Clé secrète and
 * « Retenir … », and « Passer par ». The secret key is never in the form: typed, it goes as the password (dev-back2's contract).
 * @param props - The form's `draft`, `via` (the line of « Passer par »), `saved` (the connection as saved), `componentLine` (Rust's line when hold-s3 does
 * not answer), `isNew`, `password`, `locked`, `refusal`, `onSet`,
 * `onPassword`.
 * @returns The lines.
 */
function S3Fields({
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
}: {
  draft: Draft;
  via: ReactNode;
  saved: Draft | null;
  componentLine: string | null;
  isNew: boolean;
  password: string;
  locked: boolean;
  refusal: (field: FormField) => string | undefined;
  onSet: (patch: Draft) => void;
  onPassword: (password: string) => void;
}) {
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
      {via}
    </>
  );
}

/**
 * An SFTP connection's fields (mockup `Reglages.dc.html`, scene sftp; design-ux qitem-20261227185846-47acd491): Adresse,
 * Authentification (« Agent SSH », « Clé », « Mot de passe »), the key and « Parcourir… » or the password and « Retenir … »,
 * « Passer par », the host key read only.
 * @param props - The form's `draft`, `via`, the line of « Passer par », `savedFor` (`sftpKeptFor` of it as saved),
 * `isNew`, `password`, `locked`, `refusal`, `onSet`, `onPassword`.
 * @returns The lines.
 */
function SftpFields({
  draft,
  via,
  savedFor,
  isNew,
  password,
  locked,
  refusal,
  onSet,
  onPassword,
}: {
  draft: Draft;
  via: ReactNode;
  savedFor: string | null;
  isNew: boolean;
  password: string;
  locked: boolean;
  refusal: (field: FormField) => string | undefined;
  onSet: (patch: Draft) => void;
  onPassword: (password: string) => void;
}) {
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
      {via}
      <HostKeyRow hostKey={hostKey} help={VERIFY_LATER} />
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
 * An FTP connection's fields (mockup `Reglages.dc.html`, scene ftp; ftps-implicite-port; design-ux
 * qitem-20261228102207-5097d8e6): Adresse, Chiffrement and its hint or warning, « Anonyme », Mot de passe and « Retenir … »,
 * « Passer par », Proxy and Mode, passive alone with either. The address and « Chiffrement » follow each other (`ftp://` ↔ « Aucun : FTP simple »); the port shown follows the
 * encryption (21 ↔ 990) until it is changed by hand (rules 1, 2 and 4); « Anonyme » takes the user out of the address and
 * gives it back.
 * @param props - The form's `draft`, `via` (the line of « Passer par »), `savedAccount` (its account as saved), `isNew`, `password`, `locked`, `refusal`,
 * `onSet`, `onPassword`.
 * @returns The lines.
 */
function FtpFields({
  draft,
  via,
  savedAccount,
  isNew,
  password,
  locked,
  refusal,
  onSet,
  onPassword,
}: {
  draft: Draft;
  via: ReactNode;
  savedAccount: string | null;
  isNew: boolean;
  password: string;
  locked: boolean;
  refusal: (field: FormField) => string | undefined;
  onSet: (patch: Draft) => void;
  onPassword: (password: string) => void;
}) {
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
    </>
  );
}

/**
 * The result line of an answer of « Créer » or « Appliquer »: the pieces Rust gives (the line Windows gives, B), else
 * its plain line; none for neither.
 * @param answer - The answer.
 * @returns The line, or `null`.
 */
function answerLine(answer: FormAnswer): { text: string; spans: Span[] | null } | null {
  if (answer.spans?.length) return { text: answer.spans.map((s) => s.text).join(""), spans: answer.spans };
  return answer.line === null ? null : { text: answer.line, spans: null };
}

/**
 * A group's title as a field (« Nouveau groupe », « Renommer »; design-ux 7 and qitem-20261227020406-cc6dd0e1): its text
 * selected. Entrée keeps what is typed, or shows the refusal in coral under it, the field staying open; Échap, or leaving
 * it with a name refused, gives back the name it had.
 * @param props - `name`, the group's; `onDone`.
 * @returns The field.
 */
export function GroupField({ name, onDone }: { name: string; onDone: () => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const done = useRef(false);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  const finish = () => {
    done.current = true;
    onDone();
  };
  const keep = (showRefusal: boolean) => {
    const typed = ref.current?.value ?? "";
    if (typed.trim() === name) return finish();
    intents
      .connectionGroupRename(name, typed)
      .then(finish)
      .catch((error: unknown) => {
        if (showRefusal) setRefusal(String(error));
        else finish();
      });
  };
  return (
    <span className="hold-conn-group-field">
      <input
        ref={ref}
        className="hold-rename hold-set-rename"
        aria-label="Nom du groupe"
        defaultValue={name}
        onClick={(e) => e.stopPropagation()}
        onBlur={() => !done.current && keep(false)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") {
            e.preventDefault();
            keep(true);
          } else if (e.key === "Escape") {
            e.preventDefault();
            finish();
          }
        }}
        onChange={() => setRefusal(null)}
      />
      {refusal && <span className="hold-conn-refusal">{refusal}</span>}
    </span>
  );
}

/**
 * The group's menu (design-ux 7): « Nouveau groupe », « Renommer », « Supprimer le groupe »; only « Nouveau groupe » on a
 * row without a group or the list's empty part.
 * @param props - `at`; what each entry does; `onClose`.
 * @returns The menu.
 */
function GroupMenu({
  at,
  onNew,
  onRename,
  onRemove,
  onClose,
}: {
  at: { x: number; y: number; full: boolean };
  onNew: () => void;
  onRename: () => void;
  onRemove: () => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>("button")?.focus();
    const away = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && onClose();
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const onKey = (e: KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      items[(i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
    }
  };
  return (
    <div ref={ref} role="menu" className="hold-menu hold-conn-menu" style={{ left: at.x, top: at.y }} onKeyDown={onKey}>
      <button type="button" role="menuitem" className="hold-menu-item" onClick={onNew}>
        Nouveau groupe
      </button>
      {at.full && (
        <>
          <button type="button" role="menuitem" className="hold-menu-item" onClick={onRename}>
            Renommer
          </button>
          <button type="button" role="menuitem" className="hold-menu-item" onClick={onRemove}>
            Supprimer le groupe
          </button>
        </>
      )}
    </div>
  );
}

/**
 * A question before leaving a form (spec « Formulaire modifié et non appliqué »): its title, then « Appliquer » when
 * offered, « Abandonner », and « Rester », the default (Échap). Above every window of the section; it alone has the keyboard.
 * @param props - `title`; `buttons`, before « Rester »; `onStay`; `onDone`, once a button other than « Rester » acted.
 * @returns The dialog.
 */
function Question({
  title,
  buttons,
  onStay,
  onDone,
}: {
  title: string;
  buttons: { text: string; act: () => void }[];
  onStay: () => void;
  onDone: () => void;
}) {
  const stayRef = useRef<HTMLButtonElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  /** Gives the keyboard back: where it was, else in the window that is now the topmost under this one. */
  const giveBack = useRef(() => {});
  useLayoutEffect(() => {
    const box = boxRef.current;
    const before = document.activeElement;
    stayRef.current?.focus();
    // (a window under this one that opens or closes meanwhile takes no keyboard)
    const keep = (e: FocusEvent) => {
      if (!box?.contains(e.target as Node)) stayRef.current?.focus();
    };
    document.addEventListener("focusin", keep);
    const release = () => document.removeEventListener("focusin", keep);
    giveBack.current = () => {
      release();
      const under = [...document.querySelectorAll('[aria-modal="true"]')].filter((d) => d !== box).at(-1);
      const first = under && (under.querySelector("input") ?? under.querySelector(".is-primary") ?? under.querySelector("button"));
      const back = under?.contains(before) === false ? first : before;
      if (back instanceof HTMLElement) back.focus();
    };
    return release;
  }, []);
  const stay = () => {
    giveBack.current();
    onStay();
  };
  return (
    <div className="hold-set-veil hold-conn-ask" onMouseDown={keepFocus}>
      <div
        ref={boxRef}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="hold-set-dialog"
        style={{ width: 480 }}
        onKeyDown={(e) => {
          if (tabWithin(e.currentTarget, e)) return;
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            stay();
          }
        }}
      >
        <div className="hold-set-dialog-head">
          <span className="hold-set-dialog-title">{title}</span>
        </div>
        <div className="hold-set-dialog-foot">
          <span className="hold-set-dialog-note" />
          {buttons.map((b) => (
            <button
              key={b.text}
              type="button"
              className="hold-set-dialog-button"
              onClick={() => {
                giveBack.current(); // (before what it does, which may move the keyboard on)
                onDone();
                b.act();
              }}
            >
              {b.text}
            </button>
          ))}
          <button ref={stayRef} type="button" className="hold-set-dialog-button" data-primary onClick={stay}>
            Rester
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * A kind's icon (mockup's list).
 * @param props - `kind`.
 * @returns The icon.
 */
function KindIcon({ kind }: { kind: RemoteKind }) {
  const paths: Record<RemoteKind, ReactNode> = {
    smb: (
      <>
        <rect x="3" y="4" width="18" height="9" rx="2" />
        <path d="M7 8.5h.01M12 13v4M4 20h16M12 17v3" />
      </>
    ),
    sftp: (
      <>
        <rect x="3" y="4" width="18" height="16" rx="2" />
        <path d="M7 9l3 3-3 3M13 15h4" />
      </>
    ),
    ftp: (
      <>
        <circle cx="12" cy="12" r="9" />
        <path d="M3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3z" />
      </>
    ),
    s3: (
      <>
        <ellipse cx="12" cy="6" rx="8" ry="3" />
        <path d="M4 6l2 12.5c.2 1.4 2.8 2.5 6 2.5s5.8-1.1 6-2.5L20 6" />
      </>
    ),
  };
  return (
    <span className="hold-conn-icon">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        {paths[kind]}
      </svg>
    </span>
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

/**
 * Lower case without accents, for « Filtrer ».
 * @param text - The text.
 * @returns It folded.
 */
function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}
