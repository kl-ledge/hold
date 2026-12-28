//! The question at closing (PR 8b3, spec l.398): when Hold closes while a copy opened by F4 has
//! changes its server does not (its last send did not go, or one is under way), it asks first:
//! « nginx.conf modifié n'a pas été renvoyé à vps-prod. » ; « Renvoyer » (by default), « Garder
//! la copie », « Abandonner les changements » (confirmation). The answers take a list of
//! copies, so that one window for all of them, or one per copy, reads the same intents (the
//! maquette is awaiting the owner's validation). Once every copy is answered, Hold closes as
//! [`Core::quit`] does (« Des copies sont en cours » if sends are going).

use serde::{Deserialize, Serialize};

use super::ops::Origin;
use super::{Core, Effects};
use crate::ops::{Source, Work};
use crate::path;
use crate::remote::RemoteLocation;

/// A copy the question asks about (`Snapshot.closeUnsent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseUnsentView {
    /// Its edition's folder, for the answers.
    pub id: String,
    /// `nginx.conf`.
    pub file: String,
    /// `vps-prod`.
    pub server: String,
    /// « nginx.conf modifié n'a pas été renvoyé à vps-prod. »
    pub text: String,
}

/// An answer to the question at closing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseChoice {
    /// « Renvoyer »: sent now; Hold closes once the sends are done (or asks, as for copies).
    Send,
    /// « Garder la copie »: left as it is; the next launch shows it in « Modifications non
    /// renvoyées ».
    Keep,
    /// « Abandonner les changements »: asks for a confirmation first.
    Abandon,
}

/// The question at closing, while it is asked.
#[derive(Debug, Clone, Default)]
pub(super) struct Closing {
    /// The copies not answered yet, by their edition's folder.
    pub(super) left: Vec<String>,
    /// Those whose abandon waits for its confirmation.
    pub(super) abandon: Vec<String>,
}

impl Core {
    /// The copies with changes their server does not have, by their edition's folder.
    pub(super) fn closing_unsent(&self) -> Vec<String> {
        (self.ops.editing.iter())
            .filter(|e| e.unsent || e.sending.is_some() || e.again)
            .map(|e| e.dir.to_string_lossy().into_owned())
            .collect()
    }

    /// Closing: asks about the copies not sent, if any; `true` when it asks.
    pub(super) fn closing_asks(&mut self) -> bool {
        if self.ops.closing.is_some() {
            return true;
        }
        let left = self.closing_unsent();
        if left.is_empty() {
            return false;
        }
        self.ops.closing = Some(Closing {
            left,
            abandon: Vec::new(),
        });
        true
    }

    /// The copies the question asks about, in the order they were opened.
    pub(crate) fn close_unsent_views(&self) -> Vec<CloseUnsentView> {
        let Some(c) = &self.ops.closing else {
            return Vec::new();
        };
        (c.left.iter())
            .filter_map(|id| {
                let e = self
                    .ops
                    .editing
                    .iter()
                    .find(|e| e.dir.to_string_lossy() == **id)?;
                let file = path::file_name(&e.file).unwrap_or_default().to_string();
                let server = RemoteLocation::from_path(&e.file)
                    .and_then(|at| self.any_connection(at.connection))
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                Some(CloseUnsentView {
                    id: id.clone(),
                    text: format!("{file} modifié n'a pas été renvoyé à {server}."),
                    file,
                    server,
                })
            })
            .collect()
    }

    /// The copies whose abandon waits for its confirmation.
    pub(crate) fn close_unsent_abandon(&self) -> Vec<String> {
        self.ops
            .closing
            .as_ref()
            .map(|c| c.abandon.clone())
            .unwrap_or_default()
    }

    /// The answer `choice` for the copies `ids`; the last one answered, Hold closes.
    pub fn answer_close_unsent(&mut self, ids: &[String], choice: CloseChoice) -> Effects {
        let mut fx = Effects::default();
        let Some(c) = &self.ops.closing else {
            return fx;
        };
        // (an abandon waits while a send reads its copy: it is answered once that ends)
        let sending = |id: &String| {
            (self.ops.editing.iter())
                .any(|e| e.sending.is_some() && e.dir.to_string_lossy() == **id)
        };
        let ids: Vec<String> = (ids.iter())
            .filter(|id| c.left.contains(id) && !c.abandon.contains(id))
            .filter(|id| choice != CloseChoice::Abandon || !sending(id))
            .cloned()
            .collect();
        let Some(c) = &mut self.ops.closing else {
            return fx;
        };
        match choice {
            CloseChoice::Abandon => {
                c.abandon.extend(ids);
                return fx;
            }
            CloseChoice::Keep => c.left.retain(|id| !ids.contains(id)),
            CloseChoice::Send => {
                c.left.retain(|id| !ids.contains(id));
                for id in &ids {
                    self.closing_send(id, &mut fx);
                }
            }
        }
        self.closing_next(&mut fx);
        fx
    }

    /// The confirmation's answer: confirmed, the copies' folders go to the recycle bin;
    /// otherwise back to the question.
    pub fn answer_close_unsent_abandon(&mut self, confirmed: bool) -> Effects {
        let mut fx = Effects::default();
        let Some(c) = &mut self.ops.closing else {
            return fx;
        };
        let abandon = std::mem::take(&mut c.abandon);
        if !confirmed || abandon.is_empty() {
            return fx;
        }
        c.left.retain(|id| !abandon.contains(id));
        let sources: Vec<Source> = (abandon.iter())
            .map(|id| Source {
                name: path::file_name(std::path::Path::new(id))
                    .unwrap_or_default()
                    .to_string(),
                is_dir: true,
                path: id.into(),
            })
            .collect();
        self.ops
            .editing
            .retain(|e| !abandon.contains(&e.dir.to_string_lossy().into_owned()));
        let (p, t) = self.active();
        let tab = self.tab(p, t).id;
        self.start_op(Work::Recycle { sources }, tab, Origin::New, false, &mut fx);
        self.tick_ops();
        self.closing_next(&mut fx);
        fx
    }

    /// Escape, the cross: Hold does not close, nothing is changed.
    pub fn close_unsent_cancel(&mut self) -> Effects {
        self.ops.closing = None;
        Effects::default()
    }

    /// `id` is sent now, unless a send of it is under way (its save during it goes after).
    fn closing_send(&mut self, id: &str, fx: &mut Effects) {
        let Some(at) = (self.ops.editing.iter()).position(|e| e.dir.to_string_lossy() == id) else {
            return;
        };
        if self.ops.editing[at].sending.is_none() {
            self.send_edition(at, fx);
        }
    }

    /// Every copy answered: Hold closes, past this question.
    fn closing_next(&mut self, fx: &mut Effects) {
        if self.ops.closing.as_ref().is_some_and(|c| c.left.is_empty()) {
            self.ops.closing = None;
            self.ops.closing_answered = true;
            self.quit(fx);
        }
    }
}
