//! The remote sources in the engine (sources distantes, PR 2c), without any real kind: the
//! blocking [`RemoteSource`] that opens a [`Session`] (choice 5: no `async` in hold-core or
//! hold-engine), and [`RemoteDirs`], the [`DirSource`] that lists a remote folder's path
//! (`<sftp c1>/var/www`, decision 162) through its connection's session and every other path
//! through the source it wraps. [`MemoryRemote`] is the double the tests use.
//!
//! Inert while no kind is offered: nothing opens a session, so a remote path is never listed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hold_core::archive::Place;
use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::remote::{Connection, ConnectionId, Health, Refusal, RemoteLocation, Secret};
use hold_core::state::TrialFailure;

use crate::lister::DirSource;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An open connection to a server.
pub trait Session: Send + Sync {
    /// Lists the folder `path` on the server (`/` separated, as typed), as
    /// [`DirSource::list`] does.
    fn list(
        &self,
        path: &str,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError>;

    /// How it is now.
    fn health(&self) -> Health;
}

/// A kind of remote source: what opens a session.
pub trait RemoteSource: Send + Sync {
    /// Opens a session to `connection`, with `secret` when Hold has one, trusting the server's
    /// key `trust` when the person did (added where `ssh` keeps them first), telling
    /// `on_step` each step reached (« Sonde du serveur »…) as the kind words it.
    ///
    /// # Errors
    ///
    /// Why it did not open, or what it needs to (a secret, a key to trust).
    fn connect(
        &self,
        connection: &Connection,
        secret: Option<&Secret>,
        trust: Option<&str>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal>;
}

/// The [`DirSource`] of the remote folders: their paths go to their connection's session,
/// every other path to `inner`.
pub struct RemoteDirs {
    inner: Arc<dyn DirSource>,
    source: Arc<dyn RemoteSource>,
    sessions: Mutex<HashMap<ConnectionId, Arc<dyn Session>>>,
}

impl RemoteDirs {
    /// Lists remote folders through `source`, and the others through `inner`.
    pub fn new(inner: Arc<dyn DirSource>, source: Arc<dyn RemoteSource>) -> Self {
        Self {
            inner,
            source,
            sessions: Mutex::default(),
        }
    }

    /// Opens a session to `connection` (closing the one it had), telling `on_step` its steps.
    ///
    /// # Errors
    ///
    /// Why it did not open; the session it had is closed all the same.
    pub fn open(
        &self,
        connection: &Connection,
        secret: Option<&Secret>,
        trust: Option<&str>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<(), Refusal> {
        lock(&self.sessions).remove(&connection.id);
        let session = self.source.connect(connection, secret, trust, on_step)?;
        lock(&self.sessions).insert(connection.id, session);
        Ok(())
    }

    /// « Tester »: opens a session of its own to `connection` (never the tabs'), lists its
    /// start folder, and closes it; how long it took. It asks nothing and trusts no key.
    ///
    /// # Errors
    ///
    /// Why the session did not open, or the folder could not be listed.
    pub fn trial(
        &self,
        connection: &Connection,
        secret: Option<&Secret>,
    ) -> Result<std::time::Duration, TrialFailure> {
        let started = std::time::Instant::now();
        let session = (self.source)
            .connect(connection, secret, None, &mut |_| {})
            .map_err(TrialFailure::Refused)?;
        session
            .list(&connection.start, 1000, &|| false, &mut |_| {})
            .map_err(TrialFailure::List)?;
        Ok(started.elapsed())
    }

    /// Closes the session of `id` (`Ctrl Maj F`, the connection removed); nothing when there
    /// is none.
    pub fn close(&self, id: ConnectionId) {
        lock(&self.sessions).remove(&id);
    }

    /// How the session of `id` is; `None` when there is none.
    pub fn health(&self, id: ConnectionId) -> Option<Health> {
        let session = lock(&self.sessions).get(&id).cloned();
        session.map(|s| s.health())
    }
}

impl DirSource for RemoteDirs {
    fn list(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_placed(dir, batch, cancelled, &mut |_| {}, on_batch)
    }

