//! What a remote source answers when Hold connects to it, without any real kind (PR 2c): the
//! step a connection is at, and why it did not open. The engine's `RemoteSource` gives
//! these; the state turns them into the connection states of the spec (« États »), whose
//! texts are here.

use serde::{Deserialize, Serialize};

use super::{Connection, ConnectionSettings, Hop, SecretSlot};
use crate::messages::Alert;

/// Why a connection did not open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Refusal {
    /// Nothing answered within [`CONNECT_SECONDS`] (« injoignable »).
    Unreachable,
    /// The host's name is not known (« Nom d'hôte introuvable »).
    NameNotFound,
    /// The connection's key file is not on the disk (« Clé introuvable »): the server is
    /// not at fault, so not said as its refusal.
    KeyNotFound {
        /// The key file looked for (`C:\Users\moi\.ssh\id_ed25519`).
        path: String,
    },
    /// The server answered no, in its words (« refusée »): an account locked… Never a secret.
    Refused {
        /// The server's answer.
        why: String,
    },
    /// It needs a secret Hold does not have, or the one it had did not do: the person is
    /// asked for it (« Se connecter à vps-prod »).
    NeedsSecret {
        /// What did not do, as the kind words it (« La clé id_ed25519 n'a pas suffi. »).
        tried: Option<String>,
    },
    /// The secret typed was refused (« Mot de passe refusé par vps-prod. »): asked again.
    SecretRefused,
    /// The access key id of the connection is not known to the service (S3's
    /// `InvalidAccessKeyId`): « Clé d'accès refusée par s3-compat : vérifiez-la dans la
    /// connexion. » Nothing is asked: the id is in the connection, not a secret.
    AccessKeyRefused,
    /// The account signs in, but may not open the start (S3's `HeadBucket` of the fixed
    /// bucket refused, without a code): « Accès refusé : s3://s3-compat/photos-famille ».
    AccessDenied {
        /// The path on the session that was refused (`/photos-famille`).
        path: String,
    },
    /// The service refused the key of an AWS profile (S3's `SignatureDoesNotMatch` or
    /// `InvalidAccessKeyId` with « Profil AWS »): « Clé du profil default refusée par s3-compat :
    /// vérifiez-la dans C:\Users\moi\.aws\credentials. » Nothing is asked: the key is in
    /// the AWS files, not in Hold.
    ProfileKeyRefused {
        /// The profile (`default`), in Geist.
        profile: String,
        /// The file Hold read the profile from, in Geist Mono; empty when not known.
        file: String,
        /// Whether the key is written in that file; else the profile gets it elsewhere (SSO,
        /// `credential_process`) and `file` is the config that says how.
        key_in_file: bool,
    },
    /// A server Hold has never met (« Première connexion à vps-prod »): its key is shown,
    /// and trusting it adds it where `ssh` keeps them.
    UnknownHost {
        /// `vps-prod.exemple.fr:22 (203.0.113.10)`.
        host: String,
        /// `ED25519 SHA256:k3J0…`, as `ssh` writes it.
        key: String,
        /// The file trusting it adds it to (`C:\Users\moi\.ssh\known_hosts`).
        known_hosts: String,
    },
    /// The server no longer shows the key that was trusted (« L'empreinte de vps-prod a
    /// changé »): Hold did not connect.
    KeyChanged {
        /// The key trusted.
        known: String,
        /// The key received.
        received: String,
    },
    /// The server's TLS certificate is refused (« Le certificat de … n'est pas valide »):
    /// Hold did not connect, and trusting it notes its fingerprint in the connection.
    Certificate(Box<super::certificate::BadCertificate>),
    /// The program that carries this kind is not installed (hold-s3.exe, beside hold.exe):
    /// nothing was started.
    ComponentMissing,
    /// The program that carries this kind is there, but did not start or answer.
    ComponentSilent,
    /// An explicit FTPS connection whose server does not take `AUTH TLS` (« Ce serveur ne
    /// propose pas le chiffrement. »): never sent in the clear instead (decision 10).
    NoEncryption,
    /// An FTPS connection, explicit or implicit, whose server encrypts its control connection
    /// but refuses `PBSZ` or `PROT P` (« Ce serveur chiffre la connexion, mais refuse de
    /// chiffrer les fichiers »): the files are never sent in the clear instead (decision 10).
    FilesNotEncrypted,
    /// The bastion, not the server behind it, said `refusal`: the server was not tried.
    AtBastion {
        /// The bastion's name.
        name: String,
        /// `bastion.exemple.fr:22`.
        address: String,
        /// What it answered, or what it asks for.
        refusal: Box<Refusal>,
    },
    /// The bastion does not let through to the server.
    BastionForbids {
        /// The bastion's name.
        name: String,
        /// `srv-interne.exemple.lan:22`.
        to: String,
    },
    /// The bastion does not reach the server.
    BastionCannotReach {
        /// The bastion's name.
        name: String,
        /// `srv-interne.exemple.lan:22`.
        to: String,
    },
    /// The PC's HTTP proxy, asked for a tunnel to the server, did not give it.
    AtProxy {
        /// `proxy.exemple.lan:3128`, never its account; empty when there is none.
        proxy: String,
        /// `ftp.exemple.fr:21`.
        to: String,
        /// Why.
        fault: ProxyFault,
    },
    /// An active FTP connection through a bastion or a proxy: the server cannot reach the PC.
    PassiveOnly,
    /// `~/.ssh/config` asks for a chain of bastions: Hold follows one.
    ManyBastions,
    /// The connection's bastion is not in the saved list: nothing was tried.
    BastionGone,
    /// The `ProxyJump` of `~/.ssh/config` does not read, or names what Hold will not hand to
    /// `ssh`: nothing was tried.
    ProxyJumpUnread,
    /// The `ProxyCommand` of `~/.ssh/config` does not read, or asks what Hold does not do:
    /// nothing was tried.
    ProxyCommandUnread,
    /// The program of the `ProxyCommand` did not start: it is not there.
    ProxyCommandMissing {
        /// Its file name (`connect.exe`): never its arguments.
        program: String,
    },
    /// The program of the `ProxyCommand` ended before the server said anything.
    ProxyCommandEnded {
        /// Its file name (`connect.exe`): never its arguments.
        program: String,
    },
}

