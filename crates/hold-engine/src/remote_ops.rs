//! The operations on remote files (sources distantes, PR 7): [`RemoteOps`] is the [`OpSource`]
//! that sends an operation touching a remote path (`<sftp c1>/var/www`, decision 162) to its
//! connection's [`Session`], and every other one to the source it wraps (the disk, `hold-win`),
//! as [`RemoteDirs`] does for the listings. A remote path's lane is its connection
//! ([`Lanes::connections`]): one operation at a time on each.
//!
//! Inert while no kind is offered: no session is open, so no remote path reaches it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hold_core::links::LinkFacts;
use hold_core::ops::queue::Lanes;
use hold_core::ops::{CutCopy, Done, Failure, Outcome, Source, Stamp, Step, Work};
use hold_core::remote::{ConnectionId, RemoteKind, RemoteLocation};

use crate::edition::{Edition, Editions};
use crate::ops::{Looked, OpCtl, OpSource};
use crate::remote::{RemoteDirs, RemoteError, Session};
use crate::remote_copy::{self, FreeSpace, Scratch};
use crate::remote_edit;
use crate::remote_journal::{self, Reconciled};
use crate::temp::TempDir;

/// What marks a copy received from a server as come from elsewhere (the mark of the web, on
/// Windows): its programs then ask before running what is in it.
pub type Mark = Box<dyn Fn(&Path) -> std::io::Result<()> + Send + Sync>;

/// Where the files received to be opened go (Entrée), and what they need there.
pub struct Received {
    /// Their folder, `%TEMP%\Hold\<instance>`.
    pub temp: Arc<TempDir>,
    /// What marks each copy as come from elsewhere before it opens: never opened without.
    pub mark: Mark,
    /// The free space where a path is, when it is known: « Pas assez de place » asks first.
    pub free: FreeSpace,
}

/// A remote path's session, and the path on its server.
pub(crate) type OnServer = (Arc<dyn Session>, String);

/// The [`OpSource`] of the remote files: their operations go to their connection's session,
/// every other one to `inner`.
pub struct RemoteOps {
    inner: Arc<dyn OpSource>,
    dirs: Arc<RemoteDirs>,
    /// The waits before trying again after a cut (2 s, 5 s, 15 s, as the session's).
    pub(crate) waits: Vec<Duration>,
    /// How a wait is waited (a sleep; nothing in the tests).
    pub(crate) pause: Box<dyn Fn(Duration) + Send + Sync>,
    /// Where copies between two servers pass; none: they are refused.
    pub(crate) scratch: Option<Scratch>,
    /// Where the journals of the copies to a server are written; none: they are not.
    pub(crate) journals: Option<PathBuf>,
    /// Where the files received to be opened go (Entrée); none: they are refused.
    pub(crate) received: Option<Received>,
    /// Where the copies to change go (F4); none: F4 on a server's file is refused.
    pub(crate) editions: Option<Editions>,
    /// The editions this Hold made, by folder: held (their `.instance` locked) while it runs.
    pub(crate) held: Mutex<HashMap<PathBuf, Edition>>,
    /// The files of the disk's sources, themselves or under them, that have extra data (NTFS
    /// streams), which no server keeps; `None` once stopped. Windows' own look, none elsewhere.
    pub(crate) streams: WithStreams,
}

/// [`RemoteOps::streams`].
pub(crate) type WithStreams =
    Box<dyn Fn(&[PathBuf], &dyn Fn() -> bool) -> Option<Vec<PathBuf>> + Send + Sync>;

/// The files of `sources` with extra data, as Windows says (issue 6).
#[cfg(windows)]
fn with_streams(sources: &[PathBuf], stop: &dyn Fn() -> bool) -> Option<Vec<PathBuf>> {
    hold_win::ops::streams::with_streams(sources, stop)
}

/// No disk keeps extra data outside Windows.
#[cfg(not(windows))]
#[allow(clippy::unnecessary_wraps)]
fn with_streams(_: &[PathBuf], _: &dyn Fn() -> bool) -> Option<Vec<PathBuf>> {
    Some(Vec::new())
}

