//! The remote connections' sessions (sources distantes, PR 2c), as « Se connecter à nas »
//! ([`super::accounts`]) does for a share: a tab sent to a remote folder (`<sftp c1>/var/www`,
//! decision 162) whose connection is not open waits while the engine connects, off the
//! window's thread and the state's lock ([`ConnectJob`]); open, its listing starts; refused,
//! the tab goes back to where it was with the alert of the spec. What the server asks (a
//! secret, a key to trust) is a question of the session, which the view answers by an intent.
//! The states and the questions are in the snapshot, by connection, never a secret.
//!
//! Inert while no kind is offered ([`crate::remote::OFFERED_KINDS`]): no tab reaches a remote
//! folder, so no session opens.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::trial::plain;
use super::{Core, Effects, ListJob};
use crate::listing::ListError;
use crate::messages::Alert;
use crate::remote::book;
use crate::remote::certificate::{BadCertificate, CertFor};
use crate::remote::session::{self, Health, Refusal, SessionState};
use crate::remote::{
    BastionId, Connection, ConnectionId, Hop, RemoteKind, RemoteLocation, Secret, SecretSlot, route,
};

/// Asks the open session of a connection whether its rename overwrites a name taken
/// (`Session::refuses_taken_names_in`): two test names written and removed in `folder`. The
/// answer comes back through [`Core::on_remote_names`]. Asked when the Copy or Move window opens
/// toward it, never while browsing (spec l.309).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamesJob {
    /// The connection whose session is asked.
    pub connection: ConnectionId,
    /// Its session's attempt, given back with the answer.
    pub attempt: u64,
    /// Where it is asked: the folder a copy goes to, which Hold may write in.
    pub folder: String,
}

/// The bastion a session or a test goes through, with its own secret and key: never the
/// server's, which never get these.
#[derive(Debug, Clone)]
pub struct HopJob {
    /// The bastion.
    pub hop: Hop,
    /// The secret it signs in with: typed in its question, or kept in the store for its address.
    pub secret: Option<Secret>,
    /// Its key the person trusted in the question.
    pub trust: Option<String>,
}

/// Opens a session to `connection` off the state's lock; the steps come back through
/// [`Core::on_remote_step`], the end through [`Core::on_remote_open`], with `attempt`.
#[derive(Debug, Clone)]
pub struct ConnectJob {
    /// The connection, as it is now: an open session keeps these settings until it closes.
    pub connection: Connection,
    /// The secret it signs in with: typed in the question, or kept in the store for its
    /// server (decision 159).
    pub secret: Option<Secret>,
    /// The server's key the person trusted in the question (« Faire confiance », « Remplacer
    /// »), which the kind adds where `ssh` keeps them before it connects.
    pub trust: Option<String>,
    /// The bastion it goes through; `None`: directly.
    pub hop: Option<HopJob>,
    /// Given back with the answers: an older attempt's are dropped.
    pub attempt: u64,
}

/// What a question is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteQuestionKind {
    /// « Se connecter à vps-prod »: a password, a passphrase, a secret key.
    Secret,
    /// « Première connexion à vps-prod ».
    HostNew,
    /// « L'empreinte de vps-prod a changé ».
    KeyChanged,
    /// « Le certificat de minio.maison.lan n'est pas valide ».
    Certificate,
    /// `Ctrl Maj F` while copies of the connection go on: « 2 copies avec vps-prod sont en
    /// cours. »
    Leave,
}

/// A line of the keys' box: « Hôte », « Clé », « Connue », « Reçue ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyLine {
    /// « Hôte ».
    pub label: String,
    /// `ED25519 SHA256:k3J0…`, in Geist Mono.
    pub value: String,
    /// In coral: the key received when it changed.
    pub coral: bool,
    /// The value is not data of the certificate (« Noms illisibles », no name read): in the
    /// normal font and the secondary ink, never in coral (maquette certificat, the owner).
    pub muted: bool,
}

/// « Retenir … dans le Gestionnaire d'identification de Windows ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RememberView {
    /// Its words.
    pub label: String,
    /// Ticked.
    pub checked: bool,
}

/// What a session asks the person, as its window shows it. The secret typed is never in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteQuestion {
    /// Which window.
    pub kind: RemoteQuestionKind,
    /// Given back with the answer: an answer to an older question is dropped.
    pub attempt: u64,
    /// Its title.
    pub title: String,
    /// A warning (coral triangle): the key changed.
    pub warn: bool,
    /// Its sentence, its subject in Geist Mono.
    pub text: Alert,
    /// The keys' box.
    pub keys: Vec<KeyLine>,
    /// The line under the box (« Faire confiance l'ajoute à … »).
    pub note: Option<Alert>,
    /// The secret's field: a password field under the sentence.
    pub field: bool,
    /// Why the last answer did not do (« Mot de passe refusé par vps-prod. »), in coral.
    pub refusal: Option<String>,
    /// The box to keep the secret; `None` for a connection of a day, which keeps none.
    pub remember: Option<RememberView>,
    /// « Connexion à vps-prod… » while the answer is tried: the window waits.
    pub busy: Option<String>,
    /// The button that answers (« Se connecter », « Faire confiance et se connecter »,
    /// « Remplacer l'empreinte… », then « Remplacer »).
    pub confirm: String,
    /// The button that gives up (« Annuler », « Ne pas se connecter »).
    pub cancel: String,
    /// Enter and Escape give up: the safe answer is the default.
    pub cancel_default: bool,
    /// The answering button is red (« Remplacer »).
    pub danger: bool,
}

