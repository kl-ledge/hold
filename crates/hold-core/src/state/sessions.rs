//! The remote connections' sessions (sources distantes, PR 2c), as « Se connecter à nas »
//! ([`super::accounts`]) does for a share: a tab sent to a remote folder (`<sftp c1>/var/www`,
//! decision 162) whose connection is not open waits while the engine connects, off the
//! window's thread and the state's lock ([`ConnectJob`]); open, its listing starts; refused,
//! the tab goes back to where it was with the alert of the spec. The states (connecting at a
//! step, open, slow, lost and its tries) are in the snapshot, by connection, never a secret.
//!
//! Inert while no kind is offered ([`crate::remote::OFFERED_KINDS`]): no tab reaches a remote
//! folder, so no session opens.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Core, Effects, ListJob};
use crate::listing::ListError;
use crate::remote::book;
use crate::remote::session::{self, Health, Refusal, SessionState};
use crate::remote::{Connection, ConnectionId, RemoteLocation, Secret};

/// Opens a session to `connection` off the state's lock; the steps come back through
/// [`Core::on_remote_step`], the end through [`Core::on_remote_open`], with `attempt`.
#[derive(Debug, Clone)]
pub struct ConnectJob {
    /// The connection, as it is now: an open session keeps these settings until it closes.
    pub connection: Connection,
    /// The secret it signs in with, when the store keeps one for its server (decision 159).
    pub secret: Option<Secret>,
    /// Given back with the answers: an older attempt's are dropped.
    pub attempt: u64,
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
    /// The alert line of a lost session (« La connexion à vps-prod est perdue. Nouvel essai
    /// dans 5 s. »).
    pub line: Option<String>,
    /// « · vps-prod répond lentement », after the listing's count.
    pub note: Option<String>,
    /// « Reconnecter » once the tries are spent.
    pub button: Option<String>,
}

/// A session, open or opening.
#[derive(Debug)]
struct Live {
    connection: Connection,
    state: SessionState,
    attempt: u64,
    /// The listings that wait for it to open (or to come back).
    waiting: Vec<ListJob>,
}

/// The sessions, by connection.
#[derive(Debug, Default)]
pub(crate) struct Sessions {
    live: BTreeMap<ConnectionId, Live>,
    attempts: u64,
}

impl Core {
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
        let Some(connection) = self.book.find(at.connection).cloned() else {
            fx.list.push(job);
            return;
        };
        self.connect(connection, vec![job], fx);
    }

    /// Asks the engine for a session to `connection`, for the listings `waiting`.
    fn connect(&mut self, connection: Connection, waiting: Vec<ListJob>, fx: &mut Effects) {
        self.sessions.attempts += 1;
        let attempt = self.sessions.attempts;
        // (a store that does not answer keeps none: the server asks, as without one)
        let store = self.env.secrets.clone();
        let secret = (connection.secret_slot()).and_then(|slot| {
            book::recall(store.as_ref(), &connection, slot)
                .ok()
                .flatten()
        });
        fx.connect.push(ConnectJob {
            connection: connection.clone(),
            secret,
            attempt,
        });
        self.sessions.live.insert(
            connection.id,
            Live {
                connection,
                state: SessionState::Connecting { step: None },
                attempt,
                waiting,
            },
        );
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

    /// The engine's answer for the session of `id`, `attempt`. Open, the listings that wait
    /// start; refused, each tab that waited goes back to where it was, with the alert of the
    /// spec. Late (another attempt since, the session closed): nothing.
    pub fn on_remote_open(
        &mut self,
        id: ConnectionId,
        attempt: u64,
        result: Result<(), Refusal>,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some(live) = self.sessions.live.get_mut(&id) else {
            return fx;
        };
        if live.attempt != attempt || !matches!(live.state, SessionState::Connecting { .. }) {
            return fx;
        }
        match result {
            Ok(()) => {
                live.state = SessionState::Open;
                let waiting = std::mem::take(&mut live.waiting);
                self.resume_listings(waiting, &mut fx);
            }
            Err(refusal) => {
                let Some(live) = self.sessions.live.remove(&id) else {
                    return fx;
                };
                let alert = session::refusal_alert(&refusal, &live.connection);
                for job in live.waiting {
                    let more = self.take_failure(job.tab, job.generation, ListError::ServerSilent);
                    fx.merge(more);
                    if let Some((p, t)) = self.locate(job.tab)
                        && alert.is_some()
                    {
                        self.tab_mut(p, t).alert = alert.clone();
                    }
                }
            }
        }
        self.follow_preview(&mut fx);
        fx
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
    /// that waited for it still waiting. Nothing while it connects.
    pub fn remote_reconnect(&mut self, id: ConnectionId) -> Effects {
        let mut fx = Effects::default();
        let waiting = match self.sessions.live.remove(&id) {
            Some(live) if matches!(live.state, SessionState::Connecting { .. }) => {
                self.sessions.live.insert(id, live);
                return fx;
            }
            Some(live) => live.waiting,
            None => Vec::new(),
        };
        let Some(connection) = self.book.find(id).cloned() else {
            return fx;
        };
        fx.disconnect.push(id);
        self.connect(connection, waiting, &mut fx);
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

    /// How the session of `id` is; `None` when none is open or opening.
    pub fn session_state(&self, id: ConnectionId) -> Option<&SessionState> {
        self.sessions.live.get(&id).map(|l| &l.state)
    }

    /// The sessions for the snapshot, by connection.
    pub(crate) fn sessions_view(&self) -> Vec<SessionView> {
        (self.sessions.live.values())
            .map(|live| {
                let name = live.connection.name.clone();
                let state = live.state.clone();
                let (mut title, mut line, mut note, mut button) = (None, None, None, None);
                match state {
                    SessionState::Connecting { .. } => {
                        title = Some(session::connecting_title(&name))
                    }
                    SessionState::Open => {}
                    SessionState::Slow => note = Some(session::slow_note(&name)),
                    SessionState::Lost { tries } => {
                        line = Some(session::lost_line(&name, tries));
                        button =
                            (tries >= session::LOST_TRIES).then(|| session::RECONNECT.to_string());
                    }
                }
                SessionView {
                    id: live.connection.id,
                    name,
                    state,
                    title,
                    line,
                    note,
                    button,
                }
            })
            .collect()
    }
}
