//! An address typed in a pane (Ctrl L, the path line, `cd`) without a connection (sources
//! distantes, PR 2c, decision 165): `sftp://deploy@vps-prod.exemple.fr/var/www` opens at
//! once, as a connection of a day (`t1`), in memory until Hold closes, never in
//! `settings.json`. Once its session has opened, it offers once « Garder vps-prod.exemple.fr
//! comme connexion » (decision 16), which gives Paramètres › Connexions its « Nouvelle
//! connexion » filled in; never for SMB (decision 15), whose UNC path, history and favourites
//! do.
//!
//! Only an address of an offered kind ([`crate::remote::OFFERED_KINDS`]) is one.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::Core;
use crate::messages::Alert;
use crate::remote::book::Resolved;
use crate::remote::{Connection, ConnectionId, RemoteKind, RemoteLocation};

/// The connections of a day.
#[derive(Debug, Default)]
pub(crate) struct Typed {
    list: Vec<Connection>,
    /// The last `t<n>` given: never given again until Hold closes.
    last: u32,
    /// Those whose « Garder … comme connexion » was offered: once.
    offered: BTreeSet<ConnectionId>,
}

/// Where a typed address goes.
#[derive(Debug)]
pub(super) enum Typing {
    /// To this folder: of a saved connection, or of a connection of a day.
    To(PathBuf),
    /// Refused, with its alert line (« aws-perso est limitée au bucket photos-famille. »).
    Refused(Alert),
    /// Several saved connections of that host, port and user: the person chooses among them,
    /// in a list the view brings (PR 9); the tab stays where it is.
    Choose,
}

impl Typed {
    /// The connection of a day with the same settings as `probe` (the same server typed
    /// again), if there is one.
    pub(super) fn like(&self, probe: &Connection) -> Option<&Connection> {
        self.list.iter().find(|c| c.settings == probe.settings)
    }
}

impl Core {
    /// The connection `id`, saved or of a day.
    pub(crate) fn any_connection(&self, id: ConnectionId) -> Option<&Connection> {
        (self.book.find(id)).or_else(|| self.typed.list.iter().find(|c| c.id == id))
    }

    /// Where `text`, typed in a pane, goes; `None` when it is no address of an offered kind,
    /// read as a path as before. The same server typed again is the same connection of a day.
    pub(super) fn typed_address(&mut self, text: &str) -> Option<Typing> {
        let resolved = match self.book.resolve(text.trim(), self.env.offered)? {
            Ok(r) => r,
            Err(text) => return Some(Typing::Refused(plain(&text))),
        };
        let at = match resolved {
            Resolved::Saved(at) => at,
            Resolved::Candidates(_) => return Some(Typing::Choose),
            Resolved::Typed(address) => {
                let probe = Connection::typed(ConnectionId::Typed(0), &address);
                let id = match (self.typed.list.iter()).find(|c| c.settings == probe.settings) {
                    Some(c) => c.id,
                    None => {
                        self.typed.last += 1;
                        let id = ConnectionId::Typed(self.typed.last);
                        self.typed.list.push(Connection::typed(id, &address));
                        id
                    }
                };
                // S3: the path starts with its bucket (`RemoteLocation::path`)
                let path = match address.kind {
                    RemoteKind::S3 => match address.path.as_str() {
                        "/" => format!("/{}", address.authority.host),
                        p => format!("/{}{p}", address.authority.host),
                    },
                    _ => address.path.clone(),
                };
                RemoteLocation {
                    kind: address.kind,
                    connection: id,
                    path,
                }
            }
        };
        let Some(dir) = at.to_path() else {
            // (SMB has no such path: its UNC paths are read as paths)
            return None;
        };
        Some(Typing::To(dir))
    }

    /// Whether the session of `id`, just open, offers « Garder … comme connexion »: a
    /// connection of a day of SFTP, FTP or S3, the first time.
    pub(super) fn offers_keep(&mut self, id: ConnectionId) -> bool {
        let Some(c) = self.typed.list.iter().find(|c| c.id == id) else {
            return false;
        };
        c.kind() != RemoteKind::Smb && self.typed.offered.insert(id)
    }

    /// « Garder … comme connexion »: « Nouvelle connexion » filled in with what the address
    /// of the day `id` said, its name proposed after its host, to create in Paramètres ›
    /// Connexions (the type's choice skipped: it is known). `None` when it offers nothing.
    pub fn remote_keep(&mut self, id: ConnectionId) -> Option<Connection> {
        if !self.take_keep(id) {
            return None;
        }
        self.typed.list.iter().find(|c| c.id == id).cloned()
    }

    /// The offer to keep `id` closed without keeping it: it does not come back.
    pub fn remote_keep_dismiss(&mut self, id: ConnectionId) {
        self.take_keep(id);
    }
}

fn plain(text: &str) -> Alert {
    Alert {
        before: text.to_string(),
        subject: String::new(),
        after: String::new(),
    }
}
