//! The « Mot de passe » window (lot 4): what needs an archive's password waits for it, then goes
//! on. The password goes to the engine as soon as it is typed and stays there
//! (`hold-engine`'s `Passwords`): the state never keeps one.
//!
//! To make something else wait: a variant of [`Waiting`], what it does in the four functions
//! that match on it ([`Core::waits`], [`Core::resume`], [`Core::give_up`], [`Core::cannot`]), and
//! a call of [`Core::ask_password`].
//!
//! The window is shown after the operations' own ([`Core::password_view`]), one at a time, and
//! only while what waits is in sight: a tab behind another asks once it is back in front.

use std::path::{Path, PathBuf};

use super::{Asker, Core, Effects, ListState, ViewToken};
use crate::archive::{ArchiveFault, Password};
use crate::listing::{ListError, TabId};
use crate::messages;
use crate::ops::OpId;
use crate::ops::view::{DialogKind, DialogView, FieldView};
use crate::path;

/// Tries `password` on `archive`, off the window's thread and the state's lock, and keeps it if
/// it is the right one; the answer comes back through [`Core::on_password`] with `ask`.
#[derive(Debug, Clone)]
pub struct PasswordJob {
    /// The window it was typed in.
    pub ask: u64,
    /// The archive.
    pub archive: PathBuf,
    /// The password typed.
    pub password: Password,
}

/// What waits for a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Waiting {
    /// The listing `generation` of tab `tab`, which failed for want of it. The tab stays as the
    /// listing left it: still being read, with its way back.
    Listing { tab: TabId, generation: u64 },
    /// An operation that found its archive locked, before it did anything: it starts again.
    Op(OpId),
    /// The viewer, on the member it asked for with this token.
    Preview(ViewToken),
}

/// A password asked for.
#[derive(Debug, Clone)]
struct Ask {
    /// The window's number ([`DialogView::shown`]).
    shown: u64,
    archive: PathBuf,
    waiting: Waiting,
    /// Under the field: the last password was not the right one.
    refusal: Option<&'static str>,
    /// One was typed, and is being tried.
    trying: bool,
}

/// The passwords asked for, in order.
#[derive(Debug, Default)]
pub(crate) struct Asks(Vec<Ask>);

impl Asks {
    /// No password is asked.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Core {
    /// Opens the password window of `archive` for `waiting`, which goes on once the right one is
    /// typed. `wrong`: the one kept for it, or given with it, was not the right one. Asked again
    /// for the same thing, it is one window.
    pub(super) fn ask_password(&mut self, archive: PathBuf, wrong: bool, waiting: Waiting) {
        let mut asks = std::mem::take(&mut self.asks.0);
        asks.retain(|a| a.waiting != waiting && self.waits(&a.waiting).is_some());
        asks.push(Ask {
            shown: self.next_window(),
            archive,
            waiting,
            refusal: wrong.then_some(messages::WRONG_PASSWORD),
            trying: false,
        });
        self.asks.0 = asks;
    }

    /// Whether `waiting` still waits, and then whether it is in sight.
    pub(super) fn waits(&self, waiting: &Waiting) -> Option<bool> {
        match *waiting {
            Waiting::Listing { tab, generation } => {
                let (p, t) = self.locate(tab)?;
                (self.tab(p, t).awaiting == generation)
                    .then(|| p < self.shown() && self.panes[p].active == t)
            }
            Waiting::Op(id) => self.is_held(id).then_some(true),
            Waiting::Preview(token) => self.views_member(token).then_some(true),
        }
    }

    /// The password is known: `waiting` goes on.
    fn resume(&mut self, waiting: Waiting, fx: &mut Effects) {
        match waiting {
            Waiting::Listing { tab, .. } => {
                if let Some((p, t)) = self.locate(tab) {
                    self.read_again(p, t, fx);
                }
            }
            Waiting::Op(id) => self.start_held(id, fx),
            // (read again with what else shows a member of that archive: `on_password`)
            Waiting::Preview(_) => {}
        }
    }

    /// « Annuler »: `waiting` is given up, without a word.
    fn give_up(&mut self, waiting: Waiting, archive: &Path, fx: &mut Effects) {
        match waiting {
            Waiting::Listing { tab, .. } => {
                if let Some((p, t)) = self.locate(tab) {
                    self.leave_unread(p, t, archive, fx);
                }
            }
            Waiting::Op(id) => {
                self.drop_held(id);
            }
            // (its details stay shown)
            Waiting::Preview(_) => {}
        }
    }

    /// The archive could not even be tried (gone, damaged): `waiting` fails with `error`.
    fn cannot(&mut self, waiting: Waiting, archive: &Path, error: ListError, fx: &mut Effects) {
        match waiting {
            Waiting::Listing { tab, generation } => {
                fx.merge(self.take_failure(tab, generation, error));
            }
            Waiting::Op(id) => {
                let tab = match self.drop_held(id) {
                    Some(Asker::Person(tab)) => tab,
                    // (an agent's never waits for a password)
                    Some(Asker::Agent(_)) | None => return,
                };
                let alert = messages::archive_unread(error, archive, &*self.env.os_message);
                let (p, t) = self.locate(tab).unwrap_or_else(|| self.active());
                self.tab_mut(p, t).alert = Some(alert);
            }
            Waiting::Preview(token) => {
                let why = messages::error_text(error, &*self.env.os_message);
                self.preview_failed(token, &why);
            }
        }
    }

