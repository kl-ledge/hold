//! The bastions of Paramètres › Connexions (spec `2026-12-29-hold-bastions-design.md`, « Les
//! écrans » and « Tester »): their list, their form, « Ajouter », « Appliquer » and
//! « Supprimer », « Tester », and the way a connection goes.
//!
//! « Tester » a bastion signs in to it and leaves. Unlike a connection's, it asks: the key to
//! check, the secret missing or refused. It writes nothing but the key the person trusts; a
//! secret typed in it stays in memory, until « Ajouter » or « Appliquer » keeps it or the test
//! is let go.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::sessions::{bastion_secret_question, hop_slot, host_new_question};
use super::trial::plain;
use super::{Core, Effects, HopJob, KnownKey, KnownKeys, RemoteQuestion, TrialView};
use crate::messages::Alert;
use crate::remote::book::{self, BookError};
use crate::remote::connection::{Field, SftpAuth};
use crate::remote::route::alone;
use crate::remote::ssh_config::host_config;
use crate::remote::{
    Bastion, BastionId, Connection, ConnectionId, ConnectionSettings, FieldError, Hop, Refusal,
    RemoteKind, Secret, SecretSlot, bastion, program_to, session,
};

/// The bastion of a connection is no longer in the list.
const GONE: &str = "Bastion introuvable";
/// Under « Empreinte de l'hôte » while `known_hosts` has none.
const VERIFY_LATER: &str = "Vous la vérifierez à la première ouverture.";
/// There while `known_hosts` cannot be read: not said as a server never met.
const KEYS_UNREADABLE: &str = "Le fichier known_hosts n'est pas lisible.";
/// Under « Supprimer Bastion prod ? ».
const USED_BY_NONE: &str = "Aucune connexion ne passe par lui.";

/// A saved bastion, as Paramètres lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BastionView {
    /// Its identifier (`b1`).
    pub id: BastionId,
    /// Its name.
    pub name: String,
    /// `alice@bastion.exemple.fr`, `:2222` when not 22.
    pub address: String,
    /// How it signs in.
    pub auth: SftpAuth,
    /// The saved connections that choose it, whatever their kind, in the order they are shown.
    pub used_by: Vec<ConnectionId>,
}

/// « Tester » in a bastion's form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BastionTrialView {
    /// The button and the line, as a connection's.
    pub trial: TrialView,
    /// What it asks, over Paramètres. Its `attempt` goes back with the answer
    /// ([`Core::bastion_test_answer`]); « Annuler » is [`Core::bastion_test_clear`].
    pub question: Option<RemoteQuestion>,
}

/// Which way a connection or a bastion goes, for its form. All empty: directly, or by the
/// bastion chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteView {
    /// The bastion of the `ProxyJump` of `~/.ssh/config` (`rebond.exemple.fr`), followed as no
    /// other was chosen.
    pub jump: Option<String>,
    /// The program of the `ProxyCommand` of `~/.ssh/config` (`connect.exe`), which reaches it.
    pub program: Option<String>,
    /// Why it goes nowhere, under the field, in the words of a connection that did not open:
    /// the bastion chosen is gone, `~/.ssh/config` asks for several, or its `ProxyJump` or
    /// `ProxyCommand` does not read.
    pub line: Option<String>,
}

/// What « Ajouter » or « Appliquer » answers, as [`FormAnswer`](super::FormAnswer) for a
/// connection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BastionAnswer {
    /// The bastion added.
    pub id: Option<BastionId>,
    /// « Appliqué. »…, after « Appliquer ».
    pub line: Option<String>,
    /// The refusals under « Nom » and « Adresse », the form staying open.
    pub refusals: Vec<FieldError>,
    /// The bastion was removed meanwhile.
    pub gone: bool,
}

/// What « Supprimer… » shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum BastionDelete {
    /// Connections go through it: it stays.
    Used {
        /// Their names, in the order they are shown.
        names: Vec<String>,
    },
    /// The question, under its title.
    Confirm {
        /// « Aucune connexion ne passe par lui. Son mot de passe retenu est effacé. »
        text: String,
    },
}

/// The fields of a bastion's form ([`bastion_draft`]).
#[derive(Debug, Clone)]
pub struct BastionDraft {
    /// The bastion they make; without a host when the address does not read.
    bastion: Bastion,
    /// It is saved: the form is its own, not a new one's.
    saved: bool,
    /// Why the address does not read.
    refusal: Option<FieldError>,
}

