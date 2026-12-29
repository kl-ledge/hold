//! A saved connection, as `settings.json` keeps it (spec, « Données et secrets »): never a
//! secret, the fields of its kind, its group. Read leniently and written back with what this
//! Hold does not know (a field of a newer Hold stays, in its place at the end).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{ConnectionId, Hop, RemoteKind};

/// The most UTF-16 units of [`Connection::server`]: Windows keeps a credential's `Comment` to
/// `CRED_MAX_STRING_LENGTH`, 256 with its NUL (256 units without it: « Limites de tableau non
/// valides (1734) »).
pub const SERVER_MAX: usize = 255;

/// How SFTP signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SftpAuth {
    /// « Agent SSH », the default.
    Agent,
    /// « Clé »: the key file of [`ConnectionSettings::Sftp::key`].
    Key,
    /// « Mot de passe ».
    Password,
}

impl SftpAuth {
    /// The one `settings.json` writes as `text`; [`Self::Agent`], the default, for any other.
    pub(super) fn from_written(text: &str) -> Self {
        match text {
            "key" => Self::Key,
            "password" => Self::Password,
            _ => Self::Agent,
        }
    }

    /// As `settings.json` writes it.
    pub(crate) fn written(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Key => "key",
            Self::Password => "password",
        }
    }
}

/// FTP's encryption.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FtpTls {
    /// « FTPS explicite », the default.
    Explicit,
    /// « FTPS implicite ».
    Implicit,
    /// « Aucun : FTP simple ».
    None,
}

impl FtpTls {
    /// Its port when none is written: 990 in implicit FTPS, 21 otherwise (rule validated by
    /// Ledge for PR 12). A port written is always kept, `:21` included.
    pub fn default_port(self) -> u16 {
        match self {
            Self::Implicit => 990,
            Self::Explicit | Self::None => 21,
        }
    }

    /// The port a session uses: `port` when one was written (`:21` included), else its
    /// [default](Self::default_port), worked out at each use so that changing the encryption
    /// still moves an unwritten port between 21 and 990.
    pub fn port(self, port: Option<u16>) -> u16 {
        port.unwrap_or(self.default_port())
    }
}

/// Which S3 service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum S3Service {
    /// « Amazon S3 ».
    Amazon,
    /// « Autre service compatible S3 ».
    Compatible,
}

/// How S3 signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum S3Access {
    /// « Profil AWS », read in `%USERPROFILE%\.aws`; Hold copies none of its keys.
    Profile,
    /// « Clés d'accès »: the key id here, the secret key in the store.
    Keys,
}

/// Which account SMB uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmbAccount {
    /// « Mon compte Windows ».
    Windows,
    /// « Un autre compte ».
    Other,
}

/// The fields of each kind (spec, « Les champs de chaque type » and « Données et secrets »).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionSettings {
    /// A Windows share.
    Smb {
        /// `\\nas\photos`, or `\\nas` alone for its shares.
        share: String,
        /// Which account.
        account: SmbAccount,
        /// `domaine\utilisateur` or `utilisateur@domaine` for another account.
        user: String,
        /// The drive letter, for the session only (decision 28); `None`: « Aucune ».
        letter: Option<char>,
    },
    /// Files over SSH.
    Sftp {
        /// The host, or a name of `~/.ssh/config`.
        host: String,
        /// 22 by default.
        port: u16,
        /// The user.
        user: String,
        /// How it signs in.
        auth: SftpAuth,
        /// The key file, with [`SftpAuth::Key`].
        key: String,
    },
    /// FTP or FTPS.
    Ftp {
        /// The host.
        host: String,
        /// The port written, if one was (`:21` included); `None` uses [`FtpTls::port`]'s
        /// default at each use, 21 or 990 in implicit FTPS, never written down.
        port: Option<u16>,
        /// The user; empty with `anonymous`.
        user: String,
        /// « Anonyme ».
        anonymous: bool,
        /// Its encryption.
        tls: FtpTls,
        /// Passive (the default) or active, which neither a bastion nor a proxy lets through.
        passive: bool,
        /// « Celui du PC »: through the HTTP proxy of `HTTPS_PROXY`. A bastion chosen wins.
        proxy: bool,
    },
    /// Amazon S3 or compatible.
    S3 {
        /// Which service.
        service: S3Service,
        /// The endpoint of a compatible service.
        endpoint: String,
        /// The region.
        region: String,
        /// « Adresse avec le bucket dans le chemin » (compatible only).
        path_style: bool,
        /// The bucket it is limited to; empty: all the buckets of the account.
        bucket: String,
        /// How it signs in.
        access: S3Access,
        /// The AWS profile, with [`S3Access::Profile`].
        profile: String,
        /// The access key id, with [`S3Access::Keys`] (not a secret: the secret key is).
        access_key_id: String,
    },
}