/// Why a proxy gave no tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProxyFault {
    /// The PC names no HTTP proxy.
    Missing,
    /// It does not answer.
    Silent,
    /// It wants an account, or not the one of its address.
    Account,
    /// It does not let through to that host or that port.
    Forbids,
    /// It does not reach the server; some say it of a port they do not let through.
    CannotReach,
}

/// The words for [`Refusal::PassiveOnly`].
pub const PASSIVE_ONLY: &str = "Avec un bastion ou un proxy, seul le mode passif est possible.";

/// « Ce serveur ne propose pas le chiffrement. » (spec, « Certificats TLS »).
pub const NO_ENCRYPTION: &str = "Ce serveur ne propose pas le chiffrement.";

/// The words for [`Refusal::FilesNotEncrypted`] (the owner's, qitem-20261228070005-f25bb10f).
pub const FILES_NOT_ENCRYPTED: &str = "Ce serveur chiffre la connexion, mais refuse de chiffrer les fichiers : Hold ne s'est pas connecté.";

/// What the dates a server lists are worth, for a comparison by date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Dates {
    /// The files' own, to the second or finer.
    #[default]
    Exact,
    /// The files' own, to the minute or coarser (FTP without `MLSD`).
    Minute,
    /// When each was sent (S3): the file's own is read one file at a time.
    Apart,
}

/// How a session that was open is now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Health {
    /// It answers.
    #[default]
    Open,
    /// It answers slowly (« lente »): nothing for [`SLOW_SECONDS`].
    Slow,
    /// It no longer answers: Hold tries again, [`LOST_TRIES`] times (« perdue »).
    Lost {
        /// The tries made, 0 to [`LOST_TRIES`]: at [`LOST_TRIES`], Hold no longer tries on
        /// its own and only « Reconnecter » is left.
        tries: u8,
    },
}

/// How many times Hold tries a lost session again before giving up (spec).
pub const LOST_TRIES: u8 = 3;

/// The wait before each try of a lost session, in seconds (spec: 2 s, 5 s, 15 s).
pub const RETRY_SECONDS: [u64; LOST_TRIES as usize] = [2, 5, 15];

/// The time a connection has to open, in seconds (spec, « Délais », as rustyfiles).
pub const CONNECT_SECONDS: u64 = 15;

/// The time without an answer after which a server « répond lentement », in seconds.
pub const SLOW_SECONDS: u64 = 3;

/// The state of a connection's session, as the snapshot gives it to the view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SessionState {
    /// Connecting, at `step` (« Résolution du nom », « Authentification par la clé
    /// id_ed25519 »…, as the kind words it); `None` before the first step.
    Connecting {
        /// The step reached.
        step: Option<String>,
    },
    /// Open: it answers.
    Open,
    /// Open, and slow.
    Slow,
    /// Lost: Hold tries again; at [`LOST_TRIES`] tries, only « Reconnecter » is left.
    Lost {
        /// The tries made.
        tries: u8,
    },
}

impl SessionState {
    /// The state of an open session that is `health`.
    pub fn of(health: Health) -> Self {
        match health {
            Health::Open => Self::Open,
            Health::Slow => Self::Slow,
            Health::Lost { tries } => Self::Lost {
                tries: tries.min(LOST_TRIES),
            },
        }
    }

    /// Whether a folder can be listed through it now.
    pub fn lists(&self) -> bool {
        matches!(self, Self::Open | Self::Slow)
    }
}

impl Connection {
    /// The host as the person typed it (`vps-prod.exemple.fr`), for the refusals' texts: the
    /// server of a share, the endpoint of a compatible S3 service, « Amazon S3 ».
    pub fn host(&self) -> String {
        match &self.settings {
            ConnectionSettings::Smb { share, .. } => {
                let server = share.trim_start_matches('\\');
                server.split('\\').next().unwrap_or(server).to_string()
            }
            ConnectionSettings::Sftp { host, .. } | ConnectionSettings::Ftp { host, .. } => {
                host.clone()
            }
            ConnectionSettings::S3 { endpoint, .. } if !endpoint.is_empty() => endpoint.clone(),
            ConnectionSettings::S3 { .. } => "Amazon S3".to_string(),
        }
    }

    /// Who signs in where, as the connection window shows it while it connects:
    /// `deploy@vps-prod.exemple.fr:22`; the share for SMB, the host for S3.
    pub fn target(&self) -> String {
        match &self.settings {
            ConnectionSettings::Smb { share, .. } => share.clone(),
            ConnectionSettings::Sftp { port, .. } => format!("{}:{port}", self.user_at()),
            ConnectionSettings::Ftp { port, tls, .. } => {
                format!("{}:{}", self.user_at(), tls.port(*port))
            }
            ConnectionSettings::S3 { .. } => self.host(),
        }
    }

    /// `deploy@vps-prod.exemple.fr`; the host alone without a user.
    pub fn user_at(&self) -> String {
        let user = match &self.settings {
            ConnectionSettings::Sftp { user, .. } | ConnectionSettings::Ftp { user, .. } => {
                user.as_str()
            }
            _ => "",
        };
        if user.is_empty() {
            self.host()
        } else {
            format!("{user}@{}", self.host())
        }
    }

    /// Its line in the drives' window, under its name, in Geist Mono: `deploy@vps-prod.exemple.fr`,
    /// `photos-famille · eu-west-3`, `\\nas\photos · NAS\jdupont` (spec, « Lecteurs et
    /// connexions »). Never a secret.
    pub fn address_line(&self) -> String {
        let joined = |parts: [&str; 2]| {
            let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
            parts.join(" · ")
        };
        match &self.settings {
            ConnectionSettings::Smb {
                share,
                account,
                user,
                ..
            } => match account {
                super::connection::SmbAccount::Other => joined([share, user]),
                super::connection::SmbAccount::Windows => share.clone(),
            },
            ConnectionSettings::Sftp { .. } | ConnectionSettings::Ftp { .. } => self.user_at(),
            ConnectionSettings::S3 { bucket, region, .. } => {
                let line = joined([bucket, region]);
                if line.is_empty() { self.host() } else { line }
            }
        }
    }

    /// The key a passphrase opens (`id_ed25519`, the file's name), or S3's access key id.
    pub fn key_name(&self) -> String {
        match &self.settings {
            ConnectionSettings::Sftp { key, .. } => file_name(key),
            ConnectionSettings::S3 { access_key_id, .. } => access_key_id.clone(),
            _ => self.user_at(),
        }
    }

