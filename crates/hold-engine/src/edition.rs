//! The copies of remote files being changed (F4, « Copies temporaires et F4 » of the remote
//! sources' spec, decision 113): `%LOCALAPPDATA%\dev.hold.app\Édition\<id d'édition>\`, one
//! folder per edition, which the sweep of the temporary copies never touches.
//!
//! Each folder holds the copy, its journal `edition.json` and `.instance`, which the Hold that
//! made it keeps locked while it runs. The journal is written beside, flushed, then put in place
//! in one go, **before** the editor opens: two Holds never write the same journal.
//!
//! A folder goes only when its journal reads and says the copy was sent back, with the hash of
//! the copy that last went, or that it never changed, with the hash it was received with. In any
//! other case (no journal or one that does not read, no copy or files more, a copy the editor
//! holds, a hash that matches nothing) it is kept, and never removed without the user's choice.
//! No secret is ever in a journal: a connection's id, paths, names and hashes.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use hold_core::remote::ConnectionId;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The journal's name, in an edition's folder.
pub const JOURNAL: &str = "edition.json";
/// The journal while it is written, beside it, before it takes its place.
const JOURNAL_NEW: &str = "edition.json.new";
/// The file the Hold that made an edition keeps locked.
pub const INSTANCE: &str = ".instance";
/// What a send takes of the copy, in the edition's folder: the copy as it was when its turn
/// came, which goes as it is whatever the editor does meanwhile. Left there by a Hold that
/// ended during a send, it keeps the folder for the next start.
pub const SNAPSHOT: &str = ".renvoi";
/// The names Hold's own files take in an edition's folder: a copy never takes one.
const OWN_NAMES: [&str; 4] = [JOURNAL, JOURNAL_NEW, INSTANCE, SNAPSHOT];

/// What a file on a server was, to tell later whether it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identity {
    /// Its SHA-256: from `check-file`, or read again (16 MB at most).
    Hash([u8; 32]),
    /// The tag the server gives it (S3's ETag).
    Tag(String),
    /// Nothing tells: Hold asks before each send.
    Unknown,
}

impl Identity {
    fn to_json(&self) -> Value {
        match self {
            Identity::Hash(h) => json!({ "hachage": hex(h) }),
            Identity::Tag(t) => json!({ "étiquette": t }),
            Identity::Unknown => Value::Null,
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        if v.is_null() {
            return Some(Identity::Unknown);
        }
        if let Some(h) = v.get("hachage") {
            return unhex(h.as_str()?).map(Identity::Hash);
        }
        Some(Identity::Tag(v.get("étiquette")?.as_str()?.to_string()))
    }
}

/// Where a send back stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendState {
    /// The copy changed; it is to go (« à renvoyer »).
    ToSend,
    /// It is going: it may have reached the server (« renvoi en cours »).
    Sending,
    /// It went (« renvoyé »).
    Sent,
}

impl SendState {
    fn word(self) -> &'static str {
        match self {
            SendState::ToSend => "à renvoyer",
            SendState::Sending => "renvoi en cours",
            SendState::Sent => "renvoyé",
        }
    }

    fn of(word: &str) -> Option<Self> {
        [SendState::ToSend, SendState::Sending, SendState::Sent]
            .into_iter()
            .find(|s| s.word() == word)
    }
}

/// The last send back of a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Send {
    /// Where the send back stands.
    pub state: SendState,
    /// The SHA-256 of the copy that goes, or went.
    pub hash: [u8; 32],
    /// What the file became on the server, once sent.
    pub identity: Identity,
}

/// An edition's journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Journal {
    /// The connection the file is on.
    pub connection: ConnectionId,
    /// The file's path on the server.
    pub remote: String,
    /// The copy's name, in the edition's folder.
    pub copy: String,
    /// What the file was on the server when received.
    pub received: Identity,
    /// The SHA-256 and size of the copy when received.
    pub received_hash: [u8; 32],
    /// (its size)
    pub received_size: u64,
    /// The last send back, if any.
    pub last: Option<Send>,
    /// How many sends went.
    pub sends: u32,
    /// The old files the sends kept aside on the server (decision 14), their paths there.
    pub kept: Vec<String>,
}

