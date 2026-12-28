//! F4 on a server's file (« Copies temporaires et F4 » of the remote sources' spec, PR 8b1):
//! the file is received in an edition of its own ([`crate::edition`]), whose journal is written
//! before the editor opens; each save of the copy sends it back, after the server was checked.
//!
//! Nothing a person changed is ever lost on the way: the journal says « à renvoyer » until a
//! send is done, « renvoi en cours » while one goes, and the edition's folder stays (with the
//! copy, and what the send took of it) until a later start shows it (PR 8b2).

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use hold_core::ops::names::free_name;
use hold_core::ops::{Done, Outcome, Resolve, SendBackEnd, SendBackQuestion, Stamp};
use hold_core::remote::RemoteLocation;
use sha2::{Digest, Sha256};

use crate::edition::{Identity, Journal, Send, SendState, hash_file};
use crate::ops::OpCtl;
use crate::remote::{RemoteError, Session};
use crate::remote_copy;
use crate::remote_ops::{RemoteOps, failure, fatal, join, last_name, local_name};

/// The most of a file read again to know whether it changed on a server that gives no hash of
/// it: 16 MB. Above, without a hash, Hold cannot know, and asks before each send.
pub const REREAD_MAX: u64 = 16 * 1024 * 1024;

pub use crate::edition::SNAPSHOT;

/// What the journal says when it does not read: the send is not done.
const NO_JOURNAL: &str = "journal d'édition illisible";

fn local(e: &io::Error) -> RemoteError {
    RemoteError::Local(e.to_string())
}

/// F4 on a server's file: it is received in a new edition, writable, and the edition's journal
/// is written; then the copy opens in the editor ([`Outcome::copy`]). The edition stays held by
/// this Hold while it runs. Stopped or failed, the edition's folder goes with what was received
/// of it: nothing was changed in it yet.
pub(crate) fn receive_to_edit(this: &RemoteOps, file: &Path, ctl: &OpCtl) -> Outcome {
    let Some(editions) = &this.editions else {
        return fatal(&RemoteError::Unsupported);
    };
    let Some(connection) = RemoteLocation::from_path(file).map(|at| at.connection) else {
        return fatal(&RemoteError::Unsupported);
    };
    let (session, at) = match this.session(file) {
        Some(Ok(found)) => found,
        Some(Err(e)) => return fatal(&e),
        None => return fatal(&RemoteError::Unsupported),
    };
    let name = last_name(&at);
    let copy_name = crate::edition::copy_name(&local_name(name));
    let edition = match editions.begin(&copy_name) {
        Ok(edition) => edition,
        Err(e) => {
            let mut outcome = Outcome::default();
            outcome.failed.push(failure(name, &local(&e)));
            return outcome;
        }
    };
    let received = (|| {
        // (as Enter's: the room asked about first, its progress told, a cut tried again)
        let size = session.stat(&at)?.ok_or(RemoteError::NotFound)?.size;
        if let Some(r) = &this.received {
            remote_copy::ask_room(ctl, &r.free, edition.dir(), size)?;
        }
        let hash = remote_copy::receive_file(this, ctl, &session, &at, edition.copy(), size)?;
        on_the_disk(edition.copy()).map_err(|e| local(&e))?;
        if ctl.cancelled() {
            return Err(RemoteError::Cancelled);
        }
        let size = fs::metadata(edition.copy()).map_err(|e| local(&e))?.len();
        let received = known(session.as_ref(), &at, hash, size, false);
        let journal = Journal {
            connection,
            remote: at.clone(),
            copy: copy_name.clone(),
            received,
            received_hash: hash,
            received_size: size,
            last: None,
            sends: 0,
            kept: Vec::new(),
        };
        // (before the editor opens: from now on, a change of the copy is never lost)
        journal.write(edition.dir()).map_err(|e| local(&e))
    })();
    let mut outcome = Outcome::default();
    match received {
        Ok(()) => {
            outcome.copy = Some(edition.copy().to_path_buf());
            let dir = edition.dir().to_path_buf();
            lock(&this.held).insert(dir, edition);
        }
        Err(e) => {
            edition.abandon();
            match e {
                RemoteError::Cancelled => outcome.cancelled = true,
                e => outcome.failed.push(failure(name, &e)),
            }
        }
    }
    outcome
}