/// The form as the view sends it: `{ id?, name, address, auth, key, remember }`, the address
/// in one text. `None` when it is not an object.
pub fn bastion_draft(form: &Value) -> Option<BastionDraft> {
    let text = |k: &str| form.get(k).and_then(Value::as_str).unwrap_or_default();
    form.as_object()?;
    let saved = BastionId::parse(text("id")).is_some();
    let (place, refusal) = match Bastion::parse_address(text("address")) {
        Ok(place) => (place, None),
        Err(refusal) => ((String::new(), String::new(), 22), Some(refusal)),
    };
    let (user, host, port) = place;
    let bastion = Bastion::read(&json!({
        // (a new one: the list gives it its identifier)
        "id": if saved { text("id") } else { "b1" },
        "name": text("name"),
        "host": host,
        "port": port,
        "user": user,
        "auth": text("auth"),
        "key": text("key"),
        "remember": form.get("remember").and_then(Value::as_bool).unwrap_or(true),
    }))?;
    Some(BastionDraft {
        bastion,
        saved,
        refusal,
    })
}

/// A saved bastion's form, its key in `~/.ssh/known_hosts` still to read.
pub struct BastionForm {
    fields: Value,
    /// Where the bastion is, after `~/.ssh/config`.
    host: String,
    port: u16,
    known_key: Arc<KnownKeys>,
}

impl BastionForm {
    /// The form as the view takes it: `{ id, name, address, auth, key, remember }`, then what it
    /// reads and never sends back: `keeps`, the secrets kept for the bastion, and `hostKey`, its
    /// `key` (`None` when there is none to show) and the line under it (`help`). Never a secret.
    /// Reads the disk: off the state's lock.
    pub fn read(mut self) -> Value {
        let (key, help) = match (self.known_key)(&self.host, self.port) {
            KnownKey::Trusted { key, file } => (Some(key), format!("Lue dans {file}.")),
            KnownKey::NotMet => (None, VERIFY_LATER.to_string()),
            KnownKey::Unreadable => (None, KEYS_UNREADABLE.to_string()),
        };
        self.fields["hostKey"] = json!({ "key": key, "help": help });
        self.fields
    }
}

/// Signs in to a bastion and leaves, off the state's lock; the answer comes back through
/// [`Core::on_bastion_test`], with `attempt`.
#[derive(Debug, Clone)]
pub struct BastionTestJob {
    /// The bastion, with its secret and the key the person trusted.
    pub hop: HopJob,
    /// Given back with the answer: an older attempt's is dropped.
    pub attempt: u64,
}

/// What the test of a bastion asks.
#[derive(Debug)]
enum Ask {
    HostNew {
        host: String,
        key: String,
        known_hosts: String,
    },
    Secret {
        tried: Option<String>,
        refused: bool,
        /// A secret was typed, and the engine tries it.
        trying: bool,
    },
}

/// « Tester » a bastion, under way or answered.
#[derive(Debug)]
pub(crate) struct BastionTrial {
    attempt: u64,
    /// The bastion as its form was; the address for a name while it has none.
    hop: Hop,
    /// The secret typed in the form.
    typed: Option<Secret>,
    /// The secret given with every attempt: typed, kept, or answered.
    secret: Option<Secret>,
    /// `secret` was typed in the test's own question: kept nowhere yet.
    answered: bool,
    ask: Option<Ask>,
    /// What it found, and whether it is an error; `None` while it goes on.
    line: Option<(Alert, bool)>,
}

impl BastionTrial {
    fn job(&self, trust: Option<String>) -> BastionTestJob {
        BastionTestJob {
            hop: HopJob {
                hop: self.hop.clone(),
                secret: self.secret.clone(),
                trust,
            },
            attempt: self.attempt,
        }
    }

    fn question(&self) -> Option<RemoteQuestion> {
        let name = &self.hop.name;
        Some(match self.ask.as_ref()? {
            Ask::HostNew {
                host,
                key,
                known_hosts,
            } => RemoteQuestion {
                confirm: "Faire confiance et continuer".to_string(),
                ..host_new_question(
                    self.attempt,
                    session::bastion_new_title(name),
                    host,
                    key,
                    known_hosts,
                )
            },
            Ask::Secret {
                tried,
                refused,
                trying,
            } => RemoteQuestion {
                // (a form without « Retenir » for it, that of the SSH agent, keeps none)
                note: Some(plain(&session::bastion_test_note(
                    hop_slot(&self.hop),
                    self.hop.secret_slot().is_some(),
                ))),
                busy: trying.then(|| session::bastion_connecting(name)),
                confirm: "Continuer".to_string(),
                ..bastion_secret_question(self.attempt, &self.hop, tried.as_deref(), *refused)
            },
        })
    }
}

