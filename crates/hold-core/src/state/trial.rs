//! « Tester » in the form of a connection (sources distantes, PR 2c, decision 167): the engine
//! connects with the fields as they are, lists the start folder, and closes; the form says it
//! on the line of the button (« Connexion réussie en 0,4 s. », or the error in coral). While it
//! tries, the button says « Test… » and the window stays usable. A test opens no session the
//! tabs would use, asks nothing (no secret, no key to trust) and keeps nothing.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Core, Effects, HopJob};
use crate::listing::ListError;
use crate::messages::{self, Alert, Span};
use crate::remote::address::Address;
use crate::remote::book;
use crate::remote::session::{self, Refusal};
use crate::remote::{Connection, Hop, RemoteKind, Secret, SecretSlot, route};

/// Connects to `connection`, lists its start folder and closes, off the state's lock; the
/// answer comes back through [`Core::on_connection_test`], with `attempt`.
#[derive(Debug, Clone)]
pub struct TrialJob {
    /// The fields of the form, as they are (not applied).
    pub connection: Connection,
    /// The secret typed in the form, else the one kept for its server (decision 159).
    pub secret: Option<Secret>,
    /// The bastion it goes through, with the secret kept for it; `None`: directly.
    pub hop: Option<HopJob>,
    /// Given back with the answer: an older test's is dropped.
    pub attempt: u64,
    /// An SMB share with « Un autre compte » whose server Hold is already connected to with
    /// that account (for its tabs): the test lists the share through that connection, never
    /// connects again (which would close it first), and closes nothing (decision 167).
    pub held: bool,
    /// An SMB share with « Un autre compte », no password typed, whose account Windows keeps one
    /// for: Windows connects with it (no password given), as the form's dots say (m-l).
    pub stored: bool,
}

/// What a test that did found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    /// How long it took.
    pub took: Duration,
    /// The account Windows used for an SMB share (PR 5, C), if it says.
    pub account: Option<String>,
    /// The items of an SMB share listed.
    pub count: Option<u64>,
}

impl From<Duration> for Tried {
    fn from(took: Duration) -> Self {
        Self {
            took,
            account: None,
            count: None,
        }
    }
}

/// Why a test did not do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrialFailure {
    /// The session did not open, or needed what a test does not give.
    Refused(Refusal),
    /// It opened, and the start folder could not be listed.
    List(ListError),
    /// Windows did not connect to the SMB server with the account typed (« Un autre compte »,
    /// PR 5): the user or the password, another account Windows is connected with, or another
    /// error.
    Connect(super::ConnectError),
}

/// « Tester » and its line, as the form shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialView {
    /// « Tester », « Test… » while it tries.
    pub button: String,
    /// It tries: the button waits.
    pub busy: bool,
    /// What it found, its subject in Geist Mono; `None` before an answer.
    pub line: Option<Alert>,
    /// The line is an error, in coral.
    pub failed: bool,
    /// The line in pieces, for an SMB connection: the server, the account, the share and the
    /// drive letter in Geist Mono (PR 5). The view shows them rather than `line`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spans: Option<Vec<Span>>,
}

impl TrialView {
    /// A test that found `line`, or that still tries.
    pub(super) fn of(line: Option<Alert>, failed: bool) -> Self {
        let busy = line.is_none();
        Self {
            button: if busy { session::TRYING } else { session::TRY }.to_string(),
            busy,
            line,
            failed,
            spans: None,
        }
    }
}

/// A test, under way or answered.
#[derive(Debug)]
pub(crate) struct Trial {
    attempt: u64,
    /// The connection tried, for the words of its answer.
    connection: Connection,
    /// The bastion it goes through, named by its answer.
    bastion: Option<String>,
    /// It is in the book; else « Créer » comes before « Ouvrir dans le volet ».
    saved: bool,
    line: Option<Alert>,
    failed: bool,
    spans: Option<Vec<Span>>,
}

impl Core {
    /// « Tester » in the form of `draft`: the engine tries its fields as they are, with the
    /// secret `typed` in the form, else the one kept for its server. A test under way is
    /// replaced.
    pub fn connection_test(&mut self, draft: Connection, typed: Option<Secret>) -> Effects {
        self.test_form(draft, typed, true)
    }