/// `file` flushed to the disk. Through a handle that may write: Windows refuses to flush one
/// opened to read (« Access is denied »).
fn on_the_disk(file: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new().write(true).open(file)?.sync_all()
}

/// The copy of the edition in `edition`, saved, goes back to its server (`file`, the remote
/// path it was received from, for its connection): as it is now, after the server was checked.
/// When the file may have changed there, the person is asked first ([`OpCtl::send_back`]).
pub(crate) fn send_back(this: &RemoteOps, edition: &Path, file: &Path, ctl: &OpCtl) -> Outcome {
    let Some(mut journal) = Journal::read(edition) else {
        return fatal(&RemoteError::Other(NO_JOURNAL.into()));
    };
    let name = last_name(&journal.remote).to_string();
    let snapshot = edition.join(SNAPSHOT);
    let mut outcome = Outcome::default();
    let taken = fs::copy(edition.join(&journal.copy), &snapshot)
        .and_then(|_| on_the_disk(&snapshot))
        .and_then(|()| hash_file(&snapshot));
    let (hash, size) = match taken {
        Ok(taken) => taken,
        // (the editor holds the copy: it goes with the next save)
        Err(e) => {
            let _ = fs::remove_file(&snapshot);
            outcome.failed.push(failure(&name, &local(&e)));
            return outcome;
        }
    };
    let kept = journal.kept.len();
    let end = send_snapshot(
        this,
        &mut journal,
        edition,
        file,
        &snapshot,
        (hash, size),
        ctl,
    );
    let _ = fs::remove_file(&snapshot);
    match end {
        // (« Annuler »: nothing went, the card says « non renvoyé »)
        Ok(SendBackEnd::Declined) => {
            outcome.send_back = Some(SendBackEnd::Declined);
            outcome.cancelled = true;
        }
        Ok(end) => outcome.send_back = Some(end),
        Err(RemoteError::Cancelled) => outcome.cancelled = true,
        Err(e) => outcome.failed.push(failure(&name, &e)),
    }
    // (the old ones it put aside join « Anciens fichiers gardés », as a copy's do)
    if let Some(at) = RemoteLocation::from_path(file) {
        let aside = (journal.kept.iter().skip(kept)).filter_map(|old| {
            let old = RemoteLocation {
                path: old.into(),
                ..at.clone()
            };
            old.to_path()
        });
        outcome.kept_old.extend(aside);
    }
    if let Some(SendBackEnd::Sent { to }) = &outcome.send_back {
        outcome.done.push(Done::Copied {
            from: edition.join(&journal.copy),
            to: to.clone(),
            made: None,
        });
    }
    outcome
}