impl Core {
    /// The saved bastions for the snapshot.
    pub(super) fn bastions_view(&self) -> Vec<BastionView> {
        let view = |b: &Bastion| BastionView {
            id: b.id,
            name: b.name.clone(),
            address: b.address(),
            auth: b.auth,
            used_by: self.used_by(b.id).iter().map(|c| c.id).collect(),
        };
        self.bastions.all().iter().map(view).collect()
    }

    /// [`ConnectionView::via`](super::ConnectionView::via) of `c`.
    pub(super) fn via(&self, c: &Connection) -> Option<String> {
        // (the only kind that goes through one yet: any other connects directly)
        let chosen = (c.bastion.as_ref()).filter(|_| c.kind() == RemoteKind::Sftp)?;
        let bastion = self.bastions.usable(chosen);
        Some(bastion.map_or_else(|| GONE.to_string(), |b| b.name.clone()))
    }

    /// The saved connections that choose `id`, in the order they are shown: those of the kinds
    /// that do not use it yet too, whose settings would name a bastion gone.
    fn used_by(&self, id: BastionId) -> Vec<&Connection> {
        let chosen = |c: &Connection| c.bastion.as_deref().and_then(BastionId::parse);
        let mut all = self.book.displayed();
        all.retain(|c| chosen(c) == Some(id));
        all
    }

    fn bastion(&self, id: BastionId) -> Option<&Bastion> {
        self.bastions.all().iter().find(|b| b.id == id)
    }

    /// Which way `draft`, a connection's form saved or not, goes. Reads `~/.ssh/config`: asked
    /// by the form, never for a snapshot.
    pub fn connection_route(&self, draft: &Connection) -> RouteView {
        let nothing = RouteView::default();
        let direct = || match &draft.settings {
            ConnectionSettings::Sftp {
                host, port, user, ..
            } => program_to(host, *port, user, &(self.env.ssh_config)()),
            _ => Ok(None),
        };
        let way = (self.route_of(draft)).and_then(|hop| match hop {
            Some(hop) => Ok((Some(hop), None)),
            None => Ok((None, direct()?)),
        });
        match way {
            Ok((None, program)) => RouteView { program, ..nothing },
            Ok((Some(hop), _)) => RouteView {
                jump: (hop.id.is_none()).then(|| bastion::address(&hop.user, &hop.host, hop.port)),
                ..nothing
            },
            Err(refusal) => RouteView {
                line: session::refusal_alert(&refusal, draft).map(|alert| alert.text()),
                ..nothing
            },
        }
    }

    /// Which way `draft`, a bastion's form saved or not, is reached; nothing of an address that
    /// does not read. Reads `~/.ssh/config`, as [`Self::connection_route`].
    pub fn bastion_route(&self, draft: &BastionDraft) -> RouteView {
        let b = &draft.bastion;
        if draft.refusal.is_some() {
            return RouteView::default();
        }
        let config = (self.env.ssh_config)();
        let way =
            alone(&b.host, &config).and_then(|()| program_to(&b.host, b.port, &b.user, &config));
        match way {
            Ok(program) => RouteView {
                program,
                ..RouteView::default()
            },
            Err(refusal) => {
                let name = match b.name.trim() {
                    "" => b.address(),
                    name => name.to_string(),
                };
                RouteView {
                    line: Some(session::bastion_tried(&name, "", &refusal).text()),
                    ..RouteView::default()
                }
            }
        }
    }

    /// Bastion `id` for its form, all but its key, which [`BastionForm::read`] reads once the
    /// state's lock is released. `None` for a bastion removed meanwhile.
    pub fn bastion_form(&self, id: BastionId) -> Option<BastionForm> {
        let b = self.bastion(id)?;
        let kept = self.bastion_keeps(b);
        let config = (self.env.ssh_config)();
        let (host, port) = host_config(&config, &b.host).place(&b.host, b.port);
        let fields = json!({
            "id": b.id,
            "name": b.name,
            "address": b.address(),
            "auth": b.auth.written(),
            "key": b.key,
            "remember": b.remember,
            "keeps": {
                "password": kept.contains(&SecretSlot::Password),
                "passphrase": kept.contains(&SecretSlot::Passphrase),
            },
        });
        Some(BastionForm {
            fields,
            host,
            port,
            known_key: self.env.known_key.clone(),
        })
    }