    /// Enter, « Valider » in the password window drawn with `shown`: the password is tried, the
    /// window staying open until the answer ([`on_password`](Self::on_password)). Nothing for a
    /// window replaced since, nor while another one is being tried.
    pub fn password_submit(&mut self, shown: u64, password: Password) -> Effects {
        let mut fx = Effects::default();
        if self.dialog_shown() != shown {
            return fx;
        }
        let ask = self.asks.0.iter_mut().find(|a| a.shown == shown);
        let Some(ask) = ask.filter(|a| !a.trying) else {
            return fx;
        };
        if password.is_empty() {
            ask.refusal = Some(messages::WRONG_PASSWORD);
            return fx;
        }
        ask.refusal = None;
        ask.trying = true;
        fx.passwords.push(PasswordJob {
            ask: shown,
            archive: ask.archive.clone(),
            password,
        });
        fx
    }

    /// Whether the password typed in window `ask` is its archive's, which the engine then keeps:
    /// everything that waits for that archive goes on. A wrong one leaves the window open. Late,
    /// the window closed: nothing.
    pub fn on_password(&mut self, ask: u64, result: Result<(), ListError>) -> Effects {
        let mut fx = Effects::default();
        let Some(at) = self.asks.0.iter().position(|a| a.shown == ask) else {
            return fx;
        };
        match result {
            Err(ListError::Archive(ArchiveFault::PasswordNeeded | ArchiveFault::PasswordWrong)) => {
                let ask = &mut self.asks.0[at];
                ask.refusal = Some(messages::WRONG_PASSWORD);
                ask.trying = false;
            }
            // (stopped by nobody's wish here: it can be typed again)
            Err(ListError::Cancelled) => self.asks.0[at].trying = false,
            Err(error) => {
                let ask = self.asks.0.remove(at);
                self.cannot(ask.waiting, &ask.archive, error, &mut fx);
            }
            Ok(()) => {
                let archive = self.asks.0[at].archive.clone();
                let (its, others) = std::mem::take(&mut self.asks.0)
                    .into_iter()
                    .partition(|a| path::same(&a.archive, &archive));
                self.asks.0 = others;
                self.unlock_preview(&archive);
                for ask in its {
                    if self.waits(&ask.waiting).is_some() {
                        self.resume(ask.waiting, &mut fx);
                    }
                }
            }
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// Escape, « Annuler » in the password window shown, if one is.
    pub(super) fn password_cancel(&mut self) -> Effects {
        let mut fx = Effects::default();
        let Some(shown) = self.asked().map(|a| a.shown) else {
            return fx;
        };
        if let Some(at) = self.asks.0.iter().position(|a| a.shown == shown) {
            let ask = self.asks.0.remove(at);
            if ask.trying {
                fx.password_stops.push(ask.shown);
            }
            self.give_up(ask.waiting, &ask.archive, &mut fx);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The password asked for now; none while an operation asks something (a conflict, the room),
    /// whose window would be over it.
    fn asked(&self) -> Option<&Ask> {
        if self.has_own_question() {
            return None;
        }
        self.asks
            .0
            .iter()
            .find(|a| self.waits(&a.waiting) == Some(true))
    }

    /// The number of the password window shown, if one is.
    pub(super) fn password_shown(&self) -> Option<u64> {
        self.asked().map(|a| a.shown)
    }

    /// The password window, for the snapshot. What was typed is never in it.
    pub(super) fn password_view(&self) -> Option<DialogView> {
        let ask = self.asked()?;
        let name = path::file_name(&ask.archive).unwrap_or_default();
        Some(DialogView {
            kind: DialogKind::Password,
            title: "Mot de passe".to_string(),
            text: messages::password_prompt(name),
            field: Some(FieldView {
                value: String::new(),
                select: [0, 0],
            }),
            secret: true,
            account: None,
            busy: ask.trying.then(|| messages::CHECKING.to_string()),
            on_conflict: None,
            formats: Vec::new(),
            format: None,
            refusal: ask.refusal.map(str::to_string),
            button: "Valider".to_string(),
            cancel: "Annuler".to_string(),
            danger: false,
            note: None,
            names: Vec::new(),
            limit: None,
            flat: None,
            id: ask.shown,
            shown: ask.shown,
        })
    }

    /// Lists tab `t`'s folder again where its listing stopped, its way back kept: the list shown
    /// stays if there was one (Ctrl R).
    pub(super) fn read_again(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let sizes = self.tab(p, t).sizes.names();
        if self.tab(p, t).list.state == ListState::Ready {
            self.relist(p, t, false, fx);
        } else {
            self.list(p, t, fx);
        }
        for name in sizes {
            self.walk_name(p, t, name, fx);
        }
    }
}