impl RemoteOps {
    /// Carries out the remote operations through the sessions of `dirs`, the others through
    /// `inner`.
    pub fn new(inner: Arc<dyn OpSource>, dirs: Arc<RemoteDirs>) -> Self {
        Self {
            inner,
            dirs,
            waits: hold_core::remote::session::RETRY_SECONDS
                .iter()
                .map(|s| Duration::from_secs(*s))
                .collect(),
            pause: Box::new(std::thread::sleep),
            scratch: None,
            journals: None,
            received: None,
            editions: None,
            held: Mutex::default(),
            streams: Box::new(with_streams),
        }
    }

    /// The files of a server changed with F4 are received in an edition of `editions`
    /// (`%LOCALAPPDATA%\dev.hold.app\Édition`), and sent back from it. The free space is asked
    /// about as for Enter's ([`Received::free`]), when there is one.
    #[must_use]
    pub fn with_editions(mut self, editions: Editions) -> Self {
        self.editions = Some(editions);
        self
    }

    /// The files received to be opened go where `received` says (« Recevoir index.html pour
    /// l'ouvrir »), each marked before it opens.
    #[must_use]
    pub fn with_received(mut self, received: Received) -> Self {
        self.received = Some(received);
        self
    }

    /// The copies to a server note their steps in `dir` (« Coupure pendant la publication »).
    #[must_use]
    pub fn with_journals(mut self, dir: PathBuf) -> Self {
        self.journals = Some(dir);
        self
    }

    /// Settles what a cut left on `connection`'s server, from the journals: to call at its
    /// reconnection, before any other operation on it. Nothing without journals or session.
    pub fn reconcile(&self, kind: RemoteKind, connection: ConnectionId) -> Vec<Reconciled> {
        let (Some(dir), Some(session)) = (&self.journals, self.dirs.session(connection)) else {
            return Vec::new();
        };
        let at = RemoteLocation {
            kind,
            connection,
            path: "/".into(),
        };
        remote_journal::reconcile(dir, &at, session.as_ref())
    }

    /// Copies from one server to another pass through `scratch`, whose leftovers (Hold ended
    /// during one) are deleted now.
    #[must_use]
    pub fn with_scratch(mut self, scratch: Scratch) -> Self {
        Scratch::clear_orphans(&scratch.dir);
        self.scratch = Some(scratch);
        self
    }

    /// The source of the disk's operations.
    pub(crate) fn inner(&self) -> &Arc<dyn OpSource> {
        &self.inner
    }

    /// The sessions.
    pub(crate) fn dirs(&self) -> &Arc<RemoteDirs> {
        &self.dirs
    }

    /// The session of the remote path `path`, and the path on its server.
    pub(crate) fn session(&self, path: &Path) -> Option<Result<OnServer, RemoteError>> {
        let at = RemoteLocation::from_path(path)?;
        Some(match self.dirs.session(at.connection) {
            Some(session) => Ok((session, at.path)),
            None => Err(RemoteError::Lost),
        })
    }
}

/// The path of `name` in the server's folder `dir`.
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// The last name of a server's path.
pub(crate) fn last_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(crate) fn failure(name: &str, error: &RemoteError) -> Failure {
    Failure {
        name: name.to_string(),
        message: error.message(),
        check: None,
    }
}

pub(crate) fn fatal(error: &RemoteError) -> Outcome {
    Outcome {
        fatal: Some(error.message()),
        ..Outcome::default()
    }
}

/// Deletes what [`gather`] read, in its order; stops at the first refusal.
fn remove_all(session: &dyn Session, all: Vec<(String, bool)>, ctl: &OpCtl) -> Result<(), Delete> {
    for (at, dir) in all {
        if ctl.cancelled() {
            return Err(Delete::Failed(RemoteError::Cancelled));
        }
        if dir {
            session.remove_dir(&at)
        } else {
            session.remove_file(&at)
        }
        .map_err(Delete::Failed)?;
    }
    Ok(())
}

/// Why a deletion on a server did not (spec l.371).
#[derive(Debug)]
enum Delete {
    /// A folder in it could not be read: nothing was deleted.
    Unreadable,
    /// What the server said, the deletion begun or not.
    Failed(RemoteError),
}

impl From<RemoteError> for Delete {
    fn from(e: RemoteError) -> Self {
        Self::Failed(e)
    }
}

