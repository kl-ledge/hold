//! The remote sources in the engine (sources distantes, PR 2c), without any real kind: the
//! blocking [`RemoteSource`] that opens a [`Session`] (choice 5: no `async` in hold-core or
//! hold-engine), and [`RemoteDirs`], the [`DirSource`] that lists a remote folder's path
//! (`<sftp c1>/var/www`, decision 162) through its connection's session and every other path
//! through the source it wraps. [`MemoryRemote`] is the double the tests use.
//!
//! A session also carries out the operations on its server's files (PR 7: copies, renames,
//! deletions, new folders), which [`RemoteOps`](crate::remote_ops::RemoteOps) sends it; every one
//! has a default that says it cannot, for a kind that does not yet.
//!
//! Inert while no kind is offered: nothing opens a session, so a remote path is never listed.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hold_core::archive::Place;
use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::ops::Stamp;
use hold_core::remote::{
    Connection, ConnectionId, Dates, Health, Hop, Refusal, RemoteKind, RemoteLocation, Secret,
};
use hold_core::state::{HopJob, TrialFailure, Tried};

use crate::lister::DirSource;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why an operation on a server's file did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteError {
    /// Nothing is there.
    NotFound,
    /// The name is taken: a session never replaces what is there.
    Exists,
    /// The server refused, with what it said.
    Denied(String),
    /// The connection is lost.
    Lost,
    /// Stopped by the person.
    Cancelled,
    /// The file there changed since the person was asked about it: asked again.
    Changed,
    /// This kind of source cannot do it.
    Unsupported,
    /// The local side failed (reading or writing the file on the disk), with what it said.
    Local(String),
    /// Anything else the server said.
    Other(String),
}

impl RemoteError {
    /// What the failures of an operation show for it.
    pub fn message(&self) -> String {
        match self {
            Self::NotFound => "introuvable sur le serveur".into(),
            Self::Exists => "le nom est déjà pris sur le serveur".into(),
            Self::Denied(why) | Self::Local(why) | Self::Other(why) => why.clone(),
            Self::Lost => "connexion perdue".into(),
            Self::Cancelled => "annulé".into(),
            Self::Changed => "a changé depuis la question".into(),
            Self::Unsupported => "impossible sur ce serveur".into(),
        }
    }
}

impl From<ListError> for RemoteError {
    /// A folder's listing that failed in an operation (a copy, a deletion): said as the
    /// failures of an operation say it, never as Rust writes the error (review A2 of PR 10).
    fn from(e: ListError) -> Self {
        match e {
            ListError::NotFound => Self::NotFound,
            ListError::AccessDenied | ListError::Account => Self::Denied("accès refusé".into()),
            ListError::Cancelled => Self::Cancelled,
            ListError::NetworkPath | ListError::ServerSilent => Self::Lost,
            ListError::NotADirectory => Self::Other("ce n'est pas un dossier".into()),
            _ => Self::Other("le dossier n'a pas pu être lu".into()),
        }
    }
}

/// What a server guarantees where a folder is (spec, « Contrôler, puis agir : ce que chaque
/// serveur garantit »). Not known, or not tried, is `false`: in doubt, Hold neither deletes nor
/// replaces by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conditions {
    /// A write and a deletion refused by the server when the file is no longer the one seen
    /// (S3's `If-Match` on `PutObject` and `DeleteObject`).
    pub if_match: bool,
    /// The server keeps the versions a write or a deletion replaces (an S3 bucket's
    /// versioning, enabled).
    pub versions: bool,
}