impl Journal {
    fn to_json(&self) -> Value {
        json!({
            "version": 1,
            "connexion": self.connection.to_string(),
            "chemin": self.remote,
            "copie": self.copy,
            "reçu": {
                "identité": self.received.to_json(),
                "hachage": hex(&self.received_hash),
                "taille": self.received_size,
            },
            "renvoi": self.last.as_ref().map(|s| json!({
                "état": s.state.word(),
                "hachage": hex(&s.hash),
                "identité": s.identity.to_json(),
            })),
            "renvois": self.sends,
            "anciens": self.kept,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        if v.get("version")?.as_u64()? != 1 {
            return None;
        }
        let text = |k: &str| v.get(k)?.as_str().map(str::to_string);
        let received = v.get("reçu")?;
        let last = match v.get("renvoi")? {
            Value::Null => None,
            s => Some(Send {
                state: SendState::of(s.get("état")?.as_str()?)?,
                hash: unhex(s.get("hachage")?.as_str()?)?,
                identity: Identity::from_json(s.get("identité")?)?,
            }),
        };
        let copy = text("copie")?;
        // (a copy's name is a name, never a way out of its folder)
        if !is_plain_name(&copy) {
            return None;
        }
        Some(Self {
            connection: ConnectionId::parse(&text("connexion")?)?,
            remote: text("chemin")?,
            copy,
            received: Identity::from_json(received.get("identité")?)?,
            received_hash: unhex(received.get("hachage")?.as_str()?)?,
            received_size: received.get("taille")?.as_u64()?,
            last,
            sends: u32::try_from(v.get("renvois")?.as_u64()?).ok()?,
            kept: v
                .get("anciens")?
                .as_array()?
                .iter()
                .map(|k| k.as_str().map(str::to_string))
                .collect::<Option<_>>()?,
        })
    }

    /// Reads the journal of the edition in `dir`; `None` when there is none or it does not read.
    pub fn read(dir: &Path) -> Option<Self> {
        let bytes = fs::read(dir.join(JOURNAL)).ok()?;
        Self::from_json(&serde_json::from_slice(&bytes).ok()?)
    }

    /// Writes it in `dir`: beside, flushed to the disk, then put in place in one go.
    ///
    /// # Errors
    ///
    /// The system's: then the journal is as it was, and what was to follow is not to be done.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        let beside = dir.join(JOURNAL_NEW);
        let mut file = File::create(&beside)?;
        file.write_all(&serde_json::to_vec_pretty(&self.to_json())?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&beside, dir.join(JOURNAL))
    }

    /// Whether the copy whose hash is `now` may go with its folder: it was sent back as it is,
    /// or it never changed.
    pub fn settled(&self, now: &[u8; 32]) -> bool {
        match &self.last {
            Some(send) => send.state == SendState::Sent && send.hash == *now,
            None => self.received_hash == *now,
        }
    }
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !is_own_name(name)
        && !name.contains(['/', '\\', ':'])
}

/// Whether `name` is one of Hold's own files in an edition's folder; in any case, as Windows
/// does not tell `Edition.JSON` from `edition.json`.
fn is_own_name(name: &str) -> bool {
    OWN_NAMES.iter().any(|own| own.eq_ignore_ascii_case(name))
}

/// The name the copy of a server's file named `name` (already a plain local name) takes in its
/// edition's folder: the same, but `_` before one of Hold's own (review-qa M2: a copy named
/// `.renvoi` or `edition.json.new` would be overwritten by the send or the journal).
pub fn copy_name(name: &str) -> String {
    if is_own_name(name) {
        format!("_{name}")
    } else {
        name.to_string()
    }
}

fn hex(hash: &[u8; 32]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    if text.len() != 64 {
        return None;
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The SHA-256 and size of the file at `path`.
///
/// # Errors
///
/// The system's: among them, on Windows, a file an editor holds without sharing it.
pub fn hash_file(path: &Path) -> io::Result<([u8; 32], u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    Ok((hasher.finalize().into(), size))
}

/// An edition this Hold made, and holds: its folder stays this Hold's while the value lives.
#[derive(Debug)]
pub struct Edition {
    dir: PathBuf,
    copy: PathBuf,
    // (the lock on `.instance`, released with it)
    _instance: File,
}

impl Edition {
    /// Its folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where the copy is to be received, and changed.
    pub fn copy(&self) -> &Path {
        &self.copy
    }

    /// Settles the edition as Hold closes, or the user is done with it: its folder goes if
    /// [`Journal::settled`] says so and nothing else is in it; else it stays, for the next start.
    pub fn finish(self) -> Finished {
        let Self { dir, _instance, .. } = self;
        settle(&dir, Some(_instance))
    }

    /// Gives up an edition whose copy was never given to the person (its receiving stopped or
    /// failed): its folder goes, with all in it.
    pub(crate) fn abandon(self) {
        let Self { dir, _instance, .. } = self;
        drop(_instance);
        let _ = fs::remove_dir_all(&dir);
    }
}

/// What became of an edition's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finished {
    /// It went, with all that was in it.
    Removed,
    /// It stays: what the user decides on.
    Kept(Box<Kept>),
}

/// A folder kept, as the window « Modifications non renvoyées » shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The edition's folder.
    pub dir: PathBuf,
    /// Its journal, when it reads.
    pub journal: Option<Journal>,
    /// The files in it but `.instance` and the journal, with when each last changed (ms since
    /// 1970), name first.
    pub files: Vec<(String, Option<u64>)>,
}

/// All the editions, in `%LOCALAPPDATA%\dev.hold.app\Édition`.
#[derive(Debug, Clone)]
pub struct Editions {
    root: PathBuf,
}

impl Editions {
    /// The editions under `root`.
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Where they are.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// A new edition of a server's file, whose copy is to be named `name`. Its folder is made
    /// and locked; nothing is in it yet. Receive the copy into
    /// [`Edition::copy`], then write its [`Journal`] before opening the editor.
    ///
    /// # Errors
    ///
    /// The system's; also when `name` is not a plain name, or a folder on the way is a link.
    pub fn begin(&self, name: &str) -> io::Result<Edition> {
        if !is_plain_name(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        fs::create_dir_all(&self.root)?;
        if !is_real(&self.root) {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        static N: AtomicU64 = AtomicU64::new(0);
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        loop {
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir = self
                .root
                .join(format!("{}-{since:x}-{n}", std::process::id()));
            // (never one that is there: what is in it is not ours)
            match fs::create_dir(&dir) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
                Ok(()) => {}
            }
            let instance = lock(&dir)?.ok_or(io::ErrorKind::WouldBlock)?;
            return Ok(Edition {
                copy: dir.join(name),
                dir,
                _instance: instance,
            });
        }
    }

    /// At the start, before any sweep: each edition no running Hold holds is settled; those
    /// kept are what the window « Modifications non renvoyées » shows, oldest first.
    pub fn sweep(&self) -> Vec<Kept> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        if !is_real(&self.root) {
            return Vec::new();
        }
        let mut kept: Vec<Kept> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|dir| is_real(dir))
            .filter_map(|dir| match lock(&dir) {
                // (another Hold's, alive: not ours to look at)
                Ok(None) => None,
                Ok(Some(instance)) => match settle(&dir, Some(instance)) {
                    Finished::Removed => None,
                    Finished::Kept(k) => Some(*k),
                },
                // (no `.instance` can be made there: kept, as it is)
                Err(_) => Some(kept_as_is(&dir, Journal::read(&dir))),
            })
            .collect();
        kept.sort_by(|a, b| a.dir.cmp(&b.dir));
        kept
    }
}

