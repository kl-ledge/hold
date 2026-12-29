//! « Se connecter à nas »: a server that refuses the Windows account asks for another one. The
//! tab whose folder was refused waits, as for an archive's password ([`super::passwords`]); the
//! account goes to Windows through the engine, which reads the folder again. The state keeps the
//! user's name for the next time, never the password.

use std::path::{Path, PathBuf};

use super::passwords::Waiting;
use super::tab::Tab;
use super::{Core, Effects};
use crate::archive::Password;
use crate::listing::{ListError, TabId};
use crate::messages;
use crate::ops::OpId;
use crate::ops::view::{AccountConflict, AccountView, DialogKind, DialogView};
use crate::path;
use crate::snapshot::ConnectingView;

/// Connects Windows to `address` with an account, off the window's thread and the state's lock;
/// the answer comes back through [`Core::on_account`] with `ask`.
#[derive(Debug, Clone)]
pub struct AccountJob {
    /// The window it was typed in.
    pub ask: u64,
    /// The share refused (`\\nas\photos`), or the server alone for its list of shares.
    pub address: PathBuf,
    /// The server's name.
    pub server: String,
    /// `DOMAINE\utilisateur`, `utilisateur@domaine`, or a name of the server's own.
    pub user: String,
    /// Its password.
    pub password: Password,
    /// Windows keeps it, for Explorer too.
    pub remember: bool,
    /// No password given (`password` is empty): Windows uses the one it keeps for the server
    /// (« Tester » of a connection whose form shows dots, m-l).
    pub stored: bool,
}

/// Gives an SMB share the drive letter of its saved connection, for Hold's session only
/// (`CONNECT_TEMPORARY`, decision 28), with the account Windows already uses for its server; the
/// answer comes back through [`Core::on_letter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetterJob {
    /// The share (`\\nas\photos`).
    pub share: PathBuf,
    /// The letter (`Z`).
    pub letter: char,
}

/// Why Windows did not connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    /// The user or the password.
    Refused,
    /// Windows takes one account a server, and is connected to it with another: Hold's or
    /// another program's.
    Conflict(AccountConflict),
    /// Another system error, by its code.
    Os(u32),
}

/// An account asked for.
#[derive(Debug, Clone)]
struct Ask {
    /// The window's number ([`DialogView::shown`]).
    shown: u64,
    address: PathBuf,
    server: String,
    /// The tab it was asked from: the one refused, or the one an operation was started from.
    tab: TabId,
    /// What waits for the account: that tab's listing, or an operation into a share never
    /// opened, held until then.
    waiting: Waiting,
    user: String,
    remember: bool,
    refusal: Option<String>,
    /// Windows is connected to the server with another account.
    conflict: Option<AccountConflict>,
    /// An account was typed, and Windows is connecting.
    trying: bool,
    /// « Fermer cet accès et réessayer » while copies of that server run: Hold's access closes,
    /// and the account is tried again with this password, once they are over (spec l.133).
    closing: Option<Password>,
}

impl Ask {
    fn waiting(&self) -> Waiting {
        self.waiting.clone()
    }

    /// It waits for a tab's listing, not an operation.
    fn listing(&self) -> bool {
        matches!(self.waiting, Waiting::Listing { .. })
    }
}

/// The accounts asked for, in order.
#[derive(Debug, Default)]
pub(crate) struct Accounts {
    asks: Vec<Ask>,
    /// The last user typed for each server that took it, the server in lower case.
    users: Vec<(String, String)>,
    /// The listings started again by an account Windows took: refused still, it is the share's
    /// doing.
    again: Vec<(TabId, u64)>,
    /// The servers, in lower case, whose Windows password was forgotten (« Oublier le mot de
    /// passe de nas retenu par Windows », PR 5): Hold's accesses close once their copies are over.
    pub(super) servers_closing: Vec<String>,
}

/// The share of `dir`, or the server alone, with the server's name.
pub(super) fn address_of(dir: &Path) -> Option<(PathBuf, String)> {
    let address = path::root(dir)?;
    let server = path::server(&address).or_else(|| path::server(&path::up(&address)?))?;
    Some((address, server))
}