/// What a write in place may go over ([`Session::put_resumable`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PutWhen {
    /// Only where nothing is: a new file (`If-None-Match: *`).
    Absent,
    /// Only over the file whose ETag is this one (`If-Match`).
    Etag(String),
    /// Over whatever is there: the caller has said why it may (a bucket with versions).
    Anything,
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

    /// What is at `path` (`dir`, `size`, `modified_ms`; never an `id`); `None` when nothing is.
    ///
    /// # Errors
    ///
    /// Why the server could not say.
    fn stat(&self, path: &str) -> Result<Option<Stamp>, RemoteError> {
        let _ = path;
        Err(RemoteError::Unsupported)
    }

    /// Writes to `out` the file `path` from byte `from` on; the bytes written.
    ///
    /// # Errors
    ///
    /// Why it stopped; what was written stays written.
    fn read(
        &self,
        path: &str,
        from: u64,
        out: &mut dyn Write,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let _ = (path, from, out, cancelled);
        Err(RemoteError::Unsupported)
    }

    /// Writes `data` to the file `path`: a new one when `from` is 0 (never over one that is
    /// there: [`RemoteError::Exists`]), else after its first `from` bytes, which are kept (an
    /// upload resumed); the bytes written.
    ///
    /// # Errors
    ///
    /// Why it stopped; what was written stays written.
    fn write(
        &self,
        path: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let _ = (path, from, data, cancelled);
        Err(RemoteError::Unsupported)
    }

    /// Renames `from` to `to`, never over what is at `to` ([`RemoteError::Exists`]).
    ///
    /// # Errors
    ///
    /// Why it did not.
    fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        let _ = (from, to);
        Err(RemoteError::Unsupported)
    }

    /// Copies `from` to `to` on the server itself (Shift F5, spec « Ce qui change selon le
    /// type »): a file, or a folder (`dir`) with all it holds; never over what is at `to`
    /// ([`RemoteError::Exists`]). `dir` says which where S3 has an object and a prefix of the
    /// same name. Only S3 can: the others refuse it, and the state says so first.
    ///
    /// # Errors
    ///
    /// Why it did not; what a folder's copy made before stays.
    fn duplicate(
        &self,
        from: &str,
        to: &str,
        dir: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), RemoteError> {
        let _ = (from, to, dir, cancelled);
        Err(RemoteError::Unsupported)
    }

    /// Whether [`rename`](Self::rename) refuses a name that is taken, as the server does it:
    /// asked once per session, by its own test names.
    fn refuses_taken_names(&self) -> bool {
        false
    }

    /// What the server guarantees in the folder `folder`: tried once per session by the kind
    /// that can (S3: its own test object, then the bucket's versioning), kept in memory, never
    /// in the connection. A kind without conditions says none.
    fn conditions(&self, folder: &str) -> Conditions {
        let _ = folder;
        Conditions::default()
    }

    /// Whether a read cut can go on from where it stopped ([`read`](Self::read) with a `from`
    /// past 0) with the certainty of reading the same file: the server refuses the rest of a
    /// file changed since its read began ([`RemoteError::Changed`]), as S3 does with
    /// `If-Match` on a range. A kind without that says no, and a cut read starts again.
    fn reads_resume(&self) -> bool {
        false
    }

    /// What the dates this server lists are worth.
    fn dates(&self) -> Dates {
        Dates::Exact
    }

    /// The file's own date (Unix milliseconds) where the listed one is when it was sent
    /// ([`Dates::Apart`]); `None` for a file that carries none.
    ///
    /// # Errors
    ///
    /// Why it could not be read.
    fn file_date(&self, path: &str) -> Result<Option<i64>, RemoteError> {
        let _ = path;
        Ok(None)
    }

    /// Whether a write under a file's own name replaces it in one go, the server having no
    /// rename that would keep the old one aside (S3): a copy then publishes under the name
    /// itself, with neither a temporary name nor an old file put aside
    /// ([`put_over`](Self::put_over)). A kind that renames says no.
    fn publishes_in_place(&self) -> bool {
        false
    }

    /// What is at the file `path` and its ETag, read together (one `HeadObject`): what a
    /// conditional [`put_over`](Self::put_over) names. `None` when no file is there.
    ///
    /// # Errors
    ///
    /// Why the server could not say; [`RemoteError::Unsupported`] for a kind without ETags.
    fn tag(&self, path: &str) -> Result<Option<(Stamp, String)>, RemoteError> {
        let _ = path;
        Err(RemoteError::Unsupported)
    }

    /// Writes `data` over the file `path` in one go, all of it or nothing; the bytes written.
    /// With `if_match`, only while the file's ETag is still that one: else the server refuses
    /// and nothing is written ([`RemoteError::Changed`]). Without, whatever is there is
    /// replaced: the caller has said why it may.
    ///
    /// # Errors
    ///
    /// Why it did not; [`RemoteError::NotFound`] when no file is there.
    fn put_over(
        &self,
        path: &str,
        if_match: Option<&str>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let _ = (path, if_match, data, cancelled);
        Err(RemoteError::Unsupported)
    }

    /// Writes `data` under `path` in place, as [`write`](Self::write) does a new file (`when`
    /// [`PutWhen::Absent`]) and [`put_over`](Self::put_over) an old one, and keeps what a cut
    /// left of it under `key`, the identity of its source, where the server can (S3's upload in
    /// parts, under its `UploadId`, in the session's memory): with `from` > 0, the write goes on
    /// from that byte, as [`resumable`](Self::resumable) gave it. A kind that cannot keep it
    /// writes from 0 only.
    ///
    /// # Errors
    ///
    /// As [`write`](Self::write) and [`put_over`](Self::put_over);
    /// [`RemoteError::Unsupported`] for `from` > 0 where nothing is kept.
    fn put_resumable(
        &self,
        path: &str,
        when: &PutWhen,
        key: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let _ = key;
        if from != 0 {
            return Err(RemoteError::Unsupported);
        }
        match when {
            PutWhen::Absent => self.write(path, 0, data, cancelled),
            PutWhen::Etag(etag) => self.put_over(path, Some(etag), data, cancelled),
            PutWhen::Anything => self.put_over(path, None, data, cancelled),
        }
    }

    /// How many bytes of `path` a cut [`put_resumable`](Self::put_resumable) of the source
    /// `key` left kept on the server, to go on from; `None` when nothing is (another source,
    /// the upload gone, a kind that keeps nothing): the file starts again.
    fn resumable(&self, path: &str, key: &str) -> Option<u64> {
        let _ = (path, key);
        None
    }

    /// [`refuses_taken_names`](Self::refuses_taken_names), asked in `folder` (where a copy
    /// goes, which Hold may write in) when not known yet: still once per session. Browsing a
    /// server never asks it, since asking writes two test names (spec l.309).
    fn refuses_taken_names_in(&self, folder: &str) -> bool {
        let _ = folder;
        self.refuses_taken_names()
    }

    /// Deletes the file `path`.
    ///
    /// # Errors
    ///
    /// Why it did not.
    fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        let _ = path;
        Err(RemoteError::Unsupported)
    }

    /// Whether `path` is a symbolic link. [`stat`](Self::stat) and a listing say what it leads
    /// to (a link to a folder opens as one); a deletion takes the link itself, never what it
    /// leads to, and a copy never goes into it. A source without links says no.
    ///
    /// # Errors
    ///
    /// Why it could not tell.
    fn is_link(&self, path: &str) -> Result<bool, RemoteError> {
        let _ = path;
        Ok(false)
    }

    /// Deletes the empty folder `path`.
    ///
    /// # Errors
    ///
    /// Why it did not.
    fn remove_dir(&self, path: &str) -> Result<(), RemoteError> {
        let _ = path;
        Err(RemoteError::Unsupported)
    }

    /// Makes the folder `path`, its parent being there.
    ///
    /// # Errors
    ///
    /// Why it did not; [`RemoteError::Exists`] when something is there.
    fn make_dir(&self, path: &str) -> Result<(), RemoteError> {
        let _ = path;
        Err(RemoteError::Unsupported)
    }

    /// Sets the date of the file `path` to `modified_ms` (milliseconds since 1970, UTC), when
    /// the server lets it (FTP's `MFMT`): a copy keeps its file's date.
    ///
    /// # Errors
    ///
    /// Why it did not; [`RemoteError::Unsupported`] for a server that cannot.
    fn set_modified(&self, path: &str, modified_ms: i64) -> Result<(), RemoteError> {
        let _ = (path, modified_ms);
        Err(RemoteError::Unsupported)
    }

    /// The free space where `path` is, when the server says it.
    fn free_space(&self, path: &str) -> Option<u64> {
        let _ = path;
        None
    }

    /// The SHA-256 of the first `length` bytes of the file `path`, when the server computes it
    /// (SFTP's `check-file`): what lets an upload resume.
    fn check_file(&self, path: &str, length: u64) -> Option<[u8; 32]> {
        let _ = (path, length);
        None
    }
}

/// What a kind that goes through no bastion says of one.
const NO_BASTION: &str = "pas de bastion pour ce type";

/// All a session is opened with.
#[derive(Debug, Clone, Copy)]
pub struct Access<'a> {
    /// The server.
    pub connection: &'a Connection,
    /// The server's secret, when Hold has one.
    pub secret: Option<&'a Secret>,
    /// The server's key, when the person trusted it.
    pub trust: Option<&'a str>,
    /// The bastion passed through; `None`: a direct connection.
    pub hop: Option<HopAccess<'a>>,
}

