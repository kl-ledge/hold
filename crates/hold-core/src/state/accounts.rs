//! « Se connecter à nas »: a server that refuses the Windows account asks for another one. The
//! tab whose folder was refused waits, as for an archive's password ([`super::passwords`]); the
//! account goes to Windows through the engine, which reads the folder again. The state keeps the
//! user's name for the next time, never the password.

use std::path::{Path, PathBuf};

use super::passwords::Waiting;
use super::{Core, Effects};
use crate::archive::Password;
use crate::listing::{ListError, TabId};
use crate::messages;
use crate::ops::view::{AccountView, DialogKind, DialogView};
use crate::path;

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
}

/// Why Windows did not connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectError {
    /// The user or the password.
    Refused,
    /// Windows takes one account a server, and is connected to it with another.
    OtherAccount,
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
    tab: TabId,
    generation: u64,
    user: String,
    remember: bool,
    refusal: Option<String>,
    /// An account was typed, and Windows is connecting.
    trying: bool,
}

impl Ask {
    fn waiting(&self) -> Waiting {
        Waiting::Listing {
            tab: self.tab,
            generation: self.generation,
        }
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
}

/// The share of `dir`, or the server alone, with the server's name.
fn address_of(dir: &Path) -> Option<(PathBuf, String)> {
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
        let mut asks = std::mem::take(&mut self.accounts.asks);
        asks.retain(|a| a.tab != tab && self.waits(&a.waiting()).is_some());
        asks.push(Ask {
            shown: self.next_window(),
            refusal: again.then(|| messages::account_without_access(&address)),
            address,
            server,
            tab,
            generation,
            user,
            remember: true,
            trying: false,
        });
        self.accounts.asks = asks;
        true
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
        let Some(ask) = ask.filter(|a| !a.trying) else {
            return fx;
        };
        ask.user = user.trim().to_string();
        ask.remember = remember;
        if ask.user.is_empty() {
            ask.refusal = Some(messages::USER_NEEDED.to_string());
            return fx;
        }
        ask.refusal = None;
        ask.trying = true;
        fx.accounts.push(AccountJob {
            ask: shown,
            address: ask.address.clone(),
            server: ask.server.clone(),
            user: ask.user.clone(),
            password,
            remember,
        });
        fx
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
            Err(error) => {
                let os = self.env.os_message.clone();
                let ask = &mut self.accounts.asks[at];
                ask.trying = false;
                ask.refusal = Some(messages::connect_failed(error, &ask.server, &*os));
                return fx;
            }
        };
        let (server, user) = {
            let ask = &self.accounts.asks[at];
            (ask.server.to_lowercase(), ask.user.clone())
        };
        self.accounts.users.retain(|(s, _)| *s != server);
        self.accounts.users.push((server.clone(), user));
        let (its, others) = std::mem::take(&mut self.accounts.asks)
            .into_iter()
            .partition(|a| a.server.to_lowercase() == server);
        self.accounts.asks = others;
        for one in its {
            if self.waits(&one.waiting()).is_none() {
                continue;
            }
            let Some((p, t)) = self.locate(one.tab) else {
                continue;
            };
            self.read_again(p, t, &mut fx);
            let awaited = self.tab(p, t).awaiting;
            self.accounts.again.retain(|(tab, _)| *tab != one.tab);
            self.accounts.again.push((one.tab, awaited));
            if !kept && one.shown == ask {
                self.say(p, t, &messages::password_not_kept(&one.server));
            }
        }
        self.follow_preview(&mut fx);
        fx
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
        let mut fx = self.take_failure(ask.tab, ask.generation, ListError::AccessDenied);
        self.follow_preview(&mut fx);
        fx
    }

    /// The account window, for the snapshot. The password typed is never in it.
    pub(super) fn account_view(&self) -> Option<DialogView> {
        let ask = self.account_asked()?;
        Some(DialogView {
            kind: DialogKind::Account,
            title: format!("Se connecter à {}", ask.server),
            text: messages::account_prompt(&ask.server),
            field: None,
            secret: false,
            account: Some(AccountView {
                user: ask.user.clone(),
                remember: ask.remember,
            }),
            busy: ask.trying.then(|| format!("Connexion à {}…", ask.server)),
            on_conflict: None,
            formats: Vec::new(),
            format: None,
            refusal: ask.refusal.clone(),
            button: "Se connecter".to_string(),
            cancel: "Annuler".to_string(),
            danger: false,
            note: Some(messages::ACCOUNT_NOTE.to_string()),
            names: Vec::new(),
            id: ask.shown,
            shown: ask.shown,
        })
    }
}