    /// The secrets kept for `b` at its address, none of them read. A store that does not
    /// answer keeps none.
    fn bastion_keeps(&self, b: &Bastion) -> Vec<SecretSlot> {
        let server = Hop::from(b).server();
        let holds = |slot: &SecretSlot| {
            let target = slot.bastion_target(b.id);
            matches!(self.env.secrets.holds(&target, &server), Ok(true))
        };
        BASTION_SLOTS.into_iter().filter(holds).collect()
    }

    /// The refusals under the fields of `draft`, for the bastion `me` or a new one.
    fn bastion_refusals(&self, draft: &BastionDraft, me: Option<BastionId>) -> Vec<FieldError> {
        let mut all = self.bastions.refusals(&draft.bastion, me);
        if let Some(refusal) = &draft.refusal {
            all.retain(|e| e.field == Field::Name);
            all.push(refusal.clone());
        }
        for e in &mut all {
            if matches!(e.field, Field::Host | Field::Port) {
                e.field = Field::Address;
            }
        }
        all
    }

    /// « Ajouter »: `draft` saved at the end of the list. With « Retenir » ticked, its secret is
    /// kept: the one its test was just let in with, else `typed` in the form.
    pub fn bastion_create(
        &mut self,
        draft: BastionDraft,
        typed: Option<Secret>,
    ) -> (BastionAnswer, Effects) {
        let mut fx = Effects::default();
        let refusals = self.bastion_refusals(&draft, None);
        if !refusals.is_empty() {
            return (refused(refusals), fx);
        }
        let secret = self.secret_to_keep(&draft.bastion, typed);
        let id = match self.bastions.create(draft.bastion) {
            Ok(id) => id,
            Err(e) => return (BastionAnswer::from(e), fx),
        };
        self.keep_bastion_secret(id, secret, &mut fx);
        let answer = BastionAnswer {
            id: Some(id),
            ..BastionAnswer::default()
        };
        (answer, fx)
    }

    /// « Créer le bastion alice@192.0.2.8 », from a connection's « Bastion »: `address` saved
    /// at once, with the SSH agent and its host for a name. Refused as at « Ajouter ».
    pub fn bastion_create_from(&mut self, address: &str) -> BastionAnswer {
        let host = Bastion::parse_address(address).map(|(_, host, _)| host);
        let form = json!({
            "name": self.bastions.free_name(&host.unwrap_or_default()),
            "address": address,
            "auth": SftpAuth::Agent,
        });
        let draft = bastion_draft(&form).expect("an object");
        // (the agent keeps no secret: nothing else to do)
        self.bastion_create(draft, None).0
    }

    /// « Appliquer » on bastion `id`; the secret as at « Ajouter ». Another host, port, user,
    /// sign-in or key, or « Retenir » unticked, first forgets those kept. A session open
    /// through it keeps the old settings until it is disconnected.
    pub fn bastion_apply(
        &mut self,
        id: BastionId,
        draft: BastionDraft,
        typed: Option<Secret>,
    ) -> (BastionAnswer, Effects) {
        let mut fx = Effects::default();
        let Some(before) = self.bastion(id).map(Hop::from) else {
            return (BastionAnswer::from(BookError::Unknown), fx);
        };
        let refusals = self.bastion_refusals(&draft, Some(id));
        if !refusals.is_empty() {
            return (refused(refusals), fx);
        }
        let now = Hop::from(&draft.bastion);
        let secret = self.secret_to_keep(&draft.bastion, typed);
        if let Err(e) = self.bastions.apply(id, draft.bastion) {
            return (BastionAnswer::from(e), fx);
        }
        let moved = !now.signs_in_as(&before);
        if moved || !now.remember {
            self.forget_bastion(id, &mut fx);
        }
        self.keep_bastion_secret(id, secret, &mut fx);
        let name = self.bastion(id).map_or(now.name, |b| b.name.clone());
        let through = self.sessions_through(id, &name);
        let copies = through.iter().map(|c| self.copies_on(*c)).sum();
        let answer = BastionAnswer {
            line: Some(book::applied_line(moved && !through.is_empty(), copies)),
            ..BastionAnswer::default()
        };
        (answer, fx)
    }