/// A connection's session, as the snapshot gives it: what the tabs on it show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    /// The connection (`c1`, `t1`).
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// How it is.
    pub state: SessionState,
    /// « Connexion à vps-prod… », while it connects.
    pub title: Option<String>,
    /// `deploy@vps-prod.exemple.fr:22`, in Geist Mono, while it connects.
    pub target: Option<String>,
    /// The alert line of a lost session (« La connexion à vps-prod est perdue. Nouvel essai
    /// dans 5 s. »).
    pub line: Option<String>,
    /// « · vps-prod répond lentement », after the listing's count.
    pub note: Option<String>,
    /// « Reconnecter », while it is lost.
    pub button: Option<String>,
    /// What it asks, if it does.
    pub question: Option<RemoteQuestion>,
    /// « Garder vps-prod.exemple.fr comme connexion », once an address typed without a
    /// connection has opened (decision 16), until it is used or closed.
    pub keep: Option<String>,
    /// It runs on settings that « Appliquer » has changed since (decision 49): the drives'
    /// window shows « connectée · anciens réglages ».
    pub old_settings: bool,
}

/// Who asks: the server, or the bastion on the way to it. The answer goes to that one only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Party {
    Server,
    Bastion,
}

/// What a session asks.
#[derive(Debug)]
enum Ask {
    Secret {
        who: Party,
        tried: Option<String>,
        refused: bool,
        remember: bool,
        /// A secret was typed, and the engine is connecting with it.
        trying: bool,
    },
    HostNew {
        who: Party,
        host: String,
        key: String,
        known_hosts: String,
    },
    KeyChanged {
        who: Party,
        known: String,
        received: String,
        /// « Remplacer l'empreinte… » was pressed: « Remplacer » confirms.
        confirming: bool,
    },
    /// The server's certificate refused.
    Certificate {
        bad: Box<BadCertificate>,
        /// « Faire confiance à ce certificat… » was pressed: « Faire confiance et se
        /// connecter » confirms.
        confirming: bool,
    },
    /// `Ctrl Maj F` with copies under way.
    Leave { copies: usize },
}

/// A session, open or opening.
#[derive(Debug)]
struct Live {
    connection: Connection,
    /// The bastion it goes through, decided as it opened ([`route`]) and kept for every attempt
    /// and question until it closes, whatever the settings become.
    hop: Option<Hop>,
    /// The bastion's secret, kept or typed: sent again with every attempt, so that it is never
    /// asked twice, until the bastion refuses it. `true`: to keep once the bastion takes it.
    hop_secret: Option<(Secret, bool)>,
    state: SessionState,
    attempt: u64,
    /// The listings that wait for it to open (or to come back).
    waiting: Vec<ListJob>,
    ask: Option<Ask>,
    /// The server's secret typed, until the server takes it (then kept, when the box was
    /// ticked) or refuses it.
    typed: Option<(Secret, bool)>,
    /// « Garder … comme connexion » is offered.
    keep: bool,
    /// Its rename overwrites a name taken, as the engine found once it opened (spec l.311);
    /// `None` until it says.
    overwrites: Option<bool>,
    /// It was asked ([`NamesJob`]): once per session.
    names_asked: bool,
}

impl Live {
    /// A session of `connection` by `hop`, whose secret is kept, that `waiting` waits for: not
    /// asked of the engine yet.
    fn new(
        connection: Connection,
        hop: Option<Hop>,
        hop_secret: Option<Secret>,
        waiting: Vec<ListJob>,
    ) -> Self {
        Self {
            connection,
            hop,
            hop_secret: hop_secret.map(|secret| (secret, false)),
            state: SessionState::Connecting { step: None },
            attempt: 0,
            waiting,
            ask: None,
            typed: None,
            keep: false,
            overwrites: None,
            names_asked: false,
        }
    }

    /// Whether « Retenir » can be offered to `who`: a connection of a day and a `ProxyJump`
    /// keep no secret.
    fn keeps(&self, who: Party) -> bool {
        match who {
            Party::Server => self.connection.id.is_saved(),
            Party::Bastion => self.hop.as_ref().is_some_and(|hop| hop.id.is_some()),
        }
    }

    /// Whether « Retenir » is ticked at first for `who`.
    fn remembers(&self, who: Party) -> bool {
        self.keeps(who)
            && match who {
                Party::Server => self.connection.remember,
                Party::Bastion => self.hop.as_ref().is_some_and(|hop| hop.remember),
            }
    }

    /// The secret its server signs in with: its connection's, else a password (the SSH
    /// agent's keys did not do, as `ssh` falls back).
    fn slot(&self) -> SecretSlot {
        self.connection
            .secret_slot()
            .unwrap_or(SecretSlot::Password)
    }
}

/// The sessions, by connection.
#[derive(Debug, Default)]
pub(crate) struct Sessions {
    live: BTreeMap<ConnectionId, Live>,
    attempts: u64,
    /// « Tester » in the form, and its last answer.
    pub(super) trial: Option<super::trial::Trial>,
    /// « Tester » in a bastion's form.
    pub(super) bastion_trial: Option<super::bastions::BastionTrial>,
}

impl Sessions {
    pub(super) fn next(&mut self) -> u64 {
        self.attempts += 1;
        self.attempts
    }
}

/// The secret `hop` signs in with: its own, else a password (as [`Live::slot`]).
pub(super) fn hop_slot(hop: &Hop) -> SecretSlot {
    hop.secret_slot().unwrap_or(SecretSlot::Password)
}

impl Core {
    /// Which way `c` goes ([`route`]). It reads `~/.ssh/config`: on a person's action only,
    /// never for a snapshot.
    pub(super) fn route_of(&self, c: &Connection) -> Result<Option<Hop>, Refusal> {
        // (the only kind that goes through a bastion yet: nothing read for the others)
        if c.kind() != RemoteKind::Sftp {
            return Ok(None);
        }
        route(c, &self.bastions, &(self.env.ssh_config)())
    }

