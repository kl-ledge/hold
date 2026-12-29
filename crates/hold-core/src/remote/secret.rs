//! The secrets of the connections (spec, « Secrets »; choice 4): a password, an S3 secret key
//! or a key's passphrase, kept by Windows' Credential Manager, one target per connection and
//! per secret (`Hold/<id>/password`…). The store is a trait: `hold-win` has Windows' one
//! (`credentials.rs`), the tests [`MemoryStore`]. A [`Secret`] never shows: its `Debug` writes
//! `•••`, it has no `Serialize` (writing one is a compile error, not a wrong value), and it is
//! wiped from memory when it goes (`zeroize`). Every secret kept carries the server it was
//! typed for ([`Connection::server`](super::Connection::server)): read for another one, it is
//! absent (decision 159).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use zeroize::Zeroizing;

use super::{BastionId, ConnectionId};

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
    /// `None` for a connection of a day (`t<n>`): its identifiers start again at each launch, so
    /// its secret stays in memory and is never kept (decision 159).
    pub fn target(self, id: ConnectionId) -> Option<String> {
        if matches!(id, ConnectionId::Typed(_)) {
            return None;
        }
        Some(format!("Hold/{id}/{}", self.what()))
    }

    /// Its target for a bastion: `Hold/b1/password`.
    #[must_use]
    pub fn bastion_target(self, id: BastionId) -> String {
        format!("Hold/{id}/{}", self.what())
    }

    /// The end of a target.
    fn what(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::SecretKey => "secret-key",
            Self::Passphrase => "passphrase",
        }
    }

    /// « mot de passe », « clé secrète », « phrase de passe », and whether it is feminine.
    fn noun(self) -> (&'static str, bool) {
        match self {
            Self::Password => ("mot de passe", false),
            Self::SecretKey => ("clé secrète", true),
            Self::Passphrase => ("phrase de passe", true),
        }
    }
}

/// How the secrets of `slots` are named in a sentence: « Le mot de passe », « Son mot de passe
/// et sa phrase de passe », « Les secrets » (three); `possessive` says « son, sa » instead of
/// « le, la ». Returns the words, then whether they are plural, then whether feminine (a plural
/// is feminine only when every noun is). Empty for no slot.
#[must_use]
pub fn named(slots: &[SecretSlot], possessive: bool) -> (String, bool, bool) {
    let article = |feminine: bool| match (possessive, feminine) {
        (false, false) => "le",
        (false, true) => "la",
        (true, false) => "son",
        (true, true) => "sa",
    };
    let words = match slots {
        [] => return (String::new(), false, false),
        [one] => {
            let (noun, feminine) = one.noun();
            return (
                capital(&format!("{} {noun}", article(feminine))),
                false,
                feminine,
            );
        }
        [a, b] => {
            let ((x, fx), (y, fy)) = (a.noun(), b.noun());
            let words = format!("{} {x} et {} {y}", article(fx), article(fy));
            return (capital(&words), true, fx && fy);
        }
        _ => {
            if possessive {
                "ses secrets"
            } else {
                "les secrets"
            }
        }
    };
    (capital(words), true, false)
}

/// `words` with its first letter in capital.
fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// « retenu », « retenue », « retenus », « retenues ».
#[must_use]
pub fn agreed(word: &str, plural: bool, feminine: bool) -> String {
    format!(
        "{word}{}{}",
        if feminine { "e" } else { "" },
        if plural { "s" } else { "" }
    )
}