impl ConnectionSettings {
    /// The kind these are of.
    pub fn kind(&self) -> RemoteKind {
        match self {
            Self::Smb { .. } => RemoteKind::Smb,
            Self::Sftp { .. } => RemoteKind::Sftp,
            Self::Ftp { .. } => RemoteKind::Ftp,
            Self::S3 { .. } => RemoteKind::S3,
        }
    }

    /// The defaults of `kind`'s form.
    pub fn new(kind: RemoteKind) -> Self {
        match kind {
            RemoteKind::Smb => Self::Smb {
                share: String::new(),
                account: SmbAccount::Windows,
                user: String::new(),
                letter: None,
            },
            RemoteKind::Sftp => Self::Sftp {
                host: String::new(),
                port: 22,
                user: String::new(),
                auth: SftpAuth::Agent,
                key: String::new(),
            },
            RemoteKind::Ftp => Self::Ftp {
                host: String::new(),
                port: None,
                user: String::new(),
                anonymous: false,
                tls: FtpTls::Explicit,
                passive: true,
                proxy: false,
            },
            RemoteKind::S3 => Self::S3 {
                service: S3Service::Amazon,
                endpoint: String::new(),
                region: String::new(),
                path_style: false,
                bucket: String::new(),
                access: S3Access::Profile,
                profile: String::new(),
                access_key_id: String::new(),
            },
        }
    }
}

/// `server`, or past [`SERVER_MAX`] UTF-16 units its start, `…#` and its BLAKE3 fingerprint.
pub(super) fn capped(server: String) -> String {
    if server.encode_utf16().count() <= SERVER_MAX {
        return server;
    }
    let hash = blake3::hash(server.as_bytes()).to_hex();
    let mut start = String::new();
    let mut units = 0;
    for ch in server.chars() {
        units += ch.len_utf16();
        if units > SERVER_MAX - 2 - hash.len() {
            break;
        }
        start.push(ch);
    }
    format!("{start}…#{hash}")
}

/// A saved connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    /// Its stable identifier.
    pub id: ConnectionId,
    /// Its name: unique without case, no `/ : @`, no space at its edges ([`check_name`]).
    pub name: String,
    /// Its group (TRAVAIL, PERSO…); `None`: without a group.
    pub group: Option<String>,
    /// The folder it opens at; empty: the user's home (SFTP, FTP), the bucket or the list of
    /// the buckets (S3), the share (SMB).
    pub start: String,
    /// « Retenir … dans le Gestionnaire d'identification de Windows » (checked by default,
    /// decision 3). Whether a secret is kept, never the secret.
    pub remember: bool,
    /// The fields of its kind.
    pub settings: ConnectionSettings,
    /// The bastion it goes through, as written (`b1`), whatever its kind (only SFTP uses it
    /// yet). Kept even when it names no bastion or does not read: never taken for none.
    pub bastion: Option<String>,
    /// The SHA-256 fingerprint of a TLS certificate trusted by the person (`trustedCert`, not
    /// a secret; choice 7). Written by PR 10 and 12.
    pub trusted_cert: Option<String>,
    /// What Hold probed on first use (`probed`, choice 7), kept as written: PR 7, 10 and 12
    /// give it its fields.
    pub probed: Option<Value>,
    /// The fields this Hold does not know, kept in their order.
    pub extra: Map<String, Value>,
}