/// What deleting `path` takes, into `all`: each path with whether it goes as a folder, the
/// deepest first and `path` last. A folder refused to be read is [`Delete::Unreadable`].
fn gather(
    session: &dyn Session,
    path: &str,
    ctl: &OpCtl,
    all: &mut Vec<(String, bool)>,
) -> Result<(), Delete> {
    if ctl.cancelled() {
        return Err(Delete::Failed(RemoteError::Cancelled));
    }
    let Some(stamp) = session.stat(path)? else {
        return Err(Delete::Failed(RemoteError::NotFound));
    };
    // (a link goes itself, as a file: never what it leads to, a folder say)
    if !stamp.dir || session.is_link(path)? {
        all.push((path.to_string(), false));
        return Ok(());
    }
    let mut names = Vec::new();
    session
        .list(path, 1000, &|| ctl.cancelled(), &mut |batch| {
            names.extend(batch.into_iter().map(|e| e.name.to_string()));
        })
        .map_err(|e| match e {
            hold_core::listing::ListError::AccessDenied
            | hold_core::listing::ListError::Account => Delete::Unreadable,
            e => Delete::Failed(RemoteError::from(e)),
        })?;
    for name in names {
        gather(session, &join(path, &name), ctl, all)?;
    }
    all.push((path.to_string(), true));
    Ok(())
}

/// The failure of a folder a part of which could not be read (spec l.371): a whole sentence,
/// so no name of its own (the view shows the message alone; contract with dev-front2).
fn unreadable(name: &str) -> Failure {
    Failure {
        name: String::new(),
        message: format!("Une partie de {name}/ ne peut pas être lue : rien n'est supprimé."),
        check: None,
    }
}

/// Shift F5 on the server (S3 alone can: the state refuses it before for the others). Each
/// source is copied in its own folder under `name` (one source, named in the window) or its
/// free name, `nom (2).ext` as on the disk; never over what is there.
fn duplicate(
    this: &RemoteOps,
    sources: &[Source],
    name: Option<&str>,
    ctl: &OpCtl,
    outcome: &mut Outcome,
) {
    for source in sources {
        if ctl.cancelled() {
            outcome.cancelled = true;
            return;
        }
        let (session, from) = match this.session(&source.path) {
            Some(Ok(found)) => found,
            Some(Err(e)) => {
                outcome.fatal = Some(e.message());
                return;
            }
            None => {
                outcome.fatal = Some(RemoteError::Unsupported.message());
                return;
            }
        };
        let Some(at) = RemoteLocation::from_path(&source.path) else {
            continue;
        };
        let dir = remote_parent(&from);
        let copy = match (name, sources) {
            (Some(name), [_]) => name.to_string(),
            _ => hold_core::ops::names::free_name(&source.name, source.is_dir, |n| {
                matches!(session.stat(&join(dir, n)), Ok(Some(_)))
            }),
        };
        let to = join(dir, &copy);
        let Some(to_path) = (RemoteLocation {
            path: to.clone(),
            ..at
        })
        .to_path() else {
            continue;
        };
        match session.duplicate(&from, &to, source.is_dir, &|| ctl.cancelled()) {
            Ok(()) => {
                outcome.done.push(Done::Copied {
                    from: source.path.clone(),
                    to: to_path.clone(),
                    made: None,
                });
                if let Ok(Some(stamp)) = session.stat(&to) {
                    outcome.seen.push((to_path, stamp));
                }
            }
            Err(RemoteError::Cancelled) => {
                outcome.cancelled = true;
                return;
            }
            Err(e) => outcome.failed.push(failure(&source.name, &e)),
        }
    }
}

/// The folder of a server's path (`/` for one at the root).
fn remote_parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