    /// The secret kept for the bastion `hop`, at its address; `None` for a `ProxyJump`.
    pub(super) fn hop_secret(&self, hop: &Hop) -> Option<Secret> {
        let target = hop_slot(hop).bastion_target(hop.id?);
        book::peek(self.env.secrets.as_ref(), &target, &hop.server())
    }

    /// Whether connection `id` has a session, open or opening, that a copy can use.
    pub(crate) fn session_live(&self, id: ConnectionId) -> bool {
        self.sessions.live.contains_key(&id)
    }

    /// Starts `job`: at once, or once its connection's session lists.
    pub(super) fn send_list(&mut self, job: ListJob, fx: &mut Effects) {
        let Some(at) = RemoteLocation::from_path(&job.dir) else {
            fx.list.push(job);
            return;
        };
        if let Some(live) = self.sessions.live.get_mut(&at.connection) {
            if live.state.lists() {
                fx.list.push(job);
            } else {
                live.waiting.retain(|j| j.tab != job.tab);
                live.waiting.push(job);
            }
            return;
        }
        // (a connection removed meanwhile: the engine has no session, the listing fails)
        let Some(connection) = self.any_connection(at.connection).cloned() else {
            fx.list.push(job);
            return;
        };
        // (without hold-s3.exe, or a way to go, nothing is started: the tab stays, the alert
        // says what to do)
        let way = match self.component_ready(connection.kind()) {
            true => self.route_of(&connection),
            false => Err(Refusal::ComponentMissing),
        };
        let hop = match way {
            Ok(hop) => hop,
            Err(refusal) => {
                let alert = session::refusal_alert(&refusal, &connection);
                self.send_back(vec![job], alert, fx);
                return;
            }
        };
        let hop_secret = hop.as_ref().and_then(|hop| self.hop_secret(hop));
        let mut live = Live::new(connection, hop, hop_secret, vec![job]);
        live.attempt = self.sessions.next();
        self.sessions.live.insert(at.connection, live);
        self.connect(at.connection, None, fx);
    }

