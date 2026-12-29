//! « Comparer deux fichiers » (lot 8, PR 34): the reading of a [`CompareFilesJob`], on the
//! `hold-compare-files` thread, never on the window's (decision 237). Each file is read whole
//! when neither is over [`MAX_TEXT`]; else both are read side by side, a piece at a time, up to
//! their first byte that differs (decision 230). A file on a server is downloaded for that,
//! kept in memory or compared as it comes ([`crate::compare_server`]). The differences are
//! [`hold_core::compare_files`]'s.

use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hold_core::compare_files::MAX_TEXT;
use hold_core::remote::{Dates, RemoteLocation};
use hold_core::state::{
    CompareFilesJob, CompareFilesSave, FileFacts, FileSide, FilesProgress, FilesRead, Written,
};

use crate::compare::Servers;
use crate::compare_server::{self, End, Stop};
use crate::ops::words;
use crate::remote::RemoteError;

/// The progress of a download is told at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// What is read of each file at a time when they are too big to be read whole.
const PIECE: usize = 64 << 10;

/// Reads the two files of `job`, those on a server through `servers`, `progress` told their
/// sizes and dates, then the bytes downloaded and those to download; `None`: stopped by `cancel` (the screen closed or
/// another).
pub fn read(
    job: &CompareFilesJob,
    servers: Option<Servers<'_>>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(FilesProgress),
) -> Option<FilesRead> {
    let remote = [&job.left, &job.right]
        .iter()
        .any(|p| RemoteLocation::from_path(p).is_some());
    let read = match remote {
        false => read_both(&job.left, &job.right, cancel),
        true => read_remote(job, servers, cancel, progress),
    };
    match read {
        Ok(read) => read,
        Err(reason) => Some(FilesRead::Failed { reason }),
    }
}

/// [`read_both`] with one file or both on a server.
fn read_remote(
    job: &CompareFilesJob,
    servers: Option<Servers<'_>>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(FilesProgress),
) -> Result<Option<FilesRead>, String> {
    let cancelled = || cancel.load(Ordering::SeqCst);
    let at = |path: &Path, side: FileSide| -> Result<(End, FileFacts), String> {
        let end = servers
            .as_ref()
            .ok_or(RemoteError::Lost)
            .and_then(|s| End::of(s.dirs, path))
            .map_err(|e| reason_of(path, side, &e))?;
        let facts = match &end {
            End::Disk(path) => open(path, side)?.1,
            End::Server(session, from) => {
                let stamp = (session.stat(from))
                    .and_then(|s| s.ok_or(RemoteError::NotFound))
                    .map_err(|e| reason_of(path, side, &e))?;
                if stamp.dir {
                    let e = io::Error::from(io::ErrorKind::IsADirectory);
                    return Err(reason_on(path, side, &e));
                }
                // (the file's own date where the server lists when it was sent)
                let own = (session.dates() == Dates::Apart)
                    .then(|| session.file_date(from).ok().flatten())
                    .flatten();
                FileFacts {
                    size: stamp.size,
                    modified_ms: own.unwrap_or(stamp.modified_ms),
                    read_only: false,
                }
            }
        };
        Ok((end, facts))
    };
    let (left, left_facts) = at(&job.left, FileSide::Left)?;
    let (right, right_facts) = at(&job.right, FileSide::Right)?;
    if cancelled() {
        return Ok(None);
    }
    let total = [(&left, &left_facts), (&right, &right_facts)]
        .iter()
        .filter(|(end, _)| matches!(end, End::Server(..)))
        .map(|(_, f)| f.size)
        .sum::<u64>();
    let mut done = 0;
    let mut told = Instant::now();
    progress(FilesProgress::Facts {
        left: left_facts.clone(),
        right: right_facts.clone(),
    });
    progress(FilesProgress::Received { done: 0, total });
    let mut received = |n: u64| {
        done += n;
        if told.elapsed() >= PROGRESS_EVERY {
            told = Instant::now();
            progress(FilesProgress::Received { done, total });
        }
    };
    if left_facts.size <= MAX_TEXT && right_facts.size <= MAX_TEXT {
        let mut bytes = |end: &End, path: &Path, side: FileSide| match end {
            End::Disk(path) => {
                whole(&mut open(path, side)?.0).map_err(|e| reason_on(path, side, &e))
            }
            End::Server(session, from) => {
                let mut out = Capped {
                    bytes: Vec::new(),
                    over: false,
                    received: &mut received,
                };
                let got = session.read(from, 0, &mut out, &cancelled);
                match (out.over, got) {
                    (true, _) => Ok(None),
                    (false, Ok(_)) => Ok(Some(out.bytes)),
                    (false, Err(_)) if cancelled() => Ok(Some(out.bytes)),
                    (false, Err(e)) => Err(reason_of(path, side, &e)),
                }
            }
        };
        let l_bytes = bytes(&left, &job.left, FileSide::Left)?;
        let r_bytes = bytes(&right, &job.right, FileSide::Right)?;
        if cancelled() {
            return Ok(None);
        }
        // (else one grew since its size was read: compared as they come)
        if let (Some(lb), Some(rb)) = (l_bytes, r_bytes) {
            return Ok(Some(FilesRead::Both {
                left: (left_facts, lb),
                right: (right_facts, rb),
            }));
        }
    }
    let scratch = servers
        .as_ref()
        .map(|s| s.scratch)
        .ok_or_else(|| reason_of(&job.left, FileSide::Left, &RemoteError::Lost))?;
    let found = compare_server::first_difference(&left, &right, scratch, &cancelled, &mut received);
    match found {
        Ok(first_difference) => Ok(Some(FilesRead::TooBig {
            left: left_facts,
            right: right_facts,
            first_difference,
        })),
        Err(Stop::Cancelled) => Ok(None),
        Err(Stop::Failed(FileSide::Left, e)) => Err(reason_of(&job.left, FileSide::Left, &e)),
        Err(Stop::Failed(FileSide::Right, e)) => Err(reason_of(&job.right, FileSide::Right, &e)),
    }
}