/// Carries out on the server what only touches it: a rename, a new folder or file, a deletion.
fn run_remote(this: &RemoteOps, work: &Work, ctl: &OpCtl) -> Outcome {
    let mut outcome = Outcome::default();
    match work {
        Work::Rename { from, to } => {
            let (Some(a), Some(b)) = (this.session(from), RemoteLocation::from_path(to)) else {
                return fatal(&RemoteError::Unsupported);
            };
            let (session, old) = match a {
                Ok(found) => found,
                Err(e) => return fatal(&e),
            };
            match session.rename(&old, &b.path) {
                Ok(()) => {
                    outcome.done.push(Done::Renamed {
                        from: from.clone(),
                        to: to.clone(),
                    });
                    // (S3 without `If-Match` copies and leaves the old one, never deleted
                    // alone: the card offers to, as for a move's sources — spec l.295)
                    // (a name changed only in its case, on a server that ignores it, finds
                    // the file renamed under its old name: nothing is kept then)
                    if old.to_lowercase() != b.path.to_lowercase()
                        && matches!(session.stat(&old), Ok(Some(_)))
                    {
                        outcome.kept_sources.push(from.clone());
                    }
                    if let Ok(Some(stamp)) = session.stat(&b.path) {
                        outcome.seen.push((to.clone(), stamp));
                    }
                }
                Err(e) => outcome.failed.push(failure(last_name(&old), &e)),
            }
        }
        Work::NewFolder { path } | Work::NewFile { path } => {
            let (session, at) = match this.session(path) {
                Some(Ok(found)) => found,
                Some(Err(e)) => return fatal(&e),
                None => return fatal(&RemoteError::Unsupported),
            };
            let made = if matches!(work, Work::NewFolder { .. }) {
                session.make_dir(&at)
            } else {
                session
                    .write(&at, 0, &mut std::io::empty(), &|| false)
                    .map(|_| ())
            };
            match made {
                Ok(()) => {
                    outcome.done.push(Done::Created { path: path.clone() });
                    if let Ok(Some(stamp)) = session.stat(&at) {
                        outcome.seen.push((path.clone(), stamp));
                    }
                }
                Err(e) => outcome.failed.push(failure(last_name(&at), &e)),
            }
        }
        Work::Duplicate { sources, name } => {
            duplicate(this, sources, name.as_deref(), ctl, &mut outcome)
        }
        Work::Transfer { .. } => return remote_copy::transfer(this, work, ctl),
        Work::Receive { file, .. } => return receive(this, file, ctl),
        Work::ReceiveToEdit { file, .. } => return remote_edit::receive_to_edit(this, file, ctl),
        Work::SendBack { edition, file } => {
            return remote_edit::send_back(this, edition, file, ctl);
        }
        Work::Delete { sources, seen } => {
            // the whole operation read first: a part of any item that cannot be read refuses
            // it all, before anything is deleted (spec l.371)
            let mut read = Vec::new();
            for Source { path, name, .. } in sources {
                let (session, at) = match this.session(path) {
                    Some(Ok(found)) => found,
                    Some(Err(e)) => return fatal(&e),
                    None => return fatal(&RemoteError::Unsupported),
                };
                // (an agent's deletion: only what it saw, read when it goes)
                let all = if seen.iter().any(|(p, _)| p == path) {
                    None
                } else {
                    let mut all = Vec::new();
                    Some(gather(session.as_ref(), &at, ctl, &mut all).map(|()| all))
                };
                read.push((path, name, session, at, all));
            }
            let unreadable_ones: Vec<&String> = (read.iter())
                .filter(|(.., all)| matches!(all, Some(Err(Delete::Unreadable))))
                .map(|(_, name, ..)| *name)
                .collect();
            let cancelled = (read.iter())
                .any(|(.., all)| matches!(all, Some(Err(Delete::Failed(RemoteError::Cancelled)))));
            if !unreadable_ones.is_empty() {
                outcome
                    .failed
                    .extend(unreadable_ones.into_iter().map(|n| unreadable(n)));
            } else if cancelled {
                outcome.cancelled = true;
            } else {
                for (path, name, session, at, all) in read {
                    // (a server gives no file number, so a folder seen is never known for
                    // sure: it goes only while empty)
                    let Some(all) = all else {
                        let was = seen.iter().find(|(p, _)| p == path).map(|(_, w)| w);
                        match delete_seen(session.as_ref(), &at, was) {
                            Ok(true) => {}
                            Ok(false) => outcome.changed += 1,
                            Err(e) => outcome.failed.push(failure(name, &e)),
                        }
                        continue;
                    };
                    match all.and_then(|all| remove_all(session.as_ref(), all, ctl)) {
                        Ok(()) => {}
                        Err(Delete::Unreadable) => outcome.failed.push(unreadable(name)),
                        Err(Delete::Failed(RemoteError::Cancelled)) => {
                            outcome.cancelled = true;
                            break;
                        }
                        // (already gone: a failure as before, and said, for the old files a
                        // replacement kept, which the list takes as deleted — PR 8b3. Only the
                        // item itself: a file inside it gone meanwhile is a failure of the item)
                        Err(Delete::Failed(e @ RemoteError::NotFound))
                            if matches!(session.stat(&at), Ok(None)) =>
                        {
                            outcome.failed.push(failure(name, &e));
                            outcome.absent.push(path.clone());
                        }
                        Err(Delete::Failed(e)) => outcome.failed.push(failure(name, &e)),
                    }
                }
            }
        }
        Work::Steps(steps) => {
            for step in steps {
                if ctl.cancelled() {
                    outcome.cancelled = true;
                    break;
                }
                match disk_step(this, step) {
                    Some(Ok(step)) => {
                        let part = this.inner.run(&Work::Steps(vec![step]), ctl);
                        add_part(&mut outcome, part);
                    }
                    Some(Err(())) => outcome.changed += 1,
                    None => undo_step(this, step, &mut outcome),
                }
            }
        }
        _ => return fatal(&RemoteError::Unsupported),
    }
    outcome
}