    /// The secret « Retenir » keeps for `bastion`, being saved: the one typed in the question
    /// of the test that has just let in, if it was the test of this form, else the one `typed`
    /// in the form.
    fn secret_to_keep(&mut self, bastion: &Bastion, typed: Option<Secret>) -> Option<Secret> {
        let typed = typed.filter(|s| !s.is_empty());
        let hop = Hop::from(bastion);
        let answered = (self.sessions.bastion_trial.as_mut())
            .filter(|t| t.answered && matches!(t.line, Some((_, false))))
            .filter(|t| t.hop.signs_in_as(&hop) && t.typed == typed)
            .and_then(|t| t.secret.take());
        answered.or(typed)
    }

    /// Keeps `secret` for bastion `id`, with « Retenir » ticked. Windows refusing does not
    /// block: the alert line says so.
    fn keep_bastion_secret(&mut self, id: BastionId, secret: Option<Secret>, fx: &mut Effects) {
        let hop = self.bastion(id).filter(|b| b.remember).map(Hop::from);
        let (Some(hop), Some(secret)) = (hop, secret) else {
            return;
        };
        // (its form shows « Retenir » for these only: none with the SSH agent)
        let Some(slot) = hop.secret_slot() else {
            return;
        };
        let target = slot.bastion_target(id);
        if let Err(e) = (self.env.secrets).put(&target, &hop.server(), &secret) {
            self.alert_line(&e.alert(slot), fx);
        }
    }

    /// Forgets the secrets kept for bastion `id`. Windows refusing does not block: the alert
    /// line says so.
    fn forget_bastion(&mut self, id: BastionId, fx: &mut Effects) {
        let mut failed = Vec::new();
        let mut first = None;
        for slot in BASTION_SLOTS {
            if let Err(e) = self.env.secrets.delete(&slot.bastion_target(id)) {
                failed.push(slot);
                first.get_or_insert(e);
            }
        }
        if let Some(e) = first {
            self.alert_line(&e.forgotten(&failed), fx);
        }
    }

    /// What « Supprimer… » shows for bastion `id`; `None` once it is gone.
    pub fn bastion_delete_question(&self, id: BastionId) -> Option<BastionDelete> {
        let b = self.bastion(id)?;
        let names: Vec<String> = (self.used_by(id).iter()).map(|c| c.name.clone()).collect();
        if !names.is_empty() {
            return Some(BastionDelete::Used { names });
        }
        let erased = book::kept_erased(&self.bastion_keeps(b));
        Some(BastionDelete::Confirm {
            text: match erased {
                Some(erased) => format!("{USED_BY_NONE} {erased}"),
                None => USED_BY_NONE.to_string(),
            },
        })
    }

    /// « Supprimer »: bastion `id` goes with the secrets kept for it. Nothing while a
    /// connection chooses it. A session open through it goes on.
    pub fn bastion_delete(&mut self, id: BastionId) -> Effects {
        let mut fx = Effects::default();
        if self.used_by(id).is_empty() && self.bastions.delete(id).is_some() {
            self.forget_bastion(id, &mut fx);
        }
        fx
    }

    /// « Tester » `draft` as it is, with the secret `typed` in the form, else the one kept for
    /// the bastion when nothing it signs in with has changed. A test under way is replaced.
    pub fn bastion_test(&mut self, draft: BastionDraft, typed: Option<Secret>) -> Effects {
        let mut fx = Effects::default();
        let typed = typed.filter(|s| !s.is_empty());
        let mut hop = Hop::from(&draft.bastion);
        if !draft.saved {
            hop.id = None;
        }
        hop.name = hop.name.trim().to_string();
        if hop.name.is_empty() {
            hop.name = draft.bastion.address();
        }
        // (nothing is tried of a form that does not read, nor of a bastion behind another)
        let line = match draft.refusal {
            Some(refusal) => Some(plain(&refusal.text)),
            None => (alone(&hop.host, &(self.env.ssh_config)()).err())
                .map(|refusal| session::bastion_tried(&hop.name, "", &refusal)),
        };
        let kept = || {
            let saved = self.bastion(hop.id?)?;
            Hop::from(saved)
                .signs_in_as(&hop)
                .then(|| self.hop_secret(&hop))?
        };
        let secret = typed.clone().or_else(kept);
        let trial = BastionTrial {
            attempt: self.sessions.next(),
            hop,
            typed,
            secret,
            answered: false,
            ask: None,
            line: line.map(|line| (line, true)),
        };
        if trial.line.is_none() {
            fx.test_bastion.push(trial.job(None));
        }
        self.sessions.bastion_trial = Some(trial);
        fx
    }