impl Connection {
    /// A connection of `kind` named `name`, with its form's defaults.
    pub fn new(id: ConnectionId, name: &str, kind: RemoteKind) -> Self {
        Self {
            id,
            name: name.to_string(),
            group: None,
            start: String::new(),
            remember: true,
            settings: ConnectionSettings::new(kind),
            bastion: None,
            trusted_cert: None,
            probed: None,
            extra: Map::new(),
        }
    }

    /// The connection of a day `id` that opens `address`, typed without a connection
    /// (decision 165), named after its host (or bucket): what `address` says, the form's
    /// defaults for the rest. SFTP signs in with the SSH agent's keys, then asks a password, as
    /// `ssh` does; `ftp://` is plain FTP and `ftps://` explicit FTPS, as typed, anonymous
    /// without a user; S3 is limited to the bucket typed. A day keeps no secret (decision 159).
    pub fn typed(id: ConnectionId, address: &super::Address) -> Self {
        let a = &address.authority;
        let user = a.user.clone().unwrap_or_default();
        let mut c = Self::new(id, &a.host, address.kind);
        match &mut c.settings {
            ConnectionSettings::Sftp {
                host,
                port,
                user: u,
                ..
            } => {
                *host = a.host.clone();
                *port = a.port.unwrap_or(22);
                *u = user;
            }
            ConnectionSettings::Ftp {
                host,
                port,
                user: u,
                anonymous,
                tls,
                ..
            } => {
                *host = a.host.clone();
                *anonymous = a.user.is_none();
                *u = user;
                *tls = if address.tls {
                    FtpTls::Explicit
                } else {
                    FtpTls::None
                };
                *port = a.port;
            }
            ConnectionSettings::S3 { bucket, .. } => *bucket = a.host.clone(),
            ConnectionSettings::Smb { .. } => {}
        }
        c
    }

    /// Its kind.
    pub fn kind(&self) -> RemoteKind {
        self.settings.kind()
    }

    /// The server its secrets are kept for (not a secret): `sftp://deploy@vps:22`,
    /// `ftp://anonymous@h:21`, `s3://AKIA…@Aws:/eu-west-3`, `smb://user@\\nas\photos`. A secret
    /// read for another server is absent (decision 159). Longer than [`SERVER_MAX`] UTF-16
    /// units (an S3 endpoint can be), it is its start, `…#` and its BLAKE3 fingerprint.
    pub fn server(&self) -> String {
        capped(self.full_server())
    }

    /// [`Self::server`] as reached through `hop`: the same address behind two bastions may be
    /// two machines, so a secret is kept for one of them (decision 159). Without a hop, it is
    /// `server()`; for S3 always: its secret key signs the requests and is never sent, so no
    /// machine can take it.
    pub fn server_by(&self, hop: Option<&Hop>) -> String {
        match hop.filter(|_| self.secret_is_of_its_way()) {
            None => self.server(),
            Some(hop) => capped(format!("{} via {}", self.full_server(), hop.server())),
        }
    }

    /// Whether its secret is for the server as one way reaches it: not S3's, never sent.
    pub(crate) fn secret_is_of_its_way(&self) -> bool {
        self.kind() != RemoteKind::S3
    }

    /// The server its secrets are kept for, whatever its length.
    fn full_server(&self) -> String {
        match &self.settings {
            ConnectionSettings::Smb { share, user, .. } => format!("smb://{user}@{share}"),
            ConnectionSettings::Sftp {
                host, port, user, ..
            } => format!("sftp://{user}@{host}:{port}"),
            ConnectionSettings::Ftp {
                host,
                port,
                user,
                tls,
                ..
            } => format!("ftp://{user}@{host}:{}", tls.port(*port)),
            ConnectionSettings::S3 {
                service,
                endpoint,
                region,
                access_key_id,
                ..
            } => format!("s3://{access_key_id}@{service:?}:{endpoint}/{region}"),
        }
    }