    fn list_placed(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_stepped(dir, batch, cancelled, &mut |_| {}, on_place, on_batch)
    }

    fn list_stepped(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_step: &mut dyn FnMut(&'static str),
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let Some(at) = RemoteLocation::from_path(dir) else {
            return (self.inner).list_stepped(dir, batch, cancelled, on_step, on_place, on_batch);
        };
        // (no session: the connection is not open, which the state says before it lists)
        let session = lock(&self.sessions).get(&at.connection).cloned();
        let Some(session) = session else {
            return Err(ListError::ServerSilent);
        };
        session.list(&at.path, batch, cancelled, on_batch)
    }
}

/// A remote source in memory, for the tests: folders and their entries, the steps it says,
/// and how it fails, as a server may.
#[derive(Default)]
pub struct MemoryRemote {
    folders: Mutex<HashMap<String, Vec<Entry>>>,
    steps: Vec<String>,
    refusal: Mutex<Option<Refusal>>,
    health: Arc<Mutex<Health>>,
    /// The secrets it was given, to check none is lost or sent where it should not be.
    given: Mutex<Vec<Option<String>>>,
    /// The keys it was asked to trust.
    trusted: Mutex<Vec<String>>,
    /// The answers of the next connections, before `refusal`: one each.
    answers: Mutex<Vec<Refusal>>,
}

impl MemoryRemote {
    /// A source whose connections go through `steps`.
    pub fn new(steps: &[&str]) -> Self {
        Self {
            steps: steps.iter().map(|s| s.to_string()).collect(),
            ..Self::default()
        }
    }

    /// The folder `path` holds `entries`.
    pub fn folder(&self, path: &str, entries: Vec<Entry>) {
        lock(&self.folders).insert(path.to_string(), entries);
    }

    /// The next connections fail with `refusal`; `None` mends it.
    pub fn refuse(&self, refusal: Option<Refusal>) {
        *lock(&self.refusal) = refusal;
    }

    /// Its sessions are now `health`.
    pub fn set_health(&self, health: Health) {
        *lock(&self.health) = health;
    }

    /// The secrets it was given, one per connection.
    pub fn given(&self) -> Vec<Option<String>> {
        lock(&self.given).clone()
    }

    /// The next connections fail with `answers`, one each, in order; then as before.
    pub fn answer(&self, answers: Vec<Refusal>) {
        *lock(&self.answers) = answers;
    }

    /// The keys it was asked to trust.
    pub fn trusted(&self) -> Vec<String> {
        lock(&self.trusted).clone()
    }
}

struct MemorySession {
    folders: HashMap<String, Vec<Entry>>,
    health: Arc<Mutex<Health>>,
}

impl Session for MemorySession {
    fn list(
        &self,
        path: &str,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        if matches!(*lock(&self.health), Health::Lost { .. }) {
            return Err(ListError::ServerSilent);
        }
        let entries = self.folders.get(path).ok_or(ListError::NotFound)?;
        for chunk in entries.chunks(batch.max(1)) {
            if cancelled() {
                return Err(ListError::Cancelled);
            }
            on_batch(chunk.to_vec());
        }
        Ok(entries.len())
    }