/// What the start found kept in an edition, for « Modifications non renvoyées » (PR 8b2); `bin`:
/// its folder can go to the recycle bin.
pub fn unsent_found(kept: Kept, bin: bool) -> hold_core::state::UnsentFound {
    let edition = kept.journal.map(|j| hold_core::state::UnsentEdition {
        connection: j.connection,
        remote: j.remote,
        copy: j.copy,
        maybe_sent: j.last.is_some_and(|s| s.state == SendState::Sending),
    });
    hold_core::state::UnsentFound {
        dir: kept.dir,
        edition,
        files: kept.files,
        bin,
    }
}

/// The edition in `dir`, sent back from « Modifications non renvoyées »: removed if it is
/// settled and no running Hold holds it; else left as it is.
pub fn settle_unheld(dir: &Path) -> Option<Finished> {
    if !is_real(dir) {
        return None;
    }
    let instance = lock(dir).ok()??;
    Some(settle(dir, Some(instance)))
}

/// Locks `.instance` in `dir`, making it if need be: `None` when another Hold holds it.
fn lock(dir: &Path) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(INSTANCE))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Removes the edition in `dir` if it is settled, else says what is kept. `instance` is the
/// lock held on it, released before its file goes.
fn settle(dir: &Path, instance: Option<File>) -> Finished {
    let journal = Journal::read(dir);
    let removable = journal.as_ref().is_some_and(|j| {
        only(dir, &j.copy) && hash_file(&dir.join(&j.copy)).is_ok_and(|(h, _)| j.settled(&h))
    });
    if !removable {
        drop(instance);
        return Finished::Kept(Box::new(kept_as_is(dir, journal)));
    }
    let copy = journal.as_ref().map(|j| dir.join(&j.copy));
    // (the copy first: an editor holding it stops all; the journal last, so that a folder
    // stopped halfway still tells what it was)
    let gone = copy.is_some_and(|c| fs::remove_file(c).is_ok())
        && fs::remove_file(dir.join(JOURNAL)).is_ok();
    drop(instance);
    if gone && fs::remove_file(dir.join(INSTANCE)).is_ok() && fs::remove_dir(dir).is_ok() {
        return Finished::Removed;
    }
    Finished::Kept(Box::new(kept_as_is(dir, Journal::read(dir))))
}

/// Whether `dir` holds the copy `copy`, the journal and `.instance`, and nothing else.
fn only(dir: &Path, copy: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut copy_seen = false;
    for e in entries {
        let Ok(e) = e else { return false };
        let name = e.file_name();
        let Some(name) = name.to_str() else {
            return false;
        };
        let is_file = e.file_type().is_ok_and(|t| t.is_file());
        match name {
            JOURNAL | INSTANCE if is_file => {}
            n if n == copy && is_file => copy_seen = true,
            _ => return false,
        }
    }
    copy_seen
}

fn kept_as_is(dir: &Path, journal: Option<Journal>) -> Kept {
    let mut files: Vec<(String, Option<u64>)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name != INSTANCE && name != JOURNAL).then(|| {
                let when = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .and_then(|d| u64::try_from(d.as_millis()).ok());
                (name, when)
            })
        })
        .collect();
    files.sort();
    Kept {
        dir: dir.to_path_buf(),
        journal,
        files,
    }
}

/// Whether `path` is a folder and not a link to one.
fn is_real(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

#[cfg(test)]
#[path = "edition_tests.rs"]
mod tests;