    /// Asks the engine for the session of `id` again, with the server's secret typed (else the
    /// one kept for it, by this way), the bastion's, and the key `trust`ed, as a new attempt.
    fn connect(&mut self, id: ConnectionId, trust: Option<(Party, String)>, fx: &mut Effects) {
        let attempt = self.sessions.next();
        let store = self.env.secrets.clone();
        let old = (self.sessions.live.get(&id))
            .is_some_and(|live| live.typed.is_none() && self.moved_on(live));
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return;
        };
        live.attempt = attempt;
        live.state = SessionState::Connecting { step: None };
        // (a store that does not answer keeps none: the server asks, as without one)
        let slot = live.slot();
        let typed = live.typed.as_ref().map(|(secret, _)| secret.clone());
        let secret = typed.or_else(|| {
            let server = live.connection.server_by(live.hop.as_ref());
            if old {
                // (what is kept there now may be the new settings': left as it is)
                return book::peek(store.as_ref(), &slot.target(id)?, &server);
            }
            book::recall(store.as_ref(), &live.connection, &server, slot)
                .ok()
                .flatten()
        });
        let (trust, hop_trust) = match trust {
            Some((Party::Server, key)) => (Some(key), None),
            Some((Party::Bastion, key)) => (None, Some(key)),
            None => (None, None),
        };
        let hop = live.hop.clone().map(|hop| HopJob {
            hop,
            secret: live.hop_secret.as_ref().map(|(secret, _)| secret.clone()),
            trust: hop_trust,
        });
        fx.connect.push(ConnectJob {
            connection: live.connection.clone(),
            secret,
            trust,
            hop,
            attempt,
        });
    }

    /// The session of `id` opening, for `attempt`: the engine reached `step`.
    pub fn on_remote_step(&mut self, id: ConnectionId, attempt: u64, step: &str) {
        if let Some(live) = self.sessions.live.get_mut(&id)
            && live.attempt == attempt
            && matches!(live.state, SessionState::Connecting { .. })
        {
            live.state = SessionState::Connecting {
                step: Some(step.to_string()),
            };
        }
    }

    /// What the engine found of the session of `id`, `attempt`, once open: whether its rename
    /// overwrites a name taken. Late: nothing.
    pub fn on_remote_names(&mut self, id: ConnectionId, attempt: u64, overwrites: bool) -> Effects {
        if let Some(live) = self.sessions.live.get_mut(&id)
            && live.attempt == attempt
        {
            live.overwrites = Some(overwrites);
        }
        Effects::default()
    }

    /// The server folder the destination `typed` of the Copy or Move window names, as the
    /// window reads it (`dest_location`: a server's path as Hold writes it, an address
    /// of a saved connection or of a day, the one open of several), whether its session is open
    /// or not; `None` for a path of the disk or an address that names no folder yet.
    fn dialog_server(&self, typed: &str) -> Option<RemoteLocation> {
        self.dest_location(typed, false)?.ok()
    }

    /// Whether the open session of `id` renames without overwriting a name taken, as the
    /// engine found when the Copy or Move window first opened toward it; `None` until it says.
    pub(super) fn renames_safely(&self, id: ConnectionId) -> Option<bool> {
        let live = self.sessions.live.get(&id)?;
        live.overwrites.map(|overwrites| !overwrites)
    }

    /// The Copy or Move window opened toward a server whose session is open: whether its rename
    /// overwrites a name taken is asked there, once per session.
    pub(crate) fn ask_names_for_dialog(&mut self, fx: &mut Effects) {
        let Some(target) = self.ops.dialog_target() else {
            return;
        };
        let Some(at) = self.dialog_server(target) else {
            return;
        };
        let Some(live) = self.sessions.live.get_mut(&at.connection) else {
            return;
        };
        if live.names_asked
            || live.overwrites.is_some()
            || !matches!(live.state, SessionState::Open)
        {
            return;
        }
        live.names_asked = true;
        fx.probe_names.push(NamesJob {
            connection: at.connection,
            attempt: live.attempt,
            folder: at.path,
        });
    }

    /// Under « Si un fichier existe » of the Copy or Move window whose destination is on an
    /// SFTP or FTP server: what « Remplacer » cannot promise there, as data (spec l.311 and
    /// l.314). Said unless the server's session found its rename refuses a name taken (not
    /// known: said, as the engine does).
    pub(crate) fn replace_limit(
        &self,
        field: Option<&crate::ops::view::FieldView>,
    ) -> Option<crate::ops::view::LimitView> {
        let at = self.dialog_server(&field?.value)?;
        if !matches!(at.kind, RemoteKind::Sftp | RemoteKind::Ftp)
            || self.renames_safely(at.connection) == Some(true)
        {
            return None;
        }
        Some(crate::ops::view::LimitView {
            kind: super::LimitKind::Overwrites,
            server: self
                .any_connection(at.connection)
                .map_or_else(|| at.connection.to_string(), |c| c.name.clone()),
            send_back: false,
        })
    }

    /// The engine's answer for the session of `id`, `attempt`. Open, the listings that wait
    /// start, and a secret typed with the box ticked is kept; a secret or a key to trust
    /// asked, the session asks the person; refused, each tab that waited goes back to where
    /// it was, with the alert of the spec. What the bastion asks is asked for it, the server
    /// not tried: its secret typed waits. An answer that shows the bastion let through
    /// ([`let_through`]) keeps its secret typed with the box ticked. Late (another attempt since, the session
    /// closed): nothing.
    pub fn on_remote_open(
        &mut self,
        id: ConnectionId,
        attempt: u64,
        result: Result<(), Refusal>,
    ) -> Effects {
        let mut fx = Effects::default();
        let kind = match self.sessions.live.get(&id) {
            Some(live)
                if live.attempt == attempt
                    && matches!(live.state, SessionState::Connecting { .. }) =>
            {
                live.connection.kind()
            }
            _ => return fx,
        };
        self.component_answered(kind, result.as_ref().err());
        let at_bastion = matches!(result, Err(Refusal::AtBastion { .. }));
        if let_through(&result) {
            self.keep_hop_secret(id, &mut fx);
        }
        // (for the secret typed only: `~/.ssh/config` is read for nothing else here)
        let old = (self.sessions.live.get(&id)).is_some_and(|live| {
            result.is_ok() && matches!(live.typed, Some((_, true))) && self.moved_on(live)
        });
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return fx;
        };
        let typed = (!at_bastion).then(|| live.typed.take()).flatten();
        let mut who = Party::Server;
        let result = result.map_err(|refusal| match refusal {
            Refusal::AtBastion { refusal, .. } if asks(&refusal) => {
                who = Party::Bastion;
                *refusal
            }
            refusal => refusal,
        });
        if who == Party::Bastion
            && matches!(
                result,
                Err(Refusal::NeedsSecret { .. } | Refusal::SecretRefused)
            )
        {
            // (the one it had did not do)
            live.hop_secret = None;
        }
        let asked = match result {
            Ok(()) => {
                live.state = SessionState::Open;
                live.ask = None;
                let waiting = std::mem::take(&mut live.waiting);
                let (connection, slot) = (live.connection.clone(), live.slot());
                let server = connection.server_by(live.hop.as_ref());
                // (the new settings' secret, kept since, is not replaced)
                if let Some((secret, true)) = typed.filter(|_| !old) {
                    self.keep_secret(&connection, &server, slot, &secret, &mut fx);
                }
                if self.offers_keep(id)
                    && let Some(live) = self.sessions.live.get_mut(&id)
                {
                    live.keep = true;
                }
                self.resume_listings(waiting, &mut fx);
                self.follow_preview(&mut fx);
                return fx;
            }
            Err(Refusal::NeedsSecret { tried }) => Ask::Secret {
                who,
                tried,
                refused: false,
                remember: live.remembers(who),
                trying: false,
            },
            Err(Refusal::SecretRefused) => match live.ask.take() {
                Some(Ask::Secret {
                    who: asked,
                    tried,
                    remember,
                    ..
                }) if asked == who => Ask::Secret {
                    who,
                    tried,
                    refused: true,
                    remember,
                    trying: false,
                },
                _ => Ask::Secret {
                    who,
                    tried: None,
                    refused: true,
                    remember: live.remembers(who),
                    trying: false,
                },
            },
            Err(Refusal::UnknownHost {
                host,
                key,
                known_hosts,
            }) => Ask::HostNew {
                who,
                host,
                key,
                known_hosts,
            },
            Err(Refusal::KeyChanged { known, received }) => Ask::KeyChanged {
                who,
                known,
                received,
                confirming: false,
            },
            Err(Refusal::Certificate(bad)) => Ask::Certificate {
                bad,
                confirming: false,
            },
            Err(refusal) => {
                let connection = live.connection.clone();
                let retry = super::remote_open::retries(&refusal, &live.waiting);
                let alert = session::refusal_alert(&refusal, &connection);
                // (the panes of the tabs that waited, before a locked one's new tab closes)
                let panes = (retry.iter()).filter_map(|(t, _)| self.locate(*t).map(|(p, _)| p));
                let panes: Vec<usize> = panes.collect();
                self.end_session(id, alert, &mut fx);
                self.offer_retry(retry, &panes);
                return fx;
            }
        };
        live.ask = Some(asked);
        fx
    }

    /// « Se connecter » in the secret's question of `id`, `attempt`: the engine connects
    /// again with `secret`, kept once who asked (the server, or its bastion) takes it when
    /// `remember`. Nothing for an older question, nor while the last secret is tried.
    pub fn remote_submit(
        &mut self,
        id: ConnectionId,
        attempt: u64,
        secret: Secret,
        remember: bool,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return fx;
        };
        let Some(Ask::Secret {
            who,
            trying,
            remember: kept,
            ..
        }) = &mut live.ask
        else {
            return fx;
        };
        if live.attempt != attempt || *trying {
            return fx;
        }
        *trying = true;
        *kept = remember;
        let who = *who;
        let answer = Some((secret, remember && live.keeps(who)));
        match who {
            Party::Server => live.typed = answer,
            Party::Bastion => live.hop_secret = answer,
        }
        self.connect(id, None, &mut fx);
        fx
    }

    /// The answering button of a key's question of `id`, `attempt`: « Faire confiance et se
    /// connecter » connects, trusting the key shown; « Remplacer l'empreinte… » asks to
    /// confirm in the same window, and « Remplacer » then connects, trusting the key
    /// received. Nothing for an older question.
    pub fn remote_trust(&mut self, id: ConnectionId, attempt: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return fx;
        };
        if live.attempt != attempt {
            return fx;
        }
        let trust = match &mut live.ask {
            Some(Ask::HostNew { who, key, .. }) => (*who, key.clone()),
            Some(Ask::KeyChanged { confirming, .. }) if !*confirming => {
                *confirming = true;
                return fx;
            }
            Some(Ask::KeyChanged { who, received, .. }) => (*who, received.clone()),
            Some(Ask::Certificate { confirming, .. }) if !*confirming => {
                *confirming = true;
                return fx;
            }
            Some(Ask::Certificate { bad, .. }) => {
                // noted in the connection (`trustedCert`), asked again if it changes; an
                // address typed keeps it in its session until Hold closes
                let noted = bad.fingerprint.clone();
                live.connection.trusted_cert = Some(noted.clone());
                live.ask = None;
                // (only the trust changes in the connection: what was applied since stays)
                if let Some(mut kept) = self.book.find(id).cloned() {
                    kept.trusted_cert = Some(noted);
                    let _ = self.book.apply(id, kept);
                }
                self.connect(id, None, &mut fx);
                return fx;
            }
            _ => return fx,
        };
        live.ask = None;
        self.connect(id, Some(trust), &mut fx);
        fx
    }

    /// « Annuler » while the session of `id` connects, Escape, « Annuler » or « Ne pas se
    /// connecter » in its question: it is given up, and each tab that waited goes back to
    /// where it was, without an alert. « Continuer les copies » (Escape, Enter) in `Ctrl Maj
    /// F`'s question: it stays open. Nothing else for a session open.
    pub fn remote_cancel(&mut self, id: ConnectionId) -> Effects {
        let mut fx = Effects::default();
        // « Continuer les copies »: nothing changes
        if let Some(live) = self.sessions.live.get_mut(&id)
            && matches!(live.ask, Some(Ask::Leave { .. }))
        {
            live.ask = None;
            return fx;
        }
        if let Some(live) = self.sessions.live.get(&id)
            && matches!(live.state, SessionState::Connecting { .. })
        {
            // (the engine keeps no session of an answer still coming)
            fx.disconnect.push((id, live.attempt));
            self.end_session(id, None, &mut fx);
        }
        fx
    }

    /// `Ctrl Maj F`: the connection of the active tab's folder is left (spec, « Déconnexion et
    /// sessions partagées »). Its session closes and each tab on it, in both panes, goes back
    /// to the last local folder of its history, its remote places kept (Alt ← comes back to
    /// them, connecting again). With copies of the connection under way, its question asks
    /// first. While it connects, it is given up. Nothing on a local folder.
    pub fn remote_disconnect(&mut self) -> Effects {
        let mut fx = Effects::default();
        let (p, t) = self.active();
        let Some(at) = RemoteLocation::from_path(self.tab(p, t).path()) else {
            return fx;
        };
        let id = at.connection;
        let copies = self.copies_on(id);
        if let Some(live) = self.sessions.live.get_mut(&id) {
            if matches!(live.state, SessionState::Connecting { .. }) {
                return self.remote_cancel(id);
            }
            if copies > 0 {
                live.ask = Some(Ask::Leave { copies });
                return fx;
            }
        }
        self.leave(id, &mut fx);
        fx
    }

    /// « Mettre en pause et se déconnecter » in `Ctrl Maj F`'s question of `id`, `attempt`:
    /// the copies of the connection under way pause, and it is left. Nothing for an older
    /// question.
    pub fn remote_leave(&mut self, id: ConnectionId, attempt: u64) -> Effects {
        let mut fx = Effects::default();
        let asked = (self.sessions.live.get(&id))
            .is_some_and(|l| l.attempt == attempt && matches!(l.ask, Some(Ask::Leave { .. })));
        if !asked {
            return fx;
        }
        for op in self.copy_ids_on(id) {
            fx.merge(self.op_pause(op));
        }
        self.leave(id, &mut fx);
        fx
    }

    /// The connection `id` is left: its session closes, and each tab on it goes back to a
    /// local folder.
    fn leave(&mut self, id: ConnectionId, fx: &mut Effects) {
        if let Some(live) = self.sessions.live.get(&id) {
            fx.disconnect.push((id, live.attempt));
        }
        self.end_session(id, None, fx);
        self.tabs_back(id, fx);
    }

    /// The tabs open on connection `id`.
    pub(super) fn tabs_on(&self, id: ConnectionId) -> Vec<(usize, usize)> {
        let on = |path: &std::path::Path| {
            RemoteLocation::from_path(path).is_some_and(|at| at.connection == id)
        };
        (self.panes.iter().enumerate())
            .flat_map(|(p, pane)| {
                (pane.tabs.iter().enumerate())
                    .filter(|(_, tab)| on(tab.path()))
                    .map(move |(t, _)| (p, t))
            })
            .collect()
    }

    /// Each tab on connection `id` goes back to the last local folder of its history, else to
    /// the folder of the other pane, its history kept; a locked one too, in its place. With
    /// neither, it stays.
    pub(super) fn tabs_back(&mut self, id: ConnectionId, fx: &mut Effects) {
        let local = |path: &std::path::Path| RemoteLocation::from_path(path).is_none();
        for (p, t) in self.tabs_on(id) {
            self.tab_back(p, t, &local, fx);
        }
        self.follow_preview(fx);
    }

    /// Tab `t` of pane `p` goes to the last folder of its history that `fits`, or else to the
    /// other pane's if it fits; it stays where it is when none does. Its lock is kept.
    pub(super) fn tab_back(
        &mut self,
        p: usize,
        t: usize,
        fits: &dyn Fn(&std::path::Path) -> bool,
        fx: &mut Effects,
    ) {
        let other = (self.panes.len() > 1).then(|| {
            let pane = &self.panes[1 - p.min(1)];
            pane.tabs[pane.active].path().to_path_buf()
        });
        let to = (self.tab(p, t).history.back_entries())
            .find(|path| fits(path))
            .map(std::path::Path::to_path_buf)
            .or(other.filter(|path| fits(path)));
        let Some(to) = to else { return };
        let locked = std::mem::take(&mut self.tab_mut(p, t).locked);
        self.go(p, t, super::intents::Step::To(to), fx);
        self.tab_mut(p, t).locked = locked;
    }

    /// The session of `id` goes; each tab that waited for it goes back to where it was, with
    /// `alert`.
    pub(super) fn end_session(&mut self, id: ConnectionId, alert: Option<Alert>, fx: &mut Effects) {
        let Some(live) = self.sessions.live.remove(&id) else {
            return;
        };
        self.send_back(live.waiting, alert, fx);
    }

    /// Each tab of `waiting` goes back to where it was, with `alert`.
    fn send_back(&mut self, waiting: Vec<ListJob>, alert: Option<Alert>, fx: &mut Effects) {
        for job in waiting {
            let more = self.take_failure(job.tab, job.generation, ListError::ServerSilent);
            fx.merge(more);
            if let Some((p, t)) = self.locate(job.tab) {
                self.tab_mut(p, t).alert = alert.clone();
            }
        }
        self.follow_preview(fx);
    }

    /// Keeps the secret typed for the bastion of the session `id`, which it took, if the box was
    /// ticked; Windows' refusal gives the alert line. Nothing once the bastion is gone from the
    /// list, or is another: the secret would be left behind, or replace the new one's.
    fn keep_hop_secret(&mut self, id: ConnectionId, fx: &mut Effects) {
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return;
        };
        let (Some(hop), Some((secret, keep))) = (&live.hop, &mut live.hop_secret) else {
            return;
        };
        let saved =
            (self.bastions.all().iter()).any(|b| Some(b.id) == hop.id && !hop.differs(&b.into()));
        if !std::mem::take(keep) || !saved {
            return;
        }
        let Some(bastion) = hop.id else { return };
        let slot = hop_slot(hop);
        let target = slot.bastion_target(bastion);
        if let Err(e) = (self.env.secrets).put(&target, &hop.server(), secret) {
            self.alert_line(&e.alert(slot), fx);
        }
    }

    /// Keeps `secret`, which `server` took, for `connection`; Windows' refusal gives the
    /// alert line, as « Créer » does.
    fn keep_secret(
        &mut self,
        connection: &Connection,
        server: &str,
        slot: SecretSlot,
        secret: &Secret,
        fx: &mut Effects,
    ) {
        let store = self.env.secrets.clone();
        if let Some(text) = book::remember(store.as_ref(), connection, server, slot, secret) {
            self.alert_line(&text, fx);
        }
    }

    /// The session of `id`, open, is now `health`: back to answering, the listings that waited
    /// start. Nothing for a session still connecting or closed.
    pub fn on_remote_health(&mut self, id: ConnectionId, health: Health) -> Effects {
        let mut fx = Effects::default();
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return fx;
        };
        if matches!(live.state, SessionState::Connecting { .. }) {
            return fx;
        }
        live.state = SessionState::of(health);
        if live.state.lists() {
            let waiting = std::mem::take(&mut live.waiting);
            self.resume_listings(waiting, &mut fx);
            self.follow_preview(&mut fx);
        }
        fx
    }

    /// « Reconnecter » on connection `id`: its session closes and opens again, the listings
    /// that waited for it still waiting. Nothing while it connects; without a way to go, the
    /// alert line only.
    pub fn remote_reconnect(&mut self, id: ConnectionId) -> Effects {
        let mut fx = Effects::default();
        match self.sessions.live.get(&id) {
            Some(live) if matches!(live.state, SessionState::Connecting { .. }) => return fx,
            Some(live) => fx.disconnect.push((id, live.attempt)),
            None => {
                let Some(connection) = self.any_connection(id).cloned() else {
                    return fx;
                };
                let hop = match self.route_of(&connection) {
                    Ok(hop) => hop,
                    Err(refusal) => {
                        if let Some(alert) = session::refusal_alert(&refusal, &connection) {
                            self.alert_line(&alert.text(), &mut fx);
                        }
                        return fx;
                    }
                };
                let hop_secret = hop.as_ref().and_then(|hop| self.hop_secret(hop));
                let live = Live::new(connection, hop, hop_secret, Vec::new());
                self.sessions.live.insert(id, live);
            }
        }
        self.connect(id, None, &mut fx);
        fx
    }

    /// The listings of `waiting` whose tab still waits for them start.
    fn resume_listings(&mut self, waiting: Vec<ListJob>, fx: &mut Effects) {
        for job in waiting {
            let Some((p, t)) = self.locate(job.tab) else {
                continue;
            };
            if self.tab(p, t).awaiting == job.generation {
                fx.list.push(job);
            }
        }
    }

    /// Closes the offer to keep `id`; whether it was offered.
    pub(super) fn take_keep(&mut self, id: ConnectionId) -> bool {
        (self.sessions.live.get_mut(&id)).is_some_and(|l| std::mem::take(&mut l.keep))
    }

    /// « Appliquer » on `id`: its session, open or opening, takes the new name and group at
    /// once and keeps the rest of its settings until it is disconnected (decision 49).
    /// Whether it has one.
    pub(super) fn session_takes_names(&mut self, id: ConnectionId) -> bool {
        let Some(applied) = self.book.find(id) else {
            return false;
        };
        let (name, group) = (applied.name.clone(), applied.group.clone());
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return false;
        };
        live.connection.name = name;
        live.connection.group = group;
        true
    }

    /// « Appliquer » on `bastion`: the sessions through it take its new name at once, and keep
    /// the rest of its settings until they are disconnected. Their connections.
    pub(super) fn sessions_through(&mut self, bastion: BastionId, name: &str) -> Vec<ConnectionId> {
        let mut through = Vec::new();
        for (id, live) in &mut self.sessions.live {
            if let Some(hop) = live.hop.as_mut().filter(|hop| hop.id == Some(bastion)) {
                hop.name = name.to_string();
                through.push(*id);
            }
        }
        through
    }

    /// How the session of `id` is; `None` when none is open or opening.
    pub fn session_state(&self, id: ConnectionId) -> Option<&SessionState> {
        self.sessions.live.get(&id).map(|l| &l.state)
    }

    /// The attempt of the session of `id`, and whether it is still opening.
    pub(super) fn session_attempt(&self, id: ConnectionId) -> Option<(u64, bool)> {
        let live = self.sessions.live.get(&id)?;
        let opening = matches!(live.state, SessionState::Connecting { .. });
        Some((live.attempt, opening))
    }

    /// The sessions for the snapshot, by connection.
    /// « Connexion à vps-prod… » in the pane of `tab`, while it waits for its session to open.
    pub(super) fn session_connecting(
        &self,
        tab: &super::tab::Tab,
    ) -> Option<crate::snapshot::ConnectingView> {
        let at = RemoteLocation::from_path(tab.path())?;
        let live = self.sessions.live.get(&at.connection)?;
        let SessionState::Connecting { step } = &live.state else {
            return None;
        };
        if !live.waiting.iter().any(|job| job.tab == tab.id) {
            return None;
        }
        Some(crate::snapshot::ConnectingView {
            title: session::connecting_title(&live.connection.name),
            target: live.connection.target(),
            step: step.clone(),
            connection: Some(at.connection),
        })
    }

    pub(crate) fn sessions_view(&self) -> Vec<SessionView> {
        let view = |live: &Live| session_view(live, self.old_settings(live));
        self.sessions.live.values().map(view).collect()
    }
}