    /// The secret its session signs in with, kept in the store when the person asked; `None`
    /// when it takes none (SSH agent, AWS profile, anonymous FTP) or Windows keeps it (SMB).
    pub fn secret_slot(&self) -> Option<super::SecretSlot> {
        use super::SecretSlot;
        use super::connection::{S3Access, SftpAuth};
        match &self.settings {
            ConnectionSettings::Smb { .. } => None,
            ConnectionSettings::Sftp { auth, .. } => match auth {
                SftpAuth::Agent => None,
                SftpAuth::Key => Some(SecretSlot::Passphrase),
                SftpAuth::Password => Some(SecretSlot::Password),
            },
            ConnectionSettings::Ftp { anonymous, .. } => {
                (!anonymous).then_some(SecretSlot::Password)
            }
            ConnectionSettings::S3 { access, .. } => match access {
                S3Access::Profile => None,
                S3Access::Keys => Some(SecretSlot::SecretKey),
            },
        }
    }
}

/// The name of the key file `key` (`id_ed25519`).
fn file_name(key: &str) -> String {
    key.rsplit(['\\', '/']).next().unwrap_or(key).to_string()
}

/// « Connexion à vps-prod… »: the title of a connection under way.
pub fn connecting_title(name: &str) -> String {
    format!("Connexion à {name}…")
}

/// The alert line of a lost session (spec, « Connexion perdue »): « La connexion à vps-prod
/// est perdue. Nouvel essai dans 5 s. », then, the tries spent, « La connexion à vps-prod est
/// perdue. » alone, with « Reconnecter ».
pub fn lost_line(name: &str, tries: u8) -> String {
    let lost = format!("La connexion à {name} est perdue.");
    match RETRY_SECONDS.get(usize::from(tries)) {
        Some(wait) => format!("{lost} Nouvel essai dans {wait} s."),
        None => lost,
    }
}

/// « · vps-prod répond lentement », after the listing's count (spec, « Lenteur »).
pub fn slow_note(name: &str) -> String {
    format!(" · {name} répond lentement")
}

/// The alert line of a connection that did not open, the host in Geist Mono; the tab stays
/// where it was (spec, « Hôte injoignable, nom introuvable »). `None` for what a window asks
/// (a secret, a key to trust).
pub fn refusal_alert(refusal: &Refusal, connection: &Connection) -> Option<Alert> {
    // (a form with no name yet: its host, as « Tester »'s other lines say it; recette 5.16)
    let name = if connection.name.trim().is_empty() {
        connection.host()
    } else {
        connection.name.clone()
    };
    let alert = |before: &str, subject: String, after: String| Alert {
        before: before.to_string(),
        subject,
        after,
    };
    Some(match refusal {
        Refusal::Unreachable => alert(
            "",
            connection.host(),
            format!(" ne répond pas (délai de {CONNECT_SECONDS} s dépassé)."),
        ),
        Refusal::NameNotFound => alert(
            "Nom d'hôte introuvable : ",
            connection.host(),
            String::new(),
        ),
        Refusal::KeyNotFound { path } => alert("Clé introuvable : ", path.clone(), String::new()),
        Refusal::Refused { why } => {
            alert("", name.clone(), format!(" a refusé la connexion : {why}"))
        }
        // (the name in Geist, not Geist Mono: no subject; design-ux, 2026-12-28)
        Refusal::AccessKeyRefused => {
            alert(&access_key_refused(&name), String::new(), String::new())
        }
        Refusal::ProfileKeyRefused {
            profile,
            file,
            key_in_file,
        } => {
            let refused = format!("Clé du profil {profile} refusée par {name}");
            match (file.is_empty(), key_in_file) {
                (true, _) => alert(&format!("{refused}."), String::new(), String::new()),
                (false, true) => alert(
                    &format!("{refused} : vérifiez-la dans "),
                    file.clone(),
                    ".".into(),
                ),
                (false, false) => alert(
                    &format!("{refused} : vérifiez le profil {profile} dans "),
                    file.clone(),
                    ".".into(),
                ),
            }
        }
        Refusal::AccessDenied { path } => alert(
            "Accès refusé : ",
            super::Address::named(connection.kind(), &name, path).to_string(),
            String::new(),
        ),
        // (v0.9.12: a missing component is a fault, said as a silent one)
        Refusal::ComponentMissing if !super::component::CHOSEN_AT_INSTALL => {
            alert(super::component::S3_SILENT, String::new(), String::new())
        }
        Refusal::ComponentMissing => {
            alert(super::component::S3_MISSING, String::new(), String::new())
        }
        Refusal::ComponentSilent => {
            alert(super::component::S3_SILENT, String::new(), String::new())
        }
        Refusal::NoEncryption => alert(NO_ENCRYPTION, String::new(), String::new()),
        Refusal::FilesNotEncrypted => alert(FILES_NOT_ENCRYPTED, String::new(), String::new()),
        // (which of the two refused: the bastion is named; what a window asks, and what only
        // the server can say, go on to the server's words)
        Refusal::AtBastion {
            name: bastion,
            address,
            refusal,
        } => match bastion_alert(bastion, address, refusal) {
            Some(mut said) => {
                if matches!(**refusal, Refusal::Unreachable) {
                    (said.after).push_str(&format!(" Le serveur {name} n'a pas été essayé."));
                }
                said
            }
            None => return refusal_alert(refusal, connection),
        },
        Refusal::BastionForbids { name: bastion, to } => alert(
            &format!("Le bastion {bastion} n'autorise pas le passage vers "),
            to.clone(),
            ".".into(),
        ),
        Refusal::BastionCannotReach { name: bastion, to } => alert(
            &format!("Le bastion {bastion} n'arrive pas à joindre "),
            to.clone(),
            ".".into(),
        ),
        Refusal::AtProxy { proxy, to, fault } => {
            let (before, after) = match fault {
                ProxyFault::Missing => {
                    let none = "Aucun proxy HTTP n'est réglé sur ce PC (HTTPS_PROXY).";
                    return Some(alert(none, String::new(), String::new()));
                }
                ProxyFault::Silent => {
                    return Some(alert("Le proxy ", proxy.clone(), " ne répond pas.".into()));
                }
                ProxyFault::Account => {
                    let after = " demande un compte, ou refuse celui de HTTPS_PROXY.";
                    return Some(alert("Le proxy ", proxy.clone(), after.into()));
                }
                ProxyFault::Forbids => ("n'autorise pas le passage vers", "."),
                ProxyFault::CannotReach => ("n'arrive pas à joindre", "."),
            };
            alert(
                &format!("Le proxy {proxy} {before} "),
                to.clone(),
                after.into(),
            )
        }
        Refusal::PassiveOnly => alert(PASSIVE_ONLY, String::new(), String::new()),
        Refusal::ManyBastions => alert(&many_bastions(&name), String::new(), String::new()),
        Refusal::ProxyJumpUnread => alert(&proxy_jump_unread(&name), String::new(), String::new()),
        Refusal::ProxyCommandUnread => {
            alert(&proxy_command_unread(&name), String::new(), String::new())
        }
        Refusal::ProxyCommandMissing { program } => alert(
            &format!("Le programme {}.", program_missing(program)),
            String::new(),
            String::new(),
        ),
        Refusal::ProxyCommandEnded { program } => alert(
            &format!("Le programme {}.", program_ended(program)),
            String::new(),
            String::new(),
        ),
        Refusal::BastionGone => alert(
            &format!(
                "Le bastion de {name} n'existe plus : choisissez-en un autre dans la connexion."
            ),
            String::new(),
            String::new(),
        ),
        Refusal::NeedsSecret { .. }
        | Refusal::SecretRefused
        | Refusal::UnknownHost { .. }
        | Refusal::KeyChanged { .. }
        | Refusal::Certificate(_) => return None,
    })
}

