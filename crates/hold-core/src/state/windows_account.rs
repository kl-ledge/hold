//! « Mon compte Windows » for an SMB connection (PR 5, the owner's decision A + B): Windows
//! takes one account a server, so a password Windows keeps for the server, or a connection of
//! another program with another account than the session's, is the account Hold connects with
//! too. Paramètres offers to forget that password (A) and says, after « Créer » or « Appliquer »,
//! when Windows stays connected with another account (B). The reads are local: they run under
//! the state's lock.

use std::path::Path;

use super::accounts::address_of;
use super::{Core, Effects};
use crate::messages::{self, Span};
use crate::remote::connection::SmbAccount;
use crate::remote::secret::server_not_forgotten;
use crate::remote::windows::same_account;
use crate::remote::{Connection, ConnectionId, ConnectionSettings};

/// The server of an SMB connection with « Mon compte Windows », as its share writes it (`nas`);
/// `None` for another kind or account.
pub(super) fn windows_server(c: &Connection) -> Option<String> {
    let ConnectionSettings::Smb {
        share,
        account: SmbAccount::Windows,
        ..
    } = &c.settings
    else {
        return None;
    };
    address_of(Path::new(share.trim())).map(|(_, server)| server)
}

impl Core {
    /// Whether Windows keeps a password for the account of `draft`, an SMB share with « Un autre
    /// compte », in the Credential Manager (`CRED_TYPE_DOMAIN_PASSWORD`, spec l.130): known
    /// without reading it. The form shows dots for it, and « Tester » without a password typed
    /// lets Windows use it (design-ux, qitem-20261227234325-9188e86d, m-l).
    pub(super) fn windows_keeps_password(&self, draft: &Connection) -> bool {
        let ConnectionSettings::Smb {
            share,
            account: SmbAccount::Other,
            user,
            ..
        } = &draft.settings
        else {
            return false;
        };
        let Some((_, server)) = address_of(Path::new(share.trim())) else {
            return false;
        };
        let kept = self.env.secrets.server_user(&server).ok().flatten();
        kept.is_some_and(|kept| !user.trim().is_empty() && same_account(&kept, user.trim()))
    }

    /// The account Windows keeps a password for, for the server of `draft`'s share: what the box
    /// « Oublier le mot de passe de nas retenu par Windows » names (PR 5, A). `None` when `draft`
    /// is not SMB with « Mon compte Windows », Windows keeps none, it is the session's account,
    /// or Windows does not answer. Read again when the share changes.
    pub fn connection_server_kept(&self, draft: &Connection) -> Option<String> {
        let server = windows_server(draft)?;
        let kept = self.env.secrets.server_user(&server).ok().flatten()?;
        let session = self.env.windows.session_account();
        (!session.is_some_and(|s| same_account(&s, &kept))).then_some(kept)
    }

    /// The box ticked at « Créer » or « Appliquer », once the connection is saved: Windows
    /// forgets the password it keeps for `server`, then Hold's accesses to that server close, as
    /// for « Fermer cet accès et réessayer »: the tabs on it go back to a local folder, after that
    /// server's copies are over (spec l.133). Windows refusing: the alert line says so, and the
    /// connection stays saved.
    pub fn connection_forget_server(&mut self, server: &str) -> Effects {
        let mut fx = Effects::default();
        let server = server.trim();
        if let Err(e) = self.env.secrets.forget_server(server) {
            self.alert_line(&server_not_forgotten(server, &e), &mut fx);
            return fx;
        }
        let key = server.to_lowercase();
        // (Hold's own list: Windows may not list Hold's connections without a drive letter)
        if !self.env.windows.hold_has(&key) {
            return fx;
        }
        if self.copies_on_server(&key) > 0 {
            if !self.accounts.servers_closing.contains(&key) {
                self.accounts.servers_closing.push(key);
            }
            return fx;
        }
        self.close_server_access(&key, &mut fx);
        fx
    }

    /// Hold's accesses to `server` (in lower case) close: the tabs on it go back to a local
    /// folder, and the engine closes them.
    fn close_server_access(&mut self, server: &str, fx: &mut Effects) {
        self.leave_server(server, None, fx);
        fx.close_servers.push(server.to_string());
        self.follow_preview(fx);
    }

    /// The servers whose copies are over close Hold's accesses, as the box asked.
    pub(super) fn close_servers_when_free(&mut self, fx: &mut Effects) {
        let (free, busy): (Vec<_>, Vec<_>) = std::mem::take(&mut self.accounts.servers_closing)
            .into_iter()
            .partition(|s| self.copies_on_server(s) == 0);
        self.accounts.servers_closing = busy;
        for server in free {
            self.close_server_access(&server, fx);
        }
    }

    /// The line after « Créer » (`created`) or « Appliquer » of the connection `id` (PR 5, B):
    /// SMB with « Mon compte Windows » while Windows has a connection to its server that is not
    /// Hold's, with another account than the session's. « Appliqué. Windows reste connecté à nas
    /// avec NAS\jdupont par le lecteur Z: : Hold utilisera ce compte tant que cet accès est
    /// ouvert. » `None` otherwise, or when Windows does not say the session's account: the form
    /// keeps its own line. In pieces: the server, the account and the letter in Geist Mono.
    pub fn connection_windows_line(&self, id: ConnectionId, created: bool) -> Option<Vec<Span>> {
        let server = windows_server(self.connection(id)?)?;
        let session = self.env.windows.session_account()?;
        let others: Vec<_> = (self.env.windows.uses_of(&server).into_iter())
            .filter(|u| !u.hold && !same_account(&u.user, &session))
            .collect();
        let one = (others.iter().find(|u| u.letter.is_some())).or_else(|| others.first())?;
        Some(messages::windows_stays(
            created, &server, &one.user, one.letter,
        ))
    }
}