    /// Whether `other` changes what its session uses (kind, host, port, user, sign-in, key,
    /// account, bucket, region, bastion…): then a session already open keeps the old settings
    /// until it is disconnected (spec, « Changements non appliqués, sessions ouvertes »). The
    /// name, the group and the start folder do not.
    pub fn session_differs(&self, other: &Connection) -> bool {
        self.settings != other.settings
            || self.bastion != other.bastion
            || self.trusted_cert != other.trusted_cert
    }

    /// Reads a connection written in `settings.json`; `None` when it is not one this Hold can
    /// use (no id, an unknown kind…), which the book then keeps as written.
    pub fn read(value: &Value) -> Option<Self> {
        let o = value.as_object()?;
        let id = ConnectionId::parse(o.get("id")?.as_str()?).filter(|id| id.is_saved())?;
        let kind: RemoteKind = serde_json::from_value(o.get("kind")?.clone()).ok()?;
        let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let flag = |k: &str, default: bool| o.get(k).and_then(Value::as_bool).unwrap_or(default);
        let port = |default: u16| {
            o.get("port")
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p > 0)
                .unwrap_or(default)
        };
        let settings = match kind {
            RemoteKind::Smb => ConnectionSettings::Smb {
                share: text("share"),
                account: match text("account").as_str() {
                    "other" => SmbAccount::Other,
                    _ => SmbAccount::Windows,
                },
                user: text("user"),
                letter: text("letter")
                    .chars()
                    .next()
                    .filter(char::is_ascii_alphabetic)
                    .map(|c| c.to_ascii_uppercase()),
            },
            RemoteKind::Sftp => ConnectionSettings::Sftp {
                host: text("host"),
                port: port(22),
                user: text("user"),
                auth: SftpAuth::from_written(&text("auth")),
                key: text("key"),
            },
            RemoteKind::Ftp => {
                let tls = match text("tls").as_str() {
                    "implicit" => FtpTls::Implicit,
                    "none" => FtpTls::None,
                    _ => FtpTls::Explicit,
                };
                ConnectionSettings::Ftp {
                    host: text("host"),
                    port: o
                        .get("port")
                        .and_then(Value::as_u64)
                        .and_then(|p| u16::try_from(p).ok())
                        .filter(|p| *p > 0),
                    user: text("user"),
                    anonymous: flag("anonymous", false),
                    tls,
                    passive: flag("passive", true),
                    proxy: flag("proxy", false),
                }
            }
            RemoteKind::S3 => ConnectionSettings::S3 {
                service: match text("service").as_str() {
                    "compatible" => S3Service::Compatible,
                    _ => S3Service::Amazon,
                },
                endpoint: text("endpoint"),
                region: text("region"),
                path_style: flag("pathStyle", false),
                bucket: text("bucket"),
                access: match text("access").as_str() {
                    "keys" => S3Access::Keys,
                    _ => S3Access::Profile,
                },
                profile: text("profile"),
                access_key_id: text("accessKeyId"),
            },
        };
        let extra = o
            .iter()
            .filter(|(k, _)| !KNOWN.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Some(Self {
            id,
            name: text("name"),
            group: Some(text("group")).filter(|g| !g.is_empty()),
            start: text("start"),
            remember: flag("remember", true),
            settings,
            bastion: o
                .get("bastion")
                .filter(|b| !b.is_null())
                .map(|b| b.as_str().map_or_else(|| b.to_string(), String::from)),
            trusted_cert: Some(text("trustedCert")).filter(|t| !t.is_empty()),
            probed: o.get("probed").filter(|p| !p.is_null()).cloned(),
            extra,
        })
    }