/// What the bastion `name`, at `address` (`bastion.exemple.fr:22`), said when it did not let
/// in; `None` for what a window asks, and what only a server says.
fn bastion_alert(name: &str, address: &str, refusal: &Refusal) -> Option<Alert> {
    let alert = |before: String, subject: &str, after: &str| Alert {
        before,
        subject: subject.to_string(),
        after: after.to_string(),
    };
    Some(match refusal {
        Refusal::Unreachable => alert(format!("Le bastion {name} ("), address, ") ne répond pas."),
        Refusal::NameNotFound => {
            let host = address.rsplit_once(':').map_or(address, |(host, _)| host);
            alert(
                "Nom d'hôte du bastion introuvable : ".into(),
                host.trim_matches(['[', ']']),
                ".",
            )
        }
        Refusal::Refused { why } => alert(
            format!("Le bastion {name} a refusé la connexion : {why}"),
            "",
            "",
        ),
        Refusal::KeyNotFound { path } => {
            alert(format!("Clé du bastion {name} introuvable : "), path, "")
        }
        Refusal::ProxyCommandUnread => alert(proxy_command_unread(name), "", ""),
        Refusal::ProxyCommandMissing { program } => {
            alert(not_reached(name, &program_missing(program)), "", "")
        }
        Refusal::ProxyCommandEnded { program } => {
            alert(not_reached(name, &program_ended(program)), "", "")
        }
        _ => return None,
    })
}

/// What « Tester » says of the bastion `name`, at `address`, that did not do: the words of a
/// connection through it, without the server. What the test asks for has none.
pub fn bastion_tried(name: &str, address: &str, refusal: &Refusal) -> Alert {
    let plain = |before: String| Alert {
        before,
        subject: String::new(),
        after: String::new(),
    };
    match refusal {
        Refusal::ManyBastions => plain(many_bastions(name)),
        Refusal::ProxyJumpUnread => plain(proxy_jump_unread(name)),
        Refusal::KeyChanged { .. } => plain(tried_at_bastion(name, refusal, true)),
        // (nothing else is expected of a bastion: said all the same)
        _ => bastion_alert(name, address, refusal)
            .unwrap_or_else(|| plain(format!("Le bastion {name} a refusé la connexion."))),
    }
}

/// What a bastion or a proxy said no with to one of an open session's connections: it names them
/// and the server, never the connection.
pub fn way_refused(refusal: &Refusal) -> String {
    let alert = match refusal {
        Refusal::AtBastion {
            name,
            address,
            refusal,
        } => Some(bastion_tried(name, address, refusal)),
        refusal => {
            let any = Connection::new(super::ConnectionId::Typed(0), "", super::RemoteKind::Ftp);
            refusal_alert(refusal, &any)
        }
    };
    alert.map(|alert| alert.text()).unwrap_or_default()
}

fn many_bastions(name: &str) -> String {
    format!("~/.ssh/config fait passer {name} par plusieurs bastions : Hold n'en suit qu'un.")
}

fn proxy_jump_unread(name: &str) -> String {
    format!("Le ProxyJump de {name} dans ~/.ssh/config n'est pas lisible.")
}

fn proxy_command_unread(name: &str) -> String {
    format!("Le ProxyCommand de {name} dans ~/.ssh/config n'est pas lisible.")
}

fn program_missing(program: &str) -> String {
    format!("{program}, demandé par ~/.ssh/config, est introuvable")
}

fn program_ended(program: &str) -> String {
    format!("{program}, demandé par ~/.ssh/config, s'est arrêté avant la connexion")
}

fn not_reached(bastion: &str, why: &str) -> String {
    format!("Le bastion {bastion} n'a pas été joint : le programme {why}.")
}

/// What the person is asked for a secret (« Se connecter à vps-prod »): what did not do, then
/// whose secret, in Geist Mono. « La clé id_ed25519 n'a pas suffi. Mot de passe de
/// deploy@vps-prod.exemple.fr : »; « Phrase de passe de id_ed25519 : ».
pub fn secret_prompt(connection: &Connection, slot: SecretSlot, tried: Option<&str>) -> Alert {
    let (what, subject) = match slot {
        SecretSlot::Password => ("Mot de passe de ", connection.user_at()),
        SecretSlot::Passphrase => ("Phrase de passe de ", connection.key_name()),
        SecretSlot::SecretKey => ("Clé secrète de ", connection.key_name()),
    };
    prompt(what, subject, tried)
}

/// [`secret_prompt`] for a bastion: its own user and address, or its own key. « Mot de passe de
/// alice@bastion.exemple.fr : »; « Phrase de passe de id_bastion : ».
pub fn bastion_prompt(hop: &Hop, slot: SecretSlot, tried: Option<&str>) -> Alert {
    match slot {
        SecretSlot::Passphrase => prompt("Phrase de passe de ", file_name(&hop.key), tried),
        _ => prompt("Mot de passe de ", hop.user_at(), tried),
    }
}