    /// [`Core::connection_test`] for a connection not saved yet: its draft's identifier is the
    /// book's next one, perhaps a saved connection's, whose kept secret it must never get
    /// (review-qa m-a): only the secret typed is tried.
    pub fn connection_test_new(&mut self, draft: Connection, typed: Option<Secret>) -> Effects {
        self.test_form(draft, typed, false)
    }

    fn test_form(&mut self, draft: Connection, typed: Option<Secret>, saved: bool) -> Effects {
        let mut fx = Effects::default();
        let store = self.env.secrets.clone();
        let slot = draft.secret_slot();
        // The kept secret only for the server it was kept for, read through the connection as
        // saved: a form changed to another server must not erase it (decision 159 erases a
        // secret asked for by another server, which a test, changing nothing, never does).
        // (a store that does not answer keeps none: the server asks, and the line says so)
        // (the way counts as the server does: the same address behind two bastions may be two
        // machines; both ways by the same reading of `~/.ssh/config`)
        let config = match draft.kind() {
            RemoteKind::Sftp => (self.env.ssh_config)(),
            _ => String::new(),
        };
        // (without hold-s3.exe, or a way to go, nothing is started: the line says so at once)
        let way = match self.component_ready(draft.kind()) {
            true => route(&draft, &self.bastions, &config),
            false => Err(Refusal::ComponentMissing),
        };
        let attempt = self.sessions.next();
        let hop = match way {
            Ok(hop) => hop,
            Err(refusal) => {
                let os_message = self.env.os_message.clone();
                let refused = TrialFailure::Refused(refusal);
                let (line, spans) = failure_line(&draft, saved, refused, &*os_message);
                self.sessions.trial = Some(Trial {
                    attempt,
                    line: Some(line),
                    connection: draft,
                    bastion: None,
                    saved,
                    failed: true,
                    spans,
                });
                return fx;
            }
        };
        let server = draft.server_by(hop.as_ref());
        let secret = typed.or_else(|| {
            let known = self.connection(draft.id).filter(|_| saved)?;
            let known_hop = route(known, &self.bastions, &config).ok()?;
            let target = slot?.target(known.id)?;
            (known.server_by(known_hop.as_ref()) == server)
                .then(|| book::peek(store.as_ref(), &target, &server))?
        });
        let hop = hop.map(|hop: Hop| HopJob {
            secret: self.hop_secret(&hop),
            hop,
            trust: None,
        });
        let bastion = hop.as_ref().map(|job| job.hop.name.clone());
        let held = match self.held_for(&draft) {
            Held::No => false,
            Held::Same => true,
            // Windows takes one account a server: testing another one would close the tabs'
            // connection (decision 167: a test never touches them). Said at once, nothing tried.
            Held::Other { server, user } => {
                self.sessions.trial = Some(Trial {
                    attempt,
                    connection: draft,
                    bastion,
                    saved,
                    line: Some(held_by_tabs(&server, user.as_deref())),
                    failed: true,
                    spans: None,
                });
                return fx;
            }
        };
        self.sessions.trial = Some(Trial {
            attempt,
            connection: draft.clone(),
            bastion,
            saved,
            line: None,
            failed: false,
            spans: None,
        });
        let stored = secret.is_none() && self.windows_keeps_password(&draft);
        fx.test.push(TrialJob {
            connection: draft,
            secret,
            hop,
            attempt,
            held,
            stored,
        });
        fx
    }

    /// For an SMB share with « Un autre compte »: whether Hold is already connected to its server
    /// for the tabs, and with which account. Read from Hold's own list (`hold_has`); the account
    /// from what Windows lists of Hold's connections, unknown counting as another.
    fn held_for(&self, draft: &Connection) -> Held {
        let crate::remote::ConnectionSettings::Smb {
            share,
            account: crate::remote::connection::SmbAccount::Other,
            user,
            ..
        } = &draft.settings
        else {
            return Held::No;
        };
        let Some((_, server)) = super::accounts::address_of(Path::new(share.trim())) else {
            return Held::No;
        };
        let windows = &self.env.windows;
        if !windows.hold_has(&server) {
            return Held::No;
        }
        match windows.hold_user(&server) {
            Some(held) if crate::remote::windows::same_account(&held, user.trim()) => Held::Same,
            held => Held::Other { server, user: held },
        }
    }