/// The step of a Ctrl Z the disk does (its recycle bin with it), `None` for a server's: one
/// that touches no server, and the copy on the disk of a server's file that a move left where it
/// was. That copy goes only while the original is still on the server, checked here (the disk
/// cannot read it); `Err` when it is gone: the copy may be all that is left of it, and stays
/// (review-qa's N2).
fn disk_step(this: &RemoteOps, step: &Step) -> Option<Result<Step, ()>> {
    let remote = |p: &Path| RemoteLocation::from_path(p).is_some();
    match step {
        Step::RecycleCopy {
            path,
            seen,
            original,
        } if !remote(path) && remote(original) => Some(if still_there(this, original) {
            Ok(Step::Recycle(path.clone(), *seen))
        } else {
            Err(())
        }),
        _ if Work::Steps(vec![step.clone()])
            .paths()
            .iter()
            .any(|p| remote(p)) =>
        {
            None
        }
        _ => Some(Ok(step.clone())),
    }
}

/// What a step the disk did adds to the Ctrl Z's outcome: only what a step can give.
fn add_part(all: &mut Outcome, part: Outcome) {
    all.done.extend(part.done);
    all.failed.extend(part.failed);
    all.cancelled |= part.cancelled;
    all.fatal = all.fatal.take().or(part.fatal);
    all.changed += part.changed;
    all.seen.extend(part.seen);
    all.locked = all.locked.or(part.locked);
}

/// Enter on a file of a server: it is received in a read-only temporary copy of its own folder,
/// marked as come from elsewhere, which then opens ([`Outcome::copy`]). Stopped or failed, the
/// folder goes with what was received of it.
fn receive(this: &RemoteOps, file: &Path, ctl: &OpCtl) -> Outcome {
    let Some(received) = &this.received else {
        return fatal(&RemoteError::Unsupported);
    };
    let (session, at) = match this.session(file) {
        Some(Ok(found)) => found,
        Some(Err(e)) => return fatal(&e),
        None => return fatal(&RemoteError::Unsupported),
    };
    let name = last_name(&at);
    let local = |e: std::io::Error| RemoteError::Local(e.to_string());
    let received = (|| {
        let size = session.stat(&at)?.ok_or(RemoteError::NotFound)?.size;
        let folder = received.temp.folder().map_err(local)?;
        remote_copy::ask_room(ctl, &received.free, folder.path(), size)?;
        let copy = folder.path().join(local_name(name));
        remote_copy::receive_file(this, ctl, &session, &at, &copy, size)?;
        (received.mark)(&copy).map_err(local)?;
        let mut read_only = std::fs::metadata(&copy).map_err(local)?.permissions();
        read_only.set_readonly(true);
        std::fs::set_permissions(&copy, read_only).map_err(local)?;
        Ok::<_, RemoteError>((folder, copy))
    })();
    let mut outcome = Outcome::default();
    match received {
        // (stopped as it ended: the copy goes)
        Ok(_) if ctl.cancelled() => outcome.cancelled = true,
        Ok((folder, copy)) => {
            folder.keep();
            outcome.copy = Some(copy);
        }
        Err(RemoteError::Cancelled) => outcome.cancelled = true,
        Err(e) => outcome.failed.push(failure(name, &e)),
    }
    outcome
}