fn prompt(what: &str, subject: String, tried: Option<&str>) -> Alert {
    let before = match tried {
        Some(tried) => format!("{tried} {what}"),
        None => what.to_string(),
    };
    Alert {
        before,
        subject,
        after: " :".to_string(),
    }
}

/// « Mot de passe refusé par vps-prod. », in coral under the field.
pub fn secret_refused(name: &str, slot: SecretSlot) -> String {
    let refused = match slot {
        SecretSlot::Password => "Mot de passe refusé",
        SecretSlot::Passphrase => "Phrase de passe refusée",
        SecretSlot::SecretKey => "Clé secrète refusée",
    };
    format!("{refused} par {name}.")
}

/// « Clé d'accès refusée par s3-compat : vérifiez-la dans la connexion. », an S3 access key id
/// the service does not know, in the alert line and in « Tester » (design-ux, 2026-12-28).
pub fn access_key_refused(name: &str) -> String {
    format!("Clé d'accès refusée par {name} : vérifiez-la dans la connexion.")
}

/// « Retenir le mot de passe dans le Gestionnaire d'identification de Windows ».
pub fn remember_label(slot: SecretSlot) -> String {
    let what = match slot {
        SecretSlot::Password => "le mot de passe",
        SecretSlot::Passphrase => "la phrase de passe",
        SecretSlot::SecretKey => "la clé secrète",
    };
    format!("Retenir {what} dans le Gestionnaire d'identification de Windows")
}

/// « Se connecter à vps-prod ».
pub fn secret_title(name: &str) -> String {
    format!("Se connecter à {name}")
}

/// « Se connecter au bastion Bastion prod ».
pub fn bastion_secret_title(name: &str) -> String {
    format!("Se connecter au bastion {name}")
}

/// « Mot de passe refusé par le bastion Bastion prod. »
pub fn bastion_secret_refused(name: &str, slot: SecretSlot) -> String {
    secret_refused(&format!("le bastion {name}"), slot)
}

/// « Première connexion à vps-prod ».
pub fn host_new_title(name: &str) -> String {
    format!("Première connexion à {name}")
}

/// « Première connexion au bastion Bastion prod ».
pub fn bastion_new_title(name: &str) -> String {
    format!("Première connexion au bastion {name}")
}

/// The text of « Première connexion ».
pub const HOST_NEW_TEXT: &str = "Hold ne connaît pas encore ce serveur. Vérifiez que son empreinte est bien celle que donne son administrateur :";

/// « Faire confiance l'ajoute à C:\Users\moi\.ssh\known_hosts, comme le fait ssh. », the
/// file in Geist Mono.
pub fn host_new_note(known_hosts: &str) -> Alert {
    Alert {
        before: "Faire confiance l'ajoute à ".to_string(),
        subject: known_hosts.to_string(),
        after: ", comme le fait ssh.".to_string(),
    }
}

/// « L'empreinte de vps-prod a changé ».
pub fn key_changed_title(name: &str) -> String {
    format!("L'empreinte de {name} a changé")
}

/// « L'empreinte du bastion Bastion prod a changé ».
pub fn bastion_changed_title(name: &str) -> String {
    format!("L'empreinte du bastion {name} a changé")
}

/// The text of « L'empreinte a changé ».
pub const KEY_CHANGED_TEXT: &str = "Le serveur ne présente plus la clé que vous aviez acceptée. C'est normal s'il a été réinstallé ; sinon quelqu'un se fait peut-être passer pour lui. Hold ne s'est pas connecté.";

/// The advice under the keys of « L'empreinte a changé ».
pub const KEY_CHANGED_ADVICE: &str =
    "Remplacez l'empreinte seulement si l'administrateur du serveur vous a confirmé ce changement.";

/// « Reconnecter », the button of a lost session.
pub const RECONNECT: &str = "Reconnecter";

/// « Garder vps-prod.exemple.fr comme connexion », the button of an address typed without a
/// connection, once it has opened (decision 16).
pub fn keep_label(host: &str) -> String {
    format!("Garder {host} comme connexion")
}

/// « Se déconnecter de vps-prod », the title of `Ctrl Maj F`'s question while copies go on.
pub fn leave_title(name: &str) -> String {
    format!("Se déconnecter de {name}")
}

/// « 2 copies avec vps-prod sont en cours. »
pub fn leave_text(name: &str, copies: usize) -> String {
    if copies == 1 {
        format!("1 copie avec {name} est en cours.")
    } else {
        format!("{copies} copies avec {name} sont en cours.")
    }
}

/// « Tester », in the form of a connection.
pub const TRY: &str = "Tester";

/// « Bastion joint, connexion acceptée. », what « Tester » says of a bastion that let in.
pub const BASTION_REACHED: &str = "Bastion joint, connexion acceptée.";

/// « Connexion au bastion Bastion prod… », while the secret typed in its test is tried.
pub fn bastion_connecting(name: &str) -> String {
    format!("Connexion au bastion {name}…")
}

/// Under the secret's field in a bastion's test, which has no box of its own; `form_keeps`: its
/// form has « Retenir » for this secret.
pub fn bastion_test_note(slot: SecretSlot, form_keeps: bool) -> String {
    let (it, object) = match slot {
        SecretSlot::Password => ("Il", "le"),
        SecretSlot::Passphrase | SecretSlot::SecretKey => ("Elle", "la"),
    };
    let serves = format!("{it} sert à ce test.");
    match form_keeps {
        true => format!(
            "{serves} Hold {object} retient si vous enregistrez le bastion avec « Retenir » coché."
        ),
        false => serves,
    }
}

/// « Test… », while it tries.
pub const TRYING: &str = "Test…";

/// « Connexion réussie en 0,4 s. », what « Tester » says once it has listed the start folder.
pub fn tried_ok(secs: f64) -> String {
    format!("Connexion réussie en {} s.", tenths(secs))
}

/// « Connexion réussie par Bastion prod, en 0,4 s. »
pub fn tried_ok_by(bastion: &str, secs: f64) -> String {
    format!("Connexion réussie par {bastion}, en {} s.", tenths(secs))
}

fn tenths(secs: f64) -> String {
    format!("{secs:.1}").replace('.', ",")
}