    /// The engine's answer to the test `attempt`: what it found (how long it took; for an SMB
    /// share, the account Windows used and the items), or why it did not do. Nothing for an
    /// older test, nor once the form has let it go.
    pub fn on_connection_test(
        &mut self,
        attempt: u64,
        result: Result<impl Into<Tried>, TrialFailure>,
    ) {
        let os_message = self.env.os_message.clone();
        let session_account = self.env.windows.session_account();
        let Some(trial) = self.sessions.trial.as_mut() else {
            return;
        };
        if trial.attempt != attempt || trial.line.is_some() {
            return;
        }
        let kind = trial.connection.kind();
        let refusal = match &result {
            Err(TrialFailure::Refused(refusal)) => Some(refusal.clone()),
            _ => None,
        };
        self.component_answered(kind, refusal.as_ref());
        let Some(trial) = self.sessions.trial.as_mut() else {
            return;
        };
        let ((line, spans), failed) = match result.map(Into::into) {
            Ok(tried) => (
                match &trial.bastion {
                    Some(bastion) => {
                        let line = session::tried_ok_by(bastion, tried.took.as_secs_f64());
                        (plain(&line), None)
                    }
                    None => success_line(&trial.connection, &tried, session_account.as_deref()),
                },
                false,
            ),
            Err(failure) => (
                failure_line(&trial.connection, trial.saved, failure, &*os_message),
                true,
            ),
        };
        trial.line = Some(line);
        trial.spans = spans;
        trial.failed = failed;
    }

    /// The form closed, or its fields changed: « Tester » and its line start again.
    pub fn connection_test_clear(&mut self) {
        self.sessions.trial = None;
    }

    /// « Tester » for the snapshot.
    pub(crate) fn trial_view(&self) -> Option<TrialView> {
        let trial = self.sessions.trial.as_ref()?;
        Some(TrialView {
            spans: trial.spans.clone(),
            ..TrialView::of(trial.line.clone(), trial.failed)
        })
    }
}

/// Hold's connection to an SMB server, as « Tester » with « Un autre compte » finds it.
enum Held {
    /// None: the test connects with the account typed, then closes its connection.
    No,
    /// With the account typed: the test lists through it.
    Same,
    /// With another account, to `server` as the address writes it; `user` from Hold's own list
    /// (Windows always has it there).
    Other {
        server: String,
        user: Option<String>,
    },
}

/// The line of a test refused because Hold is connected to `server` with another account, for
/// its tabs: « Hold est déjà connecté à nas avec NAS\\admin. », the words of spec l.133 alone,
/// without its buttons, all in Geist: only paths are in Geist Mono (design-ux,
/// qitem-20261227234325-9188e86d and qitem-20261228024611-272c348a).
fn held_by_tabs(server: &str, user: Option<&str>) -> Alert {
    let Some(user) = user else {
        return plain(&format!("Hold est déjà connecté à {server}."));
    };
    let conflict = crate::ops::view::AccountConflict::Hold {
        user: user.to_string(),
    };
    plain(&messages::account_conflict(&conflict, server))
}

/// What a test that did says: « Connexion réussie en 0,4 s. », or, for an SMB share Windows
/// opened with another account than the session's, « Connexion réussie avec NAS\jdupont :
/// 2 312 éléments dans \\nas\photos. » (PR 5, C), with its pieces.
fn success_line(
    c: &Connection,
    tried: &Tried,
    session_account: Option<&str>,
) -> (Alert, Option<Vec<Span>>) {
    let ok = || (plain(&session::tried_ok(tried.took.as_secs_f64())), None);
    // (S3 without a bucket: its start lists the account's buckets, spec « Tester »)
    if let crate::remote::ConnectionSettings::S3 { bucket, .. } = &c.settings
        && bucket.trim().is_empty()
        && let Some(count) = tried.count
    {
        return (plain(&session::tried_buckets(count)), None);
    }
    let crate::remote::ConnectionSettings::Smb { share, .. } = &c.settings else {
        return ok();
    };
    let (Some(account), Some(count)) = (&tried.account, tried.count) else {
        return ok();
    };
    if session_account.is_some_and(|s| crate::remote::windows::same_account(s, account)) {
        return ok();
    }
    let spans = messages::tried_with_account(account, count, share.trim());
    let line = Alert {
        before: messages::joined(&spans[..3]),
        subject: share.trim().to_string(),
        after: ".".to_string(),
    };
    (line, Some(spans))
}

