//! The saved remote connections' intents (sources distantes, PR 2b): create, apply,
//! duplicate, delete, move and group, as Paramètres › Connexions and the drives' window send
//! them. The book ([`crate::remote::Book`]) is read with the settings and written with them;
//! a secret goes to the store of [`Env`](super::Env) only, never to the settings or the
//! snapshot.
//!
//! Inert while no kind is offered ([`crate::remote::OFFERED_KINDS`]): no view sends these
//! yet, and a book written by hand only shows in [`Snapshot::connections`](crate::snapshot::Snapshot::connections).

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::remote::book::{self, BookError};
use crate::remote::{Connection, ConnectionId, RemoteKind, Secret, SecretSlot};

/// Paramètres › Connexions is there (plan, PR 5): until then the drives' window has neither
/// « Nouvelle connexion… » nor « Gérer les connexions… », and F4 there does nothing.
pub const CONNECTIONS_SETTINGS: bool = false;

/// A saved connection, as the drives' window and Paramètres list it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionView {
    /// Its identifier (`c1`).
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: RemoteKind,
    /// Its group; `None`, among those without one.
    pub group: Option<String>,
    /// Its line under the name in the drives' window ([`Connection::address_line`]).
    pub address: String,
}

/// The saved connections, in the order they are shown (decision 38), and the groups.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsView {
    /// Those without a group first, then each group in its order.
    pub list: Vec<ConnectionView>,
    /// The groups, in their order, empty ones included.
    pub groups: Vec<String>,
    /// The sessions open or opening, saved connections and connections of a day alike
    /// (PR 2c): what the tabs on them show. Never a secret.
    pub sessions: Vec<super::SessionView>,
    /// « Tester » in the form, and its line (PR 2c).
    pub trial: Option<super::TrialView>,
}

impl Core {
    /// The saved connections for the snapshot.
    pub(crate) fn connections_view(&self) -> ConnectionsView {
        ConnectionsView {
            list: (self.book.displayed().into_iter())
                .map(|c| ConnectionView {
                    id: c.id,
                    name: c.name.clone(),
                    kind: c.kind(),
                    group: c.group.clone(),
                    address: c.address_line(),
                })
                .collect(),
            groups: self.book.groups().to_vec(),
            sessions: self.sessions_view(),
            trial: self.trial_view(),
        }
    }

    /// The connection `id` as saved, for its form.
    pub fn connection(&self, id: ConnectionId) -> Option<&Connection> {
        self.book.find(id)
    }

    /// « Créer »: saves `draft` as a new connection, and keeps `secret` for it when the person
    /// ticked « Retenir ». Windows refusing to keep it does not block: the alert line says so.
    ///
    /// # Errors
    ///
    /// The refusals under the fields.
    pub fn connection_create(
        &mut self,
        draft: Connection,
        secret: Option<(SecretSlot, Secret)>,
    ) -> Result<(ConnectionId, Effects), BookError> {
        let id = self.book.create(draft)?;
        let mut fx = Effects::default();
        if let Some((slot, secret)) = secret {
            self.remember_secret(id, slot, &secret, &mut fx);
        }
        Ok((id, fx))
    }

    /// Keeps `secret`, typed in the form with « Retenir » ticked, for connection `id` (« Créer »
    /// or « Appliquer »): for an SMB connection with « Un autre compte », as Windows' password of
    /// its user for the server (decision 17); for the others, at its `Hold/<id>/…` target.
    /// Nothing for an empty secret, an SMB connection with « Mon compte Windows » or without a
    /// user, or a connection removed. Windows refusing does not block: the alert line says so.
    pub fn connection_remember(&mut self, id: ConnectionId, secret: Secret) -> Effects {
        let mut fx = Effects::default();
        let Some(c) = self.book.find(id).filter(|_| !secret.is_empty()) else {
            return fx;
        };
        if matches!(c.settings, crate::remote::ConnectionSettings::Smb { .. }) {
            let Some((server, user)) = book::smb_account(c).filter(|(_, u)| !u.is_empty()) else {
                return fx;
            };
            let (server, user) = (server.to_string(), user.to_string());
            let secrets = self.env.secrets.clone();
            if let Err(e) = secrets.keep_server(&server, &user, &secret) {
                let line = crate::remote::secret::server_not_kept(&server, &e);
                self.alert_line(&line, &mut fx);
            }
            return fx;
        }
        if let Some(slot) = c.secret_slot() {
            self.remember_secret(id, slot, &secret, &mut fx);
        }
        fx
    }

    /// « Appliquer » on connection `id`: its name and group change everywhere at once; an open
    /// session keeps its old settings until it is disconnected. Returns the result line
    /// (« Appliqué. »…).
    ///
    /// # Errors
    ///
    /// The refusals under the fields; [`BookError::Unknown`] for a connection removed meanwhile.
    pub fn connection_apply(
        &mut self,
        id: ConnectionId,
        draft: Connection,
    ) -> Result<String, BookError> {
        let touched = self.book.apply(id, draft)?;
        let open = self.session_takes_names(id);
        Ok(book::applied_line(touched && open, self.copies_on(id)))
    }

    /// « Dupliquer »: the copy, named « (2) », right after it; its secret is not copied.
    ///
    /// # Errors
    ///
    /// [`BookError::Unknown`].
    pub fn connection_duplicate(&mut self, id: ConnectionId) -> Result<ConnectionId, BookError> {
        self.book.duplicate(id)
    }