    /// Writes it for `settings.json`: never a secret.
    pub fn write(&self) -> Value {
        let mut o = Map::new();
        let mut put = |k: &str, v: Value| {
            o.insert(k.to_string(), v);
        };
        put("id", self.id.to_string().into());
        put("name", self.name.clone().into());
        put(
            "kind",
            serde_json::to_value(self.kind()).expect("a kind is text"),
        );
        match &self.settings {
            ConnectionSettings::Smb {
                share,
                account,
                user,
                letter,
            } => {
                put("share", share.clone().into());
                let account = match account {
                    SmbAccount::Windows => "windows",
                    SmbAccount::Other => "other",
                };
                put("account", account.into());
                put("user", user.clone().into());
                put("letter", letter.map(String::from).into());
            }
            ConnectionSettings::Sftp {
                host,
                port,
                user,
                auth,
                key,
            } => {
                put("host", host.clone().into());
                put("port", (*port).into());
                put("user", user.clone().into());
                put("auth", auth.written().into());
                put("key", key.clone().into());
            }
            ConnectionSettings::Ftp {
                host,
                port,
                user,
                anonymous,
                tls,
                passive,
                proxy,
            } => {
                put("host", host.clone().into());
                // (no port written: none in the file nor in the form, the default at use)
                if let Some(port) = port {
                    put("port", (*port).into());
                }
                put("user", user.clone().into());
                put("anonymous", (*anonymous).into());
                let tls = match tls {
                    FtpTls::Explicit => "explicit",
                    FtpTls::Implicit => "implicit",
                    FtpTls::None => "none",
                };
                put("tls", tls.into());
                put("passive", (*passive).into());
                if *proxy {
                    put("proxy", true.into());
                }
            }
            ConnectionSettings::S3 {
                service,
                endpoint,
                region,
                path_style,
                bucket,
                access,
                profile,
                access_key_id,
            } => {
                let service = match service {
                    S3Service::Amazon => "amazon",
                    S3Service::Compatible => "compatible",
                };
                put("service", service.into());
                put("endpoint", endpoint.clone().into());
                put("region", region.clone().into());
                put("pathStyle", (*path_style).into());
                put("bucket", bucket.clone().into());
                let access = match access {
                    S3Access::Profile => "profile",
                    S3Access::Keys => "keys",
                };
                put("access", access.into());
                put("profile", profile.clone().into());
                put("accessKeyId", access_key_id.clone().into());
            }
        }
        put("start", self.start.clone().into());
        if let Some(group) = &self.group {
            put("group", group.clone().into());
        }
        put("remember", self.remember.into());
        if let Some(bastion) = &self.bastion {
            put("bastion", bastion.clone().into());
        }
        if let Some(cert) = &self.trusted_cert {
            put("trustedCert", cert.clone().into());
        }
        if let Some(probed) = &self.probed {
            put("probed", probed.clone());
        }
        for (k, v) in &self.extra {
            put(k, v.clone());
        }
        Value::Object(o)
    }

    /// The refusals of its fields, under each field, word for word from the spec. The name is
    /// the book's to check ([`check_name`]), against the other names.
    pub fn field_errors(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        let host = |host: &str, port: u16, errors: &mut Vec<FieldError>| {
            if host.trim().is_empty() {
                errors.push(FieldError::new(Field::Host, "Indiquez un hôte."));
            }
            if port == 0 {
                errors.push(FieldError::new(Field::Port, PORT));
            }
        };
        match &self.settings {
            ConnectionSettings::Smb { share, .. } => {
                if !is_unc_server_or_share(share) {
                    errors.push(FieldError::new(
                        Field::Share,
                        r"Indiquez \\serveur ou \\serveur\partage.",
                    ));
                }
            }
            ConnectionSettings::Sftp { host: h, port, .. } => host(h, *port, &mut errors),
            ConnectionSettings::Ftp {
                host: h,
                port,
                tls,
                user,
                anonymous,
                ..
            } => {
                host(h, tls.port(*port), &mut errors);
                // (« Anonyme » unticked needs a user: design-ux, PR 13, point a)
                if !anonymous && user.trim().is_empty() {
                    errors.push(FieldError::new(Field::User, crate::messages::USER_NEEDED));
                }
            }
            ConnectionSettings::S3 { .. } => {}
        }
        errors
    }
}