impl Core {
    /// Whether `live` runs on settings that « Appliquer » has changed since, its bastion's
    /// included.
    fn old_settings(&self, live: &Live) -> bool {
        (self.book.find(live.connection.id)).is_some_and(|saved| {
            saved.session_differs(&live.connection) || self.bastion_changed(live, saved)
        })
    }

    /// [`Self::old_settings`], or the `ProxyJump` of `~/.ssh/config` changed since: the secret
    /// kept for the connection may then be the new way's. Reads that file, never for a
    /// snapshot.
    fn moved_on(&self, live: &Live) -> bool {
        self.old_settings(live)
            || (self.book.find(live.connection.id))
                .filter(|saved| saved.bastion.is_none())
                .is_some_and(|saved| match (self.route_of(saved), &live.hop) {
                    (Ok(None), None) => false,
                    (Ok(Some(now)), Some(hop)) => now.differs(hop),
                    _ => true,
                })
    }

    /// Whether the bastion chosen in `saved` is gone from the list or no longer the one `live`
    /// goes through. A `ProxyJump` is not read again: snapshots are frequent.
    fn bastion_changed(&self, live: &Live, saved: &Connection) -> bool {
        let (Some(hop), Some(chosen)) = (&live.hop, &saved.bastion) else {
            return false;
        };
        (self.bastions.find(chosen)).is_none_or(|b| hop.differs(&b.into()))
    }
}

