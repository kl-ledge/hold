//! The question at closing (PR 8b3, spec l.398; maquette `fermeture-non-renvoyes`, validated by
//! the owner on 2026-12-28): when Hold closes while copies opened by F4 have changes their server
//! does not (their last send did not go, or one is under way), ONE window asks about all of them,
//! before « Des copies sont en cours »:
//! - « Renvoyer » / « Tout renvoyer » (by default): they are sent, the window saying so with its
//!   buttons off; once the sends end Hold closes, a copy whose send failed kept for the next
//!   launch's « Modifications non renvoyées » (owner's decision 1);
//! - « Garder la copie » / « Garder les copies », Escape and the window's cross (decision 2): Hold
//!   closes, the copies kept for the next launch;
//! - « Abandonner les changements… »: a confirmation, then the copies go to the recycle bin and Hold
//!   closes; « Annuler » goes back to the question. Refused while a send reads a copy.
//!
//! The question is asked only once the view has said it shows it ([`Core::close_unsent_shown`],
//! PR 9): until then Hold closes as before, the copies coming back at the next launch.

use serde::{Deserialize, Serialize};

use super::ops::Origin;
use super::{Core, Effects};
use crate::format::datetime_fr;
use crate::ops::{OpId, Source, Work};
use crate::path;
use crate::remote::{Address, RemoteLocation};

/// A copy the question asks about (`Snapshot.closeUnsent.copies`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseUnsentView {
    /// `nginx.conf`.
    pub file: String,
    /// `vps-prod`.
    pub server: String,
    /// When it was last saved: `09:41`.
    pub modified: String,
    /// `sftp://vps-prod/etc/nginx/nginx.conf`.
    pub to: String,
    /// The copy's path on this PC.
    pub copy: String,
    /// A send of it is under way.
    pub sending: bool,
    /// « nginx.conf modifié n'a pas été renvoyé à vps-prod. »
    pub text: String,
}

/// The question at closing, while it is asked (`Snapshot.closeUnsent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseUnsent {
    /// In the order they were changed.
    pub copies: Vec<CloseUnsentView>,
    /// « Renvoyer » was answered: the sends go, the buttons are off.
    pub sending: bool,
    /// « Abandonner les changements… » waits for its confirmation.
    pub abandon: bool,
}

/// An answer to the question at closing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseChoice {
    /// « Renvoyer », « Tout renvoyer ».
    Send,
    /// « Garder la copie », « Garder les copies », Escape, the cross.
    Keep,
    /// « Abandonner les changements… »: asks for a confirmation first.
    Abandon,
}

/// The question at closing, while it is asked.
#[derive(Debug, Clone, Default)]
pub(super) struct Closing {
    /// The copies asked about, by their edition's folder.
    pub(super) copies: Vec<std::path::PathBuf>,
    /// The abandon waits for its confirmation.
    pub(super) abandon: bool,
    /// « Renvoyer » answered: the sends it waits for.
    pub(super) sends: Option<Vec<OpId>>,
    /// The abandoned copies going to the recycle bin: Hold closes once they are there, not
    /// through « Des copies sont en cours ».
    pub(super) binning: Option<OpId>,
}

impl Core {
    /// The view shows the question at closing (PR 9, at its start): from now on it is asked.
    pub fn close_unsent_shown(&mut self) -> Effects {
        self.ops.close_unsent_shown = true;
        Effects::default()
    }

    /// Whether the question at closing is asked.
    pub fn closing_asked(&self) -> bool {
        self.ops.closing.is_some()
    }

    /// The copies with changes their server does not have, in the order they were changed.
    fn closing_unsent(&self) -> Vec<std::path::PathBuf> {
        let mut editions: Vec<_> = (self.ops.editing.iter())
            .filter(|e| e.unsent || e.sending.is_some() || e.again)
            .collect();
        editions.sort_by_key(|e| e.saved_at);
        editions.into_iter().map(|e| e.dir.clone()).collect()
    }

    /// Closing: asks about the copies not sent, if any and if the view shows the question;
    /// `true` when it asks (or still does).
    pub(super) fn closing_asks(&mut self) -> bool {
        if self.ops.closing.is_some() {
            return true;
        }
        if !self.ops.close_unsent_shown {
            return false;
        }
        let copies = self.closing_unsent();
        if copies.is_empty() {
            return false;
        }
        self.ops.closing = Some(Closing {
            copies,
            ..Closing::default()
        });
        true
    }

    /// The question, for the snapshot; `None` when it is not asked.
    pub(crate) fn close_unsent_view(&self) -> Option<CloseUnsent> {
        let c = self.ops.closing.as_ref()?;
        let tz = &*self.env.tz;
        let copies = (c.copies.iter())
            .filter_map(|dir| {
                let e = self.ops.editing.iter().find(|e| e.dir == *dir)?;
                let file = path::file_name(&e.file).unwrap_or_default().to_string();
                let at = RemoteLocation::from_path(&e.file);
                let known = at
                    .as_ref()
                    .and_then(|at| self.any_connection(at.connection));
                let server = known.map(|k| k.name.clone()).unwrap_or_default();
                let to = match (&at, known) {
                    (Some(at), Some(k)) => {
                        Address::named(k.settings.kind(), &k.name, &at.path).to_string()
                    }
                    _ => e.file.to_string_lossy().into_owned(),
                };
                let modified = e.saved_at.map_or_else(String::new, |ms| {
                    let at = datetime_fr(i64::try_from(ms).unwrap_or(0), tz);
                    at.split_once(' ')
                        .map_or_else(|| at.clone(), |(_, hour)| hour.to_string())
                });
                Some(CloseUnsentView {
                    text: format!("{file} modifié n'a pas été renvoyé à {server}."),
                    sending: e.sending.is_some(),
                    copy: e.copy.to_string_lossy().into_owned(),
                    file,
                    server,
                    modified,
                    to,
                })
            })
            .collect();
        Some(CloseUnsent {
            copies,
            sending: c.sends.is_some(),
            abandon: c.abandon,
        })
    }

