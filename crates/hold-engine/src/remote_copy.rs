//! Copies and moves to, from and between servers (sources distantes, PR 7), for [`RemoteOps`]:
//! « Garanties et cas limites » of the spec.
//!
//! - **Sending** goes to a temporary name of Hold, `.<nom>.hold-<copie>-<n>`, made exclusively.
//!   After a cut it resumes only when the server computes `check-file` and the hash of what is
//!   written equals that of the same bytes of the source; otherwise the file starts again.
//! - **Receiving** never resumes: the file starts again.
//! - **Verification**, a file done: with `check-file`, the hashes (« vérifié »); else the size
//!   alone (« copié »).
//! - **Replacing** on a server: the old file is renamed aside (`.<nom>.hold-<copie>-ancien`), then
//!   the temporary one to the name, never over a name taken (asked of the server once per
//!   connection); the old one is never deleted without the person (« Supprimer l'ancien… »).
//!   On the disk, the old file goes to the recycle bin (through the disk's own operations).
//! - **Moving** (F6) from a server deletes nothing: the sources are kept (decision 13). From the
//!   disk, a source goes once its copy is done, as lot 3 does.
//! - **From one server to another**, the bytes pass through a temporary file of this PC: the room
//!   is checked first, and it is deleted at the end, when cancelled, and at the next start.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use hold_core::ops::messages;
use hold_core::ops::names::free_name;
use hold_core::ops::{About, Done, Failure, Mode, OnConflict, Outcome, Progress, Resolve, Source};
use hold_core::ops::{Stamp, Work};
use hold_core::remote::{ConnectionId, RemoteLocation};
use hold_core::state::{Conflict, Facts, LimitKind, ReplaceAsk, ReplaceLimit, RoomChoice};
use sha2::{Digest, Sha256};

use crate::ops::OpCtl;
use crate::remote::{PutWhen, RemoteError, Session};
use crate::remote_journal::{Journal, Stage, Step};
use crate::remote_ops::{RemoteOps, join, last_name};

/// Bytes between two progress reports.
const REPORT: u64 = 1 << 20;
/// Temporary names tried for one file before giving up.
const NAMES: u32 = 100;
/// The name of the folders the copies between two servers use in the scratch folder.
pub(crate) const SCRATCH_PREFIX: &str = "hold-entre-serveurs-";

/// One end of a copy: the disk, or a path on a server.
#[derive(Clone)]
enum End {
    Disk(PathBuf),
    Server(Arc<dyn Session>, RemoteLocation),
}

impl End {
    fn path(&self) -> PathBuf {
        match self {
            End::Disk(p) => p.clone(),
            End::Server(_, at) => at.to_path().unwrap_or_default(),
        }
    }

    fn name(&self) -> String {
        match self {
            End::Disk(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            End::Server(_, at) => last_name(&at.path).to_string(),
        }
    }

    fn child(&self, name: &str) -> End {
        match self {
            End::Disk(p) => End::Disk(p.join(name)),
            End::Server(s, at) => End::Server(
                s.clone(),
                RemoteLocation {
                    path: join(&at.path, name),
                    ..at.clone()
                },
            ),
        }
    }

    /// The folder it is in; itself for a root.
    fn parent(&self) -> End {
        match self {
            End::Disk(p) => End::Disk(p.parent().map_or_else(|| p.clone(), Path::to_path_buf)),
            End::Server(s, at) => {
                let dir = match at.path.rsplit_once('/') {
                    Some(("", _)) | None => "/".to_string(),
                    Some((d, _)) => d.to_string(),
                };
                End::Server(
                    s.clone(),
                    RemoteLocation {
                        path: dir,
                        ..at.clone()
                    },
                )
            }
        }
    }

    fn stat(&self) -> Result<Option<Stamp>, RemoteError> {
        match self {
            End::Disk(p) => match fs::metadata(p) {
                Ok(m) => Ok(Some(Stamp {
                    dir: m.is_dir(),
                    size: if m.is_dir() { 0 } else { m.len() },
                    modified_ms: m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_millis() as i64),
                    id: None,
                })),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(local(&e)),
            },
            End::Server(s, at) => s.stat(&at.path),
        }
    }

    /// Whether it is a symbolic link (or, on the disk, a junction): a copy never goes into it.
    fn is_link(&self) -> Result<bool, RemoteError> {
        match self {
            End::Disk(p) => Ok(fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())),
            End::Server(s, at) => s.is_link(&at.path),
        }
    }

    /// The names in the folder, each with whether it is a folder.
    fn list(&self, ctl: &OpCtl) -> Result<Vec<(String, bool)>, RemoteError> {
        match self {
            End::Disk(p) => {
                let mut names = Vec::new();
                for entry in fs::read_dir(p).map_err(|e| local(&e))? {
                    let entry = entry.map_err(|e| local(&e))?;
                    let dir = entry.file_type().is_ok_and(|t| t.is_dir());
                    names.push((entry.file_name().to_string_lossy().into_owned(), dir));
                }
                Ok(names)
            }
            End::Server(s, at) => {
                let mut names = Vec::new();
                s.list(&at.path, 1000, &|| ctl.cancelled(), &mut |batch| {
                    names.extend(batch.into_iter().map(|e| (e.name.to_string(), e.is_dir())));
                })
                .map_err(listed)?;
                Ok(names)
            }
        }
    }

    /// Makes the folder and those above it that are missing.
    fn make_dirs(&self) -> Result<(), RemoteError> {
        match self {
            End::Disk(p) => fs::create_dir_all(p).map_err(|e| local(&e)),
            End::Server(s, at) => {
                let mut made = String::new();
                for part in at.path.split('/').filter(|p| !p.is_empty()) {
                    made = format!("{made}/{part}");
                    match s.stat(&made)? {
                        Some(stamp) if stamp.dir => {}
                        Some(_) => return Err(RemoteError::Exists),
                        None => match s.make_dir(&made) {
                            Ok(()) | Err(RemoteError::Exists) => {}
                            Err(e) => return Err(e),
                        },
                    }
                }
                Ok(())
            }
        }
    }
}

fn local(e: &io::Error) -> RemoteError {
    RemoteError::Local(e.to_string())
}