/// A file received in memory, up to [`MAX_TEXT`] bytes.
struct Capped<'r> {
    bytes: Vec<u8>,
    /// It is longer than that.
    over: bool,
    received: &'r mut dyn FnMut(u64),
}

impl Write for Capped<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.bytes.len() as u64 + data.len() as u64 > MAX_TEXT {
            self.over = true;
            return Err(io::Error::other("too big"));
        }
        self.bytes.extend_from_slice(data);
        (self.received)(data.len() as u64);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// [`reason_on`] for a file of a server.
fn reason_of(path: &Path, side: FileSide, e: &RemoteError) -> String {
    let kind = match e {
        RemoteError::NotFound => io::ErrorKind::NotFound,
        RemoteError::Lost => {
            let named = reason_on(path, side, &io::Error::other("connexion perdue"));
            return format!("{named}.");
        }
        _ => return format!("{}.", reason_on(path, side, &io::Error::other(e.message()))),
    };
    reason_on(path, side, &io::Error::from(kind))
}

fn read_both(left: &Path, right: &Path, cancel: &AtomicBool) -> Result<Option<FilesRead>, String> {
    let (mut l, l_facts) = open(left, FileSide::Left)?;
    let (mut r, r_facts) = open(right, FileSide::Right)?;
    if l_facts.size <= MAX_TEXT && r_facts.size <= MAX_TEXT {
        // (a file that grew since its size was read is read as too big)
        let l_bytes = whole(&mut l).map_err(|e| reason_on(left, FileSide::Left, &e))?;
        let r_bytes = whole(&mut r).map_err(|e| reason_on(right, FileSide::Right, &e))?;
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if let (Some(lb), Some(rb)) = (l_bytes, r_bytes) {
            return Ok(Some(FilesRead::Both {
                left: (l_facts, lb),
                right: (r_facts, rb),
            }));
        }
        // (else from the start again, read as they go)
        let (again_l, _) = open(left, FileSide::Left)?;
        let (again_r, _) = open(right, FileSide::Right)?;
        (l, r) = (again_l, again_r);
    }
    let first = match first_difference(&mut l, &mut r, cancel) {
        Ok(Some(first)) => first,
        Ok(None) => return Ok(None),
        Err((FileSide::Left, e)) => return Err(reason_on(left, FileSide::Left, &e)),
        Err((FileSide::Right, e)) => return Err(reason_on(right, FileSide::Right, &e)),
    };
    Ok(Some(FilesRead::TooBig {
        left: l_facts,
        right: r_facts,
        first_difference: first,
    }))
}