/// Sends `snapshot` (`hash`, `size`), noting each step in `journal`. On any end but a send
/// done, the journal says « à renvoyer », what it last knew of the server kept.
fn send_snapshot(
    this: &RemoteOps,
    journal: &mut Journal,
    edition: &Path,
    file: &Path,
    snapshot: &Path,
    (hash, size): ([u8; 32], u64),
    ctl: &OpCtl,
) -> Result<SendBackEnd, RemoteError> {
    // (sent as it is, or never changed: nothing to send)
    if journal.settled(&hash) {
        return Ok(SendBackEnd::Nothing);
    }
    let Some(at) = RemoteLocation::from_path(file) else {
        return Err(RemoteError::Unsupported);
    };
    let session = match this.session(file) {
        Some(found) => found?.0,
        None => return Err(RemoteError::Unsupported),
    };
    let expected = journal
        .last
        .as_ref()
        .map_or_else(|| journal.received.clone(), |l| l.identity.clone());
    let to_send = |journal: &mut Journal, state: SendState| {
        journal.last = Some(Send {
            state,
            hash,
            identity: expected.clone(),
        });
        journal.write(edition).map_err(|e| local(&e))
    };
    let result = (|| {
        // (the stamp of the file checked changes between the check and the end: checked again)
        for _ in 0..2 {
            let target = journal.remote.clone();
            let Some((folder, name)) = target.rsplit_once('/') else {
                return Err(RemoteError::Unsupported);
            };
            let folder = if folder.is_empty() { "/" } else { folder };
            let now = identity_now(session.as_ref(), &target, ctl)?;
            let question = match &now {
                None => Some(SendBackQuestion::Changed),
                Some((id, _)) => match same(&expected, id) {
                    Some(true) => None,
                    Some(false) => Some(SendBackQuestion::Changed),
                    None => Some(SendBackQuestion::CannotKnow),
                },
            };
            let mut to = name.to_string();
            let mut replace: Option<Stamp> = now.as_ref().map(|(_, stamp)| *stamp);
            if let Some(why) = question {
                let taken = |n: &str| session.stat(&join(folder, n)).ok().flatten().is_some();
                let free = free_name(name, false, taken);
                match ctl.send_back(why, &free) {
                    None => return Err(RemoteError::Cancelled),
                    Some(Some(Resolve::Replace)) => {}
                    Some(Some(Resolve::KeepBoth)) => {
                        to = free;
                        replace = None;
                    }
                    Some(_) => return Ok(SendBackEnd::Declined),
                }
            }
            to_send(journal, SendState::Sending)?;
            let sent = remote_copy::send_file(
                this,
                ctl,
                at.connection,
                snapshot,
                &session,
                folder,
                &to,
                replace,
            );
            match sent {
                Ok(sent) => {
                    let target = join(folder, &to);
                    journal.remote.clone_from(&target);
                    journal.last = Some(Send {
                        state: SendState::Sent,
                        hash,
                        identity: known(session.as_ref(), &target, hash, size, sent.verified),
                    });
                    journal.sends += 1;
                    journal.kept.extend(sent.old);
                    journal.write(edition).map_err(|e| local(&e))?;
                    let to = RemoteLocation {
                        path: target,
                        ..at.clone()
                    };
                    return Ok(SendBackEnd::Sent {
                        to: to.to_path().unwrap_or_else(|| file.to_path_buf()),
                    });
                }
                Err(RemoteError::Changed) => {}
                Err(e) => return Err(e),
            }
        }
        Err(RemoteError::Changed)
    })();
    match result {
        Ok(SendBackEnd::Sent { to }) => Ok(SendBackEnd::Sent { to }),
        Ok(SendBackEnd::Nothing) => Ok(SendBackEnd::Nothing),
        other => {
            // (not sent: kept « à renvoyer », for the next save or the next start)
            to_send(journal, SendState::ToSend)?;
            other
        }
    }
}

/// What tells the file at `at` on a server, just written or received as the bytes whose hash is
/// `hash` (`size` of them): their hash when the server can give it again (`verified`, or
/// `check-file`) or it is read again (16 MB at most); else nothing.
fn known(session: &dyn Session, at: &str, hash: [u8; 32], size: u64, verified: bool) -> Identity {
    if verified || size <= REREAD_MAX || session.check_file(at, size).is_some() {
        Identity::Hash(hash)
    } else {
        Identity::Unknown
    }
}

/// What the file at `at` is now on its server, and its stamp; `None` when nothing (or a
/// folder) is there.
fn identity_now(
    session: &dyn Session,
    at: &str,
    ctl: &OpCtl,
) -> Result<Option<(Identity, Stamp)>, RemoteError> {
    let Some(stamp) = session.stat(at)? else {
        return Ok(None);
    };
    if stamp.dir {
        return Ok(None);
    }
    if let Some(h) = session.check_file(at, stamp.size) {
        return Ok(Some((Identity::Hash(h), stamp)));
    }
    if stamp.size > REREAD_MAX {
        return Ok(Some((Identity::Unknown, stamp)));
    }
    let mut hasher = Hashing(Sha256::new());
    session.read(at, 0, &mut hasher, &|| ctl.cancelled())?;
    if ctl.cancelled() {
        return Err(RemoteError::Cancelled);
    }
    Ok(Some((Identity::Hash(hasher.0.finalize().into()), stamp)))
}

/// Whether two identities are of the same file; `None` when nothing tells.
fn same(a: &Identity, b: &Identity) -> Option<bool> {
    match (a, b) {
        (Identity::Hash(a), Identity::Hash(b)) => Some(a == b),
        (Identity::Tag(a), Identity::Tag(b)) => Some(a == b),
        _ => None,
    }
}

/// A writer that only hashes.
struct Hashing(Sha256);

impl Write for Hashing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The folder of the edition that holds `copy`, if it is one this Hold holds.
#[cfg(test)]
pub(crate) fn edition_of(this: &RemoteOps, copy: &Path) -> Option<std::path::PathBuf> {
    let dir = copy.parent()?;
    lock(&this.held)
        .contains_key(dir)
        .then(|| dir.to_path_buf())
}

#[cfg(test)]
#[path = "remote_edit_tests.rs"]
mod tests;
