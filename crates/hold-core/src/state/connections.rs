//! The saved remote connections' intents (sources distantes, PR 2b): create, apply,
//! duplicate, delete, move and group, as Paramètres › Connexions and the drives' window send
//! them. The book ([`crate::remote::Book`]) is read with the settings and written with them;
//! a secret goes to the store of [`Env`](super::Env) only, never to the settings or the
//! snapshot.
//!
//! Inert while no kind is offered ([`crate::remote::OFFERED_KINDS`]): no view sends these
//! yet, and a book written by hand only shows in [`Snapshot::connections`](crate::snapshot::Snapshot::connections).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Core, Effects};
use crate::remote::book::{self, BookError};
use crate::remote::session;
use crate::remote::{
    Connection, ConnectionId, ConnectionSettings, FieldError, FtpTls, RemoteKind, Secret,
    SecretSlot,
};

/// Paramètres › Connexions is there (plan, PR 5): the drives' window shows « Nouvelle
/// connexion… » and « Gérer les connexions… », and F4 there opens a connection in it.
pub const CONNECTIONS_SETTINGS: bool = true;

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
    /// The drive letter of an SMB connection (`Z:`), shown with its kind (« SMB · Z: »);
    /// `None` for another kind or a connection without one (design-ux, PR 6).
    pub letter: Option<String>,
    /// Windows has that letter connected to the connection's share: the connection shows in
    /// LECTEURS only, as a network drive, and not in CONNEXIONS (spec l. 82, design-ux, PR 6).
    pub in_drives: bool,
    /// An FTP connection that encrypts (FTPS explicit or implicit): its kind is written « FTPS »,
    /// « FTP » for plain FTP (spec l.169, design-ux, PR 6). `false` for another kind.
    pub ftps: bool,
    /// The bastion chosen for it, by its name (« SFTP · par Bastion prod »), or « Bastion
    /// introuvable »; `None` without one, or for a kind that goes through none. Never the
    /// `ProxyJump` of `~/.ssh/config`, which a snapshot does not read ([`Core::connection_route`]).
    #[serde(default)]
    pub via: Option<String>,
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
    /// The S3 component, hold-s3.exe: installed, missing or silent, with its texts.
    #[serde(default)]
    pub s3: crate::remote::ComponentView,
    /// The saved bastions, in their order.
    #[serde(default)]
    pub bastions: Vec<super::BastionView>,
    /// Their section of Paramètres is folded.
    #[serde(default)]
    pub bastions_folded: bool,
    /// « Tester » in the form of a bastion: its line, and what it asks.
    #[serde(default)]
    pub bastion_trial: Option<super::BastionTrialView>,
}

/// What « Créer » or « Appliquer » of Paramètres › Connexions answers: the connection
/// created, the result line, or the refusals under the fields; `gone` for a connection removed
/// meanwhile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormAnswer {
    /// The connection created.
    pub id: Option<ConnectionId>,
    /// « Appliqué. »…, after « Appliquer ».
    pub line: Option<String>,
    /// The line after « Créer » or « Appliquer » while Windows stays connected to the server with
    /// another account (PR 5, B), in pieces: the server, the account and the letter in Geist
    /// Mono. The view shows it rather than `line`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spans: Option<Vec<crate::messages::Span>>,
    /// The refusals under the fields, the form staying open.
    pub refusals: Vec<FieldError>,
    /// The connection was removed meanwhile.
    pub gone: bool,
}

impl FormAnswer {
    fn refused(e: BookError) -> Self {
        match e {
            BookError::Unknown => Self {
                gone: true,
                ..Self::default()
            },
            BookError::Fields(refusals) => Self {
                refusals,
                ..Self::default()
            },
        }
    }
}

/// Where Paramètres is asked to go from the drives' window: Connexions, on a new connection
/// (« Nouvelle connexion… », N), on the list (« Gérer les connexions… », G) or on one
/// connection (F4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsGo {
    /// Given back by the window once it went there ([`Core::settings_went`]).
    pub seq: u64,
    /// Where in Connexions.
    pub to: ConnectionsGo,
}

/// Where in Paramètres › Connexions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionsGo {
    /// A new connection, at the type's choice.
    New,
    /// The list, the connection chosen before kept.
    List,
    /// Connection `id`'s form.
    Connection {
        /// The connection.
        id: ConnectionId,
    },
}

/// Whether the form's fields are a saved connection's (its `id` is one), not a new one's.
pub fn form_is_saved(form: &Value) -> bool {
    (form.get("id").and_then(Value::as_str))
        .and_then(ConnectionId::parse)
        .is_some_and(ConnectionId::is_saved)
}