/// « Connexion réussie : 3 buckets visibles. »: « Tester » on an S3 account without a bucket
/// (spec, the form's « Tester », its short form; design-ux, 2026-12-28).
pub fn tried_buckets(count: u64) -> String {
    match count {
        0 | 1 => format!("Connexion réussie : {count} bucket visible."),
        n => format!("Connexion réussie : {n} buckets visibles."),
    }
}

/// « Mot de passe demandé par vps-prod : indiquez-le ci-dessus pour tester. », when « Tester »
/// had no secret to give and the form has the field for it (a password, an S3 secret key);
/// « Phrase de passe demandée par vps-prod. » when it has not (a key's passphrase, an agent).
pub fn secret_asked(name: &str, slot: SecretSlot, in_form: bool) -> String {
    let (asked, it) = match slot {
        SecretSlot::Password => ("Mot de passe demandé", "le"),
        SecretSlot::Passphrase => ("Phrase de passe demandée", "la"),
        SecretSlot::SecretKey => ("Clé secrète demandée", "la"),
    };
    if in_form {
        format!("{asked} par {name} : indiquez-{it} ci-dessus pour tester.")
    } else {
        format!("{asked} par {name}.")
    }
}

/// « Première connexion à vps-prod : ouvrez-la dans le volet pour vérifier son empreinte. »,
/// when « Tester » meets a server whose key is not known yet: it trusts nothing itself. A
/// connection not `saved` yet is to be created first ([`open_it`]).
pub fn tried_host_new(name: &str, saved: bool) -> String {
    let open = open_it(saved);
    format!("Première connexion à {name} : {open} pour vérifier son empreinte.")
}

/// « ouvrez-la dans le volet », after « créez-la » for a connection not `saved` yet:
/// « Ouvrir dans le volet » is greyed until « Créer ».
fn open_it(saved: bool) -> &'static str {
    if saved {
        "ouvrez-la dans le volet"
    } else {
        "créez-la, puis ouvrez-la dans le volet"
    }
}

/// What « Tester » says of a question the bastion `name` asks (`asked`, what
/// [`refusal_alert`] has no line for): it asks nothing itself.
pub fn tried_at_bastion(name: &str, asked: &Refusal, saved: bool) -> String {
    let open = open_it(saved);
    match asked {
        Refusal::UnknownHost { .. } => {
            format!("Première connexion au bastion {name} : {open} pour vérifier son empreinte.")
        }
        Refusal::KeyChanged { .. } => {
            format!("L'empreinte du bastion {name} a changé : Hold ne s'est pas connecté.")
        }
        _ => format!("Le bastion {name} demande à s'authentifier : {open}."),
    }
}

/// « L'empreinte de vps-prod a changé : Hold ne s'est pas connecté. »
pub fn tried_key_changed(name: &str) -> String {
    format!("L'empreinte de {name} a changé : Hold ne s'est pas connecté.")
}

/// « Première connexion à hebergeur-perso : ouvrez-la dans le volet pour vérifier son
/// certificat. », when « Tester » meets a certificate Windows refuses and none was trusted for
/// the connection (design-ux, acceptance 1.7); not `saved` yet, as [`tried_host_new`].
pub fn tried_cert_new(name: &str, saved: bool) -> String {
    let open = open_it(saved);
    format!("Première connexion à {name} : {open} pour vérifier son certificat.")
}

/// « Le certificat de hebergeur-perso a changé : Hold ne s'est pas connecté. », when the
/// connection trusted another certificate (design-ux, acceptance 1.7).
pub fn tried_cert_changed(name: &str) -> String {
    format!("Le certificat de {name} a changé : Hold ne s'est pas connecté.")
}

