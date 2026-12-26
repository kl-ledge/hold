//! The secrets of the connections (spec, « Secrets »; choice 4): a password, an S3 secret key
//! or a key's passphrase, kept by Windows' Credential Manager, one target per connection and
//! per secret (`Hold/<id>/password`…). The store is a trait: `hold-win` has Windows' one
//! (`credentials.rs`), the tests [`MemoryStore`]. A [`Secret`] never shows: its `Debug` and its
//! `Serialize` write `•••`, and it is wiped from memory when it goes (`zeroize`).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use zeroize::Zeroizing;

use super::ConnectionId;

/// A secret, as typed or as the store gave it.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// The secret `typed`.
    pub fn new(typed: impl Into<String>) -> Self {
        Self(Zeroizing::new(typed.into()))
    }

    /// The secret itself, for the store or the server only.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether nothing was typed.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What a secret writes anywhere: never itself.
pub const HIDDEN: &str = "•••";

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(HIDDEN)
    }
}

impl serde::Serialize for Secret {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(HIDDEN)
    }
}

impl<'de> serde::Deserialize<'de> for Secret {
    /// From the view's intent, the text typed.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(Self::new)
    }
}

impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        *self.0 == *other.0
    }
}

/// Which secret of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretSlot {
    /// SFTP's or FTP's password.
    Password,
    /// S3's secret key.
    SecretKey,
    /// The passphrase of SFTP's key.
    Passphrase,
}

impl SecretSlot {
    /// All three.
    pub const ALL: [SecretSlot; 3] = [Self::Password, Self::SecretKey, Self::Passphrase];

    /// Its target in the Credential Manager: `Hold/<id>/password`, never the connection's name.
    pub fn target(self, id: ConnectionId) -> String {
        let what = match self {
            Self::Password => "password",
            Self::SecretKey => "secret-key",
            Self::Passphrase => "passphrase",
        };
        format!("Hold/{id}/{what}")
    }

    /// « Le mot de passe », « La clé secrète », « La phrase de passe », for the alert line.
    fn subject(self) -> (&'static str, bool) {
        match self {
            Self::Password => ("Le mot de passe", false),
            Self::SecretKey => ("La clé secrète", true),
            Self::Passphrase => ("La phrase de passe", true),
        }
    }
}

/// What Windows answered when the store failed (full, refused, roaming profile away): its
/// words, never the secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl StoreError {
    /// The alert line when a secret could not be kept: the connection opens anyway with the
    /// secret typed, kept in memory (spec, « Secrets »): « Le mot de passe n'a pas pu être
    /// retenu : Windows a répondu … ».
    pub fn alert(&self, slot: SecretSlot) -> String {
        let (subject, feminine) = slot.subject();
        let kept = if feminine { "retenue" } else { "retenu" };
        format!(
            "{subject} n'a pas pu être {kept} : Windows a répondu {}",
            self.0
        )
    }
}

/// Where the secrets are kept. Every call may block on Windows: off the window's thread.
pub trait SecretStore: Send + Sync {
    /// Writes `secret` at `target`, replacing what was there.
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn put(&self, target: &str, secret: &Secret) -> Result<(), StoreError>;

    /// The secret at `target`; `None` when there is none.
    ///
    /// # Errors
    ///
    /// What Windows answered (the secret is then asked again).
    fn get(&self, target: &str) -> Result<Option<Secret>, StoreError>;

    /// Removes the secret at `target`; none there is not an error.
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn delete(&self, target: &str) -> Result<(), StoreError>;
}

/// Removes every secret of `id`, and those only (a connection removed). Returns the first
/// failure, after trying all three.
///
/// # Errors
///
/// What Windows answered.
pub fn forget(store: &dyn SecretStore, id: ConnectionId) -> Result<(), StoreError> {
    let mut first = Ok(());
    for slot in SecretSlot::ALL {
        if let Err(e) = store.delete(&slot.target(id)) {
            first = first.and(Err(e));
        }
    }
    first
}