/// All a bastion is signed in to with: its own secret and key, never the server's.
#[derive(Debug, Clone, Copy)]
pub struct HopAccess<'a> {
    /// The bastion.
    pub hop: &'a Hop,
    /// The bastion's secret, when Hold has one.
    pub secret: Option<&'a Secret>,
    /// The bastion's key, when the person trusted it.
    pub trust: Option<&'a str>,
}

impl<'a> HopAccess<'a> {
    /// The bastion of the state's `job`.
    pub fn of(job: &'a HopJob) -> Self {
        Self {
            hop: &job.hop,
            secret: job.secret.as_ref(),
            trust: job.trust.as_deref(),
        }
    }
}

impl<'a> Access<'a> {
    /// `connection` through no bastion.
    pub fn direct(
        connection: &'a Connection,
        secret: Option<&'a Secret>,
        trust: Option<&'a str>,
    ) -> Self {
        Self {
            connection,
            secret,
            trust,
            hop: None,
        }
    }

    /// For the kinds that go through no bastion: with one, nothing is tried.
    ///
    /// # Errors
    ///
    /// [`Refusal::Refused`] with a bastion.
    pub fn without_hop(&self) -> Result<(), Refusal> {
        match self.hop {
            None => Ok(()),
            Some(_) => Err(no_bastion()),
        }
    }
}

fn no_bastion() -> Refusal {
    Refusal::Refused {
        why: NO_BASTION.into(),
    }
}

/// A kind of remote source: what opens a session.
pub trait RemoteSource: Send + Sync {
    /// Opens a session to `access`'s connection, with its secret when Hold has one, trusting
    /// the server's key when the person did (added where `ssh` keeps them first), telling
    /// `on_step` each step reached (« Sonde du serveur »…) as the kind words it. With a
    /// bastion, through it or not at all: never directly.
    ///
    /// # Errors
    ///
    /// Why it did not open, or what it needs to (a secret, a key to trust).
    fn connect(
        &self,
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal>;

    /// « Tester » a bastion: signs in to it and leaves, asking it for no server.
    ///
    /// # Errors
    ///
    /// Why it did not let in, or what it needs to; a kind that goes through none refuses.
    fn reach(&self, hop: &HopAccess<'_>, on_step: &mut dyn FnMut(&str)) -> Result<(), Refusal> {
        let _ = (hop, on_step);
        Err(no_bastion())
    }
}

/// The sessions' sources, one per kind: a connection goes to its kind's. Each kind's PR adds
/// its own (`hold_remote::sources`); a kind none was given for is refused, which the state never
/// asks, since it opens only the kinds offered.
#[derive(Default, Clone)]
pub struct KindSources {
    by_kind: Vec<(RemoteKind, Arc<dyn RemoteSource>)>,
}

impl KindSources {
    /// `source` opens the sessions of `kind`'s connections (it replaces one given before).
    #[must_use]
    pub fn with(mut self, kind: RemoteKind, source: Arc<dyn RemoteSource>) -> Self {
        self.by_kind.retain(|(k, _)| *k != kind);
        self.by_kind.push((kind, source));
        self
    }

    /// The kinds given a source.
    pub fn kinds(&self) -> Vec<RemoteKind> {
        self.by_kind.iter().map(|(k, _)| *k).collect()
    }

    /// The source of `kind`.
    fn of(&self, kind: RemoteKind) -> Result<&dyn RemoteSource, Refusal> {
        match self.by_kind.iter().find(|(k, _)| *k == kind) {
            Some((_, source)) => Ok(source.as_ref()),
            // (never shown: the state opens only the kinds offered)
            None => Err(Refusal::Refused {
                why: format!("pas de source pour {kind:?}"),
            }),
        }
    }
}

impl RemoteSource for KindSources {
    fn connect(
        &self,
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        self.of(access.connection.settings.kind())?
            .connect(access, on_step)
    }

    /// A bastion speaks SSH: SFTP's source reaches it.
    fn reach(&self, hop: &HopAccess<'_>, on_step: &mut dyn FnMut(&str)) -> Result<(), Refusal> {
        self.of(RemoteKind::Sftp)?.reach(hop, on_step)
    }
}

/// The [`DirSource`] of the remote folders: their paths go to their connection's session,
/// every other path to `inner`.
pub struct RemoteDirs {
    inner: Arc<dyn DirSource>,
    source: Arc<dyn RemoteSource>,
    sessions: Mutex<HashMap<ConnectionId, Slot>>,
}

/// The session of a connection, and which attempt may put one there. The attempts are numbered
/// in the order the state asks for them, whichever thread comes first.
#[derive(Default)]
struct Slot {
    /// The newest attempt begun, or the one after the last given up: any before it is stale.
    attempt: u64,
    /// The session `attempt` opened.
    session: Option<Arc<dyn Session>>,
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