/// Whether an answer shows that the bastion let through: the session open, what only the server
/// behind says, or the bastion's own word on the way to it. Silence shows nothing: the engine
/// says it too when it could not even start.
fn let_through(result: &Result<(), Refusal>) -> bool {
    match result {
        Ok(()) => true,
        Err(refusal) => {
            asks(refusal)
                || matches!(
                    refusal,
                    Refusal::Refused { .. }
                        | Refusal::BastionForbids { .. }
                        | Refusal::BastionCannotReach { .. }
                )
        }
    }
}

/// Whether the person is asked for this (a secret, a key to trust), by the server or its bastion.
fn asks(refusal: &Refusal) -> bool {
    matches!(
        refusal,
        Refusal::NeedsSecret { .. }
            | Refusal::SecretRefused
            | Refusal::UnknownHost { .. }
            | Refusal::KeyChanged { .. }
    )
}

fn session_view(live: &Live, old_settings: bool) -> SessionView {
    let name = live.connection.name.clone();
    let state = live.state.clone();
    let (mut title, mut target, mut line, mut note, mut button) = (None, None, None, None, None);
    match state {
        SessionState::Connecting { .. } => {
            title = Some(session::connecting_title(&name));
            target = Some(live.connection.target());
        }
        SessionState::Open => {}
        SessionState::Slow => note = Some(session::slow_note(&name)),
        SessionState::Lost { tries } => {
            line = Some(session::lost_line(&name, tries));
            button = Some(session::RECONNECT.to_string());
        }
    }
    SessionView {
        id: live.connection.id,
        name,
        state,
        title,
        target,
        line,
        note,
        button,
        question: live.ask.as_ref().map(|ask| question_view(live, ask)),
        keep: live
            .keep
            .then(|| session::keep_label(&live.connection.name)),
        old_settings,
    }
}