    fn health(&self) -> Health {
        *lock(&self.health)
    }
}

impl RemoteSource for MemoryRemote {
    fn connect(
        &self,
        _connection: &Connection,
        secret: Option<&Secret>,
        trust: Option<&str>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        lock(&self.given).push(secret.map(|s| s.expose().to_string()));
        if let Some(key) = trust {
            lock(&self.trusted).push(key.to_string());
        }
        for step in &self.steps {
            on_step(step);
        }
        let next = {
            let mut answers = lock(&self.answers);
            (!answers.is_empty()).then(|| answers.remove(0))
        };
        if let Some(refusal) = next {
            return Err(refusal);
        }
        if let Some(refusal) = lock(&self.refusal).clone() {
            return Err(refusal);
        }
        Ok(Arc::new(MemorySession {
            folders: lock(&self.folders).clone(),
            health: self.health.clone(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use hold_core::entry::EntryKind;
    use hold_core::remote::RemoteKind;

    use super::*;

    struct Disk;

    impl DirSource for Disk {
        fn list(
            &self,
            _: &Path,
            _: usize,
            _: &dyn Fn() -> bool,
            on_batch: &mut dyn FnMut(Vec<Entry>),
        ) -> Result<usize, ListError> {
            on_batch(vec![Entry::new("disque.txt", EntryKind::File, 1, 0, 0)]);
            Ok(1)
        }
    }

    fn vps() -> Connection {
        Connection::new(ConnectionId::Saved(1), "vps-prod", RemoteKind::Sftp)
    }

    fn www() -> std::path::PathBuf {
        RemoteLocation {
            kind: RemoteKind::Sftp,
            connection: ConnectionId::Saved(1),
            path: "/var/www".into(),
        }
        .to_path()
        .unwrap()
    }

    fn listed(dirs: &RemoteDirs, dir: &Path) -> Result<Vec<String>, ListError> {
        let mut names = Vec::new();
        dirs.list(dir, 2, &|| false, &mut |b| {
            names.extend(b.into_iter().map(|e| e.name.to_string()));
        })?;
        Ok(names)
    }

    fn remote() -> Arc<MemoryRemote> {
        let source = MemoryRemote::new(&["Sonde du serveur", "Connexion"]);
        source.folder(
            "/var/www",
            vec![
                Entry::new("index.html", EntryKind::File, 10, 0, 0),
                Entry::new("css", EntryKind::Dir, 0, 0, 0),
                Entry::new("img", EntryKind::Dir, 0, 0, 0),
            ],
        );
        Arc::new(source)
    }

    #[test]
    fn a_remote_folder_lists_through_its_session_others_through_the_disk() {
        let source = remote();
        let dirs = RemoteDirs::new(Arc::new(Disk), source.clone());
        assert_eq!(
            listed(&dirs, Path::new(r"D:\Projets")).unwrap(),
            ["disque.txt"]
        );
        assert_eq!(
            listed(&dirs, &www()),
            Err(ListError::ServerSilent),
            "not open"
        );
        let mut steps = Vec::new();
        dirs.open(&vps(), None, None, &mut |s| steps.push(s.to_string()))
            .unwrap();
        assert_eq!(steps, ["Sonde du serveur", "Connexion"]);
        assert_eq!(listed(&dirs, &www()).unwrap(), ["index.html", "css", "img"]);
        let gone = RemoteLocation::from_path(&www()).map(|mut l| {
            l.path = "/nulle-part".into();
            l.to_path().unwrap()
        });
        assert_eq!(listed(&dirs, &gone.unwrap()), Err(ListError::NotFound));
        dirs.close(ConnectionId::Saved(1));
        assert_eq!(listed(&dirs, &www()), Err(ListError::ServerSilent));
        assert_eq!(dirs.health(ConnectionId::Saved(1)), None);
    }

    #[test]
    fn a_refused_connection_keeps_no_session() {
        let source = remote();
        let dirs = RemoteDirs::new(Arc::new(Disk), source.clone());
        dirs.open(&vps(), None, None, &mut |_| {}).unwrap();
        source.refuse(Some(Refusal::Refused {
            why: "Mot de passe incorrect".into(),
        }));
        let secret = Secret::new("hunter2");
        let e = dirs
            .open(&vps(), Some(&secret), None, &mut |_| {})
            .unwrap_err();
        assert!(matches!(e, Refusal::Refused { .. }));
        assert_eq!(listed(&dirs, &www()), Err(ListError::ServerSilent));
        assert_eq!(source.given(), [None, Some("hunter2".to_string())]);
    }

    #[test]
    fn a_session_says_how_it_is() {
        let source = remote();
        let dirs = RemoteDirs::new(Arc::new(Disk), source.clone());
        dirs.open(&vps(), None, None, &mut |_| {}).unwrap();
        assert_eq!(dirs.health(ConnectionId::Saved(1)), Some(Health::Open));
        source.set_health(Health::Lost { tries: 2 });
        assert_eq!(
            dirs.health(ConnectionId::Saved(1)),
            Some(Health::Lost { tries: 2 })
        );
        assert_eq!(listed(&dirs, &www()), Err(ListError::ServerSilent));
    }
}