/// « Réessayer », the button of a connection that did not open.
pub const RETRY: &str = "Réessayer";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{ConnectionId, RemoteKind};

    fn vps() -> Connection {
        let mut c = Connection::new(ConnectionId::Saved(1), "vps-prod", RemoteKind::Sftp);
        if let ConnectionSettings::Sftp { host, user, .. } = &mut c.settings {
            *host = "vps-prod.exemple.fr".into();
            *user = "deploy".into();
        }
        c
    }

    #[test]
    fn the_states_say_the_spec_s_words() {
        assert_eq!(connecting_title("vps-prod"), "Connexion à vps-prod…");
        assert_eq!(
            lost_line("vps-prod", 1),
            "La connexion à vps-prod est perdue. Nouvel essai dans 5 s."
        );
        assert_eq!(
            lost_line("vps-prod", 0),
            "La connexion à vps-prod est perdue. Nouvel essai dans 2 s."
        );
        assert_eq!(
            lost_line("vps-prod", LOST_TRIES),
            "La connexion à vps-prod est perdue."
        );
        assert_eq!(slow_note("vps-prod"), " · vps-prod répond lentement");
        assert_eq!(
            refusal_alert(&Refusal::Unreachable, &vps()).unwrap().text(),
            "vps-prod.exemple.fr ne répond pas (délai de 15 s dépassé)."
        );
        assert_eq!(
            refusal_alert(&Refusal::NameNotFound, &vps())
                .unwrap()
                .text(),
            "Nom d'hôte introuvable : vps-prod.exemple.fr"
        );
        // Texts of design-ux, 2026-12-26 (decision 80): the key file, never the server's
        // refusal; the server's refusals without the name twice.
        let missing = refusal_alert(
            &Refusal::KeyNotFound {
                path: r"C:\Users\moi\.ssh\id_ed25519".into(),
            },
            &vps(),
        )
        .unwrap();
        assert_eq!(missing.subject, r"C:\Users\moi\.ssh\id_ed25519");
        assert_eq!(
            missing.text(),
            r"Clé introuvable : C:\Users\moi\.ssh\id_ed25519"
        );
        assert_eq!(
            refusal_alert(
                &Refusal::Refused {
                    why: "la clé id_ed25519 n'a pas suffi.".into()
                },
                &vps()
            )
            .unwrap()
            .text(),
            "vps-prod a refusé la connexion : la clé id_ed25519 n'a pas suffi."
        );
        assert_eq!(refusal_alert(&Refusal::SecretRefused, &vps()), None);
        // the spec's sentence alone: Hold refuses, not the server
        assert_eq!(
            refusal_alert(&Refusal::NoEncryption, &vps())
                .unwrap()
                .text(),
            "Ce serveur ne propose pas le chiffrement."
        );
        // `AUTH TLS` taken, the files' encryption refused: what it is, not « ne propose pas »
        assert_eq!(
            refusal_alert(&Refusal::FilesNotEncrypted, &vps())
                .unwrap()
                .text(),
            "Ce serveur chiffre la connexion, mais refuse de chiffrer les fichiers : Hold ne s'est pas connecté."
        );
    }

    #[test]
    fn a_bastions_test_never_ends_without_a_word() {
        for refusal in [Refusal::ComponentSilent, Refusal::NoEncryption] {
            let said = bastion_tried("Bastion prod", "bastion.exemple.fr:22", &refusal);
            assert_eq!(
                said.text(),
                "Le bastion Bastion prod a refusé la connexion."
            );
        }
    }

    #[test]
    fn a_proxy_that_gives_no_tunnel_is_named_with_what_it_refused() {
        let mut c = Connection::new(
            crate::remote::ConnectionId::Saved(1),
            "x",
            crate::remote::RemoteKind::Ftp,
        );
        c.name = "ovh-perso".into();
        let said = |fault| {
            let refusal = Refusal::AtProxy {
                proxy: "proxy.exemple.lan:3128".into(),
                to: "ftp.exemple.fr:50012".into(),
                fault,
            };
            refusal_alert(&refusal, &c).unwrap().text()
        };
        assert_eq!(
            said(ProxyFault::Forbids),
            "Le proxy proxy.exemple.lan:3128 n'autorise pas le passage vers ftp.exemple.fr:50012."
        );
        assert_eq!(
            said(ProxyFault::CannotReach),
            "Le proxy proxy.exemple.lan:3128 n'arrive pas à joindre ftp.exemple.fr:50012."
        );
        assert_eq!(
            said(ProxyFault::Silent),
            "Le proxy proxy.exemple.lan:3128 ne répond pas."
        );
        assert_eq!(
            said(ProxyFault::Missing),
            "Aucun proxy HTTP n'est réglé sur ce PC (HTTPS_PROXY)."
        );
        assert_eq!(
            refusal_alert(&Refusal::PassiveOnly, &c).unwrap().text(),
            PASSIVE_ONLY
        );
    }

    #[test]
    fn bastion_refusals_say_who() {
        let mut c = vps();
        c.name = "srv-interne".into();
        let said = |r: &Refusal| {
            let a = refusal_alert(r, &c).unwrap();
            (a.text(), a.subject)
        };
        let at = |refusal| Refusal::AtBastion {
            name: "Bastion prod".into(),
            address: "bastion.exemple.fr:22".into(),
            refusal: Box::new(refusal),
        };
        let to = || "srv-interne.exemple.lan:22".to_string();
        let name = || "Bastion prod".to_string();
        assert_eq!(
            said(&at(Refusal::Unreachable)),
            (
                "Le bastion Bastion prod (bastion.exemple.fr:22) ne répond pas. Le serveur srv-interne n'a pas été essayé.".into(),
                "bastion.exemple.fr:22".into()
            )
        );
        assert_eq!(
            said(&at(Refusal::NameNotFound)),
            (
                "Nom d'hôte du bastion introuvable : bastion.exemple.fr.".into(),
                "bastion.exemple.fr".into()
            )
        );
        assert_eq!(
            said(&at(Refusal::Refused {
                why: "compte verrouillé".into()
            }))
            .0,
            "Le bastion Bastion prod a refusé la connexion : compte verrouillé"
        );
        assert_eq!(
            said(&Refusal::BastionForbids {
                name: name(),
                to: to()
            }),
            (
                "Le bastion Bastion prod n'autorise pas le passage vers srv-interne.exemple.lan:22."
                    .into(),
                to()
            )
        );
        assert_eq!(
            said(&Refusal::BastionCannotReach {
                name: name(),
                to: to()
            }),
            (
                "Le bastion Bastion prod n'arrive pas à joindre srv-interne.exemple.lan:22.".into(),
                to()
            )
        );
        assert_eq!(
            said(&Refusal::ManyBastions).0,
            "~/.ssh/config fait passer srv-interne par plusieurs bastions : Hold n'en suit qu'un."
        );
        assert_eq!(
            said(&Refusal::BastionGone).0,
            "Le bastion de srv-interne n'existe plus : choisissez-en un autre dans la connexion."
        );
        assert_eq!(
            said(&at(Refusal::KeyNotFound {
                path: r"C:\Users\Alice\.ssh\id_bastion".into()
            }))
            .0,
            r"Clé du bastion Bastion prod introuvable : C:\Users\Alice\.ssh\id_bastion"
        );
        assert_eq!(
            said(&Refusal::ProxyJumpUnread).0,
            "Le ProxyJump de srv-interne dans ~/.ssh/config n'est pas lisible."
        );
        // the program of a ProxyCommand, for the server then for the bastion
        let program = || "connect.exe".to_string();
        for (refusal, server, bastion) in [
            (
                Refusal::ProxyCommandUnread,
                "Le ProxyCommand de srv-interne dans ~/.ssh/config n'est pas lisible.",
                "Le ProxyCommand de Bastion prod dans ~/.ssh/config n'est pas lisible.",
            ),
            (
                Refusal::ProxyCommandMissing { program: program() },
                "Le programme connect.exe, demandé par ~/.ssh/config, est introuvable.",
                "Le bastion Bastion prod n'a pas été joint : le programme connect.exe, demandé par ~/.ssh/config, est introuvable.",
            ),
            (
                Refusal::ProxyCommandEnded { program: program() },
                "Le programme connect.exe, demandé par ~/.ssh/config, s'est arrêté avant la connexion.",
                "Le bastion Bastion prod n'a pas été joint : le programme connect.exe, demandé par ~/.ssh/config, s'est arrêté avant la connexion.",
            ),
        ] {
            assert_eq!(said(&refusal).0, server);
            assert_eq!(said(&at(refusal.clone())).0, bastion);
            assert_eq!(bastion_tried("Bastion prod", "", &refusal).text(), bastion);
        }
        // what a window asks, of the bastion as of the server
        for asked in [
            Refusal::NeedsSecret { tried: None },
            Refusal::SecretRefused,
            Refusal::UnknownHost {
                host: "bastion.exemple.fr:22".into(),
                key: "ED25519 SHA256:x".into(),
                known_hosts: String::new(),
            },
            Refusal::KeyChanged {
                known: "a".into(),
                received: "b".into(),
            },
        ] {
            assert_eq!(refusal_alert(&at(asked), &c), None);
        }
        // « Tester » asks nothing, and never says a key changed for another question
        assert_eq!(
            tried_at_bastion("Bastion prod", &Refusal::NeedsSecret { tried: None }, true),
            "Le bastion Bastion prod demande à s'authentifier : ouvrez-la dans le volet."
        );
        assert_eq!(
            tried_at_bastion("Bastion prod", &Refusal::SecretRefused, false),
            "Le bastion Bastion prod demande à s'authentifier : créez-la, puis ouvrez-la dans le volet."
        );
        let unknown = Refusal::UnknownHost {
            host: String::new(),
            key: String::new(),
            known_hosts: String::new(),
        };
        assert_eq!(
            tried_at_bastion("Bastion prod", &unknown, true),
            "Première connexion au bastion Bastion prod : ouvrez-la dans le volet pour vérifier son empreinte."
        );
        let changed = Refusal::KeyChanged {
            known: String::new(),
            received: String::new(),
        };
        assert_eq!(
            tried_at_bastion("Bastion prod", &changed, true),
            "L'empreinte du bastion Bastion prod a changé : Hold ne s'est pas connecté."
        );
    }

    /// The S3 key refused at connection, texts of design-ux (2026-12-28): the name in Geist
    /// (no subject), the bucket's address in Geist Mono.
    #[test]
    fn an_s3_key_or_bucket_refused_says_which() {
        let mut c = Connection::new(ConnectionId::Saved(2), "s3-compat", RemoteKind::S3);
        if let ConnectionSettings::S3 { bucket, .. } = &mut c.settings {
            *bucket = "photos-famille".into();
        }
        let key = refusal_alert(&Refusal::AccessKeyRefused, &c).unwrap();
        assert_eq!(
            key.text(),
            "Clé d'accès refusée par s3-compat : vérifiez-la dans la connexion."
        );
        assert_eq!(key.subject, "", "the name in the text's font");
        let denied = refusal_alert(
            &Refusal::AccessDenied {
                path: "/photos-famille".into(),
            },
            &c,
        )
        .unwrap();
        assert_eq!(
            denied.text(),
            "Accès refusé : s3://s3-compat/photos-famille"
        );
        assert_eq!(denied.subject, "s3://s3-compat/photos-famille");
        // an AWS profile's key: the profile in Geist, the file read in Geist Mono
        let profile = |file: &str, key_in_file| Refusal::ProfileKeyRefused {
            profile: "default".into(),
            file: file.into(),
            key_in_file,
        };
        let kept = refusal_alert(&profile(r"C:\Users\Alice\.aws\credentials", true), &c).unwrap();
        assert_eq!(
            kept.text(),
            r"Clé du profil default refusée par s3-compat : vérifiez-la dans C:\Users\Alice\.aws\credentials."
        );
        assert_eq!(kept.subject, r"C:\Users\Alice\.aws\credentials");
        let elsewhere = refusal_alert(&profile(r"C:\Users\Alice\.aws\config", false), &c).unwrap();
        assert_eq!(
            elsewhere.text(),
            r"Clé du profil default refusée par s3-compat : vérifiez le profil default dans C:\Users\Alice\.aws\config."
        );
        assert_eq!(elsewhere.subject, r"C:\Users\Alice\.aws\config");
        // a wrong secret key is asked again, by the window: no alert line
        assert_eq!(refusal_alert(&Refusal::SecretRefused, &c), None);
        assert_eq!(
            secret_refused("s3-compat", SecretSlot::SecretKey),
            "Clé secrète refusée par s3-compat."
        );
    }

    #[test]
    fn the_questions_say_the_mockup_s_words() {
        let mut c = vps();
        let prompt = secret_prompt(
            &c,
            SecretSlot::Password,
            Some("La clé id_ed25519 n'a pas suffi."),
        );
        assert_eq!(
            prompt.text(),
            "La clé id_ed25519 n'a pas suffi. Mot de passe de deploy@vps-prod.exemple.fr :"
        );
        assert_eq!(prompt.subject, "deploy@vps-prod.exemple.fr");
        if let ConnectionSettings::Sftp { key, .. } = &mut c.settings {
            *key = r"C:\Users\moi\.ssh\id_ed25519".into();
        }
        assert_eq!(
            secret_prompt(&c, SecretSlot::Passphrase, None).text(),
            "Phrase de passe de id_ed25519 :"
        );
        assert_eq!(
            secret_refused("vps-prod", SecretSlot::Password),
            "Mot de passe refusé par vps-prod."
        );
        assert_eq!(
            remember_label(SecretSlot::Password),
            "Retenir le mot de passe dans le Gestionnaire d'identification de Windows"
        );
        assert_eq!(c.target(), "deploy@vps-prod.exemple.fr:22");
        assert_eq!(
            host_new_note(r"C:\Users\moi\.ssh\known_hosts").text(),
            r"Faire confiance l'ajoute à C:\Users\moi\.ssh\known_hosts, comme le fait ssh."
        );
    }

    #[test]
    fn a_lost_session_never_counts_more_than_its_tries() {
        assert_eq!(
            SessionState::of(Health::Lost { tries: 9 }),
            SessionState::Lost { tries: LOST_TRIES }
        );
        assert!(SessionState::of(Health::Slow).lists());
        assert!(!SessionState::Connecting { step: None }.lists());
    }

    #[test]
    fn the_secret_a_session_signs_in_with() {
        use crate::remote::SecretSlot;
        use crate::remote::connection::SftpAuth;
        let mut c = vps();
        assert_eq!(c.secret_slot(), None, "agent by default");
        if let ConnectionSettings::Sftp { auth, .. } = &mut c.settings {
            *auth = SftpAuth::Password;
        }
        assert_eq!(c.secret_slot(), Some(SecretSlot::Password));
        let smb = Connection::new(ConnectionId::Saved(2), "nas", RemoteKind::Smb);
        assert_eq!(smb.secret_slot(), None);
        let s3 = Connection::new(ConnectionId::Saved(3), "aws", RemoteKind::S3);
        assert_eq!(s3.host(), "Amazon S3");
    }
}