impl Core {
    /// Opens the window for the listing `generation` of tab `tab`, whose server refused `dir`.
    /// `false` when `dir` is on no server.
    pub(super) fn ask_account(&mut self, dir: &Path, tab: TabId, generation: u64) -> bool {
        let Some((address, server)) = address_of(dir) else {
            return false;
        };
        let known = server.to_lowercase();
        let user = self.accounts.users.iter().find(|(s, _)| *s == known);
        let user = user.map(|(_, user)| user.clone()).unwrap_or_default();
        let again = self.accounts.again.contains(&(tab, generation));
        self.accounts.again.retain(|(t, _)| *t != tab);
        let refusal = again.then(|| messages::account_without_access(&address));
        let waiting = Waiting::Listing { tab, generation };
        self.push_ask(address, server, tab, waiting, user, refusal);
        true
    }

    /// Opens the window for operation `id`, started from tab `tab`, which found the share
    /// `address` refusing the session's account before it did anything: the operation is
    /// held, and starts again once Windows takes an account. `false` when `address` is on no
    /// server.
    pub(super) fn ask_account_for_op(&mut self, address: &Path, tab: TabId, id: OpId) -> bool {
        if !self.may_ask_account(address) {
            return false;
        }
        let Some((address, server)) = address_of(address) else {
            return false;
        };
        let known = server.to_lowercase();
        let user = self.accounts.users.iter().find(|(s, _)| *s == known);
        let user = user.map(|(_, user)| user.clone()).unwrap_or_default();
        self.push_ask(address, server, tab, Waiting::Op(id), user, None);
        true
    }

    /// Whether an operation into `address`, whose share refused the session's account, may ask
    /// for another: on a server, and only until an account was taken for it (the share refusing
    /// again is then the operation's own failure, not a window that comes back for ever).
    pub(super) fn may_ask_account(&self, address: &Path) -> bool {
        address_of(address).is_some_and(|(_, server)| {
            let known = server.to_lowercase();
            !self.accounts.users.iter().any(|(s, _)| *s == known)
        })
    }

    fn push_ask(
        &mut self,
        address: PathBuf,
        server: String,
        tab: TabId,
        waiting: Waiting,
        user: String,
        refusal: Option<String>,
    ) {
        let mut asks = std::mem::take(&mut self.accounts.asks);
        let replaced =
            |a: &Ask| a.listing() && a.tab == tab && matches!(waiting, Waiting::Listing { .. });
        asks.retain(|a| !replaced(a) && self.waits(&a.waiting()).is_some());
        asks.push(Ask {
            shown: self.next_window(),
            refusal,
            address,
            server,
            tab,
            waiting,
            user,
            remember: true,
            conflict: None,
            trying: false,
            closing: None,
        });
        self.accounts.asks = asks;
    }

    /// The account asked for now: after the operations' windows and the passwords.
    fn account_asked(&self) -> Option<&Ask> {
        if self.has_own_question() || self.password_shown().is_some() {
            return None;
        }
        let mut asks = self.accounts.asks.iter();
        asks.find(|a| self.waits(&a.waiting()) == Some(true))
    }

    /// The number of the account window shown, if one is.
    pub(super) fn account_shown(&self) -> Option<u64> {
        self.account_asked().map(|a| a.shown)
    }

    /// Enter, « Se connecter » in the account window drawn with `shown`: the window stays open
    /// until Windows' answer ([`on_account`](Self::on_account)). Nothing for a window replaced
    /// since, nor while Windows is connecting.
    pub fn account_submit(
        &mut self,
        shown: u64,
        user: &str,
        password: Password,
        remember: bool,
    ) -> Effects {
        let mut fx = Effects::default();
        if self.dialog_shown() != shown {
            return fx;
        }
        let ask = self.accounts.asks.iter_mut().find(|a| a.shown == shown);
        let Some(ask) = ask.filter(|a| !a.trying && a.closing.is_none()) else {
            return fx;
        };
        ask.user = user.trim().to_string();
        ask.remember = remember;
        if ask.user.is_empty() {
            ask.refusal = Some(messages::USER_NEEDED.to_string());
            return fx;
        }
        ask.refusal = None;
        ask.conflict = None;
        ask.trying = true;
        fx.accounts.push(AccountJob {
            ask: shown,
            address: ask.address.clone(),
            server: ask.server.clone(),
            user: ask.user.clone(),
            password,
            remember,
            stored: false,
        });
        fx
    }