    /// Whether a send of one of the copies asked about is under way.
    fn closing_any_sending(&self) -> bool {
        let Some(c) = &self.ops.closing else {
            return false;
        };
        (self.ops.editing.iter()).any(|e| e.sending.is_some() && c.copies.contains(&e.dir))
    }

    /// The answer `choice`, for all the copies at once (one window). Nothing once « Renvoyer »
    /// or a confirmed abandon is under way.
    pub fn answer_close_unsent(&mut self, choice: CloseChoice) -> Effects {
        let mut fx = Effects::default();
        let Some(c) = &self.ops.closing else {
            return fx;
        };
        if c.sends.is_some() || c.binning.is_some() {
            return fx;
        }
        match choice {
            CloseChoice::Keep => self.closing_end(&mut fx),
            // (not while a send reads a copy: its `sending` says why)
            CloseChoice::Abandon => {
                let sending = self.closing_any_sending();
                if let Some(c) = &mut self.ops.closing {
                    c.abandon = !sending;
                }
            }
            CloseChoice::Send => {
                let copies = c.copies.clone();
                let mut sends = Vec::new();
                for dir in copies {
                    let Some(at) = self.ops.editing.iter().position(|e| e.dir == dir) else {
                        continue;
                    };
                    // (a send already going is waited for, not started again)
                    if self.ops.editing[at].sending.is_none() {
                        self.send_edition(at, &mut fx);
                    }
                    sends.extend(self.ops.editing[at].sending);
                }
                if let Some(c) = &mut self.ops.closing {
                    c.abandon = false;
                    c.sends = Some(sends);
                }
                self.closing_next(&mut fx);
            }
        }
        fx
    }

    /// The confirmation's answer: confirmed, the copies' folders go to the recycle bin and Hold
    /// closes once they are there; « Annuler », back to the question. Nothing is binned if a
    /// save since started a send (review M2): back to the question, its `sending` saying why.
    pub fn answer_close_unsent_abandon(&mut self, confirmed: bool) -> Effects {
        let mut fx = Effects::default();
        let sending = self.closing_any_sending();
        let Some(c) = &mut self.ops.closing else {
            return fx;
        };
        if !std::mem::take(&mut c.abandon) || !confirmed || sending {
            return fx;
        }
        let copies = c.copies.clone();
        let sources: Vec<Source> = (copies.iter())
            .map(|dir| Source {
                name: path::file_name(dir).unwrap_or_default().to_string(),
                is_dir: true,
                path: dir.clone(),
            })
            .collect();
        self.ops.editing.retain(|e| !copies.contains(&e.dir));
        let (p, t) = self.active();
        let tab = self.tab(p, t).id;
        let bin = self.start_op(Work::Recycle { sources }, tab, Origin::New, false, &mut fx);
        if let Some(c) = &mut self.ops.closing {
            c.binning = Some(bin);
        }
        self.tick_ops();
        fx
    }

    /// The operation `id` ended: a send « Renvoyer » waited for, or the abandoned copies' bin.
    /// Hold closes once all of them did, sent or not (a copy not sent comes back at the next
    /// launch).
    /// Operation `id` is one of the sends « Renvoyer » at closing waits for.
    pub(super) fn closing_sends(&self, id: OpId) -> bool {
        self.ops
            .closing
            .as_ref()
            .and_then(|c| c.sends.as_ref())
            .is_some_and(|sends| sends.contains(&id))
    }

    pub(super) fn closing_op_done(&mut self, id: OpId, fx: &mut Effects) {
        let Some(c) = &mut self.ops.closing else {
            return;
        };
        if c.binning == Some(id) {
            self.closing_end(fx);
            return;
        }
        if let Some(sends) = &mut c.sends
            && sends.contains(&id)
        {
            sends.retain(|s| *s != id);
            self.closing_next(fx);
        }
    }

    /// The sends « Renvoyer » waits for are over: Hold closes.
    fn closing_next(&mut self, fx: &mut Effects) {
        let over = (self.ops.closing.as_ref())
            .and_then(|c| c.sends.as_ref())
            .is_some_and(Vec::is_empty);
        if over {
            self.closing_end(fx);
        }
    }

    /// The question is answered: Hold closes, past it (« Des copies sont en cours » still asks
    /// for other operations under way).
    fn closing_end(&mut self, fx: &mut Effects) {
        self.ops.closing = None;
        self.ops.closing_answered = true;
        self.quit(fx);
    }
}