/// « Le port est un nombre de 1 à 65535. »
pub const PORT: &str = "Le port est un nombre de 1 à 65535.";

/// The keys [`Connection::read`] takes; any other is kept in [`Connection::extra`].
const KNOWN: &[&str] = &[
    "id",
    "name",
    "kind",
    "group",
    "start",
    "remember",
    "bastion",
    "trustedCert",
    "probed",
    "share",
    "account",
    "user",
    "letter",
    "host",
    "port",
    "auth",
    "key",
    "anonymous",
    "tls",
    "passive",
    "proxy",
    "service",
    "endpoint",
    "region",
    "pathStyle",
    "bucket",
    "access",
    "profile",
    "accessKeyId",
];

/// `\\serveur` or `\\serveur\partage`, nothing deeper.
fn is_unc_server_or_share(share: &str) -> bool {
    let Some(rest) = share.strip_prefix(r"\\") else {
        return false;
    };
    let parts: Vec<&str> = rest.trim_end_matches('\\').split('\\').collect();
    (1..=2).contains(&parts.len()) && parts.iter().all(|p| !p.trim().is_empty())
}

/// A field of the form, for its refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    /// « Nom ».
    Name,
    /// « Hôte ».
    Host,
    /// « Port ».
    Port,
    /// The user (FTP's, in its address).
    User,
    /// « Partage ».
    Share,
    /// « Groupe ».
    Group,
    /// « Adresse » of a bastion, its host and port in one.
    Address,
}

/// A refusal under a field, the form staying open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldError {
    /// Under which field.
    pub field: Field,
    /// The text, in coral.
    pub text: String,
}

impl FieldError {
    fn new(field: Field, text: &str) -> Self {
        Self {
            field,
            text: text.to_string(),
        }
    }
}

/// The refusals of the name rules (spec, « Adresses, noms et identifiants »).
pub mod name_refusal {
    /// Empty.
    pub const EMPTY: &str = "Indiquez un nom.";
    /// Another connection has it, whatever the case.
    pub const TAKEN: &str = "Ce nom est déjà pris.";
    /// With `/`, `:` or `@`.
    pub const CHARACTERS: &str = "Un nom de connexion ne peut pas contenir / : @";
}

/// `name` as it is kept, its edges' spaces taken off (decision 37), or its refusal. `others`
/// are the names of the other connections.
///
/// # Errors
///
/// The refusal under « Nom ».
pub fn check_name<'a>(
    name: &str,
    others: impl IntoIterator<Item = &'a str>,
) -> Result<String, FieldError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(FieldError::new(Field::Name, name_refusal::EMPTY));
    }
    if name.contains(['/', ':', '@']) {
        return Err(FieldError::new(Field::Name, name_refusal::CHARACTERS));
    }
    let folded = name.to_lowercase();
    if others
        .into_iter()
        .any(|o| o.trim().to_lowercase() == folded)
    {
        return Err(FieldError::new(Field::Name, name_refusal::TAKEN));
    }
    Ok(name.to_string())
}