/// The longest name a copy received is given, in characters: under `%TEMP%\Hold\…\`, a path
/// stays under Windows' 260 (as an archive's opened file, `MAX_OPENED`).
const MAX_LOCAL_NAME: usize = 120;

/// The names Windows keeps for its devices, whatever their extension (`nul.txt` too).
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// A server's file name as one of Windows: what Windows refuses in a name becomes `_`, and a
/// name it would read as another's (ending in a dot or a space) loses that end; a device's name
/// (`CON`, `nul.txt`) takes a `_` before it, and a long one is cut in its stem, its extension
/// kept.
pub(crate) fn local_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 32 => '_',
            c => c,
        })
        .collect();
    let kept = kept.trim_end_matches(['.', ' ']);
    if kept.is_empty() {
        return "_".to_string();
    }
    let (stem, ext) = match kept.rfind('.') {
        Some(i) if i > 0 => kept.split_at(i),
        _ => (kept, ""),
    };
    let device = stem
        .split('.')
        .next()
        .unwrap_or(stem)
        .trim_end()
        .to_lowercase();
    let stem = if RESERVED.contains(&device.as_str()) {
        format!("_{stem}")
    } else {
        stem.to_string()
    };
    let room = MAX_LOCAL_NAME.saturating_sub(ext.chars().count()).max(1);
    let stem: String = stem.chars().take(room).collect();
    // (an extension longer than all: the name cut as a whole, never ending in a dot)
    let whole: String = format!("{stem}{ext}")
        .chars()
        .take(MAX_LOCAL_NAME)
        .collect();
    whole.trim_end_matches(['.', ' ']).to_string()
}

/// One step of a Ctrl Z on a server. A rename goes back by the rename that never replaces:
/// not when the item changed since or its old name was taken, which is counted. A server has
/// no recycle bin: what a step would send there stays, said (the state asks for a permanent
/// deletion instead).
fn undo_step(this: &RemoteOps, step: &Step, outcome: &mut Outcome) {
    match step {
        Step::Rename { from, to, seen } => {
            let (Some(found), Some(back)) = (this.session(from), RemoteLocation::from_path(to))
            else {
                outcome
                    .failed
                    .push(failure(&to.to_string_lossy(), &RemoteError::Unsupported));
                return;
            };
            let (session, now) = match found {
                Ok(found) => found,
                Err(e) => {
                    outcome.failed.push(failure(last_name(&back.path), &e));
                    return;
                }
            };
            let here = session.stat(&now).ok().flatten();
            let same = match (here, seen) {
                (Some(here), Some(seen)) => seen.same_item(&here),
                (Some(_), None) => true,
                (None, _) => false,
            };
            if !same {
                outcome.changed += 1;
                return;
            }
            match session.rename(&now, &back.path) {
                Ok(()) => {
                    outcome.done.push(Done::Renamed {
                        from: from.clone(),
                        to: to.clone(),
                    });
                    if let Ok(Some(stamp)) = session.stat(&back.path) {
                        outcome.seen.push((to.clone(), stamp));
                    }
                }
                Err(RemoteError::Exists) => outcome.changed += 1,
                Err(e) => outcome.failed.push(failure(last_name(&now), &e)),
            }
        }
        // (the state asked first, in the « Supprimer définitivement » window: a server has no
        // recycle bin)
        Step::Recycle(path, seen)
        | Step::RecycleMade { path, seen, .. }
        | Step::RecycleCopy { path, seen, .. } => {
            // (a copy goes only while its original is still there: never the only one left)
            if let Step::RecycleCopy { original, .. } = step
                && !still_there(this, original)
            {
                outcome.changed += 1;
                return;
            }
            let (session, at) = match this.session(path) {
                Some(Ok(found)) => found,
                Some(Err(e)) => {
                    outcome.failed.push(failure(&undo_name(step), &e));
                    return;
                }
                None => {
                    outcome
                        .failed
                        .push(failure(&undo_name(step), &RemoteError::Unsupported));
                    return;
                }
            };
            let deleted = match step {
                Step::RecycleMade { made, .. } if !made.is_empty() => {
                    delete_made(session.as_ref(), &at, seen.as_ref(), made)
                }
                _ => delete_seen(session.as_ref(), &at, seen.as_ref()),
            };
            match deleted {
                Ok(true) => {}
                Ok(false) => outcome.changed += 1,
                Err(e) => outcome.failed.push(failure(last_name(&at), &e)),
            }
        }
        other => {
            let name = undo_name(other);
            outcome
                .failed
                .push(failure(&name, &RemoteError::Unsupported));
        }
    }
}