    /// Opens a session to `access`'s connection as its `attempt` (closing the one it had),
    /// telling `on_step` its steps. `false` when that attempt was given up meanwhile, or a newer
    /// one begun: its session is closed, and the connection's is left as it is.
    ///
    /// # Errors
    ///
    /// Why it did not open; the session it had is closed all the same.
    pub fn open(
        &self,
        access: &Access<'_>,
        attempt: u64,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<bool, Refusal> {
        let id = access.connection.id;
        let before = {
            let mut sessions = lock(&self.sessions);
            let slot = sessions.entry(id).or_default();
            if attempt < slot.attempt {
                return Ok(false);
            }
            slot.attempt = attempt;
            slot.session.take()
        };
        // (a session closes off the lock, here and below)
        drop(before);
        let session = self.source.connect(access, on_step)?;
        let mut sessions = lock(&self.sessions);
        match sessions.get_mut(&id) {
            Some(slot) if slot.attempt == attempt => {
                slot.session = Some(session);
                Ok(true)
            }
            _ => {
                drop(sessions);
                drop(session);
                Ok(false)
            }
        }
    }

    /// « Tester »: opens a session of its own to `access`'s connection (never the tabs'), lists
    /// its start folder, and closes it; how long it took, and how many entries it listed (the
    /// buckets of an S3 account without a bucket). It asks nothing and trusts no key, whatever
    /// `access` says.
    ///
    /// # Errors
    ///
    /// Why the session did not open, or the folder could not be listed.
    pub fn trial(&self, access: &Access<'_>) -> Result<Tried, TrialFailure> {
        let started = std::time::Instant::now();
        let untrusting = Access {
            trust: None,
            hop: access.hop.map(|hop| HopAccess { trust: None, ..hop }),
            ..*access
        };
        let session = (self.source)
            .connect(&untrusting, &mut |_| {})
            .map_err(TrialFailure::Refused)?;
        let listed = session
            .list(&access.connection.start, 1000, &|| false, &mut |_| {})
            .map_err(TrialFailure::List)?;
        Ok(Tried {
            took: started.elapsed(),
            account: None,
            count: Some(listed as u64),
        })
    }

    /// « Tester » a bastion: signs in to it and leaves; no session is kept. A key is trusted when
    /// the person did, in the test's own question.
    ///
    /// # Errors
    ///
    /// As [`RemoteSource::reach`].
    pub fn reach(&self, hop: &HopAccess<'_>) -> Result<(), Refusal> {
        self.source.reach(hop, &mut |_| {})
    }

    /// Gives up `attempt` of `id` and those before it (« Annuler », `Ctrl Maj F`, the connection
    /// removed): their session closes, and one still opening will not be kept. A newer attempt
    /// is left as it is.
    pub fn close(&self, id: ConnectionId, attempt: u64) {
        let closed = {
            let mut sessions = lock(&self.sessions);
            let slot = sessions.entry(id).or_default();
            if slot.attempt > attempt {
                return;
            }
            slot.attempt = attempt + 1;
            slot.session.take()
        };
        drop(closed);
    }

    /// How the session of `id` is; `None` when there is none.
    pub fn health(&self, id: ConnectionId) -> Option<Health> {
        self.session(id).map(|s| s.health())
    }

    /// The open session of `id`, for its operations.
    pub fn session(&self, id: ConnectionId) -> Option<Arc<dyn Session>> {
        lock(&self.sessions).get(&id)?.session.clone()
    }

    /// The open session of `id` if `attempt` opened it, and nothing took its place since.
    pub fn session_of(&self, id: ConnectionId, attempt: u64) -> Option<Arc<dyn Session>> {
        let sessions = lock(&self.sessions);
        let slot = sessions.get(&id).filter(|s| s.attempt == attempt)?;
        slot.session.clone()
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
        let Some(session) = self.session(at.connection) else {
            return Err(ListError::ServerSilent);
        };
        session.list(&at.path, batch, cancelled, on_batch)
    }
}

/// A remote source in memory, for the tests: folders and their entries, the steps it says,
/// and how it fails, as a server may.
#[derive(Default)]
pub struct MemoryRemote {
    /// Its folders' entries, which every session shares.
    folders: Arc<Mutex<HashMap<String, Vec<Entry>>>>,
    steps: Vec<String>,
    refusal: Mutex<Option<Refusal>>,
    health: Arc<Mutex<Health>>,
    /// The secrets it was given, to check none is lost or sent where it should not be.
    given: Mutex<Vec<Option<String>>>,
    /// The keys it was asked to trust.
    trusted: Mutex<Vec<String>>,
    /// The answers of the next connections, before `refusal`: one each.
    answers: Mutex<Vec<Refusal>>,
    /// Its files and folders, which every session shares.
    tree: Arc<Mutex<MemoryTree>>,
}

/// The files of a [`MemoryRemote`]: by path, a folder (`None`) or a file's bytes.
#[derive(Default)]
pub struct MemoryTree {
    items: BTreeMap<String, Option<Vec<u8>>>,
    /// What `check-file` gives: `false` for a server without it.
    checks: bool,
    /// Its renames replace what is there (a server that does not refuse a taken name).
    overwrites: bool,
    /// What it guarantees (S3 with `If-Match`, a bucket with versions); none by default.
    conditions: Conditions,
    /// The next read or write is cut after this many bytes: the connection is lost.
    cut_at: Option<u64>,
    /// Its symbolic links, to the path they lead to.
    links: BTreeMap<String, String>,
    /// The dates set on its files, by path; with `dates`, its sessions set them.
    modified: BTreeMap<String, i64>,
    /// Its sessions set a file's date (`MFMT`).
    dates: bool,
    /// The bytes its reads gave, all told.
    read: u64,
    /// It publishes in place, with ETags (an S3).
    in_place: bool,
    /// What a second client writes over the next file put over, just before it is.
    before_put: Option<Vec<u8>>,
    /// It keeps what a cut write in place left, by path and source (S3's uploads in parts).
    resumes: bool,
    /// What it kept, by path and source.
    kept: BTreeMap<(String, String), Vec<u8>>,
    /// What its sessions' listed dates are worth.
    listed_dates: Dates,
    /// The files' own dates, by path (`Dates::Apart`).
    own_dates: BTreeMap<String, i64>,
    /// How many of those were asked.
    dates_read: u64,
    /// A read resumed after a cut goes on only while the file is as its read from the start
    /// found it (S3's range under `If-Match`).
    reads_resume: bool,
    /// The ETag each file had at its last read from the start.
    read_tags: BTreeMap<String, String>,
    /// How long its copies on the server take (Shift F5): a long one says nothing meanwhile.
    duplicate_takes: Option<std::time::Duration>,
    /// Its renames copy and leave the old one where it is (S3 without `If-Match`).
    rename_keeps_old: bool,
    /// The next write in place is made, then its answer is lost (the connection cut just
    /// after the service applied it).
    answer_lost: bool,
    /// Folders its listing refuses (an account without the right on a part of a bucket).
    unreadable: std::collections::BTreeSet<String>,
}

impl MemoryTree {
    /// The path `path` leads to: through its link, if it is one.
    fn followed<'a>(&'a self, path: &'a str) -> &'a str {
        self.links.get(path).map_or(path, String::as_str)
    }
}

fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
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

    /// The file `path` holds `bytes` (its folders made).
    pub fn put(&self, path: &str, bytes: &[u8]) {
        let mut tree = lock(&self.tree);
        let mut dir = parent(path);
        while dir != "/" {
            tree.items.entry(dir.to_string()).or_insert(None);
            dir = parent(dir);
        }
        tree.items.insert(path.to_string(), Some(bytes.to_vec()));
    }

    /// A symbolic link `path` to `target`.
    pub fn put_link(&self, path: &str, target: &str) {
        lock(&self.tree)
            .links
            .insert(path.to_string(), target.to_string());
    }

    /// The folder `path` is there.
    pub fn put_dir(&self, path: &str) {
        lock(&self.tree).items.insert(path.to_string(), None);
    }

    /// What the file `path` holds; `None` for no file.
    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        lock(&self.tree).items.get(path).cloned().flatten()
    }

    /// Every path there, folders and files, in order.
    pub fn paths(&self) -> Vec<String> {
        lock(&self.tree).items.keys().cloned().collect()
    }

    /// Its sessions give `check-file` (`true`) or not.
    pub fn set_checks(&self, yes: bool) {
        lock(&self.tree).checks = yes;
    }