fn key(label: &str, value: &str, coral: bool) -> KeyLine {
    KeyLine {
        label: label.to_string(),
        value: value.to_string(),
        coral,
        muted: false,
    }
}

/// A question with its title alone, « Se connecter » and « Annuler ».
fn blank_question(attempt: u64, title: String) -> RemoteQuestion {
    RemoteQuestion {
        kind: RemoteQuestionKind::Secret,
        attempt,
        title,
        warn: false,
        text: plain(""),
        keys: Vec::new(),
        note: None,
        field: false,
        refusal: None,
        remember: None,
        busy: None,
        confirm: "Se connecter".to_string(),
        cancel: "Annuler".to_string(),
        cancel_default: false,
        danger: false,
    }
}

/// The secret of the bastion `hop`, `tried` saying what did not do, `refused` the last one
/// typed: for a session, or for the bastion's own test.
pub(super) fn bastion_secret_question(
    attempt: u64,
    hop: &Hop,
    tried: Option<&str>,
    refused: bool,
) -> RemoteQuestion {
    let slot = hop_slot(hop);
    RemoteQuestion {
        text: session::bastion_prompt(hop, slot, tried),
        field: true,
        refusal: refused.then(|| session::bastion_secret_refused(&hop.name, slot)),
        ..blank_question(attempt, session::bastion_secret_title(&hop.name))
    }
}

