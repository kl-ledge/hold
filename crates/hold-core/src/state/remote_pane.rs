//! A pane on a remote source (sources distantes, PR 4; spec, « Le volet sur une source
//! distante »): its chip, its path line, what stands at the right of it, the end of its
//! summary, its tab's title and its address.

use std::path::Path;

use crate::remote::connection::{ConnectionSettings, FtpTls};
use crate::remote::{Address, RemoteKind, RemoteLocation, SessionState};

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
        let connection = self.book.find(at.connection);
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
        let scheme = match (at.kind, settings) {
            (RemoteKind::Ftp, Some(ConnectionSettings::Ftp { tls, .. }))
                if *tls != FtpTls::None =>
            {
                "ftps"
            }
            (kind, _) => kind.scheme().unwrap_or_default(),
        };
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
            address: Address::named(at.kind, &name, &at.path).to_string(),
            name,
            crumbs,
            side,
            tail,
        })
    }
}