fn open(path: &Path, side: FileSide) -> Result<(File, FileFacts), String> {
    let reason = |path: &Path, e: &io::Error| reason_on(path, side, e);
    // (before opening it: Windows refuses to open a folder as a file, with « Accès refusé »)
    if std::fs::metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(reason(path, &io::Error::from(io::ErrorKind::IsADirectory)));
    }
    let file = File::open(path).map_err(|e| reason(path, &e))?;
    let meta = file.metadata().map_err(|e| reason(path, &e))?;
    Ok((file, facts(&meta)))
}

fn facts(meta: &Metadata) -> FileFacts {
    let modified_ms = (meta.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    FileFacts {
        size: meta.len(),
        modified_ms,
        // (on Windows, the « lecture seule » attribute)
        read_only: meta.permissions().readonly(),
    }
}

/// The whole file, or `None` when it is over [`MAX_TEXT`].
fn whole(file: &mut File) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    file.take(MAX_TEXT + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= MAX_TEXT).then_some(bytes))
}

/// The first byte where `left` and `right` differ (`Some(None)`: the same), reading both a piece
/// at a time; `None`: stopped by `cancel`. An error says which of the two failed.
fn first_difference(
    left: &mut impl Read,
    right: &mut impl Read,
    cancel: &AtomicBool,
) -> Result<Option<Option<u64>>, (FileSide, io::Error)> {
    let mut l = BufReader::with_capacity(PIECE, left);
    let mut r = BufReader::with_capacity(PIECE, right);
    let mut at = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let a = l.fill_buf().map_err(|e| (FileSide::Left, e))?;
        let b = r.fill_buf().map_err(|e| (FileSide::Right, e))?;
        if a.is_empty() || b.is_empty() {
            let same = a.is_empty() && b.is_empty();
            return Ok(Some((!same).then_some(at)));
        }
        let n = a.len().min(b.len());
        if let Some(i) = a[..n].iter().zip(&b[..n]).position(|(x, y)| x != y) {
            return Ok(Some(Some(at + i as u64)));
        }
        l.consume(n);
        r.consume(n);
        at += n as u64;
    }
}

/// Where an old version goes before its file is replaced (decision 240).
pub trait Bin {
    /// Whether the bin will not take `path`: no bin on its drive, switched off, too small
    /// (decision 242).
    fn refuses(&self, path: &Path) -> bool;
    /// Sends `path` to the bin; whether it went (it is no longer at its place).
    fn recycle(&self, path: &Path) -> bool;
}

/// Windows' Recycle Bin.
pub struct RecycleBin;

#[cfg(windows)]
impl Bin for RecycleBin {
    fn refuses(&self, path: &Path) -> bool {
        hold_win::ops::fastrecycle::bin_refuses_any(&[path.to_path_buf()])
    }

    fn recycle(&self, path: &Path) -> bool {
        hold_win::ops::fileops::recycle_replaced(path, false);
        // (its place in the bin is not always known: gone from its own is what counts)
        !path.exists()
    }
}

#[cfg(not(windows))]
impl Bin for RecycleBin {
    fn refuses(&self, _: &Path) -> bool {
        true
    }

    fn recycle(&self, _: &Path) -> bool {
        false
    }
}

/// Writes `job` (decision 240): checks the file has not changed on the disk and its drive takes
/// it to the bin (unless forced), writes the new bytes in a hidden file made new beside it, sends
/// the old version to the bin and puts the new one in its place. The file is the old one or the
/// new one, never half of either, and nothing is lost that `job.force` did not let go.
pub fn save(job: &CompareFilesSave, bin: &dyn Bin) -> Written {
    save_with(job, bin, &mut |from, to| fs::rename(from, to))
}

/// [`save`], the new file put in its place by `rename`.
fn save_with(job: &CompareFilesSave, bin: &dyn Bin, rename: &mut Rename) -> Written {
    match write(job, bin, rename) {
        Ok(written) => written,
        Err(reason) => Written::Failed(reason),
    }
}

type Rename<'a> = dyn FnMut(&Path, &Path) -> io::Result<()> + 'a;