/// A server's or a bastion's key never met: for a session, or for a bastion's own test.
pub(super) fn host_new_question(
    attempt: u64,
    title: String,
    host: &str,
    shown: &str,
    known_hosts: &str,
) -> RemoteQuestion {
    RemoteQuestion {
        kind: RemoteQuestionKind::HostNew,
        text: plain(session::HOST_NEW_TEXT),
        keys: vec![key("Hôte", host, false), key("Clé", shown, false)],
        note: Some(session::host_new_note(known_hosts)),
        confirm: "Faire confiance et se connecter".to_string(),
        ..blank_question(attempt, title)
    }
}

fn question_view(live: &Live, ask: &Ask) -> RemoteQuestion {
    let c = &live.connection;
    let bastion = |who: &Party| live.hop.as_ref().filter(|_| *who == Party::Bastion);
    let mut view = blank_question(live.attempt, session::secret_title(&c.name));
    match ask {
        Ask::Secret {
            who,
            tried,
            refused,
            remember,
            trying,
        } => {
            let tried = tried.as_deref();
            let slot = match bastion(who) {
                Some(hop) => {
                    view = bastion_secret_question(live.attempt, hop, tried, *refused);
                    hop_slot(hop)
                }
                None => {
                    let slot = live.slot();
                    view.text = session::secret_prompt(c, slot, tried);
                    view.field = true;
                    view.refusal = refused.then(|| session::secret_refused(&c.name, slot));
                    slot
                }
            };
            view.remember = live.keeps(*who).then(|| RememberView {
                label: session::remember_label(slot),
                checked: *remember,
            });
            view.busy = trying.then(|| session::connecting_title(&c.name));
        }
        Ask::HostNew {
            who,
            host,
            key: k,
            known_hosts,
        } => {
            let title = match bastion(who) {
                Some(hop) => session::bastion_new_title(&hop.name),
                None => session::host_new_title(&c.name),
            };
            view = host_new_question(live.attempt, title, host, k, known_hosts);
        }
        Ask::KeyChanged {
            who,
            known,
            received,
            confirming,
        } => {
            view.kind = RemoteQuestionKind::KeyChanged;
            view.title = match bastion(who) {
                Some(hop) => session::bastion_changed_title(&hop.name),
                None => session::key_changed_title(&c.name),
            };
            view.warn = true;
            view.text = plain(session::KEY_CHANGED_TEXT);
            view.keys = vec![key("Connue", known, false), key("Reçue", received, true)];
            view.note = Some(plain(session::KEY_CHANGED_ADVICE));
            view.confirm = if *confirming {
                "Remplacer".to_string()
            } else {
                "Remplacer l'empreinte…".to_string()
            };
            view.danger = *confirming;
            view.cancel = "Ne pas se connecter".to_string();
            view.cancel_default = true;
        }
        Ask::Certificate { bad, confirming } => {
            let kind = match c.kind() {
                RemoteKind::Ftp => CertFor::Ftp,
                _ => CertFor::Other,
            };
            view.kind = RemoteQuestionKind::Certificate;
            view.title = bad.title();
            view.warn = true;
            view.text = plain(&bad.text(kind));
            let [one, two] = bad.fingerprint_lines();
            view.keys = vec![
                if bad.names.is_empty() {
                    // (no name read: « Noms illisibles », not data of the certificate)
                    KeyLine {
                        muted: true,
                        ..key("Nom", &bad.name(), false)
                    }
                } else {
                    key("Nom", &bad.name(), bad.name_at_fault())
                },
                key("Valide", &bad.valid(), bad.dates_at_fault()),
                key("SHA-256", &one, false),
                key("\u{a0}", &two, false),
            ];
            view.note = Some(plain(BadCertificate::advice(kind)));
            view.confirm = if *confirming {
                "Faire confiance et se connecter".to_string()
            } else {
                "Faire confiance à ce certificat…".to_string()
            };
            view.danger = *confirming;
            view.cancel = "Ne pas se connecter".to_string();
            view.cancel_default = true;
        }
        Ask::Leave { copies } => {
            view.kind = RemoteQuestionKind::Leave;
            view.title = session::leave_title(&c.name);
            view.text = plain(&session::leave_text(&c.name, *copies));
            view.confirm = "Mettre en pause et se déconnecter".to_string();
            view.cancel = "Continuer les copies".to_string();
            view.cancel_default = true;
        }
    }
    view
}