    /// The answer to the question of the test, drawn for `attempt`: `secret`, « Continuer », or
    /// `None`, « Faire confiance et continuer » with the key shown. The bastion is tried again.
    /// Nothing for an older question, nor while the last secret is tried.
    pub fn bastion_test_answer(&mut self, attempt: u64, secret: Option<Secret>) -> Effects {
        let mut fx = Effects::default();
        let next = self.sessions.next();
        let trial = self.sessions.bastion_trial.as_mut();
        let Some(trial) = trial.filter(|t| t.attempt == attempt) else {
            return fx;
        };
        let trust = match (&mut trial.ask, secret) {
            (Some(Ask::HostNew { key, .. }), None) => {
                let key = std::mem::take(key);
                trial.ask = None;
                Some(key)
            }
            (Some(Ask::Secret { trying, .. }), Some(secret)) if !*trying => {
                *trying = true;
                trial.secret = Some(secret);
                trial.answered = true;
                None
            }
            _ => return fx,
        };
        trial.attempt = next;
        fx.test_bastion.push(trial.job(trust));
        fx
    }

    /// The form closed or changed, or « Annuler » in the question: the test is let go, with the
    /// secret typed in it.
    pub fn bastion_test_clear(&mut self) {
        self.sessions.bastion_trial = None;
    }

    /// The engine's answer to the test `attempt`: it let in, it asks (a key never met, a
    /// secret), or it did not do, a changed key included. Nothing for an older attempt, nor once
    /// the test was let go.
    pub fn on_bastion_test(&mut self, attempt: u64, result: Result<(), Refusal>) -> Effects {
        let fx = Effects::default();
        let trial = self.sessions.bastion_trial.as_mut();
        let Some(trial) = trial.filter(|t| t.attempt == attempt && t.line.is_none()) else {
            return fx;
        };
        let before = trial.ask.take();
        let (address, refusal) = match result {
            Ok(()) => {
                trial.line = Some((plain(session::BASTION_REACHED), false));
                return fx;
            }
            Err(Refusal::AtBastion {
                address, refusal, ..
            }) => (address, *refusal),
            // (the engine could not even start)
            Err(refusal) => (format!("{}:{}", trial.hop.host, trial.hop.port), refusal),
        };
        // (the one it had, if any, did not do; a key to trust comes before it)
        if !matches!(refusal, Refusal::UnknownHost { .. }) {
            trial.secret = None;
        }
        let ask = match refusal {
            Refusal::UnknownHost {
                host,
                key,
                known_hosts,
            } => Ask::HostNew {
                host,
                key,
                known_hosts,
            },
            Refusal::NeedsSecret { tried } => Ask::Secret {
                tried,
                refused: false,
                trying: false,
            },
            Refusal::SecretRefused => Ask::Secret {
                tried: match before {
                    Some(Ask::Secret { tried, .. }) => tried,
                    _ => None,
                },
                refused: true,
                trying: false,
            },
            refusal => {
                let line = session::bastion_tried(&trial.hop.name, &address, &refusal);
                trial.line = Some((line, true));
                return fx;
            }
        };
        trial.ask = Some(ask);
        fx
    }

    /// « Tester » a bastion for the snapshot.
    pub(super) fn bastion_trial_view(&self) -> Option<BastionTrialView> {
        let trial = self.sessions.bastion_trial.as_ref()?;
        let failed = matches!(trial.line, Some((_, true)));
        let line = trial.line.as_ref().map(|(line, _)| line.clone());
        Some(BastionTrialView {
            trial: TrialView::of(line, failed),
            question: trial.question(),
        })
    }
}

/// The secrets a bastion may keep.
const BASTION_SLOTS: [SecretSlot; 2] = [SecretSlot::Password, SecretSlot::Passphrase];

fn refused(refusals: Vec<FieldError>) -> BastionAnswer {
    BastionAnswer {
        refusals,
        ..BastionAnswer::default()
    }
}

impl From<BookError> for BastionAnswer {
    fn from(e: BookError) -> Self {
        match e {
            BookError::Unknown => Self {
                gone: true,
                ..Self::default()
            },
            BookError::Fields(refusals) => refused(refusals),
        }
    }
}