/// Why the store failed, as the end of an alert line, without its period: « Windows a
/// répondu Accès refusé (5) » (its words, never the secret), or « il est trop long pour Windows
/// (1 280 caractères au plus) ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl StoreError {
    /// Windows refused: « Windows a répondu <its words> ».
    #[must_use]
    pub fn windows(words: &str) -> Self {
        Self(format!(
            "Windows a répondu {}",
            words.trim().trim_end_matches('.')
        ))
    }

    /// The alert line when a secret could not be kept: the connection opens anyway with the
    /// secret typed, kept in memory (spec, « Secrets »): « Le mot de passe n'a pas pu être
    /// retenu : Windows a répondu … ».
    #[must_use]
    pub fn alert(&self, slot: SecretSlot) -> String {
        let (subject, plural, feminine) = named(&[slot], false);
        format!(
            "{subject} n'a pas pu être {} : {}.",
            agreed("retenu", plural, feminine),
            self.0
        )
    }

    /// The alert line when the secrets `slots` of a removed connection could not be forgotten
    /// (decision 44): « Le mot de passe retenu n'a pas pu être effacé : Windows a répondu …. Il
    /// reste dans le Gestionnaire d'identification de Windows. »
    #[must_use]
    pub fn forgotten(&self, slots: &[SecretSlot]) -> String {
        let (subject, plural, feminine) = named(slots, false);
        let (could, stays) = if plural {
            ("n'ont pas pu être", "Ils restent")
        } else if feminine {
            ("n'a pas pu être", "Elle reste")
        } else {
            ("n'a pas pu être", "Il reste")
        };
        let stays = if plural && feminine {
            "Elles restent"
        } else {
            stays
        };
        format!(
            "{subject} {} {could} {} : {}. {stays} dans le Gestionnaire d'identification de Windows.",
            agreed("retenu", plural, feminine),
            agreed("effacé", plural, feminine),
            self.0
        )
    }
}

/// The alert line when « Oublier aussi… » could not forget the password Windows keeps for
/// `server`: the connection is removed all the same (decision 44).
#[must_use]
pub fn server_not_forgotten(server: &str, error: &StoreError) -> String {
    format!(
        "Le mot de passe de {server} retenu par Windows n'a pas pu être effacé : {}. Il reste dans le Gestionnaire d'identification de Windows.",
        error.0
    )
}

/// Where the secrets are kept. Every call may block on Windows: off the window's thread.
pub trait SecretStore: Send + Sync {
    /// Writes `secret` at `target` for `server` (not a secret: `sftp://deploy@vps:22`),
    /// replacing what was there.
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn put(&self, target: &str, server: &str, secret: &Secret) -> Result<(), StoreError>;

    /// The secret at `target`, if it was kept for `server`; `None` when there is none, or when
    /// it was kept for another server (an identifier given again after `settings.json` was
    /// reset or restored): that one is then removed, never sent (decision 159).
    ///
    /// # Errors
    ///
    /// What Windows answered (the secret is then asked again).
    fn get(&self, target: &str, server: &str) -> Result<Option<Secret>, StoreError>;

    /// Whether a secret is kept at `target` for `server`, read from what it was kept for (the
    /// credential's `Comment`) without reading the secret itself; nothing is removed, even one
    /// kept for another server: the deletion's question asks, it changes nothing.
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn holds(&self, target: &str, server: &str) -> Result<bool, StoreError>;

    /// Removes the secret at `target`; none there is not an error.
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn delete(&self, target: &str) -> Result<(), StoreError>;

    /// Removes the password Windows keeps for the SMB server `server` (`CRED_TYPE_DOMAIN_PASSWORD`,
    /// the one Explorer's « Mémoriser » writes): « Oublier aussi… » when an SMB connection goes.
    /// None there is not an error.
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn forget_server(&self, server: &str) -> Result<(), StoreError>;

    /// Has Windows keep `secret` as the password of `user` for the SMB server `server`
    /// (`CRED_TYPE_DOMAIN_PASSWORD`, as Explorer's « Mémoriser » writes it): the password of an
    /// SMB connection with « Un autre compte » (decision 17), never a `Hold/<id>` target.
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn keep_server(&self, server: &str, user: &str, secret: &Secret) -> Result<(), StoreError>;

    /// The account Windows keeps a password for, for the SMB server `server`
    /// (`CRED_TYPE_DOMAIN_PASSWORD`, its `UserName`: `NAS\jdupont`); `None` when it keeps none.
    /// Never the password. « Mon compte Windows » offers to forget it (PR 5, A).
    ///
    /// # Errors
    ///
    /// What Windows answered.
    fn server_user(&self, server: &str) -> Result<Option<String>, StoreError>;
}

/// The alert line when the password of `server` could not be kept by Windows: the connection is
/// saved all the same, and Windows asks for the password when it opens.
#[must_use]
pub fn server_not_kept(server: &str, error: &StoreError) -> String {
    format!(
        "Le mot de passe de {server} n'a pas pu être retenu par Windows : {}.",
        error.0
    )
}