/// Whether `path`, of the disk or of a server, is there.
fn still_there(this: &RemoteOps, path: &Path) -> bool {
    match this.session(path) {
        Some(Ok((session, at))) => session.stat(&at).is_ok_and(|s| s.is_some()),
        Some(Err(_)) => false,
        None => std::fs::symlink_metadata(path).is_ok(),
    }
}

/// Deletes `at` only if it is what was `seen`: a file surely the same, a folder only while it
/// is empty (a server gives no file number to know one). Without `seen`, nothing: what cannot
/// be known is not deleted alone. `false`: left, as it changed (or holds something).
fn delete_seen(session: &dyn Session, at: &str, seen: Option<&Stamp>) -> Result<bool, RemoteError> {
    let Some(was) = seen else {
        return Ok(false);
    };
    let Some(now) = session.stat(at)? else {
        return Ok(false);
    };
    if was.dir {
        return Ok(was.same_item(&now) && session.remove_dir(at).is_ok());
    }
    if !was.surely(&now) {
        return Ok(false);
    }
    session.remove_file(at).map(|()| true)
}

/// Deletes from the folder `at` what a copy put in it (`made`, by path in it), each only if
/// it is as it was left; its folders only once empty; then `at` itself if the copy made it
/// (`seen`) and it is left empty. `false`: something is left, as it changed or was not ours.
fn delete_made(
    session: &dyn Session,
    at: &str,
    seen: Option<&Stamp>,
    made: &[(PathBuf, Stamp)],
) -> Result<bool, RemoteError> {
    let full = |rel: &Path| format!("{at}/{}", rel.to_string_lossy().replace('\\', "/"));
    let mut all = true;
    // the files, then the folders, the deepest first
    for (rel, was) in made.iter().filter(|(_, s)| !s.dir) {
        if !delete_seen(session, &full(rel), Some(was))? {
            all = false;
        }
    }
    let mut folders: Vec<&(PathBuf, Stamp)> = made.iter().filter(|(_, s)| s.dir).collect();
    folders.sort_by_key(|(rel, _)| std::cmp::Reverse(rel.components().count()));
    for (rel, was) in folders {
        if !delete_seen(session, &full(rel), Some(was))? {
            all = false;
        }
    }
    match seen {
        Some(_) => Ok(delete_seen(session, at, seen)? && all),
        // (there before the copy: it stays)
        None => Ok(all),
    }
}

/// The name a step is about, for its failure line.
fn undo_name(step: &Step) -> String {
    let path = match step {
        Step::Recycle(path, _) => path,
        Step::RecycleCopy { path, .. } | Step::RecycleMade { path, .. } => path,
        Step::Restore { to, .. } | Step::Move { to, .. } | Step::Rename { to, .. } => to,
        Step::RenameAll { dir, .. } => dir,
    };
    RemoteLocation::from_path(path).map_or_else(
        || path.to_string_lossy().into_owned(),
        |at| last_name(&at.path).to_string(),
    )
}

impl OpSource for RemoteOps {
    fn lanes(&self, paths: &[PathBuf]) -> Lanes {
        let (remote, local): (Vec<&PathBuf>, Vec<&PathBuf>) = paths
            .iter()
            .partition(|p| RemoteLocation::from_path(p).is_some());
        let mut lanes = if local.is_empty() {
            Lanes::default()
        } else {
            let local: Vec<PathBuf> = local.into_iter().cloned().collect();
            self.inner.lanes(&local)
        };
        for at in remote.iter().filter_map(|p| RemoteLocation::from_path(p)) {
            if !lanes.connections.contains(&at.connection) {
                lanes.connections.push(at.connection);
            }
        }
        lanes
    }