    /// The bytes its reads gave so far, all told.
    pub fn bytes_read(&self) -> u64 {
        lock(&self.tree).read
    }

    /// The next read or write stops after `bytes`, the connection lost (until
    /// [`set_health`](Self::set_health) mends it).
    pub fn cut_at(&self, bytes: u64) {
        lock(&self.tree).cut_at = Some(bytes);
    }

    /// Its renames copy and leave the old one (S3 without `If-Match`).
    pub fn rename_keeps_old(&self) {
        lock(&self.tree).rename_keeps_old = true;
    }

    /// Its next write in place is made, and its answer lost.
    pub fn lose_next_answer(&self) {
        lock(&self.tree).answer_lost = true;
    }

    /// Its copies on the server (Shift F5) take `time`, stopped as soon as asked.
    pub fn duplicates_in(&self, time: std::time::Duration) {
        lock(&self.tree).duplicate_takes = Some(time);
    }

    /// What its sessions say their listed dates are worth.
    pub fn set_listed_dates(&self, dates: Dates) {
        lock(&self.tree).listed_dates = dates;
    }

    /// The file `path` carries its own date `ms` (with [`Dates::Apart`]).
    pub fn put_date(&self, path: &str, ms: i64) {
        lock(&self.tree).own_dates.insert(path.to_string(), ms);
    }

    /// How many files' own dates were asked.
    pub fn dates_read(&self) -> u64 {
        lock(&self.tree).dates_read
    }

    /// Its sessions set a file's date (`MFMT`), or not.
    pub fn set_dates(&self, yes: bool) {
        lock(&self.tree).dates = yes;
    }

    /// The date set on `path`, if one was.
    pub fn modified(&self, path: &str) -> Option<i64> {
        lock(&self.tree).modified.get(path).copied()
    }

    /// Its renames replace a taken name (`true`), as some servers do, or refuse it.
    pub fn set_overwrites(&self, yes: bool) {
        lock(&self.tree).overwrites = yes;
    }

    /// What its sessions say they guarantee, everywhere.
    pub fn set_conditions(&self, conditions: Conditions) {
        lock(&self.tree).conditions = conditions;
    }

    /// Its sessions publish in place and give ETags (`true`), as an S3 does, or rename.
    pub fn set_in_place(&self, yes: bool) {
        lock(&self.tree).in_place = yes;
    }

    /// Keeps what a cut write in place left, to go on from (an S3's uploads in parts).
    pub fn set_resumes(&self, yes: bool) {
        lock(&self.tree).resumes = yes;
    }

    /// Its reads cut go on from where they stopped, under the file's ETag (`true`), as S3's do.
    pub fn set_reads_resume(&self, yes: bool) {
        lock(&self.tree).reads_resume = yes;
    }

    /// Forgets what it kept of cut writes (an upload abandoned on the service).
    pub fn drop_kept(&self) {
        lock(&self.tree).kept.clear();
    }

    /// A second client writes `bytes` over the next file put over, just before it is: between
    /// the control and the action.
    pub fn write_before_put(&self, bytes: &[u8]) {
        lock(&self.tree).before_put = Some(bytes.to_vec());
    }

    /// Its listing of `folder` is refused, as an account without the right there sees it.
    pub fn refuse_listing(&self, folder: &str) {
        lock(&self.tree).unreadable.insert(folder.to_string());
    }

    /// The ETag its sessions give for `bytes`.
    #[must_use]
    pub fn etag_of(bytes: &[u8]) -> String {
        use sha2::Digest;
        let sum: [u8; 32] = sha2::Sha256::digest(bytes).into();
        sum[..16].iter().map(|b| format!("{b:02x}")).collect()
    }
}

struct MemorySession {
    folders: Arc<Mutex<HashMap<String, Vec<Entry>>>>,
    health: Arc<Mutex<Health>>,
    tree: Arc<Mutex<MemoryTree>>,
}

impl MemorySession {
    /// Cuts the connection when `written` reaches the cut asked for.
    fn cut(&self, written: u64) -> Result<(), RemoteError> {
        let mut tree = lock(&self.tree);
        if tree.cut_at.is_some_and(|at| written >= at) {
            tree.cut_at = None;
            *lock(&self.health) = Health::Lost { tries: 0 };
            return Err(RemoteError::Lost);
        }
        Ok(())
    }

    fn alive(&self) -> Result<(), RemoteError> {
        match *lock(&self.health) {
            Health::Lost { .. } => Err(RemoteError::Lost),
            _ => Ok(()),
        }
    }