/// What a test that did not do says, with its pieces when it names an SMB server.
fn failure_line(
    c: &Connection,
    saved: bool,
    failure: TrialFailure,
    os_message: &dyn Fn(u32) -> String,
) -> (Alert, Option<Vec<Span>>) {
    let name = if c.name.trim().is_empty() {
        c.host()
    } else {
        c.name.clone()
    };
    // the form has a field for a password and an S3 secret key, none for a key's passphrase
    // (and an SMB share's password with « Un autre compte », which has no slot of its own)
    let in_form = matches!(
        c.secret_slot(),
        Some(SecretSlot::Password | SecretSlot::SecretKey)
    ) || matches!(
        c.settings,
        crate::remote::ConnectionSettings::Smb {
            account: crate::remote::connection::SmbAccount::Other,
            ..
        }
    );
    let slot = c.secret_slot().unwrap_or(SecretSlot::Password);
    let refusal = match failure {
        TrialFailure::List(error) => {
            // (an S3 account that may not list its buckets, and names none: recette 5.3)
            if matches!(error, ListError::AccessDenied)
                && matches!(&c.settings, crate::remote::ConnectionSettings::S3 { bucket, .. }
                    if bucket.trim().is_empty())
                && c.start.trim_matches('/').is_empty()
            {
                return (plain(crate::remote::kind::refusal::BUCKETS_REFUSED), None);
            }
            let start = match c.start.as_str() {
                "" => "/".to_string(),
                s if s.starts_with('/') => s.to_string(),
                s => format!("/{s}"),
            };
            // an SMB share has no address of Hold's own (no smb:// scheme): the share typed is
            // named, as the line of a test that did says it (review-qa M2)
            let shown = match &c.settings {
                crate::remote::ConnectionSettings::Smb { share, .. } => share.trim().to_string(),
                _ => Address::named(c.kind(), &name, &start).to_string(),
            };
            let line = messages::list_failed(error, Path::new(&shown), os_message)
                .unwrap_or_else(|| plain(""));
            return (line, None);
        }
        // (« Tester » says it short, to fit the form's bottom line)
        // (v0.9.12: a missing component is a fault, said as a silent one)
        TrialFailure::Refused(Refusal::ComponentMissing)
            if !crate::remote::component::CHOSEN_AT_INSTALL =>
        {
            Refusal::ComponentSilent
        }
        TrialFailure::Refused(Refusal::ComponentMissing) => {
            return (plain(crate::remote::component::S3_MISSING_SHORT), None);
        }
        TrialFailure::Refused(refusal) => refusal,
        TrialFailure::Connect(super::ConnectError::Refused) => Refusal::SecretRefused,
        // the words of the window « Se connecter à nas », as they are (design-ux, 1464f2b5)
        TrialFailure::Connect(error) => {
            let server = match &c.settings {
                crate::remote::ConnectionSettings::Smb { share, .. } => {
                    super::accounts::address_of(Path::new(share.trim())).map(|(_, s)| s)
                }
                _ => None,
            }
            .unwrap_or_else(|| c.host());
            let spans = messages::connect_failed_spans(&error, &server, os_message);
            return (plain(&messages::joined(&spans)), Some(spans));
        }
    };
    if let Some(alert) = session::refusal_alert(&refusal, c) {
        return (alert, None);
    }
    let line = plain(&match refusal {
        Refusal::NeedsSecret { .. } => session::secret_asked(&name, slot, in_form),
        Refusal::SecretRefused => session::secret_refused(&name, slot),
        Refusal::UnknownHost { .. } => session::tried_host_new(&name, saved),
        // (a certificate FTPS or S3 refuses: the window of the pane asks, never « Tester »;
        // design-ux, acceptance 1.7)
        Refusal::Certificate(bad) if bad.trust_changed => session::tried_cert_changed(&name),
        Refusal::Certificate(_) => session::tried_cert_new(&name, saved),
        // (what the bastion asks: the pane asks it, never « Tester » a connection)
        Refusal::AtBastion {
            name: bastion,
            refusal,
            ..
        } => session::tried_at_bastion(&bastion, &refusal, saved),
        _ => session::tried_key_changed(&name),
    });
    (line, None)
}

pub(super) fn plain(text: &str) -> Alert {
    Alert {
        before: text.to_string(),
        subject: String::new(),
        after: String::new(),
    }
}
