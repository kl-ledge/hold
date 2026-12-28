//! A pane on a remote source (sources distantes, PR 4; spec, « Le volet sur une source
//! distante »): its chip, its path line, what stands at the right of it, the end of its
//! summary, its tab's title and its address.

use std::path::Path;

use crate::ops::Work;
use crate::remote::connection::{ConnectionSettings, FtpTls};
use crate::remote::{Address, ConnectionId, RemoteKind, RemoteLocation, SessionState};

use super::Core;

/// What a remote folder shows where a local one shows its drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RemotePane {
    /// The chip: the connection's name, `vps-prod`.
    pub name: String,
    /// The path line, root first: (`vps-prod`, `<sftp c1>/`), (`var`, `<sftp c1>/var`)…
    pub crumbs: Vec<(String, String)>,
    /// At the right of the path line, in the place of the free space: `sftp`, `ftps`, `ftp`,
    /// `s3 · eu-west-3`; `sftp · hors ligne` while the connection is lost.
    pub side: String,
    /// What follows the summary, after ` · `: `sur vps-prod`, `bucket s3`, `hors ligne`.
    pub tail: String,
    /// The tab's title: the folder's name, or the connection's at its root.
    pub title: String,
    /// The address, for the title bar and the command line: `sftp://vps-prod/var/www/site`.
    pub address: String,
}