/// The form's fields as the view sends them: a connection as `settings.json` writes it
/// ([`Connection::write`]), its `id` left out for a new one. `None` when it is not one
/// (no kind, an unknown kind).
pub fn connection_draft(form: &Value) -> Option<Connection> {
    let mut form = form.as_object()?.clone();
    if !form_is_saved(&Value::Object(form.clone())) {
        // (a new one: the book gives it its identifier)
        form.insert("id".into(), "c1".into());
    }
    Connection::read(&Value::Object(form))
}

impl Core {
    /// The saved connections for the snapshot.
    pub(crate) fn connections_view(&self) -> ConnectionsView {
        ConnectionsView {
            list: (self.book.displayed().into_iter())
                .map(|c| {
                    let job = self.connection_letter(c.id);
                    ConnectionView {
                        id: c.id,
                        name: c.name.clone(),
                        kind: c.kind(),
                        group: c.group.clone(),
                        address: c.address_line(),
                        letter: job.as_ref().map(|j| format!("{}:", j.letter)),
                        in_drives: job.is_some_and(|j| self.drive_holds(&j)),
                        ftps: matches!(
                            c.settings,
                            ConnectionSettings::Ftp { tls, .. } if tls != FtpTls::None
                        ),
                        via: self.via(c),
                    }
                })
                .collect(),
            groups: self.book.groups().to_vec(),
            sessions: self.sessions_view(),
            trial: self.trial_view(),
            s3: self.component_view(),
            bastions: self.bastions_view(),
            bastions_folded: self.bastions_folded,
            bastion_trial: self.bastion_trial_view(),
        }
    }

    /// Windows has letter `job.letter` connected to `job.share`.
    /// The SMB connection of CONNEXIONS whose share holds `here` (its share or a folder under
    /// it, names compared without case): the sidebar lights its row. Not one whose letter is a
    /// drive of LECTEURS (spec l.82): that drive is lit instead.
    pub(crate) fn smb_connection_at(&self, here: &std::path::Path) -> Option<ConnectionId> {
        (self.book.displayed().into_iter())
            .find(|c| {
                let ConnectionSettings::Smb { share, .. } = &c.settings else {
                    return false;
                };
                crate::path::below(std::path::Path::new(share.trim()), here).is_some()
                    && !(self.connection_letter(c.id)).is_some_and(|j| self.drive_holds(&j))
            })
            .map(|c| c.id)
    }

    fn drive_holds(&self, job: &super::LetterJob) -> bool {
        (self.drives.iter()).any(|d| {
            d.letter.eq_ignore_ascii_case(&job.letter)
                && (d.share.as_deref())
                    .is_some_and(|s| crate::path::same(std::path::Path::new(s), &job.share))
        })
    }

    /// The connection `id` as saved, for its form.
    pub fn connection(&self, id: ConnectionId) -> Option<&Connection> {
        self.book.find(id)
    }

    /// The drives' window's « Nouvelle connexion… », « Gérer les connexions… » or F4: the
    /// Settings window opens, or comes to the front, on Paramètres › Connexions there.
    pub fn settings_go_connections(&mut self, to: ConnectionsGo) -> Effects {
        let s = &mut self.settings_state;
        s.go_seq += 1;
        s.go = Some(SettingsGo { seq: s.go_seq, to });
        Effects {
            open_settings: true,
            ..Effects::default()
        }
    }

    /// The Settings window went where [`settings_go_connections`](Self::settings_go_connections)
    /// asked (`seq`); an older `seq` changes nothing.
    pub fn settings_went(&mut self, seq: u64) {
        if self
            .settings_state
            .go
            .as_ref()
            .is_some_and(|g| g.seq == seq)
        {
            self.settings_state.go = None;
        }
    }

    /// Connection `id` as `settings.json` writes it, for its form: never a secret. `None` for
    /// a connection removed meanwhile.
    pub fn connection_form(&self, id: ConnectionId) -> Option<Value> {
        let c = self.book.find(id)?;
        let mut form = c.write();
        // the dots of « Mot de passe »: Windows keeps one for its account (m-l); read, never
        // written back (the view leaves it out of what it sends)
        if self.windows_keeps_password(c)
            && let Some(fields) = form.as_object_mut()
        {
            fields.insert("windowsKeeps".into(), Value::Bool(true));
        }
        // the dots of « Mot de passe » and « Phrase de passe » of SFTP and FTP: whether one is
        // kept at its `Hold/<id>/…` target, read without the secret (PR 9, m1); read, never
        // written back
        if matches!(
            c.settings,
            ConnectionSettings::Sftp { .. }
                | ConnectionSettings::Ftp { .. }
                | ConnectionSettings::S3 { .. }
        ) && let Some(fields) = form.as_object_mut()
        {
            let kept = self.kept_slots(c);
            fields.insert(
                "keeps".into(),
                serde_json::json!({
                    "password": kept.contains(&SecretSlot::Password),
                    "passphrase": kept.contains(&SecretSlot::Passphrase),
                    "secretKey": kept.contains(&SecretSlot::SecretKey),
                }),
            );
        }
        Some(form)
    }