fn write(job: &CompareFilesSave, bin: &dyn Bin, rename: &mut Rename) -> Result<Written, String> {
    let path = &job.path;
    let fail = |e: io::Error| reason(path, &e);
    let meta = fs::metadata(path).map_err(fail)?;
    if meta.is_dir() {
        return Err(fail(io::Error::from(io::ErrorKind::IsADirectory)));
    }
    let now = facts(&meta);
    // (refusals, never forced: decision 241)
    if now.read_only {
        return Err(job.read_only(&name(path)));
    }
    let changed = now.size != job.facts.size || now.modified_ms != job.facts.modified_ms;
    if changed && !job.force {
        return Ok(Written::ChangedOnDisk {
            modified_ms: now.modified_ms,
            now_ms: now_ms(),
        });
    }
    let refused = bin.refuses(path);
    if refused && !job.force {
        return Ok(Written::NoRecycleBin);
    }
    // (a name of its own, made new: no other file is ever written over or taken away)
    let (file, hidden) = hold_archive::create_hidden(path, 'c').map_err(fail)?;
    if let Err(e) = put(file, &job.bytes).and_then(|()| keep_attributes(&meta, &hidden)) {
        let _ = fs::remove_file(&hidden);
        return Err(fail(e));
    }
    // (the bin that would take it may still not: then the old version is kept, unless forced)
    let binned = !refused && bin.recycle(path);
    if !binned && !job.force {
        let _ = fs::remove_file(&hidden);
        return Ok(Written::NoRecycleBin);
    }
    // (a file another program holds for a moment, an indexer or an antivirus: tried again as
    // the archives' replace does, decision 245)
    if let Err(e) = hold_archive::again_while_in_use(|| rename(&hidden, path)) {
        if !binned {
            // (the old version is still in its place)
            let _ = fs::remove_file(&hidden);
            return Err(fail(e));
        }
        // (the old version is in the bin: the new one is kept, never lost)
        let kept = format!("Il est gardé sous le nom « {} ».", name(&hidden));
        return Err(format!("{} {kept}", fail(e)));
    }
    let meta = fs::metadata(path).map_err(fail)?;
    Ok(Written::Saved(facts(&meta)))
}

/// The old file's Hidden and System attributes on the new one, before it takes its place: the
/// file Explorer shows stays as it was (decision 245; not its rights, which are the folder's).
#[cfg(windows)]
fn keep_attributes(old: &Metadata, new: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    hold_win::ops::fileops::keep_hidden_system(old.file_attributes(), new)
}

#[cfg(not(windows))]
#[allow(clippy::unnecessary_wraps)]
fn keep_attributes(_: &Metadata, _: &Path) -> io::Result<()> {
    Ok(())
}

/// `bytes` in `file`, just made, on the disk before it is named.
fn put(mut file: File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()
}

fn now_ms() -> i64 {
    (SystemTime::now().duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A file's name, as the panes write it.
fn name(path: &Path) -> String {
    (hold_core::path::file_name(path).map(str::to_string))
        .or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Why `path` could not be read, as « Les erreurs de Windows » says it: with its name, never a
/// code alone.
pub(crate) fn reason(path: &Path, e: &io::Error) -> String {
    // (a Windows path as the panes write it, else one of this system)
    said(&format!("« {} »", name(path)), e)
}

/// [`reason`] of one of the two files read, its side named: « « logo.svg », à droite, est
/// introuvable. » (the two files often bear one name; decision 245).
fn reason_on(path: &Path, side: FileSide, e: &io::Error) -> String {
    let at = match side {
        FileSide::Left => "à gauche",
        FileSide::Right => "à droite",
    };
    said(&format!("« {} », {at}", name(path)), e)
}

/// Why `e`, of the file `named` (« « logo.svg » » or « « logo.svg », à droite »).
fn said(named: &str, e: &io::Error) -> String {
    // (« « logo.svg », à droite, est… », but « « logo.svg » est… »)
    let subject = match named.ends_with('»') {
        true => named.to_string(),
        false => format!("{named},"),
    };
    // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
    if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
        return format!("{subject} est ouvert dans un autre programme.");
    }
    match e.kind() {
        io::ErrorKind::PermissionDenied => format!("Windows refuse l'accès à {named}."),
        io::ErrorKind::NotFound => format!("{subject} est introuvable."),
        io::ErrorKind::IsADirectory => format!("{subject} est un dossier."),
        _ => format!("{named} : {}", words::os_text(&e.to_string())),
    }
}

#[cfg(test)]
#[path = "compare_files_tests.rs"]
mod tests;
