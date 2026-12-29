import type { FieldError, RemoteKind } from "../lib/snapshot";

/** An FTP connection's encryption, as Rust writes it (`tls`). */
export type FtpTls = "explicit" | "implicit" | "none";

/** A connection as `settings.json` writes it (`Connection::write`), the form's fields. */
export type Draft = Record<string, unknown>;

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
export function ftpRewrite(address: string, scheme: "ftp" | "ftps", port?: number): string {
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
export function ftpAccountOf(parts: Draft): string {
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
 * @param bastion - The bastion's id; none for no bastion.
 * @returns The change.
 */
export function ftpMoved(d: Draft, saved: string | null, bastion: string | undefined): Draft {
  const patch: Draft = bastion === undefined ? { bastion } : { bastion, passive: true };
  if (saved === null || d.anonymous === true || !sftpKeepsOne(d)) return patch;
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
export function fromRust(form: Draft): Draft {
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
export function sftpKeptFor(d: Draft): string {
  const bastion = typeof d.bastion === "string" ? d.bastion : null;
  return JSON.stringify([sftpAccount(typeof d.address === "string" ? d.address : ""), bastion]);
}

/**
 * Whether Hold keeps an SFTP connection's password (Rust's `keeps`).
 * @param d - The form.
 * @returns It keeps one, for the connection as saved.
 */
export function sftpKeepsOne(d: Draft): boolean {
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
export function sftpMoved(d: Draft, savedFor: string | null, patch: Draft): Draft {
  if (savedFor === null || !sftpKeepsOne(d)) return patch;
  const back = sftpKeptFor({ ...d, ...patch }) === savedFor;
  return back === (sftpKeptFor(d) === savedFor) ? patch : { ...patch, remember: back };
}

/**
 * The server of an SMB share (`\\nas\photos` → `nas`), for « C’est l’identifiant de nas… ».
 * @param share - The address.
 * @returns The server, or "".
 */
export function smbServer(share: string): string {
  return /^\\\\([^\\]+)/.exec(share.trim())?.[1] ?? "";
}

/**
 * A new connection's fields, as `settings.json` writes one.
 * @param of - Its kind.
 * @returns The empty form.
 */
export function blank(of: RemoteKind): Draft {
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
 * @param folder - The folder it was started in: not typed.
 * @returns A field holds something.
 */
export function filled(d: Draft, password: string, folder: string | null): boolean {
  return (
    password !== "" ||
    (d.group || null) !== folder ||
    ["name", "share", "address", "key", "user", "host", "letter", "endpoint", "region", "profile", "accessKeyId"].some(
      (k) => typeof d[k] === "string" && d[k] !== "",
    )
  );
}

/**
 * The form as sent: under « Mon compte Windows », the user typed for « Un autre compte » is not kept (design-ux, 3).
 * @param d - The form.
 * @returns What Rust reads.
 */
export function sent(d: Draft): Draft {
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