/// `name` mended to the rules, for an entry written by hand: `fallback` for an empty one,
/// « (2) », « (3) »… when one of `others` has it.
pub(super) fn mended_name<'a>(
    name: &str,
    fallback: String,
    others: impl IntoIterator<Item = &'a str>,
) -> String {
    let others: Vec<&str> = others.into_iter().collect();
    let clean: String = name.trim().replace(['/', ':', '@'], "-");
    let base = if clean.is_empty() { fallback } else { clean };
    std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base} ({n})")))
        .find(|n| check_name(n, others.iter().copied()).is_ok())
        .expect("a free name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_spec_example_reads_and_writes_back() {
        let written = json!({ "id": "c1", "name": "vps-prod", "kind": "sftp",
            "host": "vps-prod.exemple.fr", "port": 22, "user": "deploy", "auth": "key",
            "key": "C:\\Users\\moi\\.ssh\\id_ed25519", "start": "/var/www/site" });
        let c = Connection::read(&written).unwrap();
        assert_eq!(c.id, ConnectionId::Saved(1));
        assert_eq!(
            c.settings,
            ConnectionSettings::Sftp {
                host: "vps-prod.exemple.fr".into(),
                port: 22,
                user: "deploy".into(),
                auth: SftpAuth::Key,
                key: "C:\\Users\\moi\\.ssh\\id_ed25519".into(),
            }
        );
        assert_eq!(c.start, "/var/www/site");
        assert!(c.remember);
        assert_eq!(Connection::read(&c.write()), Some(c));
    }

    #[test]
    fn every_kind_writes_back_what_it_read() {
        for kind in RemoteKind::ALL {
            let mut c = Connection::new(ConnectionId::Saved(4), "x", kind);
            c.group = Some("TRAVAIL".into());
            c.trusted_cert = Some("AB:CD".into());
            c.probed = Some(json!({"ifMatch": true}));
            assert_eq!(Connection::read(&c.write()).as_ref(), Some(&c), "{kind:?}");
        }
    }

    #[test]
    fn fields_of_a_newer_hold_are_kept() {
        let written = json!({"id": "c2", "name": "nas", "kind": "smb", "share": "\\\\nas",
            "future": {"a": 1}, "account": "other", "user": "NAS\\jdupont", "letter": "z"});
        let c = Connection::read(&written).unwrap();
        assert_eq!(c.extra.get("future"), Some(&json!({"a": 1})));
        assert!(matches!(
            c.settings,
            ConnectionSettings::Smb {
                letter: Some('Z'),
                account: SmbAccount::Other,
                ..
            }
        ));
        assert_eq!(c.write()["future"], json!({"a": 1}));
    }

    #[test]
    fn what_is_not_a_connection_is_not_read() {
        for v in [
            json!({"name": "x", "kind": "sftp"}),
            json!({"id": "t1", "name": "x", "kind": "sftp"}),
            json!({"id": "c1", "name": "x", "kind": "webdav"}),
            json!("c1"),
        ] {
            assert_eq!(Connection::read(&v), None, "{v}");
        }
    }

    #[test]
    fn a_bad_port_reads_as_the_default() {
        let c = Connection::read(&json!({"id": "c1", "kind": "ftp", "port": 70000})).unwrap();
        assert!(matches!(
            c.settings,
            ConnectionSettings::Ftp { port: None, .. }
        ));
    }

    #[test]
    fn name_rules_and_their_refusals() {
        let others = ["vps-prod", "NAS"];
        assert_eq!(check_name("  ovh  ", others).unwrap(), "ovh");
        let refused = |n: &str| check_name(n, others).unwrap_err().text;
        assert_eq!(refused("   "), "Indiquez un nom.");
        assert_eq!(refused("VPS-Prod"), "Ce nom est déjà pris.");
        assert_eq!(refused("nas "), "Ce nom est déjà pris.");
        for n in ["a/b", "a:b", "a@b"] {
            assert_eq!(refused(n), "Un nom de connexion ne peut pas contenir / : @");
        }
    }

    #[test]
    fn field_refusals() {
        let sftp = Connection::new(ConnectionId::Saved(1), "x", RemoteKind::Sftp);
        assert_eq!(
            sftp.field_errors(),
            vec![FieldError::new(Field::Host, "Indiquez un hôte.")]
        );
        let ftp = |user: &str, anonymous: bool| {
            let mut c = Connection::new(ConnectionId::Saved(1), "x", RemoteKind::Ftp);
            if let ConnectionSettings::Ftp {
                host,
                user: u,
                anonymous: a,
                ..
            } = &mut c.settings
            {
                *host = "ftp.exemple.fr".into();
                *u = user.into();
                *a = anonymous;
            }
            c.field_errors()
        };
        assert_eq!(
            ftp("", false),
            vec![FieldError::new(Field::User, "Indiquez un utilisateur.")]
        );
        assert_eq!(
            ftp(" ", false),
            vec![FieldError::new(Field::User, "Indiquez un utilisateur.")]
        );
        assert!(ftp("moi", false).is_empty());
        assert!(ftp("", true).is_empty(), "« Anonyme » needs no user");
        let mut smb = Connection::new(ConnectionId::Saved(1), "x", RemoteKind::Smb);
        assert_eq!(
            smb.field_errors()[0].text,
            r"Indiquez \\serveur ou \\serveur\partage."
        );
        for ok in [r"\\nas", r"\\nas\photos", r"\\nas\photos\"] {
            smb.settings = ConnectionSettings::Smb {
                share: ok.into(),
                account: SmbAccount::Windows,
                user: String::new(),
                letter: None,
            };
            assert!(smb.field_errors().is_empty(), "{ok}");
        }
        for bad in [r"\\", r"\\nas\photos\2026", "nas", r"\\\photos"] {
            smb.settings = ConnectionSettings::Smb {
                share: bad.into(),
                account: SmbAccount::Windows,
                user: String::new(),
                letter: None,
            };
            assert_eq!(smb.field_errors().len(), 1, "{bad}");
        }
    }

    #[test]
    fn what_touches_the_session() {
        let a = Connection::new(ConnectionId::Saved(1), "x", RemoteKind::Sftp);
        let mut b = a.clone();
        b.name = "y".into();
        b.group = Some("PERSO".into());
        b.start = "/var".into();
        assert!(!a.session_differs(&b));
        b.settings = ConnectionSettings::Sftp {
            host: "h".into(),
            port: 22,
            user: String::new(),
            auth: SftpAuth::Agent,
            key: String::new(),
        };
        assert!(a.session_differs(&b));
    }

    /// An S3 connection whose endpoint is `endpoint`.
    fn s3_at(endpoint: &str) -> Connection {
        let mut c = Connection::new(ConnectionId::Saved(7), "s3", RemoteKind::S3);
        if let ConnectionSettings::S3 { endpoint: e, .. } = &mut c.settings {
            *e = endpoint.to_string();
        }
        c
    }

    #[test]
    fn ftps_proxy_is_written_only_when_chosen() {
        let mut c = Connection::new(ConnectionId::Saved(1), "x", RemoteKind::Ftp);
        assert!(
            c.write().get("proxy").is_none(),
            "a file of before stays as it was"
        );
        if let ConnectionSettings::Ftp { proxy, .. } = &mut c.settings {
            *proxy = true;
        }
        let written = c.write();
        assert_eq!(written["proxy"], serde_json::json!(true));
        assert_eq!(Connection::read(&written), Some(c));
    }

    #[test]
    fn a_server_too_long_for_windows_is_kept_as_a_fingerprint() {
        let short = s3_at("https://minio.local:9000");
        assert!(short.server().contains("minio.local:9000"), "short: as is");
        let base = format!("https://{}.exemple.fr", "é".repeat(300));
        let (a, b) = (s3_at(&format!("{base}/a")), s3_at(&format!("{base}/b")));
        for c in [&a, &b] {
            let units = c.server().encode_utf16().count();
            assert!(units <= SERVER_MAX, "{units} units");
            assert!(c.server().starts_with("s3://"), "still says what it is");
        }
        assert_ne!(a.server(), b.server(), "two endpoints, two servers");
        assert_eq!(a.server(), s3_at(&format!("{base}/a")).server(), "stable");
    }
}