    /// « Créer » in Paramètres › Connexions: `draft` saved, and `password`, typed in the form,
    /// kept for it when « Retenir » is ticked and its kind keeps one in the store.
    pub fn connection_create_form(
        &mut self,
        draft: Connection,
        password: Option<Secret>,
        forget_server: bool,
    ) -> (FormAnswer, Effects) {
        let keep = password.filter(|_| draft.remember);
        match self.connection_create(draft, None) {
            Ok((id, mut fx)) => {
                // where the password goes is the kind's (SMB « Un autre compte »: Windows' own
                // for the server; nothing for « Mon compte Windows »)
                if let Some(secret) = keep {
                    fx.merge(self.connection_remember(id, secret));
                }
                fx.merge(self.forget_server_of(id, forget_server));
                (
                    FormAnswer {
                        id: Some(id),
                        spans: self.connection_windows_line(id, true),
                        ..FormAnswer::default()
                    },
                    fx,
                )
            }
            Err(e) => (FormAnswer::refused(e), Effects::default()),
        }
    }

    /// « Appliquer » in Paramètres › Connexions, as [`connection_apply`](Self::connection_apply),
    /// then `password`, typed in the form, kept as at « Créer » when « Retenir » is ticked. An
    /// empty or absent one keeps what is kept (spec 143: « Mon compte Windows » erases nothing).
    pub fn connection_apply_form(
        &mut self,
        id: ConnectionId,
        draft: Connection,
        password: Option<Secret>,
        forget_server: bool,
    ) -> (FormAnswer, Effects) {
        let keep = password.filter(|_| draft.remember);
        let was = self.book.find(id).map(|c| self.signs_in_as(c));
        match self.connection_apply(id, draft) {
            Ok(line) => {
                let mut fx = Effects::default();
                let moved = was != self.book.find(id).map(|c| self.signs_in_as(c));
                self.forget_unkept(id, moved, &mut fx);
                if let Some(s) = keep {
                    fx.merge(self.connection_remember(id, s));
                }
                fx.merge(self.forget_server_of(id, forget_server));
                (
                    FormAnswer {
                        line: Some(line),
                        spans: self.connection_windows_line(id, false),
                        ..FormAnswer::default()
                    },
                    fx,
                )
            }
            Err(e) => (FormAnswer::refused(e), Effects::default()),
        }
    }

    /// After « Appliquer » on an SFTP, FTP or S3 connection: forgets the secrets it no longer
    /// keeps, « Retenir » unticked or another authentication (PR 9, m1): the password unless it
    /// signs in with one, the passphrase unless with a key, S3's secret key unless with « Clés
    /// d'accès » (its server holds the key id and the endpoint: another one is « moved »).
    /// `moved`: the server, the user, the key or the bastion on the way changed, and the secrets
    /// kept are the old account's: forgotten too (a new one typed is kept after). An open session
    /// keeps what it has. Windows refusing does not undo the change: the alert line says so
    /// (decision 44).
    fn forget_unkept(&mut self, id: ConnectionId, moved: bool, fx: &mut Effects) {
        let Some(c) = self.book.find(id) else { return };
        if !matches!(
            c.settings,
            ConnectionSettings::Sftp { .. }
                | ConnectionSettings::Ftp { .. }
                | ConnectionSettings::S3 { .. }
        ) {
            return;
        }
        let keeps = c.secret_slot().filter(|_| c.remember);
        let store = self.env.secrets.clone();
        let mut failed = Vec::new();
        let mut first = None;
        let slots: &[SecretSlot] = match c.settings {
            ConnectionSettings::S3 { .. } => &[SecretSlot::SecretKey],
            _ => &[SecretSlot::Password, SecretSlot::Passphrase],
        };
        for &slot in slots {
            if Some(slot) == keeps && !moved {
                continue;
            }
            let Some(target) = slot.target(id) else {
                continue;
            };
            // (whatever way it was kept for, it is this connection's; none there is no error)
            if let Err(e) = store.delete(&target) {
                failed.push(slot);
                first.get_or_insert(e);
            }
        }
        if let Some(e) = first {
            self.alert_line(&e.forgotten(&failed), fx);
        }
    }