/// A store in memory, for the tests and for Linux: never Windows' Credential Manager. It can
/// be told to fail, as Windows may.
#[derive(Default)]
pub struct MemoryStore {
    kept: Mutex<HashMap<String, Secret>>,
    failing: Mutex<Option<String>>,
}

impl MemoryStore {
    /// Every later call fails with Windows' answer `answer`; `None` mends it.
    pub fn fail_with(&self, answer: Option<&str>) {
        *self.failing.lock().unwrap_or_else(PoisonError::into_inner) = answer.map(String::from);
    }

    /// The targets kept, sorted.
    pub fn targets(&self) -> Vec<String> {
        let mut t: Vec<_> = self.lock().keys().cloned().collect();
        t.sort();
        t
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Secret>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self) -> Result<(), StoreError> {
        match &*self.failing.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(answer) => Err(StoreError(answer.clone())),
            None => Ok(()),
        }
    }
}

impl SecretStore for MemoryStore {
    fn put(&self, target: &str, secret: &Secret) -> Result<(), StoreError> {
        self.check()?;
        self.lock().insert(target.to_string(), secret.clone());
        Ok(())
    }

    fn get(&self, target: &str) -> Result<Option<Secret>, StoreError> {
        self.check()?;
        Ok(self.lock().get(target).cloned())
    }

    fn delete(&self, target: &str) -> Result<(), StoreError> {
        self.check()?;
        self.lock().remove(target);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPED: &str = "hunter2-Zq9";

    #[test]
    fn a_secret_never_shows() {
        let s = Secret::new(TYPED);
        assert_eq!(format!("{s:?}"), "•••");
        assert_eq!(format!("{:?}", Some(&s)), "Some(•••)");
        assert_eq!(serde_json::to_string(&s).unwrap(), "\"•••\"");
        let read: Secret = serde_json::from_str(&format!("\"{TYPED}\"")).unwrap();
        assert_eq!(read.expose(), TYPED);
    }

    #[test]
    fn targets_name_the_id_never_the_name() {
        let id = ConnectionId::Saved(3);
        assert_eq!(SecretSlot::Password.target(id), "Hold/c3/password");
        assert_eq!(SecretSlot::SecretKey.target(id), "Hold/c3/secret-key");
        assert_eq!(SecretSlot::Passphrase.target(id), "Hold/c3/passphrase");
    }

    #[test]
    fn two_connections_have_their_own_secrets_and_forgetting_one_keeps_the_other() {
        let store = MemoryStore::default();
        let (a, b) = (ConnectionId::Saved(1), ConnectionId::Saved(2));
        store
            .put(&SecretSlot::Password.target(a), &Secret::new("a"))
            .unwrap();
        store
            .put(&SecretSlot::Password.target(b), &Secret::new("b"))
            .unwrap();
        store
            .put(&SecretSlot::Passphrase.target(a), &Secret::new("p"))
            .unwrap();
        forget(&store, a).unwrap();
        assert_eq!(store.targets(), vec!["Hold/c2/password".to_string()]);
        let kept = store.get(&SecretSlot::Password.target(b)).unwrap().unwrap();
        assert_eq!(kept.expose(), "b");
    }

    #[test]
    fn a_failing_store_says_windows_answer() {
        let store = MemoryStore::default();
        store.fail_with(Some("accès refusé (5)"));
        let e = store
            .put("Hold/c1/password", &Secret::new(TYPED))
            .unwrap_err();
        assert_eq!(
            e.alert(SecretSlot::Password),
            "Le mot de passe n'a pas pu être retenu : Windows a répondu accès refusé (5)"
        );
        assert_eq!(
            e.alert(SecretSlot::SecretKey),
            "La clé secrète n'a pas pu être retenue : Windows a répondu accès refusé (5)"
        );
        assert!(!format!("{e:?}").contains(TYPED));
        store.fail_with(None);
        assert_eq!(store.get("Hold/c1/password").unwrap(), None);
    }
}