/// Removes every secret of `id`, and those only (a connection removed). After trying all
/// three, returns those Windows did not remove, with its first answer.
///
/// # Errors
///
/// The secrets not removed, and what Windows answered.
pub fn forget(
    store: &dyn SecretStore,
    id: ConnectionId,
) -> Result<(), (Vec<SecretSlot>, StoreError)> {
    let mut failed = Vec::new();
    let mut first = None;
    for slot in SecretSlot::ALL {
        let Some(target) = slot.target(id) else {
            continue;
        };
        if let Err(e) = store.delete(&target) {
            failed.push(slot);
            first.get_or_insert(e);
        }
    }
    match first {
        None => Ok(()),
        Some(e) => Err((failed, e)),
    }
}

/// A store in memory, for the tests and for Linux: never Windows' Credential Manager. It can
/// be told to fail, as Windows may.
#[derive(Default)]
pub struct MemoryStore {
    kept: Mutex<HashMap<String, (String, Secret)>>,
    failing: Mutex<Option<String>>,
    servers_forgotten: Mutex<Vec<String>>,
    servers_kept: Mutex<Vec<(String, String)>>,
    /// The user Windows keeps a password for, by server in lower case.
    server_users: Mutex<HashMap<String, String>>,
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

    /// The SMB servers whose Windows password was forgotten, in order.
    pub fn servers_forgotten(&self) -> Vec<String> {
        (self.servers_forgotten.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The SMB servers whose Windows password was kept, with the user, in order (never the
    /// password).
    pub fn servers_kept(&self) -> Vec<(String, String)> {
        (self.servers_kept.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, (String, Secret)>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self) -> Result<(), StoreError> {
        match &*self.failing.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(answer) => Err(StoreError::windows(answer)),
            None => Ok(()),
        }
    }
}

impl SecretStore for MemoryStore {
    fn put(&self, target: &str, server: &str, secret: &Secret) -> Result<(), StoreError> {
        self.check()?;
        self.lock()
            .insert(target.to_string(), (server.to_string(), secret.clone()));
        Ok(())
    }

    fn get(&self, target: &str, server: &str) -> Result<Option<Secret>, StoreError> {
        self.check()?;
        let mut kept = self.lock();
        match kept.get(target) {
            Some((for_server, secret)) if for_server == server => Ok(Some(secret.clone())),
            Some(_) => {
                kept.remove(target);
                Ok(None)
            }
            None => Ok(None),
        }
    }

    fn holds(&self, target: &str, server: &str) -> Result<bool, StoreError> {
        self.check()?;
        Ok(matches!(self.lock().get(target), Some((for_server, _)) if for_server == server))
    }

    fn delete(&self, target: &str) -> Result<(), StoreError> {
        self.check()?;
        self.lock().remove(target);
        Ok(())
    }

    fn forget_server(&self, server: &str) -> Result<(), StoreError> {
        self.check()?;
        (self.servers_forgotten.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .push(server.to_string());
        (self.server_users.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&server.to_lowercase());
        Ok(())
    }

    fn keep_server(&self, server: &str, user: &str, _secret: &Secret) -> Result<(), StoreError> {
        self.check()?;
        (self.servers_kept.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .push((server.to_string(), user.to_string()));
        (self.server_users.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .insert(server.to_lowercase(), user.to_string());
        Ok(())
    }

    fn server_user(&self, server: &str) -> Result<Option<String>, StoreError> {
        self.check()?;
        Ok((self.server_users.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .get(&server.to_lowercase())
            .cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPED: &str = "hunter2-Zq9";

    #[test]
    fn secrets_are_named_as_design_ux_wrote() {
        use SecretSlot::*;
        let e = StoreError::windows("Accès refusé (5).");
        assert_eq!(
            e.forgotten(&[Password]),
            "Le mot de passe retenu n'a pas pu être effacé : Windows a répondu Accès refusé (5). Il reste dans le Gestionnaire d'identification de Windows."
        );
        assert_eq!(
            e.forgotten(&[SecretKey]),
            "La clé secrète retenue n'a pas pu être effacée : Windows a répondu Accès refusé (5). Elle reste dans le Gestionnaire d'identification de Windows."
        );
        assert_eq!(
            e.forgotten(&[Password, Passphrase]),
            "Le mot de passe et la phrase de passe retenus n'ont pas pu être effacés : Windows a répondu Accès refusé (5). Ils restent dans le Gestionnaire d'identification de Windows."
        );
        assert_eq!(
            e.forgotten(&SecretSlot::ALL),
            "Les secrets retenus n'ont pas pu être effacés : Windows a répondu Accès refusé (5). Ils restent dans le Gestionnaire d'identification de Windows."
        );
        let long = StoreError("il est trop long pour Windows (1 280 caractères au plus)".into());
        assert_eq!(
            long.alert(Password),
            "Le mot de passe n'a pas pu être retenu : il est trop long pour Windows (1 280 caractères au plus)."
        );
        assert_eq!(
            named(&[Passphrase], true),
            ("Sa phrase de passe".to_string(), false, true)
        );
    }

    #[test]
    fn a_secret_never_shows() {
        let s = Secret::new(TYPED);
        assert_eq!(format!("{s:?}"), "•••");
        assert_eq!(format!("{:?}", Some(&s)), "Some(•••)");
        let read: Secret = serde_json::from_str(&format!("\"{TYPED}\"")).unwrap();
        assert_eq!(read.expose(), TYPED);
    }

    #[test]
    fn targets_name_the_id_never_the_name() {
        let id = ConnectionId::Saved(3);
        assert_eq!(
            SecretSlot::Password.target(id).as_deref(),
            Some("Hold/c3/password")
        );
        assert_eq!(
            SecretSlot::SecretKey.target(id).as_deref(),
            Some("Hold/c3/secret-key")
        );
        assert_eq!(
            SecretSlot::Passphrase.target(id).as_deref(),
            Some("Hold/c3/passphrase")
        );
        // a connection of a day keeps nothing: its t1 is another server at the next launch
        for slot in SecretSlot::ALL {
            assert_eq!(slot.target(ConnectionId::Typed(1)), None);
        }
    }

    #[test]
    fn a_bastion_has_its_own_targets() {
        let id = crate::remote::BastionId::parse("b1").unwrap();
        assert_eq!(SecretSlot::Password.bastion_target(id), "Hold/b1/password");
        assert_eq!(
            SecretSlot::Passphrase.bastion_target(id),
            "Hold/b1/passphrase"
        );
    }

    #[test]
    fn a_secret_kept_for_another_server_is_absent_and_removed() {
        let store = MemoryStore::default();
        let target = "Hold/c1/password";
        store
            .put(target, "sftp://deploy@vps-old:22", &Secret::new(TYPED))
            .unwrap();
        assert_eq!(
            store
                .get(target, "sftp://deploy@vps-old:22")
                .unwrap()
                .unwrap()
                .expose(),
            TYPED
        );
        // settings.json reset: c1 is given again, to another server
        assert_eq!(store.get(target, "sftp://root@other:22").unwrap(), None);
        assert!(store.targets().is_empty(), "the old secret is removed");
        assert_eq!(store.get(target, "sftp://deploy@vps-old:22").unwrap(), None);
    }

    #[test]
    fn two_connections_have_their_own_secrets_and_forgetting_one_keeps_the_other() {
        let store = MemoryStore::default();
        let (a, b) = (ConnectionId::Saved(1), ConnectionId::Saved(2));
        let t = |slot: SecretSlot, id| slot.target(id).unwrap();
        store
            .put(&t(SecretSlot::Password, a), "s", &Secret::new("a"))
            .unwrap();
        store
            .put(&t(SecretSlot::Password, b), "s", &Secret::new("b"))
            .unwrap();
        store
            .put(&t(SecretSlot::Passphrase, a), "s", &Secret::new("p"))
            .unwrap();
        forget(&store, a).unwrap();
        assert_eq!(store.targets(), vec!["Hold/c2/password".to_string()]);
        let kept = store
            .get(&t(SecretSlot::Password, b), "s")
            .unwrap()
            .unwrap();
        assert_eq!(kept.expose(), "b");
    }

    #[test]
    fn a_failing_store_says_windows_answer() {
        let store = MemoryStore::default();
        store.fail_with(Some("accès refusé (5)"));
        let e = store
            .put("Hold/c1/password", "s", &Secret::new(TYPED))
            .unwrap_err();
        assert_eq!(
            e.alert(SecretSlot::Password),
            "Le mot de passe n'a pas pu être retenu : Windows a répondu accès refusé (5)."
        );
        assert_eq!(
            e.alert(SecretSlot::SecretKey),
            "La clé secrète n'a pas pu être retenue : Windows a répondu accès refusé (5)."
        );
        assert!(!format!("{e:?}").contains(TYPED));
        store.fail_with(None);
        assert_eq!(store.get("Hold/c1/password", "s").unwrap(), None);
    }
}