impl Core {
    /// The pane on folder `dir`, if it is a remote one (`<sftp c1>/var/www`); `None` for any
    /// other, SMB included (its UNC paths keep the lot 1 pane).
    pub(crate) fn remote_pane(&self, dir: &Path) -> Option<RemotePane> {
        let at = RemoteLocation::from_path(dir)?;
        let connection = self.any_connection(at.connection);
        // (a connection removed while its tab was open: its identifier, until the tab leaves)
        let name = connection.map_or_else(|| at.connection.to_string(), |c| c.name.clone());
        let lost = matches!(
            self.session_state(at.connection),
            Some(SessionState::Lost { .. })
        );
        let names: Vec<&str> = at.path.split('/').filter(|s| !s.is_empty()).collect();
        let place = |path: String| {
            RemoteLocation { path, ..at.clone() }
                .to_path()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let mut crumbs = vec![(name.clone(), place("/".to_string()))];
        crumbs.extend(names.iter().enumerate().map(|(i, n)| {
            (
                (*n).to_string(),
                place(format!("/{}", names[..=i].join("/"))),
            )
        }));
        let settings = connection.map(|c| &c.settings);
        let scheme = self.scheme_of(at.kind, at.connection);
        let side = match settings {
            _ if lost => format!("{scheme} · hors ligne"),
            Some(ConnectionSettings::S3 { region, .. }) if !region.trim().is_empty() => {
                format!("{scheme} · {}", region.trim())
            }
            _ => scheme.to_string(),
        };
        let tail = match at.kind {
            _ if lost => "hors ligne".to_string(),
            RemoteKind::S3 => "bucket s3".to_string(),
            _ => format!("sur {name}"),
        };
        Some(RemotePane {
            title: names
                .last()
                .map_or_else(|| name.clone(), |n| (*n).to_string()),
            address: match connection {
                // (a connection of a day as it was typed, with its user and a port not the
                // default one, as the Copy window's field and the cards write it; design-ux (a))
                Some(c) if matches!(at.connection, ConnectionId::Typed(_)) => {
                    super::ops::day_address(c, &at.path).to_string()
                }
                // (`ftps://` for an FTP connection over TLS, as the right side and the copy
                // cards say)
                _ => Address {
                    tls: scheme == "ftps",
                    ..Address::named(at.kind, &name, &at.path)
                }
                .to_string(),
            },
            name,
            crumbs,
            side,
            tail,
        })
    }
}

impl Core {
    /// `text` with each remote path written as its address, for the person: `3 dossiers →
    /// <sftp c1>/var/www/site` is `3 dossiers → sftp://vps-prod/var/www/site` (spec, « Copier
    /// entre local et distant »). The state keeps the paths; only what is shown changes.
    pub(crate) fn with_addresses(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find('<') {
            out.push_str(&rest[..at]);
            let tail = &rest[at..];
            let head = tail[1..].split_once('>').and_then(|(head, _)| {
                let (scheme, id) = head.split_once(' ')?;
                let (kind, false) = RemoteKind::from_scheme(scheme)? else {
                    return None;
                };
                let id = ConnectionId::parse(id)?;
                Some((head.len() + 2, kind, id))
            });
            match head {
                Some((len, kind, id)) => {
                    match self.any_connection(id) {
                        // (a connection of a day as it was typed: its user and port with its
                        // host, never `t1`; design-ux, spec l.52)
                        Some(c) if matches!(id, ConnectionId::Typed(_)) => {
                            let server = super::ops::day_address(c, "").to_string();
                            out.push_str(server.trim_end_matches('/'));
                        }
                        c => {
                            let name = c.map_or_else(|| id.to_string(), |c| c.name.clone());
                            out.push_str(&format!("{}://{name}", self.scheme_of(kind, id)));
                        }
                    }
                    rest = &tail[len..];
                }
                None => {
                    out.push('<');
                    rest = &tail[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// The scheme an address shows: `ftps` for an FTP connection over TLS, else the kind's.
    fn scheme_of(&self, kind: RemoteKind, id: ConnectionId) -> &'static str {
        match (kind, self.any_connection(id).map(|c| &c.settings)) {
            (RemoteKind::Ftp, Some(ConnectionSettings::Ftp { tls, .. }))
                if *tls != FtpTls::None =>
            {
                "ftps"
            }
            (kind, _) => kind.scheme().unwrap_or_default(),
        }
    }

    /// The connection a copy receives from, for the head of its card's detail (`depuis
    /// aws-perso`); `None` when its sources are not remote.
    pub(crate) fn received_from(&self, work: &Work) -> Option<String> {
        let source = match work {
            Work::Transfer { sources, .. } => sources.first().map(|s| s.path.as_path()),
            _ => None,
        }?;
        let at = RemoteLocation::from_path(source)?;
        Some(
            self.book
                .find(at.connection)
                .map_or_else(|| at.connection.to_string(), |c| c.name.clone()),
        )
    }

    /// Under « Si un fichier existe », when the Copy or Move window's destination is on a
    /// server, what « Remplacer » does there (spec, « Garanties et cas limites »):
    /// - SFTP or FTP whose rename refuses a name taken (l.313): `Sur vps-prod, l'ancien fichier
    ///   est gardé à côté sous un nom caché ; vous pourrez le supprimer ensuite.`
    /// - SFTP or FTP whose rename overwrites, or not known yet (l.311, the prudent line):
    ///   `Sur vps-prod, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être
    ///   écrasé.`
    /// - S3 (l.202): `Sur aws-perso, un fichier remplacé ne va pas à la corbeille : il est
    ///   perdu.` A bucket that keeps the versions would say nothing (l.303), but whether it does
    ///   is not known here: the prudent line.
    ///
    /// The server by its connection's name, a connection of a day by its host.
    pub(crate) fn replaced_is_lost(
        &self,
        field: Option<&crate::ops::view::FieldView>,
    ) -> Option<String> {
        // (the field as the window reads it: an address, or a server's path as Hold writes it)
        let at = self.dest_location(&field?.value, false)?.ok()?;
        let name = self
            .any_connection(at.connection)
            .map_or_else(|| at.connection.to_string(), |c| c.name.clone());
        Some(match at.kind {
            RemoteKind::Sftp | RemoteKind::Ftp => match self.renames_safely(at.connection) {
                Some(true) => format!(
                    "Sur {name}, l'ancien fichier est gardé à côté sous un nom caché ; vous pourrez le supprimer ensuite."
                ),
                _ => format!(
                    "Sur {name}, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé."
                ),
            },
            RemoteKind::S3 | RemoteKind::Smb => {
                format!("Sur {name}, un fichier remplacé ne va pas à la corbeille : il est perdu.")
            }
        })
    }
}