    /// The box « Oublier le mot de passe de nas retenu par Windows » ticked at « Créer » or
    /// « Appliquer » (PR 5, A), once connection `id` is saved: Windows forgets the password it
    /// keeps for its server, and Hold's accesses to it close. Nothing when unticked, or for a
    /// connection that is not SMB with « Mon compte Windows ».
    fn forget_server_of(&mut self, id: ConnectionId, forget_server: bool) -> Effects {
        let server = forget_server
            .then(|| {
                self.connection(id)
                    .and_then(super::windows_account::windows_server)
            })
            .flatten();
        server.map_or_else(Effects::default, |s| self.connection_forget_server(&s))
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
        // its copies have ended (the engine's, PR 7); one still opening is given up
        if let Some((attempt, opening)) = self.session_attempt(id)
            && (opening || self.copies_on(id) == 0)
        {
            fx.disconnect.push((id, attempt));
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

    /// « Nouveau dossier » in `parent` (`None`: the root), numbered when taken; returns its
    /// path.
    pub fn connection_folder_create(&mut self, parent: Option<&str>) -> String {
        self.book.folder_create(parent)
    }

    /// « Renommer » the folder `path` to `name`, its name alone; returns its new path.
    ///
    /// # Errors
    ///
    /// The refusal under the field.
    pub fn connection_folder_rename(&mut self, path: &str, name: &str) -> Result<String, String> {
        self.book.folder_rename(path, name).map_err(|e| e.text)
    }

    /// « Déplacer vers… »: the folder `path` into `parent` (`None`: the root); returns its new
    /// path, `None` when refused.
    pub fn connection_folder_move(&mut self, path: &str, parent: Option<&str>) -> Option<String> {
        self.book.folder_move(path, parent)
    }

    /// « Supprimer le dossier »: what is inside goes up to its parent.
    pub fn connection_folder_remove(&mut self, path: &str) {
        self.book.folder_remove(path);
    }

    /// Keeps `secret` for connection `id` in the store; Windows' refusal, or that of a connection
    /// without a way to go, gives the alert line.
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
        // (no way to go: nothing says whose secret it is, so none is kept, and the line says why)
        let server = match self.route_of(c) {
            Ok(hop) => c.server_by(hop.as_ref()),
            Err(_) if !c.secret_is_of_its_way() => c.server(),
            Err(refusal) => {
                if let Some(alert) = session::refusal_alert(&refusal, c) {
                    self.alert_line(&alert.text(), fx);
                }
                return;
            }
        };
        let secrets = self.env.secrets.clone();
        if let Some(text) = book::remember(secrets.as_ref(), c, &server, slot, secret) {
            self.alert_line(&text, fx);
        }
    }

    /// The secrets the store keeps for `c`, for the deletion's question: asked by what each
    /// was kept for, never read, nothing removed (review-qa2, PR 2b). A store that does not
    /// answer, or a connection without a way to go, keeps none that Hold can name.
    fn kept_slots(&self, c: &Connection) -> Vec<SecretSlot> {
        let store = self.env.secrets.as_ref();
        let Some(server) = self.kept_for(c) else {
            return Vec::new();
        };
        (SecretSlot::ALL.into_iter())
            .filter(|s| {
                s.target(c.id)
                    .is_some_and(|t| matches!(store.holds(&t, &server), Ok(true)))
            })
            .collect()
    }

    /// The server the secrets of `c` are kept for, by the way it goes now
    /// ([`Connection::server_by`]); `None` when it has none (its bastion gone, a chain).
    fn kept_for(&self, c: &Connection) -> Option<String> {
        if !c.secret_is_of_its_way() {
            return Some(c.server());
        }
        let hop = self.route_of(c).ok()?;
        Some(c.server_by(hop.as_ref()))
    }

    /// What a connection's secrets were kept for: its server (`sftp://deploy@vps:22`, the user
    /// in it) with the bastion on the way and, for SFTP, its key's file, whose passphrase it
    /// is.
    fn signs_in_as(&self, c: &Connection) -> (String, Option<String>, Option<String>) {
        let key = match &c.settings {
            ConnectionSettings::Sftp { key, .. } => Some(key.clone()),
            _ => None,
        };
        (c.server(), self.kept_for(c), key)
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