    /// The question before removing `id` (decision 42): the tabs open on it, the copies under
    /// way, the secrets it keeps. `None` for a connection removed meanwhile.
    pub fn connection_delete_question(&self, id: ConnectionId) -> Option<String> {
        let c = self.book.find(id)?;
        let kept = self.kept_slots(c);
        let tabs = self.tabs_on(id).len();
        Some(book::delete_question(
            &c.name,
            tabs,
            self.copies_on(id),
            &kept,
        ))
    }

    /// The box of the question before removing `id`, unticked: « Oublier aussi le mot de passe
    /// de nas retenu par Windows » for an SMB connection with « Un autre compte », whose password
    /// is Windows' own for the server (decision 17); `None` for any other connection.
    pub fn connection_delete_forget(&self, id: ConnectionId) -> Option<String> {
        let server = smb_server(self.book.find(id)?)?;
        // (another connection to that server still uses it: no box, review-qa PR 3)
        let shared = (self.book.connections().iter())
            .filter(|c| c.id != id)
            .filter_map(smb_server)
            .any(|s| s.eq_ignore_ascii_case(&server));
        if shared {
            return None;
        }
        Some(format!(
            "Oublier aussi le mot de passe de {server} retenu par Windows"
        ))
    }

    /// « Supprimer », once the question is answered: the connection goes, its secrets are
    /// forgotten, its identifier is never given again; each tab on it goes back to the last
    /// local folder of its history. `forget`, the box of
    /// [`connection_delete_forget`](Self::connection_delete_forget) ticked, also has Windows
    /// forget the SMB server's password. A secret Windows did not forget gives
    /// the alert line, and the connection is removed all the same (decision 44).
    ///
    /// # Errors
    ///
    /// [`BookError::Unknown`].
    pub fn connection_delete(
        &mut self,
        id: ConnectionId,
        forget: bool,
    ) -> Result<Effects, BookError> {
        let secrets = self.env.secrets.clone();
        let server = (self.connection_delete_forget(id).and(self.book.find(id)))
            .and_then(smb_server)
            .filter(|_| forget);
        let (_, mut alert) = self.book.delete(id, secrets.as_ref())?;
        if let Some(server) = server
            && let Err(e) = secrets.forget_server(&server)
        {
            let line = crate::remote::secret::server_not_forgotten(&server, &e);
            alert = Some(match alert {
                Some(before) => format!("{before} {line}"),
                None => line,
            });
        }
        let mut fx = Effects::default();
        // its tabs go back to a local folder, as with Ctrl Maj F; its session closes once
        // its copies have ended (the engine's, PR 7)
        if self.copies_on(id) == 0 && self.session_state(id).is_some() {
            fx.disconnect.push(id);
        }
        self.end_session(id, None, &mut fx);
        self.tabs_back(id, &mut fx);
        if let Some(text) = alert {
            self.alert_line(&text, &mut fx);
        }
        Ok(fx)
    }

    /// `Alt ↑` (`by` = -1) and `Alt ↓` (1) on connection `id`, within its group. Returns
    /// whether it moved.
    pub fn connection_move(&mut self, id: ConnectionId, by: i32) -> bool {
        self.book.move_by(id, by)
    }

    /// Connection `id` dropped in `group` (`None`: those without one) at `index`. Returns
    /// whether it moved.
    pub fn connection_place(
        &mut self,
        id: ConnectionId,
        group: Option<&str>,
        index: usize,
    ) -> bool {
        self.book.place(id, group, index)
    }

    /// « Nouveau groupe »: returns its name as kept.
    ///
    /// # Errors
    ///
    /// The refusal under the field (« Un groupe porte déjà ce nom. »…).
    pub fn connection_group_add(&mut self, name: &str) -> Result<String, String> {
        self.book.add_group(name).map_err(|e| e.text)
    }

    /// « Renommer » a group.
    ///
    /// # Errors
    ///
    /// The refusal under the field.
    pub fn connection_group_rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        self.book.rename_group(old, new).map_err(|e| e.text)
    }

    /// « Supprimer le groupe »: its connections go among those without one.
    pub fn connection_group_remove(&mut self, name: &str) {
        self.book.remove_group(name);
    }

    /// Keeps `secret` for connection `id` in the store; Windows' refusal gives the alert line.
    fn remember_secret(
        &mut self,
        id: ConnectionId,
        slot: SecretSlot,
        secret: &Secret,
        fx: &mut Effects,
    ) {
        let Some(c) = self.book.find(id) else {
            return;
        };
        let secrets = self.env.secrets.clone();
        if let Some(text) = book::remember(secrets.as_ref(), c, slot, secret) {
            self.alert_line(&text, fx);
        }
    }

    /// The secrets the store keeps for `c`, for the deletion's question. A store that does not
    /// answer keeps none that Hold can name.
    fn kept_slots(&self, c: &Connection) -> Vec<SecretSlot> {
        let store = self.env.secrets.as_ref();
        (SecretSlot::ALL.into_iter())
            .filter(|s| matches!(book::recall(store, c, *s), Ok(Some(_))))
            .collect()
    }

    /// `text` on the alert line of the active tab.
    pub(super) fn alert_line(&mut self, text: &str, fx: &mut Effects) {
        self.begin();
        let (p, t) = self.active();
        self.say(p, t, text);
        self.follow_preview(fx);
    }
}

/// The server of an SMB connection with « Un autre compte » (`nas` for `\\nas\photos`);
/// `None` for any other connection.
fn smb_server(c: &Connection) -> Option<String> {
    book::smb_account(c).map(|(server, _)| server.to_string())
}