    fn folder_there(tree: &MemoryTree, path: &str) -> bool {
        path == "/" || matches!(tree.items.get(path), Some(None))
    }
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
        let path = lock(&self.tree).followed(path).to_string();
        if lock(&self.tree).unreadable.contains(&path) {
            return Err(ListError::AccessDenied);
        }
        let entries = lock(&self.folders)
            .get(&path)
            .cloned()
            .ok_or(ListError::NotFound)?;
        for chunk in entries.chunks(batch.max(1)) {
            if cancelled() {
                return Err(ListError::Cancelled);
            }
            on_batch(chunk.to_vec());
        }
        Ok(entries.len())
    }

    fn dates(&self) -> Dates {
        lock(&self.tree).listed_dates
    }

    fn file_date(&self, path: &str) -> Result<Option<i64>, RemoteError> {
        self.alive()?;
        let mut tree = lock(&self.tree);
        tree.dates_read += 1;
        Ok(tree.own_dates.get(path).copied())
    }

    fn health(&self) -> Health {
        *lock(&self.health)
    }

    fn stat(&self, path: &str) -> Result<Option<Stamp>, RemoteError> {
        self.alive()?;
        let tree = lock(&self.tree);
        let path = tree.followed(path);
        if path == "/" {
            return Ok(Some(Stamp {
                dir: true,
                size: 0,
                modified_ms: 0,
                id: None,
            }));
        }
        Ok(tree.items.get(path).map(|item| Stamp {
            dir: item.is_none(),
            size: item.as_ref().map_or(0, |b| b.len() as u64),
            modified_ms: tree.modified.get(path).copied().unwrap_or(0),
            id: None,
        }))
    }

    fn read(
        &self,
        path: &str,
        from: u64,
        out: &mut dyn Write,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        self.alive()?;
        let bytes = {
            let tree = lock(&self.tree);
            tree.items.get(tree.followed(path)).cloned().flatten()
        };
        let bytes = bytes.ok_or(RemoteError::NotFound)?;
        {
            let mut tree = lock(&self.tree);
            let now = MemoryRemote::etag_of(&bytes);
            if from == 0 {
                tree.read_tags.insert(path.to_string(), now);
            } else if tree.reads_resume && tree.read_tags.get(path).is_some_and(|was| *was != now) {
                return Err(RemoteError::Changed);
            }
        }
        let rest = bytes.get(from as usize..).unwrap_or_default();
        let mut written = 0;
        for chunk in rest.chunks(4096) {
            if cancelled() {
                return Err(RemoteError::Cancelled);
            }
            self.alive()?;
            out.write_all(chunk)
                .map_err(|e| RemoteError::Local(e.to_string()))?;
            written += chunk.len() as u64;
            lock(&self.tree).read += chunk.len() as u64;
            self.cut(written)?;
        }
        Ok(written)
    }

    fn write(
        &self,
        path: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        self.alive()?;
        {
            let mut tree = lock(&self.tree);
            if !Self::folder_there(&tree, parent(path)) {
                return Err(RemoteError::NotFound);
            }
            match (tree.items.get_mut(path), from) {
                (Some(_), 0) => return Err(RemoteError::Exists),
                (None, 0) => {
                    tree.items.insert(path.to_string(), Some(Vec::new()));
                }
                (Some(Some(bytes)), from) if bytes.len() as u64 >= from => {
                    bytes.truncate(from as usize);
                }
                _ => return Err(RemoteError::NotFound),
            }
        }
        let mut buf = [0u8; 4096];
        let mut written = 0;
        loop {
            if cancelled() {
                return Err(RemoteError::Cancelled);
            }
            self.alive()?;
            let n = data
                .read(&mut buf)
                .map_err(|e| RemoteError::Local(e.to_string()))?;
            if n == 0 {
                return Ok(written);
            }
            let mut tree = lock(&self.tree);
            let Some(Some(bytes)) = tree.items.get_mut(path) else {
                return Err(RemoteError::NotFound);
            };
            bytes.extend_from_slice(&buf[..n]);
            written += n as u64;
            drop(tree);
            self.cut(written)?;
        }
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        self.alive()?;
        let mut tree = lock(&self.tree);
        if !tree.items.contains_key(from) {
            return Err(RemoteError::NotFound);
        }
        if tree.items.contains_key(to) && !tree.overwrites {
            return Err(RemoteError::Exists);
        }
        if !Self::folder_there(&tree, parent(to)) {
            return Err(RemoteError::NotFound);
        }
        let below = format!("{from}/");
        let moved: Vec<String> = tree
            .items
            .keys()
            .filter(|k| *k == from || k.starts_with(&below))
            .cloned()
            .collect();
        for old in moved {
            let item = match tree.rename_keeps_old {
                true => tree.items.get(&old).cloned().flatten(),
                false => tree.items.remove(&old).flatten(),
            };
            let new = format!("{to}{}", &old[from.len()..]);
            if let Some(date) = tree.modified.remove(&old) {
                tree.modified.insert(new.clone(), date);
            }
            tree.items.insert(new, item);
        }
        Ok(())
    }

    fn duplicate(
        &self,
        from: &str,
        to: &str,
        _dir: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), RemoteError> {
        self.alive()?;
        let takes = lock(&self.tree).duplicate_takes;
        if let Some(takes) = takes {
            let begun = std::time::Instant::now();
            while begun.elapsed() < takes {
                if cancelled() {
                    return Err(RemoteError::Cancelled);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        let mut tree = lock(&self.tree);
        if !tree.items.contains_key(from) {
            return Err(RemoteError::NotFound);
        }
        if tree.items.contains_key(to) {
            return Err(RemoteError::Exists);
        }
        let below = format!("{from}/");
        let copied: Vec<String> = tree
            .items
            .keys()
            .filter(|k| *k == from || k.starts_with(&below))
            .cloned()
            .collect();
        for old in copied {
            if cancelled() {
                return Err(RemoteError::Cancelled);
            }
            let item = tree.items.get(&old).cloned().flatten();
            tree.items
                .insert(format!("{to}{}", &old[from.len()..]), item);
        }
        Ok(())
    }

    fn refuses_taken_names(&self) -> bool {
        !lock(&self.tree).overwrites
    }

    fn conditions(&self, _folder: &str) -> Conditions {
        lock(&self.tree).conditions
    }

    fn publishes_in_place(&self) -> bool {
        lock(&self.tree).in_place
    }

    fn reads_resume(&self) -> bool {
        lock(&self.tree).reads_resume
    }

    fn tag(&self, path: &str) -> Result<Option<(Stamp, String)>, RemoteError> {
        self.alive()?;
        let tree = lock(&self.tree);
        if !tree.in_place {
            return Err(RemoteError::Unsupported);
        }
        Ok(match tree.items.get(path) {
            Some(Some(bytes)) => Some((
                Stamp {
                    dir: false,
                    size: bytes.len() as u64,
                    modified_ms: 0,
                    id: None,
                },
                MemoryRemote::etag_of(bytes),
            )),
            _ => None,
        })
    }

    fn put_over(
        &self,
        path: &str,
        if_match: Option<&str>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        self.alive()?;
        if !lock(&self.tree).in_place {
            return Err(RemoteError::Unsupported);
        }
        // (taken whole first: the object changes in one go, or not at all)
        let mut body = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            if cancelled() {
                return Err(RemoteError::Cancelled);
            }
            let n = data
                .read(&mut buf)
                .map_err(|e| RemoteError::Local(e.to_string()))?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        self.alive()?;
        let mut tree = lock(&self.tree);
        if let Some(theirs) = tree.before_put.take()
            && let Some(Some(bytes)) = tree.items.get_mut(path)
        {
            *bytes = theirs;
        }
        let Some(Some(bytes)) = tree.items.get_mut(path) else {
            return Err(RemoteError::NotFound);
        };
        if if_match.is_some_and(|etag| etag != MemoryRemote::etag_of(bytes)) {
            return Err(RemoteError::Changed);
        }
        let n = body.len() as u64;
        *bytes = body;
        Ok(n)
    }

    fn put_resumable(
        &self,
        path: &str,
        when: &PutWhen,
        key: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        self.alive()?;
        let id = (path.to_string(), key.to_string());
        let mut body = {
            let mut tree = lock(&self.tree);
            if !tree.in_place {
                return Err(RemoteError::Unsupported);
            }
            match (from, tree.kept.remove(&id)) {
                (0, _) => Vec::new(),
                (from, Some(kept)) if kept.len() as u64 == from => kept,
                _ => return Err(RemoteError::Unsupported),
            }
        };
        let mut buf = [0u8; 4096];
        loop {
            if cancelled() {
                return Err(RemoteError::Cancelled);
            }
            let n = data
                .read(&mut buf)
                .map_err(|e| RemoteError::Local(e.to_string()))?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
            if let Err(e) = self.cut(body.len() as u64 - from) {
                let mut tree = lock(&self.tree);
                if tree.resumes {
                    tree.kept.insert(id, body);
                }
                return Err(e);
            }
        }
        self.alive()?;
        let mut tree = lock(&self.tree);
        if let Some(theirs) = tree.before_put.take()
            && let Some(Some(bytes)) = tree.items.get_mut(path)
        {
            *bytes = theirs;
        }
        let there = tree.items.get(path).cloned();
        match (when, &there) {
            (PutWhen::Absent, Some(_)) => return Err(RemoteError::Exists),
            (PutWhen::Etag(_) | PutWhen::Anything, None | Some(None)) => {
                return Err(RemoteError::NotFound);
            }
            (PutWhen::Etag(etag), Some(Some(bytes))) if *etag != MemoryRemote::etag_of(bytes) => {
                return Err(RemoteError::Changed);
            }
            _ => {}
        }
        if !Self::folder_there(&tree, parent(path)) {
            return Err(RemoteError::NotFound);
        }
        let n = body.len() as u64 - from;
        tree.items.insert(path.to_string(), Some(body));
        if std::mem::take(&mut tree.answer_lost) {
            return Err(RemoteError::Lost);
        }
        Ok(n)
    }

    fn resumable(&self, path: &str, key: &str) -> Option<u64> {
        lock(&self.tree)
            .kept
            .get(&(path.to_string(), key.to_string()))
            .map(|b| b.len() as u64)
    }

    fn is_link(&self, path: &str) -> Result<bool, RemoteError> {
        self.alive()?;
        Ok(lock(&self.tree).links.contains_key(path))
    }

    fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        self.alive()?;
        let mut tree = lock(&self.tree);
        // (a link goes itself, as a file: never what it leads to)
        if tree.links.remove(path).is_some() {
            return Ok(());
        }
        match tree.items.get(path) {
            Some(Some(_)) => {
                tree.items.remove(path);
                Ok(())
            }
            Some(None) => Err(RemoteError::Denied("c'est un dossier".into())),
            None => Err(RemoteError::NotFound),
        }
    }

    fn remove_dir(&self, path: &str) -> Result<(), RemoteError> {
        self.alive()?;
        let mut tree = lock(&self.tree);
        let below = format!("{path}/");
        if tree.items.keys().any(|k| k.starts_with(&below)) {
            return Err(RemoteError::Denied("le dossier n'est pas vide".into()));
        }
        match tree.items.get(path) {
            Some(None) => {
                tree.items.remove(path);
                Ok(())
            }
            Some(Some(_)) => Err(RemoteError::Denied("c'est un fichier".into())),
            None => Err(RemoteError::NotFound),
        }
    }

    fn make_dir(&self, path: &str) -> Result<(), RemoteError> {
        self.alive()?;
        let mut tree = lock(&self.tree);
        if tree.items.contains_key(path) {
            return Err(RemoteError::Exists);
        }
        if !Self::folder_there(&tree, parent(path)) {
            return Err(RemoteError::NotFound);
        }
        tree.items.insert(path.to_string(), None);
        Ok(())
    }

    fn set_modified(&self, path: &str, modified_ms: i64) -> Result<(), RemoteError> {
        self.alive()?;
        let mut tree = lock(&self.tree);
        if !tree.dates {
            return Err(RemoteError::Unsupported);
        }
        match tree.items.get(path) {
            Some(Some(_)) => {
                tree.modified.insert(path.to_string(), modified_ms);
                Ok(())
            }
            Some(None) => Err(RemoteError::Denied("c'est un dossier".into())),
            None => Err(RemoteError::NotFound),
        }
    }

    fn check_file(&self, path: &str, length: u64) -> Option<[u8; 32]> {
        use sha2::Digest;
        let tree = lock(&self.tree);
        if !tree.checks {
            return None;
        }
        let bytes = tree.items.get(path)?.as_ref()?;
        let head = bytes.get(..usize::try_from(length).ok()?)?;
        Some(sha2::Sha256::digest(head).into())
    }
}

impl RemoteSource for MemoryRemote {
    fn connect(
        &self,
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        lock(&self.given).push(access.secret.map(|s| s.expose().to_string()));
        if let Some(key) = access.trust {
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
            folders: self.folders.clone(),
            health: self.health.clone(),
            tree: self.tree.clone(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use hold_core::entry::EntryKind;
    use hold_core::remote::RemoteKind;

    use super::*;

    #[test]
    fn a_listing_that_failed_is_said_in_words_never_as_rust_writes_it() {
        assert_eq!(
            RemoteError::from(ListError::AccessDenied).message(),
            "accès refusé"
        );
        assert_eq!(
            RemoteError::from(ListError::NotFound),
            RemoteError::NotFound
        );
        assert_eq!(
            RemoteError::from(ListError::Cancelled),
            RemoteError::Cancelled
        );
        assert_eq!(
            RemoteError::from(ListError::ServerSilent),
            RemoteError::Lost
        );
        assert_eq!(
            RemoteError::from(ListError::Os(5)).message(),
            "le dossier n'a pas pu être lu"
        );
    }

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
        dirs.open(&Access::direct(&vps(), None, None), 1, &mut |s| {
            steps.push(s.to_string())
        })
        .unwrap();
        assert_eq!(steps, ["Sonde du serveur", "Connexion"]);
        assert_eq!(listed(&dirs, &www()).unwrap(), ["index.html", "css", "img"]);
        let gone = RemoteLocation::from_path(&www()).map(|mut l| {
            l.path = "/nulle-part".into();
            l.to_path().unwrap()
        });
        assert_eq!(listed(&dirs, &gone.unwrap()), Err(ListError::NotFound));
        dirs.close(ConnectionId::Saved(1), 1);
        assert_eq!(listed(&dirs, &www()), Err(ListError::ServerSilent));
        assert_eq!(dirs.health(ConnectionId::Saved(1)), None);
    }

    #[test]
    fn a_refused_connection_keeps_no_session() {
        let source = remote();
        let dirs = RemoteDirs::new(Arc::new(Disk), source.clone());
        dirs.open(&Access::direct(&vps(), None, None), 1, &mut |_| {})
            .unwrap();
        source.refuse(Some(Refusal::Refused {
            why: "Mot de passe incorrect".into(),
        }));
        let secret = Secret::new("hunter2");
        let e = dirs
            .open(&Access::direct(&vps(), Some(&secret), None), 1, &mut |_| {})
            .unwrap_err();
        assert!(matches!(e, Refusal::Refused { .. }));
        assert_eq!(listed(&dirs, &www()), Err(ListError::ServerSilent));
        assert_eq!(source.given(), [None, Some("hunter2".to_string())]);
    }

    /// The threads that open and close may come in any order: only the attempts' numbers tell.
    #[test]
    fn an_attempt_given_up_or_replaced_never_opens_a_session() {
        let id = ConnectionId::Saved(1);
        let source = remote();
        let dirs = RemoteDirs::new(Arc::new(Disk), source.clone());
        let (vps, tried) = (vps(), || source.given().len());
        let open = |attempt| dirs.open(&Access::direct(&vps, None, None), attempt, &mut |_| {});
        // closed before its thread begins: the server is not even tried
        dirs.close(id, 1);
        assert_eq!((open(1), tried()), (Ok(false), 0));
        assert!(dirs.session(id).is_none());
        // replaced before its thread begins: the newer one stays
        assert_eq!((open(3), tried()), (Ok(true), 1));
        assert_eq!((open(2), tried()), (Ok(false), 1));
        // an older attempt closed late: the newer one stays
        dirs.close(id, 2);
        assert!(dirs.session_of(id, 3).is_some());
        assert!(dirs.session_of(id, 2).is_none());
        dirs.close(id, 3);
        assert!(dirs.session(id).is_none() && dirs.session_of(id, 4).is_none());
        assert_eq!(open(4), Ok(true));
    }

    #[test]
    fn a_session_says_how_it_is() {
        let source = remote();
        let dirs = RemoteDirs::new(Arc::new(Disk), source.clone());
        dirs.open(&Access::direct(&vps(), None, None), 1, &mut |_| {})
            .unwrap();
        assert_eq!(dirs.health(ConnectionId::Saved(1)), Some(Health::Open));
        source.set_health(Health::Lost { tries: 2 });
        assert_eq!(
            dirs.health(ConnectionId::Saved(1)),
            Some(Health::Lost { tries: 2 })
        );
        assert_eq!(listed(&dirs, &www()), Err(ListError::ServerSilent));
    }

    #[test]
    fn a_connection_goes_to_its_kinds_source() {
        let sftp = remote();
        let ftp = remote();
        let sources = KindSources::default()
            .with(RemoteKind::Sftp, sftp.clone())
            .with(RemoteKind::Ftp, ftp.clone());
        assert_eq!(sources.kinds(), [RemoteKind::Sftp, RemoteKind::Ftp]);
        let secret = Secret::new("hunter2");
        let mut steps = Vec::new();
        sources
            .connect(
                &Access::direct(&vps(), Some(&secret), Some("ED25519 SHA256:k3J0")),
                &mut |s| {
                    steps.push(s.to_string());
                },
            )
            .unwrap();
        assert_eq!(steps, ["Sonde du serveur", "Connexion"]);
        assert_eq!(sftp.given(), [Some("hunter2".to_string())]);
        assert_eq!(sftp.trusted(), ["ED25519 SHA256:k3J0"]);
        assert!(ftp.given().is_empty(), "the other kind is not asked");
    }

    /// A source that opens nothing, and notes the keys it was given to trust: the server's,
    /// then the bastion's.
    #[derive(Default)]
    struct Doors {
        trusted: Mutex<Vec<(Option<String>, Option<String>)>>,
        reached: Mutex<Vec<String>>,
    }

    impl RemoteSource for Doors {
        fn connect(
            &self,
            access: &Access<'_>,
            _on_step: &mut dyn FnMut(&str),
        ) -> Result<Arc<dyn Session>, Refusal> {
            let own = |s: Option<&str>| s.map(str::to_string);
            let bastion = access.hop.and_then(|hop| hop.trust);
            lock(&self.trusted).push((own(access.trust), own(bastion)));
            Err(Refusal::Unreachable)
        }

        fn reach(
            &self,
            hop: &HopAccess<'_>,
            _on_step: &mut dyn FnMut(&str),
        ) -> Result<(), Refusal> {
            lock(&self.reached).push(hop.hop.name.clone());
            Ok(())
        }
    }

    fn bastion() -> Hop {
        let written = serde_json::json!({ "id": "b1", "name": "Bastion prod" });
        Hop::from(&hold_core::remote::Bastion::read(&written).unwrap())
    }

    #[test]
    fn a_bastion_is_reached_by_the_source_of_sftp() {
        let sftp = Arc::new(Doors::default());
        let hop = bastion();
        let access = HopAccess {
            hop: &hop,
            secret: None,
            trust: None,
        };
        let sources = KindSources::default().with(RemoteKind::Ftp, remote());
        assert!(sources.reach(&access, &mut |_| {}).is_err());
        let sources = sources.with(RemoteKind::Sftp, sftp.clone());
        assert_eq!(sources.reach(&access, &mut |_| {}), Ok(()));
        assert_eq!(*lock(&sftp.reached), ["Bastion prod"]);
        // (a kind that goes through none)
        assert!(remote().reach(&access, &mut |_| {}).is_err());
    }

    #[test]
    fn a_trial_trusts_neither_key() {
        let source = Arc::new(Doors::default());
        let dirs = RemoteDirs::new(Arc::new(Disk), source.clone());
        let (vps, hop) = (vps(), bastion());
        let access = Access {
            hop: Some(HopAccess {
                hop: &hop,
                secret: None,
                trust: Some("ED25519 SHA256:k3J0"),
            }),
            ..Access::direct(&vps, None, Some("ED25519 SHA256:m7Qx"))
        };
        assert!(dirs.trial(&access).is_err());
        assert_eq!(*lock(&source.trusted), [(None, None)]);
    }

    #[test]
    fn a_kind_without_a_source_is_refused() {
        let sources = KindSources::default().with(RemoteKind::Ftp, remote());
        let e = sources
            .connect(&Access::direct(&vps(), None, None), &mut |_| {})
            .err();
        assert!(matches!(e, Some(Refusal::Refused { .. })), "{e:?}");
    }

    #[test]
    fn a_kind_given_again_keeps_the_last_source() {
        let first = remote();
        let last = remote();
        let sources = KindSources::default()
            .with(RemoteKind::Sftp, first.clone())
            .with(RemoteKind::Sftp, last.clone());
        assert_eq!(sources.kinds(), [RemoteKind::Sftp]);
        sources
            .connect(&Access::direct(&vps(), None, None), &mut |_| {})
            .unwrap();
        assert!(first.given().is_empty());
        assert_eq!(last.given(), [None]);
    }
}