    /// The drive letter of the saved SMB connection `id`, to give its share when it opens (PR 4
    /// opens it): `None` for another kind, a connection without a letter, or the server alone.
    pub fn connection_letter(&self, id: crate::remote::ConnectionId) -> Option<LetterJob> {
        let c = self.book.find(id)?;
        let crate::remote::ConnectionSettings::Smb {
            share,
            letter: Some(letter),
            ..
        } = &c.settings
        else {
            return None;
        };
        let share = PathBuf::from(share.trim());
        path::server(&share).is_none().then_some(LetterJob {
            share,
            letter: letter.to_ascii_uppercase(),
        })
    }

    /// Windows' answer to [`LetterJob`] `job`: refused (Windows' error code), the alert line says
    /// so; the share is open by its address all the same (design-ux, PR 3).
    pub fn on_letter(&mut self, job: &LetterJob, result: Result<(), u32>) -> Effects {
        let mut fx = Effects::default();
        if let Err(code) = result {
            let words = (self.env.os_message)(code);
            let line = messages::letter_not_given(job.letter, &job.share, &words, code);
            self.alert_line(&line, &mut fx);
        }
        fx
    }

    /// The letter to give the share `address` once connected: that of its saved SMB connection.
    fn book_letter(&self, address: &Path) -> Option<LetterJob> {
        (self.book.connections().iter())
            .filter_map(|c| self.connection_letter(c.id))
            .find(|job| path::same(&job.share, address))
    }

    /// Windows' answer to the account typed in window `ask`. Connected (`Ok`: whether the password
    /// was kept as asked), every tab that waits for that server reads its folder again; refused,
    /// the window stays. Late, the window closed: nothing.
    pub fn on_account(&mut self, ask: u64, result: Result<bool, ConnectError>) -> Effects {
        let mut fx = Effects::default();
        let Some(at) = self.accounts.asks.iter().position(|a| a.shown == ask) else {
            return fx;
        };
        let kept = match result {
            Ok(kept) => kept,
            Err(ConnectError::Conflict(conflict)) => {
                let ask = &mut self.accounts.asks[at];
                ask.trying = false;
                ask.refusal = None;
                ask.conflict = Some(conflict);
                return fx;
            }
            Err(error) => {
                let os = self.env.os_message.clone();
                let ask = &mut self.accounts.asks[at];
                ask.trying = false;
                ask.refusal = Some(messages::connect_failed(&error, &ask.server, &*os));
                return fx;
            }
        };
        let (server, user) = {
            let ask = &self.accounts.asks[at];
            (ask.server.to_lowercase(), ask.user.clone())
        };
        self.accounts.users.retain(|(s, _)| *s != server);
        self.accounts.users.push((server.clone(), user));
        // (its letter after the connection, never with it: a letter taken does not keep the
        // share from opening)
        let address = self.accounts.asks[at].address.clone();
        if let Some(job) = self.book_letter(&address) {
            // (given here: no longer waiting for the share's reading, PR 4)
            (self.letters_after).retain(|j| !path::same(&j.share, &job.share));
            fx.letters.push(job);
        }
        self.read_server_again(&server, ask, kept, &mut fx);
        fx
    }

    /// Every tab that waits for `server` (in lower case) reads its folder again; `kept` false
    /// tells, in the tab of window `ask`, that the password was not kept as asked.
    fn read_server_again(&mut self, server: &str, ask: u64, kept: bool, fx: &mut Effects) {
        let (its, others) = std::mem::take(&mut self.accounts.asks)
            .into_iter()
            .partition(|a| a.server.to_lowercase() == server);
        self.accounts.asks = others;
        for one in its {
            if self.waits(&one.waiting()).is_none() {
                continue;
            }
            if let Waiting::Op(id) = one.waiting {
                self.start_held(id, fx);
                if !kept && one.shown == ask {
                    let (p, t) = self.locate(one.tab).unwrap_or_else(|| self.active());
                    self.say(p, t, &messages::password_not_kept(&one.server));
                }
                continue;
            }
            let Some((p, t)) = self.locate(one.tab) else {
                continue;
            };
            self.read_again(p, t, fx);
            let awaited = self.tab(p, t).awaiting;
            self.accounts.again.retain(|(tab, _)| *tab != one.tab);
            self.accounts.again.push((one.tab, awaited));
            if !kept && one.shown == ask {
                self.say(p, t, &messages::password_not_kept(&one.server));
            }
        }
        self.follow_preview(fx);
    }

