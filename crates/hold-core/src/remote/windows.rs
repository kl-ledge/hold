//! What Windows is connected to, for « Mon compte Windows » (PR 5, A + B + C): the session's
//! account, and the connections Windows has to a server now, with their account and drive
//! letter. Windows takes one account a server: a connection of another program with another
//! account than the session's is the one Hold uses too. `hold-win` reads Windows; the tests and
//! Linux use [`MemoryUses`].

use std::sync::{Mutex, PoisonError};

/// A connection Windows has to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerUse {
    /// What is connected: `\\nas\photos`, `\\nas\IPC$`.
    pub remote: String,
    /// Its account, as Windows names it (`NAS\jdupont`).
    pub user: String,
    /// Its drive letter (`Z`), if it has one.
    pub letter: Option<char>,
    /// Hold opened it itself.
    pub hold: bool,
}

/// What Windows is connected to. Local reads, quick: they may run under the state's lock.
pub trait WindowsUses: Send + Sync {
    /// The session's account (`PC\moi`, `DOMAINE\moi`); `None` when Windows does not say.
    fn session_account(&self) -> Option<String>;

    /// The connections Windows has to `server` (its name, any case) now. Windows may leave out
    /// a connection without a drive letter, or one whose account it does not say: never the
    /// way to know whether Hold has an access ([`hold_has`](Self::hold_has) is).
    fn uses_of(&self, server: &str) -> Vec<ServerUse>;

    /// Whether Hold opened a connection to `server` (its name, any case) that is still open:
    /// from Hold's own list, not from what Windows lists (spec l.133, « l'accès est à Hold »).
    fn hold_has(&self, server: &str) -> bool;

    /// The account of Hold's connection to `server` (its name, any case), from Hold's own list;
    /// `None` when Hold has none. By default, read from what Windows lists of Hold's.
    fn hold_user(&self, server: &str) -> Option<String> {
        (self.uses_of(server).into_iter())
            .find(|u| u.hold)
            .map(|u| u.user)
    }
}

/// Whether `a` and `b` name the same account, as Windows compares them: without case.
/// `NAS\jdupont` and `jdupont` are two accounts.
#[must_use]
pub fn same_account(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Windows in memory, for the tests and for Linux: the session's account and the connections
/// they are given.
#[derive(Debug, Default)]
pub struct MemoryUses {
    session: Mutex<Option<String>>,
    uses: Mutex<Vec<(String, ServerUse)>>,
    /// The servers Hold opened a connection to, in lower case, listed by Windows or not.
    hold_s: Mutex<Vec<String>>,
}

impl MemoryUses {
    /// The session's account is `account`.
    pub fn set_session(&self, account: Option<&str>) {
        *self.session.lock().unwrap_or_else(PoisonError::into_inner) = account.map(String::from);
    }

    /// Windows is connected to `server` by `one`; Hold's (`one.hold`) is in Hold's list too.
    pub fn add(&self, server: &str, one: ServerUse) {
        if one.hold {
            self.hold_opened(server);
        }
        (self.uses.lock().unwrap_or_else(PoisonError::into_inner))
            .push((server.to_lowercase(), one));
    }

    /// Hold opened a connection to `server` that Windows does not list (one without a drive
    /// letter, or whose account Windows does not say).
    pub fn hold_opened(&self, server: &str) {
        (self.hold_s.lock().unwrap_or_else(PoisonError::into_inner)).push(server.to_lowercase());
    }

    /// Windows' connections to `server` closed, Hold's only (`hold_only`) or all.
    pub fn close(&self, server: &str, hold_only: bool) {
        let server = server.to_lowercase();
        (self.uses.lock().unwrap_or_else(PoisonError::into_inner))
            .retain(|(s, u)| *s != server || (hold_only && !u.hold));
        (self.hold_s.lock().unwrap_or_else(PoisonError::into_inner)).retain(|s| *s != server);
    }
}

impl WindowsUses for MemoryUses {
    fn session_account(&self) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn uses_of(&self, server: &str) -> Vec<ServerUse> {
        let server = server.to_lowercase();
        (self.uses.lock().unwrap_or_else(PoisonError::into_inner))
            .iter()
            .filter(|(s, _)| *s == server)
            .map(|(_, u)| u.clone())
            .collect()
    }

    fn hold_has(&self, server: &str) -> bool {
        let server = server.to_lowercase();
        (self.hold_s.lock().unwrap_or_else(PoisonError::into_inner)).contains(&server)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_are_compared_without_case_and_with_their_domain() {
        assert!(same_account(r"NAS\JDupont", r"nas\jdupont"));
        assert!(!same_account(r"NAS\jdupont", "jdupont"));
    }

    #[test]
    fn memory_gives_the_uses_of_a_server_whatever_its_case() {
        let w = MemoryUses::default();
        let one = |hold| ServerUse {
            remote: r"\\nas\photos".into(),
            user: r"NAS\jdupont".into(),
            letter: None,
            hold,
        };
        w.add("NAS", one(false));
        w.add("nas", one(true));
        w.add("other", one(false));
        assert_eq!(w.uses_of("Nas").len(), 2);
        assert!(w.hold_has("NAS") && !w.hold_has("other"));
        w.close("nas", true);
        assert_eq!(w.uses_of("nas"), vec![one(false)]);
        assert!(!w.hold_has("nas"));
        w.hold_opened("Other");
        assert!(w.hold_has("other") && w.uses_of("other").len() == 1);
        assert_eq!(w.session_account(), None);
        w.set_session(Some(r"PC\moi"));
        assert_eq!(w.session_account().as_deref(), Some(r"PC\moi"));
    }
}