/// The drive of `path` (`E:`), as « Pas assez de place » names it.
fn drive_of(path: &Path) -> String {
    path.components()
        .next()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// « Pas assez de place » (lot 3) while `free` says fewer than `need` bytes are free where
/// `dir` is: « Réessayer » looks again, « Continuer quand même » goes on.
///
/// # Errors
///
/// [`RemoteError::Cancelled`]: « Annuler ».
pub(crate) fn ask_room(
    ctl: &OpCtl,
    free: &FreeSpace,
    dir: &Path,
    need: u64,
) -> Result<(), RemoteError> {
    while let Some(free) = free(dir)
        && free < need
    {
        match ctl.room(need, free, &drive_of(dir)) {
            Some(RoomChoice::Anyway) => break,
            Some(RoomChoice::Retry) => {}
            None => return Err(RemoteError::Cancelled),
        }
    }
    Ok(())
}

/// Receives the file `path` of `session` (`size` bytes) into the new file `to` on the disk as a
/// copy from a server does: its progress told, a cut tried again from the start (2 s, 5 s,
/// 15 s), and what it received compared to the server's hash when it gives one. The SHA-256 of
/// what was received.
///
/// # Errors
///
/// Why it stopped; `to` then holds part of it, or nothing.
pub(crate) fn receive_file(
    ops: &RemoteOps,
    ctl: &OpCtl,
    session: &Arc<dyn Session>,
    path: &str,
    to: &Path,
    size: u64,
) -> Result<[u8; 32], RemoteError> {
    let copy = copy_name();
    let mut run = Run {
        ops,
        ctl,
        journal: Journal::new(None, &copy),
        to: None,
        copy,
        progress: Progress {
            total_bytes: size,
            total_items: 1,
            ..Progress::default()
        },
        reported: 0,
        outcome: Outcome::default(),
        all_verified: true,
        files: 0,
        confirmed: false,
    };
    run.report();
    let (hash, _) = run.receive(session, path, to)?;
    if let Some(h) = session.check_file(path, size)
        && h != hash
    {
        return Err(RemoteError::Other(messages::copy_differs(last_name(path))));
    }
    run.progress.items = 1;
    run.report();
    Ok(hash)
}

/// One file sent, for a send back (F4): what it left on the server.
pub(crate) struct SentFile {
    /// Its hash on the server was compared to the file's (`check-file`).
    pub verified: bool,
    /// The old file put aside, its path on the server.
    pub old: Option<String>,
}

/// Sends the file `from` (on the disk) to `folder`/`name` on `connection`'s server as a copy
/// does it, with its journal (« Remplacer, publier, annuler »): under a temporary name, checked,
/// then put in place; with `replace`, the file there, still as `replace` says, is put aside
/// first, and stays there.
///
/// # Errors
///
/// Why it did not go; the file there is then untouched, or what the journal says of a cut.
#[allow(clippy::too_many_arguments)]
pub(crate) fn send_file(
    ops: &RemoteOps,
    ctl: &OpCtl,
    connection: ConnectionId,
    from: &Path,
    session: &Arc<dyn Session>,
    folder: &str,
    name: &str,
    replace: Option<Stamp>,
) -> Result<SentFile, RemoteError> {
    let size = fs::metadata(from).map_err(|e| local(&e))?.len();
    let copy = copy_name();
    let mut run = Run {
        ops,
        ctl,
        journal: Journal::new(ops.journals.as_deref(), &copy),
        to: Some(connection),
        copy,
        progress: Progress {
            total_bytes: size,
            total_items: 1,
            ..Progress::default()
        },
        reported: 0,
        outcome: Outcome::default(),
        all_verified: true,
        files: 0,
        confirmed: false,
    };
    run.report();
    let done = run.send(from, session, folder, name, replace)?;
    Ok(SentFile {
        verified: done.verified,
        old: done.old,
    })
}

/// What one file's copy left.
#[derive(Default)]
struct FileDone {
    /// Compared by a hash.
    verified: bool,
    /// Started again from its beginning after a cut.
    restarted: bool,
    /// The old file put aside, its path on the server.
    old: Option<String>,
    /// The old file sent to the recycle bin, on the disk.
    binned: Vec<Done>,
}

/// A copy under way: its random name part, its counters.
struct Run<'a> {
    /// The journal of its sending to servers.
    journal: Journal,
    /// The connection of the file being sent.
    to: Option<ConnectionId>,
    ops: &'a RemoteOps,
    ctl: &'a OpCtl,
    /// `<copie>`: 8 characters of its own.
    copy: String,
    progress: Progress,
    reported: u64,
    outcome: Outcome,
    /// Every file copied so far was verified by a hash.
    all_verified: bool,
    /// Files copied.
    files: u64,
    /// The person confirmed « Remplacer sur … » (spec l.314): on S3 without conditions nor
    /// versions, a file is written over without a condition, its ETag read again just before.
    confirmed: bool,
}

/// What a server's folder that could not be listed shows on the card, in the words the copies
/// already use; never the error's own name (« AccessDenied », review of PR 10, A2).
fn listed(e: hold_core::listing::ListError) -> RemoteError {
    use hold_core::listing::ListError;
    match e {
        ListError::NotFound => RemoteError::NotFound,
        ListError::Cancelled => RemoteError::Cancelled,
        ListError::AccessDenied | ListError::Account => {
            RemoteError::Denied(crate::ops::words::ACCESS_DENIED.into())
        }
        ListError::NotADirectory => RemoteError::Denied("c'est un fichier".into()),
        // (the server stopped answering, or failed otherwise)
        _ => RemoteError::Lost,
    }
}

/// A random name part of 8 letters and digits, for the temporary names of one copy.
fn copy_name() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut h = RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    let mut n = h.finish();
    (0..8)
        .map(|_| {
            let c = ALPHABET[(n % ALPHABET.len() as u64) as usize] as char;
            n /= ALPHABET.len() as u64;
            c
        })
        .collect()
}

/// A temporary name of a copy for `name`.
fn temp_name(name: &str, copy: &str, n: u32) -> String {
    format!(".{name}.hold-{copy}-{n}")
}

/// The name an old file is put aside under, on a server.
fn old_name(name: &str, copy: &str) -> String {
    format!(".{name}.hold-{copy}-ancien")
}

/// The date of the file `p` on the disk, in milliseconds since 1970.
fn modified_ms(p: &Path) -> Option<i64> {
    let at = fs::metadata(p).ok()?.modified().ok()?;
    let since = at.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

/// The SHA-256 of the first `length` bytes of the file `p`.
fn local_hash(p: &Path, length: u64) -> io::Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut f = File::open(p)?.take(length);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(hasher.finalize().into());
        }
        hasher.update(&buf[..n]);
    }
}

/// Reads `inner`, counting what goes through for the card.
struct Counted<'r, 'a, R> {
    inner: R,
    run: &'r mut Run<'a>,
}

impl<R: Read> Read for Counted<'_, '_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.run.advance(n as u64);
        Ok(n)
    }
}

/// Writes to `inner`, hashing and counting what goes through.
struct Hashed<'r, 'a, W> {
    inner: W,
    hasher: Sha256,
    run: &'r mut Run<'a>,
}

impl<W: Write> Write for Hashed<'_, '_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.run.advance(n as u64);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// An entry of the plan: what to copy where.
struct Item {
    from: End,
    to: End,
    dir: bool,
    size: u64,
    /// The source's stamp, as planned.
    stamp: Stamp,
    /// The top source it belongs to (its index).
    top: usize,
}

impl<'a> Run<'a> {
    fn advance(&mut self, n: u64) {
        self.progress.bytes += n;
        if self.progress.bytes - self.reported >= REPORT {
            self.reported = self.progress.bytes;
            self.ctl.progress(self.progress);
        }
    }

    fn report(&mut self) {
        self.reported = self.progress.bytes;
        self.ctl.progress(self.progress);
    }

    /// Waits before trying again after a cut: `false` when there is no try left, or the copy
    /// is cancelled.
    fn wait_again(&self, tries: &mut usize) -> bool {
        if *tries >= self.ops.waits.len() || self.ctl.cancelled() {
            return false;
        }
        (self.ops.pause)(self.ops.waits[*tries]);
        *tries += 1;
        !self.ctl.cancelled()
    }