    /// Enter, the main button of the account window drawn with `shown` while Windows is
    /// connected to the server with another account:
    /// - Hold's (« Fermer cet accès et réessayer »): the other tabs on that server go back to a
    ///   local folder, then the account typed, with `password`, is tried again; Hold's access
    ///   closes first. While copies of that server run, all that waits for them to be over
    ///   (« Fermeture de l'accès à nas après la copie en cours… », spec l.133);
    /// - another program's (« Ouvrir avec le compte déjà connecté »): the window closes and the
    ///   tabs that wait for that server read their folder with the account connected.
    ///
    /// Nothing for a window replaced since, nor without a conflict.
    pub fn account_conflict_accept(&mut self, shown: u64, password: Password) -> Effects {
        let mut fx = Effects::default();
        if self.dialog_shown() != shown {
            return fx;
        }
        let Some(at) = self.accounts.asks.iter().position(|a| a.shown == shown) else {
            return fx;
        };
        let Some(conflict) = self.accounts.asks[at].conflict.clone() else {
            return fx;
        };
        let server = self.accounts.asks[at].server.to_lowercase();
        match conflict {
            AccountConflict::Other { .. } => self.read_server_again(&server, shown, true, &mut fx),
            AccountConflict::Hold { .. } => {
                // (its access still serves copies: closed once they are over, spec l.133)
                if self.accounts.asks[at].closing.is_some() {
                    return fx;
                }
                if self.copies_on_server(&server) > 0 {
                    let ask = &mut self.accounts.asks[at];
                    ask.refusal = None;
                    ask.closing = Some(password);
                    return fx;
                }
                self.close_and_retry(at, password, &mut fx);
            }
        }
        fx
    }

    /// The copies of the server of a window waiting to close Hold's access are over (done,
    /// failed or cancelled): the access closes and the account is tried again.
    pub(super) fn close_when_free(&mut self, fx: &mut Effects) {
        self.close_servers_when_free(fx);
        let free = self.accounts.asks.iter().position(|a| {
            a.closing.is_some() && self.copies_on_server(&a.server.to_lowercase()) == 0
        });
        if let Some(at) = free
            && let Some(password) = self.accounts.asks[at].closing.take()
        {
            self.close_and_retry(at, password, fx);
        }
    }

    /// « Fermer cet accès et réessayer » with no copy of that server under way: the other tabs
    /// on it go back to a local folder, and the account of window `at` is tried again with
    /// `password` (the engine closes Hold's access first).
    fn close_and_retry(&mut self, at: usize, password: Password, fx: &mut Effects) {
        let ask = &self.accounts.asks[at];
        let (server, shown) = (ask.server.to_lowercase(), ask.shown);
        let waiting = ask.listing().then_some(ask.tab);
        self.leave_server(&server, waiting, fx);
        let ask = &mut self.accounts.asks[at];
        ask.conflict = None;
        ask.trying = true;
        fx.accounts.push(AccountJob {
            ask: shown,
            address: ask.address.clone(),
            server: ask.server.clone(),
            user: ask.user.clone(),
            password,
            remember: ask.remember,
            stored: false,
        });
        self.follow_preview(fx);
    }

    /// The tabs on `server` (in lower case) but `keep` go back to a local folder: Hold's access
    /// to it closes.
    pub(super) fn leave_server(&mut self, server: &str, keep: Option<TabId>, fx: &mut Effects) {
        let off = |path: &Path| {
            crate::remote::RemoteLocation::from_path(path).is_none()
                && address_of(path).is_none_or(|(_, s)| s.to_lowercase() != server)
        };
        for (p, t) in self.tabs_on_server(server) {
            if Some(self.tab(p, t).id) != keep {
                self.tab_back(p, t, &off, fx);
            }
        }
    }