    fn run(&self, work: &Work, ctl: &OpCtl) -> Outcome {
        let remote = work
            .paths()
            .iter()
            .any(|p| RemoteLocation::from_path(p).is_some());
        if remote {
            run_remote(self, work, ctl)
        } else {
            self.inner.run(work, ctl)
        }
    }

    fn bin_refused(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        // (a server has no recycle bin: what is deleted there is deleted for good)
        let (remote, local): (Vec<PathBuf>, Vec<PathBuf>) = paths
            .iter()
            .cloned()
            .partition(|p| RemoteLocation::from_path(p).is_some());
        let mut refused = if local.is_empty() {
            Vec::new()
        } else {
            self.inner.bin_refused(&local)
        };
        refused.extend(remote);
        refused
    }

    fn identity(&self, path: &Path) -> Option<Stamp> {
        match self.session(path) {
            Some(Ok((session, at))) => session.stat(&at).ok().flatten(),
            Some(Err(_)) => None,
            None => self.inner.identity(path),
        }
    }

    fn look(&self, path: &Path) -> Result<Looked, hold_core::listing::ListError> {
        use hold_core::listing::ListError;
        match self.session(path) {
            Some(Ok((session, at))) => match session.stat(&at) {
                Ok(Some(stamp)) => Ok(Looked {
                    is_dir: stamp.dir,
                    real: path.to_path_buf(),
                }),
                Ok(None) => Err(ListError::NotFound),
                Err(_) => Err(ListError::ServerSilent),
            },
            Some(Err(_)) => Err(ListError::ServerSilent),
            None => self.inner.look(path),
        }
    }

    fn settled(&self, path: &Path) -> Option<PathBuf> {
        match RemoteLocation::from_path(path) {
            Some(_) => None,
            None => self.inner.settled(path),
        }
    }

    fn name_taken(&self, path: &Path) -> Option<String> {
        // (a server's names differ by case: only the exact name is taken)
        match self.session(path) {
            Some(Ok((session, at))) => session
                .stat(&at)
                .ok()
                .flatten()
                .map(|_| last_name(&at).to_string()),
            Some(Err(_)) => None,
            None => self.inner.name_taken(path),
        }
    }

    fn exiting(&self, yes: bool) {
        self.inner.exiting(yes);
    }

    fn interrupted(&self) -> Vec<CutCopy> {
        self.inner.interrupted()
    }

    fn unsent(&self) -> Vec<hold_core::state::UnsentFound> {
        let Some(editions) = &self.editions else {
            return Vec::new();
        };
        let kept = editions.sweep();
        let dirs: Vec<PathBuf> = kept.iter().map(|k| k.dir.clone()).collect();
        let refused = self.inner.bin_refused(&dirs);
        kept.into_iter()
            .map(|k| {
                let bin = !refused.iter().any(|r| hold_core::path::same(r, &k.dir));
                crate::edition::unsent_found(k, bin)
            })
            .collect()
    }

    fn unsent_settle(&self, dir: &Path) {
        // (not ours while another Hold holds it: left as it is)
        let _ = crate::edition::settle_unheld(dir);
    }

    fn discard(&self, journal: &Path) {
        self.inner.discard(journal);
    }

    fn not_for_bin(
        &self,
        paths: &[PathBuf],
        stop: &dyn Fn() -> bool,
    ) -> Vec<(PathBuf, crate::ops::BinRefusal)> {
        let (remote, local): (Vec<PathBuf>, Vec<PathBuf>) = paths
            .iter()
            .cloned()
            .partition(|p| RemoteLocation::from_path(p).is_some());
        let mut refused = if local.is_empty() {
            Vec::new()
        } else {
            self.inner.not_for_bin(&local, stop)
        };
        refused.extend(
            remote
                .into_iter()
                .map(|p| (p, crate::ops::BinRefusal::Never)),
        );
        refused
    }

    fn link_facts(&self, sources: &[PathBuf], dest: &Path, names: &[String]) -> LinkFacts {
        self.inner.link_facts(sources, dest, names)
    }
}

#[cfg(test)]
#[path = "remote_ops_tests.rs"]
mod tests;