    /// Sends the file `from` (on the disk) to `folder` on a server, under `name`.
    fn send(
        &mut self,
        from: &Path,
        session: &Arc<dyn Session>,
        folder: &str,
        name: &str,
        replace: Option<Stamp>,
    ) -> Result<FileDone, RemoteError> {
        if session.publishes_in_place() {
            return self.publish_in_place(from, session, folder, name, replace);
        }
        let size = fs::metadata(from).map_err(|e| local(&e))?.len();
        let start = self.progress.bytes;
        let mut done = FileDone::default();
        let mut n = 1;
        let mut temp = self.new_temp(session, folder, name, &mut n)?;
        let mut tries = 0;
        let mut at = 0u64;
        loop {
            let mut file = File::open(from).map_err(|e| local(&e))?;
            file.seek(SeekFrom::Start(at)).map_err(|e| local(&e))?;
            let ctl = self.ctl;
            let written = {
                let mut data = Counted {
                    inner: file,
                    run: self,
                };
                session.write(&temp, at, &mut data, &|| ctl.cancelled())
            };
            match written {
                Ok(_) => break,
                Err(RemoteError::Exists) if at == 0 && n < NAMES => {
                    self.progress.bytes = start;
                    n += 1;
                    temp = self.new_temp(session, folder, name, &mut n)?;
                }
                Err(RemoteError::Lost) if self.wait_again(&mut tries) => {
                    // (resumed only on equal hashes: unique is not protected)
                    let there = session.stat(&temp).ok().flatten().map_or(0, |s| s.size);
                    let same = there > 0
                        && session
                            .check_file(&temp, there)
                            .is_some_and(|h| local_hash(from, there).is_ok_and(|mine| mine == h));
                    self.progress.bytes = start;
                    if same {
                        at = there;
                        self.progress.bytes += there;
                    } else {
                        let _ = session.remove_file(&temp);
                        n += 1;
                        temp = self.new_temp(session, folder, name, &mut n)?;
                        at = 0;
                        done.restarted = true;
                    }
                }
                Err(e) => {
                    // (cut for good: the journal keeps it, for the reconnection)
                    if e != RemoteError::Lost {
                        let _ = session.remove_file(&temp);
                        self.forget(folder, name);
                    }
                    return Err(e);
                }
            }
        }
        // the file done: checked
        let there = session.stat(&temp)?.map_or(0, |s| s.size);
        let differs = || {
            let _ = session.remove_file(&temp);
            RemoteError::Other(messages::copy_differs(name))
        };
        if there != size {
            self.forget(folder, name);
            return Err(differs());
        }
        let mut hash = None;
        if let Some(h) = session.check_file(&temp, size) {
            if local_hash(from, size).map_err(|e| local(&e))? != h {
                self.forget(folder, name);
                return Err(differs());
            }
            done.verified = true;
            hash = Some(h);
        }
        // (its date kept where the server lets it, MFMT: a server that cannot changes nothing)
        if let Some(ms) = modified_ms(from) {
            let _ = session.set_modified(&temp, ms);
        }
        let target = join(folder, name);
        if let Some(was) = replace {
            // (the file there is still the one the question showed)
            if session
                .stat(&target)?
                .is_some_and(|now| !unchanged(&was, &now))
            {
                let _ = session.remove_file(&temp);
                self.forget(folder, name);
                return Err(RemoteError::Changed);
            }
            let aside = join(folder, &old_name(name, &self.copy));
            self.note(folder, name, &temp, Some(&aside), hash, Stage::Aside)?;
            match session.rename(&target, &aside) {
                Ok(()) => done.old = Some(aside),
                Err(RemoteError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        if !session.refuses_taken_names_in(folder) && session.stat(&target)?.is_some() {
            return Err(RemoteError::Exists);
        }
        let aside = done.old.clone();
        self.note(
            folder,
            name,
            &temp,
            aside.as_deref(),
            hash,
            Stage::Publishing,
        )?;
        session.rename(&temp, &target)?;
        self.forget(folder, name);
        Ok(done)
    }

    /// Sends the file `from` (on the disk) to `folder` on a server that publishes in place (S3),
    /// under `name`: in one write, with neither a temporary name nor an old file put aside (spec,
    /// « Remplacer, publier, annuler »). A new file is never written over one there. A file
    /// replaced must still be the one the question showed; then it is replaced on condition of
    /// its ETag (`If-Match`), or without where the bucket keeps the versions. Neither: only once
    /// the person confirmed « Remplacer sur … » (spec l.314), still only the object the question
    /// showed, read again just before; else nothing is replaced.
    fn publish_in_place(
        &mut self,
        from: &Path,
        session: &Arc<dyn Session>,
        folder: &str,
        name: &str,
        replace: Option<Stamp>,
    ) -> Result<FileDone, RemoteError> {
        let size = fs::metadata(from).map_err(|e| local(&e))?.len();
        let target = join(folder, name);
        let mut old_etag = None;
        let if_match = match replace {
            None => None,
            Some(was) => {
                // (the file there is still the one the question showed: else asked again)
                let etag = match session.tag(&target)? {
                    Some((now, etag)) if unchanged(&was, &now) => etag,
                    _ => return Err(RemoteError::Changed),
                };
                old_etag = Some(etag.clone());
                let can = session.conditions(folder);
                if can.if_match {
                    Some(Some(etag))
                } else if can.versions {
                    // (the old one stays in the bucket as a version: nothing is lost)
                    Some(None)
                } else if self.confirmed {
                    // (« Remplacer sur … » said yes: written without condition, over the object
                    // read just above; its ETag is in the journal)
                    Some(None)
                } else {
                    return Err(RemoteError::Unsupported);
                }
            }
        };
        // (noted before it is written: a cut is settled at the reconnection)
        let hash = local_hash(from, size).map_err(|e| local(&e))?;
        if let Some(connection) = self.to {
            self.journal
                .note(Step {
                    connection,
                    folder: folder.to_string(),
                    name: name.to_string(),
                    temp: String::new(),
                    aside: None,
                    hash: Some(hash),
                    stage: Stage::InPlace,
                    old_etag: old_etag.clone(),
                })
                .map_err(|e| local(&e))?;
        }
        let when = match if_match {
            None => PutWhen::Absent,
            Some(Some(etag)) => PutWhen::Etag(etag),
            Some(None) => PutWhen::Anything,
        };
        // (the source's identity: an upload cut goes on only for the same bytes, spec l.281)
        let key: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        let start = self.progress.bytes;
        let mut done = FileDone::default();
        let mut tries = 0;
        let mut at = 0u64;
        loop {
            let ctl = self.ctl;
            let mut file = File::open(from).map_err(|e| local(&e))?;
            file.seek(SeekFrom::Start(at)).map_err(|e| local(&e))?;
            let written = {
                let mut data = Counted {
                    inner: file,
                    run: self,
                };
                session.put_resumable(&target, &when, &key, at, &mut data, &|| ctl.cancelled())
            };
            match written {
                Ok(_) => break,
                Err(RemoteError::Lost) if self.wait_again(&mut tries) => {
                    // the write arrived, its answer did not: the object there is these very
                    // bytes (the SHA-256 the service keeps), so it is done, never « taken »
                    // nor « changed » by itself (review M6 of PR 10)
                    if session.check_file(&target, size) == Some(hash)
                        && matches!(session.stat(&target), Ok(Some(s)) if s.size == size)
                    {
                        break;
                    }
                    // (what the server kept of it, else from the start: « repris depuis le
                    // début »)
                    self.progress.bytes = start;
                    match session.resumable(&target, &key) {
                        Some(kept) if kept <= size => {
                            at = kept;
                            self.progress.bytes += kept;
                        }
                        _ => {
                            at = 0;
                            done.restarted = true;
                        }
                    }
                }
                Err(e) => {
                    self.progress.bytes = start;
                    // (cut for good: the journal keeps it, for the reconnection; refused:
                    // nothing was written)
                    if e != RemoteError::Lost {
                        self.forget(folder, name);
                    }
                    return Err(e);
                }
            }
        }
        self.forget(folder, name);
        // the file done: checked by the SHA-256 the service keeps, else by its size
        let there = session.stat(&target)?.map_or(0, |s| s.size);
        if there != size {
            return Err(RemoteError::Other(messages::copy_differs(name)));
        }
        if let Some(h) = session.check_file(&target, size) {
            if h != hash {
                return Err(RemoteError::Other(messages::copy_differs(name)));
            }
            done.verified = true;
        }
        Ok(done)
    }

    /// Notes in the journal the step about to be sent for `name` in `folder`.
    fn note(
        &mut self,
        folder: &str,
        name: &str,
        temp: &str,
        aside: Option<&str>,
        hash: Option<[u8; 32]>,
        stage: Stage,
    ) -> Result<(), RemoteError> {
        let Some(connection) = self.to else {
            return Ok(());
        };
        self.journal
            .note(Step {
                connection,
                folder: folder.to_string(),
                name: name.to_string(),
                temp: temp.to_string(),
                aside: aside.map(str::to_string),
                hash,
                stage,
                old_etag: None,
            })
            .map_err(|e| local(&e))
    }

    /// `name` in `folder` is settled: out of the journal.
    fn forget(&mut self, folder: &str, name: &str) {
        if let Some(connection) = self.to {
            self.journal.done(connection, folder, name);
        }
    }

    /// A free temporary name for `name` in `folder` on a server, noted in the journal before
    /// it is written.
    fn new_temp(
        &mut self,
        session: &Arc<dyn Session>,
        folder: &str,
        name: &str,
        n: &mut u32,
    ) -> Result<String, RemoteError> {
        while *n <= NAMES {
            let temp = join(folder, &temp_name(name, &self.copy, *n));
            // (made by the first write, exclusively: a name taken meanwhile is met there)
            match session.stat(&temp)? {
                None => {
                    self.note(folder, name, &temp, None, None, Stage::Sending)?;
                    return Ok(temp);
                }
                Some(_) => *n += 1,
            }
        }
        Err(RemoteError::Exists)
    }

    /// Receives the file `path` from a server into the file `to` on the disk, made new. A cut
    /// goes on from the bytes received where the server can say the file did not change
    /// ([`Session::reads_resume`], S3); else, or the file changed, it starts again. Gives the
    /// hash of what was received.
    fn receive(
        &mut self,
        session: &Arc<dyn Session>,
        path: &str,
        to: &Path,
    ) -> Result<([u8; 32], bool), RemoteError> {
        let start = self.progress.bytes;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to)
            .map_err(|e| local(&e))?;
        let mut tries = 0;
        let mut restarted = false;
        let mut hasher = Sha256::new();
        let mut from = 0;
        loop {
            let ctl = self.ctl;
            let mut out = Hashed {
                inner: &mut file,
                hasher,
                run: self,
            };
            let got = session.read(path, from, &mut out, &|| ctl.cancelled());
            hasher = out.hasher;
            let again = match got {
                Ok(_) => return Ok((hasher.finalize().into(), restarted)),
                Err(RemoteError::Lost) if self.wait_again(&mut tries) => {
                    let at = file.stream_position().map_err(|e| local(&e))?;
                    if session.reads_resume() {
                        // (the bytes received stay; the rest only while the file is the same)
                        from = at;
                        false
                    } else {
                        true
                    }
                }
                // changed since its read began: never two versions in one file
                Err(RemoteError::Changed) if from > 0 => true,
                Err(e) => return Err(e),
            };
            if again {
                self.progress.bytes = start;
                file.set_len(0).map_err(|e| local(&e))?;
                file.seek(SeekFrom::Start(0)).map_err(|e| local(&e))?;
                hasher = Sha256::new();
                from = 0;
                restarted = true;
            }
        }
    }

    /// Copies the file `from` (on a server) to `folder` on the disk, under `name`.
    fn fetch(
        &mut self,
        session: &Arc<dyn Session>,
        from: &str,
        folder: &Path,
        name: &str,
        replace: Option<Stamp>,
    ) -> Result<FileDone, RemoteError> {
        let size = session.stat(from)?.ok_or(RemoteError::NotFound)?.size;
        let mut n = 1;
        let temp = loop {
            let temp = folder.join(temp_name(name, &self.copy, n));
            if !temp.exists() {
                break temp;
            }
            n += 1;
            if n > NAMES {
                return Err(RemoteError::Exists);
            }
        };
        let got = self.receive(session, from, &temp);
        let (hash, restarted) = match got {
            Ok(got) => got,
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
        };
        let mut done = FileDone {
            restarted,
            ..FileDone::default()
        };
        let there = fs::metadata(&temp).map_err(|e| local(&e))?.len();
        let differs = || {
            let _ = fs::remove_file(&temp);
            RemoteError::Other(messages::copy_differs(name))
        };
        if there != size {
            return Err(differs());
        }
        if let Some(h) = session.check_file(from, size) {
            if h != hash {
                return Err(differs());
            }
            done.verified = true;
        }
        let target = folder.join(name);
        if let Some(was) = replace
            && let Some(now) = End::Disk(target.clone()).stat()?
        {
            if !unchanged(&was, &now) {
                let _ = fs::remove_file(&temp);
                return Err(RemoteError::Changed);
            }
            let binned = self.ops.inner().run(
                &Work::Recycle {
                    sources: vec![Source {
                        path: target.clone(),
                        name: name.to_string(),
                        is_dir: false,
                    }],
                },
                self.ctl,
            );
            if let Some(why) = binned
                .fatal
                .or(binned.failed.first().map(|f| f.message.clone()))
            {
                let _ = fs::remove_file(&temp);
                return Err(RemoteError::Local(why));
            }
            done.binned = binned.done;
        }
        if target.exists() {
            let _ = fs::remove_file(&temp);
            return Err(RemoteError::Exists);
        }
        fs::rename(&temp, &target).map_err(|e| {
            let _ = fs::remove_file(&temp);
            local(&e)
        })?;
        Ok(done)
    }

    /// Copies the file `from` (on one server) to `folder` on another (or the same), under
    /// `name`, through a temporary file of this PC.
    fn relay(
        &mut self,
        session: &Arc<dyn Session>,
        from: &str,
        to: &Arc<dyn Session>,
        folder: &str,
        name: &str,
        replace: Option<Stamp>,
    ) -> Result<FileDone, RemoteError> {
        let Some(scratch) = &self.ops.scratch else {
            return Err(RemoteError::Unsupported);
        };
        let size = session.stat(from)?.ok_or(RemoteError::NotFound)?.size;
        // (« Pas assez de place » of lot 3, for the drive the bytes pass through)
        ask_room(self.ctl, &scratch.free, &scratch.dir, size)?;
        let dir = scratch.dir.join(format!("{SCRATCH_PREFIX}{}", self.copy));
        fs::create_dir_all(&dir).map_err(|e| local(&e))?;
        let file = dir.join("copie");
        let _ = fs::remove_file(&file);
        let got = self
            .receive(session, from, &file)
            .and_then(|(hash, restarted)| {
                if let Some(h) = session.check_file(from, size)
                    && h != hash
                {
                    return Err(RemoteError::Other(messages::copy_differs(name)));
                }
                self.progress.total_bytes += size;
                let mut done = self.send(&file, to, folder, name, replace)?;
                done.restarted |= restarted;
                done.verified &= session.check_file(from, size).is_some();
                Ok(done)
            });
        let _ = fs::remove_dir_all(&dir);
        got
    }
}

/// The free space where a path is, when it is known.
pub type FreeSpace = Box<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// Where the copies from one server to another pass on this PC, and its room.
pub struct Scratch {
    /// Where their bytes pass.
    pub dir: PathBuf,
    /// The free space where a path is, when it is known.
    pub free: FreeSpace,
}

impl Scratch {
    /// Deletes what copies between servers left in `dir` (Hold ended during one).
    pub fn clear_orphans(dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(SCRATCH_PREFIX)
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// The end at `p`: on its server when remote.
fn end_of(ops: &RemoteOps, p: &Path) -> Result<End, RemoteError> {
    match RemoteLocation::from_path(p) {
        Some(at) => match ops.dirs().session(at.connection) {
            Some(s) => Ok(End::Server(s, at)),
            None => Err(RemoteError::Lost),
        },
        None => Ok(End::Disk(p.to_path_buf())),
    }
}

/// The answers given before (a redo's), by the source and the destination: several files of a flat
/// view can go to one place.
fn answers_before(
    asked: &[About],
    answers: &[(PathBuf, Resolve)],
) -> HashMap<(PathBuf, PathBuf), Resolve> {
    asked
        .iter()
        .zip(answers)
        .map(|(it, (dst, r))| ((it.source.clone(), dst.clone()), r.clone()))
        .collect()
}

/// Plans the copy of `from` into `to` and what is in it, for a folder. A link to a folder is
/// never gone into (it may lead anywhere, back up the tree say): it is left out, counted in
/// `links` (« 2 liens ignorés », as from an archive). A link to a file is copied as the file.
fn plan(
    from: End,
    to: End,
    top: usize,
    ctl: &OpCtl,
    items: &mut Vec<Item>,
    links: &mut u64,
) -> Result<(), RemoteError> {
    if ctl.cancelled() {
        return Err(RemoteError::Cancelled);
    }
    let stamp = from.stat()?.ok_or(RemoteError::NotFound)?;
    if stamp.dir && from.is_link()? {
        *links += 1;
        return Ok(());
    }
    if !stamp.dir {
        items.push(Item {
            size: stamp.size,
            from,
            to,
            dir: false,
            stamp,
            top,
        });
        return Ok(());
    }
    let names = from.list(ctl)?;
    items.push(Item {
        from: from.clone(),
        to: to.clone(),
        dir: true,
        size: 0,
        stamp,
        top,
    });
    for (name, _) in names {
        plan(from.child(&name), to.child(&name), top, ctl, items, links)?;
    }
    Ok(())
}

/// What becomes of a file whose name is taken at its destination.
#[derive(Clone)]
enum Fate {
    /// Under `name`, replacing what was there (as it was asked about).
    Write {
        name: String,
        replace: Option<Stamp>,
    },
    Skip,
}

/// Whether `now` is still the file `was` (a server gives no file number).
fn unchanged(was: &Stamp, now: &Stamp) -> bool {
    was.dir == now.dir && was.size == now.size && was.modified_ms == now.modified_ms
}

/// The question about `item`, its name taken by `there`.
fn conflict_of(item: &Item, there: Stamp) -> Conflict {
    let parent = item.to.parent();
    let name = item.to.name();
    let free = free_name(&name, false, |n| {
        parent.child(n).stat().ok().flatten().is_some()
    });
    Conflict {
        source: item.from.path(),
        name,
        folder: parent.path(),
        new: Facts {
            size: item.size,
            modified_ms: item.stamp.modified_ms,
        },
        existing: Facts {
            size: there.size,
            modified_ms: there.modified_ms,
        },
        there,
        mismatched: there.dir,
        free_name: free,
        limit: limit_of(&parent),
    }
}

/// What « Remplacer » cannot promise in the folder `folder` (spec, « Remplacer, publier,
/// annuler »): on a server whose rename overwrites a name taken, an entry made under the name
/// during the send could be overwritten. The disk, and a server that refuses, promise.
fn limit_of(folder: &End) -> Option<ReplaceLimit> {
    match folder {
        End::Server(s, at) if !s.refuses_taken_names_in(&at.path) => Some(ReplaceLimit {
            kind: LimitKind::Overwrites,
            connection: at.connection,
            send_back: false,
        }),
        _ => None,
    }
}

/// Why « Remplacer » cannot be promised in the server's folder `folder` (spec l.311, l.314):
/// FTP or SFTP whose rename overwrites a name taken, S3 that neither replaces on condition nor
/// keeps versions. `None` on the disk and where it can.
fn replace_limit(folder: &End) -> Option<(LimitKind, ConnectionId)> {
    let End::Server(s, at) = folder else {
        return None;
    };
    if s.publishes_in_place() {
        let can = s.conditions(&at.path);
        return (!can.if_match && !can.versions)
            .then_some((LimitKind::NoConditions, at.connection));
    }
    (!s.refuses_taken_names_in(&at.path)).then_some((LimitKind::Overwrites, at.connection))
}

/// « Remplacer sur … » for the files of `items` whose fate replaces what is there, when their
/// folder cannot promise it; `None` when there is nothing to ask.
fn replace_ask(items: &[Item], fates: &HashMap<PathBuf, Fate>, folder: &End) -> Option<ReplaceAsk> {
    let mut ask: Option<ReplaceAsk> = None;
    for item in items.iter().filter(|i| !i.dir) {
        let Some(Fate::Write {
            name,
            replace: Some(there),
        }) = fates.get(&item.to.path())
        else {
            continue;
        };
        let Some((kind, connection)) =
            replace_limit(&item.to.parent()).or_else(|| replace_limit(folder))
        else {
            continue;
        };
        let ask = ask.get_or_insert_with(|| ReplaceAsk {
            kind,
            connection,
            files: Vec::new(),
            send_back: false,
        });
        ask.files
            .push((name.clone(), there.size, there.modified_ms));
    }
    ask
}

/// What becomes of the names taken, before anything is written.
struct Settled {
    /// By their place.
    fates: HashMap<PathBuf, Fate>,
    /// « Remplacer sur … » was confirmed for them.
    confirmed: bool,
}

impl Settled {
    /// Those of `items`.
    fn of(&self, items: &[Item]) -> Settled {
        Settled {
            fates: (items.iter())
                .map(|i| i.to.path())
                .filter_map(|p| self.fates.get(&p).cloned().map(|f| (p, f)))
                .collect(),
            confirmed: self.confirmed,
        }
    }
}

/// Settles the names `items` find taken: as `given` before (a redo's), by the rule, or asked, all
/// at once. `None`: cancelled.
fn settle(
    items: &[Item],
    given: &HashMap<(PathBuf, PathBuf), Resolve>,
    on_conflict: OnConflict,
    (ops, folder_end): (&RemoteOps, &End),
    ctl: &OpCtl,
) -> Option<Settled> {
    // the names taken
    let mut confirmed = false;
    let mut fates: HashMap<PathBuf, Fate> = HashMap::new();
    let mut shown = Vec::new();
    for item in items.iter().filter(|i| !i.dir) {
        let Ok(Some(there)) = item.to.stat() else {
            continue;
        };
        let place = item.to.path();
        let question = conflict_of(item, there);
        let earlier = given.get(&(item.from.path(), place.clone())).cloned();
        let rule = match (earlier, on_conflict) {
            (Some(r), _) => Some(r),
            // (on a server that overwrites, « Remplacer » chosen beforehand is never silent: « Remplacer
            // sur … » confirms it below, spec l.311; an agent's copy, which asks no such thing,
            // shows the conflict with its limit, as before)
            (None, OnConflict::Replace)
                if !there.dir && (question.limit.is_none() || !ctl.quiet()) =>
            {
                Some(Resolve::Replace)
            }
            (None, OnConflict::Skip) => Some(Resolve::Skip),
            (None, OnConflict::KeepBoth) => Some(Resolve::KeepBoth),
            _ => None,
        };
        match rule {
            Some(r) => {
                fates.insert(place, fate(r, &question.name, &question.free_name, there));
            }
            None => shown.push(question),
        }
    }
    if !shown.is_empty() {
        // (an answer names the file there: the view joins its folder and name its own way)
        let mut places: HashMap<PathBuf, (PathBuf, String, String, Stamp)> = HashMap::new();
        for c in &shown {
            let place = end_of(ops, &c.folder)
                .map_or_else(|_| c.folder.join(&c.name), |f| f.child(&c.name).path());
            let it = (place.clone(), c.name.clone(), c.free_name.clone(), c.there);
            places.insert(hold_core::path::join(&c.folder, &c.name), it.clone());
            places.insert(place, it);
        }
        let answered = ctl.ask(shown)?;
        for (answered, r) in answered {
            if let Some((place, name, free, there)) = places.get(&answered) {
                fates.insert(place.clone(), fate(r, name, free, *there));
            }
        }
    }

    // « Remplacer sur … »: once, before any of them is written, for the files a server cannot
    // promise to replace (spec l.311, l.314)
    if let Some(ask) = replace_ask(items, &fates, folder_end)
        && !ctl.quiet()
    {
        let keep_both = ctl.replace_confirm(ask)?;
        if keep_both {
            // (each takes the free name its conflict offered)
            for item in items.iter().filter(|i| !i.dir) {
                let place = item.to.path();
                if let Some(Fate::Write {
                    replace: Some(there),
                    ..
                }) = fates.get(&place).cloned()
                {
                    let question = conflict_of(item, there);
                    fates.insert(
                        place,
                        fate(
                            Resolve::KeepBoth,
                            &question.name,
                            &question.free_name,
                            there,
                        ),
                    );
                }
            }
        } else {
            confirmed = true;
        }
    }
    Some(Settled { fates, confirmed })
}

/// What the parts before one did, of a copy in several parts ([`transfer`]).
#[derive(Default)]
struct Before {
    /// It is one of several.
    several: bool,
    /// Where they are, in the totals of all.
    progress: Progress,
    /// What was settled for all of them but those whose names a part before them takes.
    settled: Option<Settled>,
    /// The one under way is of those.
    again: bool,
}

/// Copies or moves `sources` to `dest` when a server is at one end; the files of a flat view
/// part by part, each to its folder ([`FromFlat::parts`](hold_core::ops::FromFlat::parts)).
pub(crate) fn transfer(ops: &RemoteOps, work: &Work, ctl: &OpCtl) -> Outcome {
    let Work::Transfer {
        mode,
        sources,
        dest,
        flat: Some(from),
        on_conflict,
        answers,
        asked,
        ..
    } = work
    else {
        return transfer_part(ops, work, ctl, &mut Before::default());
    };
    let size = |s: &Source| fs::metadata(&s.path).map_or(0, |m| m.len());
    let mut before = Before {
        several: true,
        progress: Progress {
            total_bytes: sources.iter().map(size).sum(),
            total_items: sources.len() as u64,
            ..Progress::default()
        },
        ..Before::default()
    };
    let with = match end_of(ops, dest) {
        Ok(end) => streams_left(ops, sources, &end, *mode, ctl),
        Err(e) => {
            return Outcome {
                fatal: Some(e.message()),
                ..Outcome::default()
            };
        }
    };
    let with = match with {
        Ok(with) => with,
        Err(out) => return *out,
    };
    let mut all = Outcome::default();
    let mut verified = true;
    let parts = from.parts(sources, dest);
    // one question for them all, before anything is written; what is wrong is told by each part
    let mut items = Vec::new();
    for part in parts.iter().filter(|p| !p.again) {
        for source in &part.sources {
            if let (Ok(file), Ok(to)) = (end_of(ops, &source.path), end_of(ops, &part.folder)) {
                let _ = plan(file, to.child(&source.name), 0, ctl, &mut items, &mut 0);
            }
        }
    }
    if let Ok(top) = end_of(ops, dest) {
        let given = answers_before(asked, answers);
        before.settled = settle(&items, &given, *on_conflict, (ops, &top), ctl);
        if before.settled.is_none() {
            all.cancelled = true;
            return all;
        }
    }
    for part in parts {
        before.again = part.again;
        let made = match folders_made(ops, dest, &part.folder) {
            Ok(made) => made,
            Err(e) => {
                all.failed.extend(part.sources.iter().map(|s| Failure {
                    name: s.name.clone(),
                    message: e.message(),
                    check: None,
                }));
                continue;
            }
        };
        // (each of its own: a Ctrl Z deletes one only while empty)
        for (path, stamp) in made {
            all.done.push(Done::Created { path: path.clone() });
            all.seen.push((path, stamp));
        }
        let work = Work::Transfer {
            mode: *mode,
            on_conflict: part.rule(*on_conflict),
            sources: part.sources,
            dest: part.folder,
            folder: true,
            flat: None,
            answers: answers.clone(),
            asked: asked.clone(),
        };
        let out = transfer_part(ops, &work, ctl, &mut before);
        verified &= out.verified || out.done.is_empty();
        let stop = out.cancelled || out.fatal.is_some();
        crate::ops::merge(&mut all, out);
        if stop {
            break;
        }
    }
    all.verified &= verified;
    if *mode == Mode::Copy {
        say_streams(&mut all, with.as_ref());
    }
    all
}

/// The folder `folder` made with those above it that are missing, from `dest` down: those it
/// made, the highest first, with what each was left as.
fn folders_made(
    ops: &RemoteOps,
    dest: &Path,
    folder: &Path,
) -> Result<Vec<(PathBuf, Stamp)>, RemoteError> {
    let top = end_of(ops, dest)?;
    let mut missing = Vec::new();
    let mut at = end_of(ops, folder)?;
    loop {
        match at.stat()? {
            Some(s) if s.dir => break,
            Some(_) => return Err(RemoteError::Exists),
            None => missing.push(at.clone()),
        }
        if at.path() == top.path() {
            break;
        }
        at = at.parent();
    }
    let mut made = Vec::new();
    for end in missing.iter().rev() {
        end.make_dirs()?;
        if let Some(stamp) = end.stat()? {
            made.push((end.path(), stamp));
        }
    }
    Ok(made)
}

/// The files of `sources` whose extra data stays behind, from the disk to a server (issue 6: as on
/// a disk that cannot keep it, `windows::ops`), and that server; a move asks before. `Err`: what
/// the operation ends with instead.
fn streams_left(
    ops: &RemoteOps,
    sources: &[Source],
    folder: &End,
    mode: Mode,
    ctl: &OpCtl,
) -> Result<Option<(Vec<PathBuf>, String)>, Box<Outcome>> {
    let with = match folder {
        End::Server(_, at) => {
            let disk: Vec<PathBuf> = sources
                .iter()
                .filter(|s| RemoteLocation::from_path(&s.path).is_none())
                .map(|s| s.path.clone())
                .collect();
            let Some(with) = (ops.streams)(&disk, &|| ctl.cancelled()) else {
                return Err(Box::new(Outcome {
                    cancelled: true,
                    ..Outcome::default()
                }));
            };
            let server = server_word(at);
            if !with.is_empty() && mode == Mode::Move {
                let n = with.len() as u64;
                if ctl.quiet() {
                    return Err(Box::new(Outcome {
                        fatal: Some(messages::streams_kept_from_agent(n, &server)),
                        ..Outcome::default()
                    }));
                }
                if !ctl.streams(n, &server) {
                    return Err(Box::new(Outcome {
                        cancelled: true,
                        ..Outcome::default()
                    }));
                }
            }
            Some((with, server))
        }
        End::Disk(_) => None,
    };
    Ok(with)
}

/// Says how many files copied are without the extra data `with` tells (a move asked before).
fn say_streams(out: &mut Outcome, with: Option<&(Vec<PathBuf>, String)>) {
    let Some((with, server)) = with else { return };
    let copied: Vec<&PathBuf> = out
        .done
        .iter()
        .filter_map(|d| match d {
            Done::Copied { from, .. } => Some(from),
            _ => None,
        })
        .collect();
    let n = with
        .iter()
        .filter(|p| copied.iter().any(|top| p.starts_with(top)))
        .count() as u64;
    if n > 0 {
        out.no_streams = Some(messages::streams_not_copied(n, server));
    }
}

/// [`transfer`] to one folder. What it did is added to `before`.
#[allow(clippy::too_many_lines)]
fn transfer_part(ops: &RemoteOps, work: &Work, ctl: &OpCtl, before: &mut Before) -> Outcome {
    let Work::Transfer {
        mode,
        sources,
        dest,
        folder,
        on_conflict,
        answers,
        asked,
        flat: _,
    } = work
    else {
        return Outcome::default();
    };
    let fatal = |e: RemoteError| Outcome {
        fatal: Some(e.message()),
        ..Outcome::default()
    };
    let dest_end = match end_of(ops, dest) {
        Ok(end) => end,
        Err(e) => return fatal(e),
    };
    // where they go
    // (as `dest::target`, with the server's own names: `/` and their case)
    let single = sources.len() == 1;
    let as_name = (dest_end.parent(), Some(dest_end.name()), false);
    let (folder_end, new_name, create) = match dest_end.stat() {
        Ok(Some(s)) if s.dir => (dest_end.clone(), None, false),
        Ok(Some(_)) if *folder => return fatal(RemoteError::Exists),
        Ok(Some(_)) if single => as_name,
        Ok(None)
            if single
                && dest_end
                    .parent()
                    .stat()
                    .ok()
                    .flatten()
                    .is_some_and(|s| s.dir) =>
        {
            as_name
        }
        Ok(_) => (dest_end.clone(), None, true),
        Err(e) => return fatal(e),
    };
    if create && let Err(e) = folder_end.make_dirs() {
        return fatal(e);
    }

    // the plan
    let mut items = Vec::new();
    let mut failed = Vec::new();
    let mut links = 0;
    // (a source with a link left out is not whole: a move keeps it)
    let mut keep = vec![false; sources.len()];
    for (top, source) in sources.iter().enumerate() {
        let from = match end_of(ops, &source.path) {
            Ok(end) => end,
            Err(e) => return fatal(e),
        };
        let name = new_name.clone().unwrap_or_else(|| source.name.clone());
        let before = links;
        let planned = plan(
            from,
            folder_end.child(&name),
            top,
            ctl,
            &mut items,
            &mut links,
        );
        keep[top] = links > before;
        match planned {
            Ok(()) => {}
            Err(RemoteError::Cancelled) => {
                return Outcome {
                    cancelled: true,
                    ..Outcome::default()
                };
            }
            Err(e) => failed.push(Failure {
                name: source.name.clone(),
                message: e.message(),
                check: None,
            }),
        }
    }
    let with_streams = match before.several {
        // (asked and said once, for all of them)
        true => None,
        false => match streams_left(ops, sources, &folder_end, *mode, ctl) {
            Ok(with) => with,
            Err(out) => return *out,
        },
    };
    let copy = copy_name();
    let mut run = Run {
        ops,
        ctl,
        journal: Journal::new(ops.journals.as_deref(), &copy),
        to: None,
        copy,
        progress: match before.several {
            true => before.progress,
            false => Progress {
                total_bytes: items.iter().map(|i| i.size).sum(),
                total_items: items.iter().filter(|i| !i.dir).count() as u64,
                ..Progress::default()
            },
        },
        reported: before.progress.bytes,
        outcome: Outcome {
            failed,
            links,
            ..Outcome::default()
        },
        all_verified: true,
        files: 0,
        confirmed: false,
    };
    run.report();

    // (of a copy in several parts, asked once for all of them)
    let settled = match before.settled.as_ref().filter(|_| !before.again) {
        Some(all) => all.of(&items),
        None => {
            let given = answers_before(asked, answers);
            match settle(&items, &given, *on_conflict, (ops, &folder_end), ctl) {
                Some(settled) => settled,
                None => {
                    run.outcome.cancelled = true;
                    return run.outcome;
                }
            }
        }
    };
    let mut fates = settled.fates;
    run.confirmed = settled.confirmed;

    // the copies
    // (a source something of which was skipped or failed is not whole: a move keeps it. That
    // stops nothing else: the folders after it are made, their files copied)
    let mut made_tops: Vec<Option<PathBuf>> = vec![None; sources.len()];
    // (on a server, what each folder copied put in it, by its path in the folder: a Ctrl Z
    // deletes only that, and the folder only if it made it and it is left empty)
    let mut made_in: Vec<Option<MadeIn>> = vec![None; sources.len()];
    for item in &items {
        if ctl.cancelled() {
            run.outcome.cancelled = true;
            break;
        }
        let failed = |run: &mut Run, e: RemoteError, name: String| {
            if matches!(e, RemoteError::Cancelled) {
                run.outcome.cancelled = true;
            } else {
                run.outcome.failed.push(Failure {
                    name,
                    message: e.message(),
                    check: None,
                });
            }
        };
        if item.dir {
            let mut created = true;
            match item.to.stat() {
                Ok(Some(s)) if s.dir => created = false,
                Ok(Some(_)) => {
                    keep[item.top] = true;
                    failed(&mut run, RemoteError::Exists, item.to.name());
                    continue;
                }
                _ => {
                    if let Err(e) = item.to.make_dirs() {
                        keep[item.top] = true;
                        failed(&mut run, e, item.to.name());
                        continue;
                    }
                }
            }
            let stamp = item.to.stat().ok().flatten();
            if made_tops[item.top].is_none() {
                made_tops[item.top] = Some(item.to.path());
                if matches!(item.to, End::Server(..)) {
                    made_in[item.top] = Some((item.to.clone(), Vec::new()));
                }
                // (what a Ctrl Z checks before it deletes it, if it made it: on a server, only
                // while empty)
                if let (true, Some(stamp)) = (created, stamp) {
                    run.outcome.seen.push((item.to.path(), stamp));
                }
            } else if let (true, Some(stamp)) = (created, stamp) {
                made_in_add(&mut made_in[item.top], &item.to, stamp);
            }
            continue;
        }
        let place = item.to.path();
        let parent_end = item.to.parent();
        let mut fated = fates.remove(&place);
        let copied = loop {
            let (name, replace) = match fated {
                Some(Fate::Skip) => break None,
                Some(Fate::Write { name, replace }) => (name, replace),
                None => (item.to.name(), None),
            };
            run.to = match &parent_end {
                End::Server(_, at) => Some(at.connection),
                End::Disk(_) => None,
            };
            let copied = match (&item.from, &parent_end) {
                (End::Disk(from), End::Server(s, at)) => {
                    run.send(from, s, &at.path, &name, replace)
                }
                (End::Server(s, at), End::Disk(folder)) => {
                    run.fetch(s, &at.path, folder, &name, replace)
                }
                (End::Server(a, from), End::Server(b, at)) => {
                    run.relay(a, &from.path, b, &at.path, &name, replace)
                }
                (End::Disk(_), End::Disk(_)) => Err(RemoteError::Unsupported),
            };
            // (changed since the question: asked again, with what is there now)
            let Err(RemoteError::Changed) = copied else {
                break Some((name, copied));
            };
            let place_now = parent_end.child(&name);
            let Ok(Some(now)) = place_now.stat() else {
                fated = Some(Fate::Write {
                    name,
                    replace: None,
                });
                continue;
            };
            let question = conflict_of(item, now);
            let Some(answered) = ctl.ask(vec![question.clone()]) else {
                break Some((name, Err(RemoteError::Cancelled)));
            };
            fated = Some(match answered.into_iter().next() {
                Some((_, r)) => fate(r, &question.name, &question.free_name, now),
                None => Fate::Skip,
            });
        };
        let Some((name, copied)) = copied else {
            run.outcome.skipped += 1;
            keep[item.top] = true;
            run.progress.bytes += item.size;
            continue;
        };
        match copied {
            Ok(done) => {
                run.files += 1;
                run.all_verified &= done.verified;
                run.outcome.restarted += u64::from(done.restarted);
                if let (Some(old), End::Server(_, at)) = (done.old, &parent_end) {
                    let aside = RemoteLocation {
                        path: old,
                        ..at.clone()
                    };
                    run.outcome.kept_old.extend(aside.to_path());
                }
                run.outcome.done.extend(done.binned);
                run.progress.items += 1;
                let to = parent_end.child(&name);
                if made_tops[item.top].is_none() {
                    made_tops[item.top] = Some(to.path());
                }
                if let Ok(Some(stamp)) = to.stat() {
                    run.outcome.seen.push((to.path(), stamp));
                    made_in_add(&mut made_in[item.top], &to, stamp);
                }
            }
            Err(e) => {
                keep[item.top] = true;
                failed(&mut run, e, item.from.name());
            }
        }
        run.report();
    }

    // what was copied, and the sources of a move
    for (top, source) in sources.iter().enumerate() {
        let Some(to) = made_tops[top].clone() else {
            continue;
        };
        let whole = !keep[top] && !run.outcome.cancelled;
        let remote_source = RemoteLocation::from_path(&source.path).is_some();
        if *mode == Mode::Move && whole && !remote_source {
            let seen = items
                .iter()
                .filter(|i| i.top == top && !i.dir && i.from.path() == source.path)
                .map(|i| (source.path.clone(), i.stamp))
                .collect();
            let gone = ops.inner().run(
                &Work::Delete {
                    sources: vec![source.clone()],
                    seen,
                },
                ctl,
            );
            if gone.failed.is_empty() && gone.fatal.is_none() && gone.changed == 0 {
                run.outcome.done.push(Done::Moved {
                    from: source.path.clone(),
                    to,
                });
                continue;
            }
            run.outcome.done.push(Done::Stayed {
                from: source.path.clone(),
                to,
            });
            continue;
        }
        if *mode == Mode::Move && whole {
            run.outcome.kept_sources.push(source.path.clone());
        }
        run.outcome.done.push(Done::Copied {
            from: source.path.clone(),
            to,
            made: made_in[top].take().map(|(_, made)| made.into()),
        });
    }
    if *mode == Mode::Copy {
        say_streams(&mut run.outcome, with_streams.as_ref());
    }
    run.outcome.verified = run.files > 0 && run.all_verified;
    run.report();
    before.progress = run.progress;
    run.outcome
}

/// The server `at` is on, for the texts of the extra data it cannot keep (issue 6): its
/// connection's own address, `<sftp c1>`, which the view names.
fn server_word(at: &RemoteLocation) -> String {
    RemoteLocation {
        path: String::new(),
        ..at.clone()
    }
    .to_path()
    .map_or_else(|| at.connection.to_string(), |p| p.display().to_string())
}

/// The top folder a copy sent to a server, and what it put in it (paths within it).
type MadeIn = (End, Vec<(PathBuf, Stamp)>);

/// Adds `item`, left as `stamp`, to what the folder copied on a server put in it, by its path
/// in it (`/` between names).
fn made_in_add(made: &mut Option<MadeIn>, item: &End, stamp: Stamp) {
    let Some((End::Server(_, top), list)) = made else {
        return;
    };
    let End::Server(_, at) = item else { return };
    if let Some(rel) = at
        .path
        .strip_prefix(&top.path)
        .and_then(|r| r.strip_prefix('/'))
    {
        list.push((PathBuf::from(rel), stamp));
    }
}

fn fate(r: Resolve, name: &str, free: &str, there: Stamp) -> Fate {
    match r {
        Resolve::Replace => Fate::Write {
            name: name.to_string(),
            replace: Some(there),
        },
        Resolve::Skip => Fate::Skip,
        Resolve::KeepBoth => Fate::Write {
            name: free.to_string(),
            replace: None,
        },
        Resolve::As(other) => Fate::Write {
            name: other,
            replace: None,
        },
    }
}

#[cfg(test)]
#[path = "remote_copy_tests.rs"]
mod tests;