    /// The listing `generation` of tab `tab` reached `step` on its way to an SMB server.
    /// Returns whether the state changed; dropped when late.
    pub fn on_step(&mut self, tab: TabId, generation: u64, step: &str) -> bool {
        let Some((p, t)) = self.locate(tab) else {
            return false;
        };
        let tab = self.tab_mut(p, t);
        if tab.reading != Some(generation) {
            return false;
        }
        tab.step = Some((generation, step.to_string()));
        true
    }

    /// « Connexion à nas… » in tab `tab`'s pane, while a server is reached for its folder: the
    /// account window open for it, a step of its listing on an SMB server, or the session it
    /// waits for.
    pub(crate) fn connecting_view(&self, tab: &Tab) -> Option<ConnectingView> {
        let smb = |address: &Path, server: &str, step: Option<String>| ConnectingView {
            title: format!("Connexion à {server}…"),
            target: address.to_string_lossy().into_owned(),
            step,
            connection: None,
        };
        let ask = (self.accounts.asks.iter())
            .find(|a| a.listing() && a.tab == tab.id && self.waits(&a.waiting()).is_some());
        if let Some(ask) = ask {
            let step = Some(crate::listing::STEP_ACCOUNT.to_string());
            return Some(smb(&ask.address, &ask.server, step));
        }
        if let Some(view) = self.session_connecting(tab) {
            return Some(view);
        }
        let (generation, step) = tab.step.as_ref()?;
        if tab.reading != Some(*generation) {
            return None;
        }
        let (address, server) = address_of(tab.path())?;
        Some(smb(&address, &server, Some(step.clone())))
    }

    /// The tabs whose folder is on `server` (in lower case), its list of shares included.
    fn tabs_on_server(&self, server: &str) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (p, pane) in self.panes.iter().enumerate() {
            for (t, tab) in pane.tabs.iter().enumerate() {
                let on = address_of(tab.path()).is_some_and(|(_, s)| s.to_lowercase() == server);
                if on {
                    out.push((p, t));
                }
            }
        }
        out
    }

    /// Escape, « Annuler » in the account window shown, if one is: the tab goes back to where it
    /// was, with the alert of a folder refused.
    pub(super) fn account_cancel(&mut self) -> Effects {
        let Some(shown) = self.account_shown() else {
            return Effects::default();
        };
        let Some(at) = self.accounts.asks.iter().position(|a| a.shown == shown) else {
            return Effects::default();
        };
        let ask = self.accounts.asks.remove(at);
        let mut fx = match ask.waiting {
            Waiting::Listing { tab, generation } => {
                self.take_failure(tab, generation, ListError::AccessDenied)
            }
            // (the operation does not start, without a word, as for an archive's password)
            Waiting::Op(id) => {
                self.drop_held(id);
                Effects::default()
            }
            Waiting::Preview(_) => Effects::default(),
        };
        self.follow_preview(&mut fx);
        fx
    }

    /// The account window, for the snapshot. The password typed is never in it.
    pub(super) fn account_view(&self) -> Option<DialogView> {
        let ask = self.account_asked()?;
        Some(DialogView {
            kind: DialogKind::Account,
            title: format!("Se connecter à {}", ask.server),
            text: match &ask.conflict {
                Some(c) => messages::account_conflict(c, &ask.server),
                None => messages::account_prompt(&ask.server),
            },
            field: None,
            secret: false,
            account: Some(AccountView {
                user: ask.user.clone(),
                remember: ask.remember,
                conflict: ask.conflict.clone(),
            }),
            busy: match &ask.closing {
                Some(_) => Some(messages::account_closing(
                    &ask.server,
                    self.copies_on_server(&ask.server.to_lowercase()),
                )),
                None => ask.trying.then(|| format!("Connexion à {}…", ask.server)),
            },
            on_conflict: None,
            formats: Vec::new(),
            format: None,
            refusal: ask.refusal.clone(),
            button: match &ask.conflict {
                Some(AccountConflict::Hold { .. }) => "Fermer cet accès et réessayer",
                Some(AccountConflict::Other { .. }) => "Ouvrir avec le compte déjà connecté",
                None => "Se connecter",
            }
            .to_string(),
            cancel: "Annuler".to_string(),
            danger: false,
            note: Some(messages::ACCOUNT_NOTE.to_string()),
            names: Vec::new(),
            limit: None,
            flat: None,
            id: ask.shown,
            shown: ask.shown,
        })
    }
}
