// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/own.rs at 00303a5, adapted for Hold.

//! Extraction through rarchive, our own decoder (RAR 5, ZIP): members decode in parallel at
//! low priority and are written straight to their final files; the calling thread only
//! reports progress and relays cancellation.

use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[cfg(windows)]
use hold_win::archive_sys::IoPriority;

use crate::error::{ArchiveError, At, Result};
use crate::names_on_disk::{sanitize, unique_path, unlinked};
use crate::{
    ArchiveEntry, ExtractStats, Only, Options, Progress, fs, messages, names, parwrite, timeconv,
};

/// rarchive's errors as this crate's. Its English words are never shown.
pub(crate) fn map_err(e: rarchive::Error) -> ArchiveError {
    use rarchive::Error as E;
    match e {
        E::NeedPassword => ArchiveError::PasswordNeeded,
        E::BadPassword => ArchiveError::PasswordWrong,
        E::Io(e) => e.into(),
        E::OldFormat => ArchiveError::Unsupported(Some(messages::OLD_RAR.into())),
        // (a part of the set is not in the folder)
        E::Unsupported("missing volume") | E::NotArchive | E::Corrupt(_) => {
            ArchiveError::Damaged(None)
        }
        E::Unsupported(what) => ArchiveError::Unsupported(messages::feature(what).map(Into::into)),
        E::BadChecksum(name) => ArchiveError::Damaged(Some(name)),
    }
}

/// [`map_err`] for an archive that does not open: the system's message names it.
pub(crate) fn map_open_err(e: rarchive::Error, path: &Path) -> ArchiveError {
    match e {
        rarchive::Error::Io(e) => failed_at(e, path),
        e => map_err(e),
    }
}

/// An archive's members as listed by our own reader.
pub(crate) fn entries_of(a: &rarchive::Archive) -> Vec<ArchiveEntry> {
    a.entries()
        .iter()
        .map(|e| ArchiveEntry {
            path: display_name(e),
            size: e.size,
            packed: e.packed_size,
            is_dir: e.is_dir,
            modified_ms: mtime(e).map_or(0, crate::list::mtime_ms),
            encrypted: e.encrypted,
        })
        .collect()
}

/// The archive through our own decoder when it can do all of it; password problems come
/// back as errors (archives with encrypted names need the password to open).
fn archive(path: &Path, opts: &Options) -> Result<Option<rarchive::Archive>> {
    match rarchive::Archive::open_with_password(fs::system(path), opts.pw()) {
        Ok(a) if a.can_extract() => Ok(Some(a)),
        Err(e @ (rarchive::Error::NeedPassword | rarchive::Error::BadPassword)) => Err(map_err(e)),
        _ => Ok(None),
    }
}

/// The ZIP through our own decoder, when it can do all of it (split and spanned sets
/// included; unsupported methods / encryption go through the zip crate).
fn zip_archive(path: &Path, opts: &Options) -> Option<rarchive::Archive> {
    rarchive::Archive::open_with_password(fs::system(path), opts.pw())
        .ok()
        .filter(|a| a.can_extract())
}

/// A ZIP's members: our own reader lists anything with a readable directory (split sets too).
pub(crate) fn zip_listing(path: &Path) -> Option<Vec<ArchiveEntry>> {
    rarchive::Archive::open(fs::system(path))
        .ok()
        .map(|a| entries_of(&a))
}

/// A 7z's members, `None` when the 7z crate has to read it.
pub(crate) fn sz_listing(path: &Path, opts: &Options) -> Result<Option<Vec<ArchiveEntry>>> {
    Ok(archive(path, opts)?.map(|a| entries_of(&a)))
}

/// Whether a ZIP needs a password, `None` when the zip crate has to tell.
pub(crate) fn zip_needs_password(path: &Path) -> Option<bool> {
    zip_archive(path, &Options::default()).map(|a| a.needs_password())
}

/// Whether a 7z needs a password, `None` when the 7z crate has to tell.
pub(crate) fn sz_needs_password(path: &Path) -> Option<bool> {
    match rarchive::Archive::open(fs::system(path)) {
        Err(rarchive::Error::NeedPassword) => Some(true),
        Ok(a) if a.can_extract() => Some(a.needs_password()),
        _ => None,
    }
}

/// Checks a ZIP's password, `None` when the zip crate has to.
pub(crate) fn check_zip_password(path: &Path, opts: &Options) -> Option<Result<()>> {
    zip_archive(path, opts).map(|a| a.verify_password().map_err(map_err))
}

/// Checks a 7z's password, `None` when the 7z crate has to.
pub(crate) fn check_7z_password(path: &Path, opts: &Options) -> Result<Option<Result<()>>> {
    Ok(archive(path, opts)?.map(|a| a.verify_password().map_err(map_err)))
}

/// Extracts a ZIP, `None` when the zip crate has to.
pub(crate) fn extract_zip(
    path: &Path,
    dest: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Option<Result<ExtractStats>> {
    zip_archive(path, opts).map(|a| extract_checked(a, dest, opts, progress, cancelled))
}

/// Extracts a 7z, `None` when the 7z crate has to.
pub(crate) fn extract_7z(
    path: &Path,
    dest: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Option<Result<ExtractStats>> {
    match archive(path, opts) {
        Ok(a) => a.map(|a| extract_checked(a, dest, opts, progress, cancelled)),
        Err(e) => Some(Err(e)),
    }
}

/// [`extract`], the password checked first: a wrong one writes nothing.
fn extract_checked(
    a: rarchive::Archive,
    dest: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    if a.needs_password() {
        a.verify_password().map_err(map_err)?;
    }
    extract(a, dest, &Only::new(opts), progress, cancelled)
}

/// The member's name: for ZIP names without the UTF-8 flag, decoded with the user's legacy
/// OEM code page (what Explorer does) instead of rarchive's code page 437.
pub(crate) fn display_name(e: &rarchive::Entry) -> String {
    names::entry_name(&e.raw_name, Cow::Borrowed(&e.name)).into_owned()
}

/// Modification time: the absolute one when stored, else the DOS local time.
pub(crate) fn mtime(e: &rarchive::Entry) -> Option<std::time::SystemTime> {
    e.mtime.or_else(|| {
        let t = e.dos_time?;
        let (y, mo, d) = (
            (t >> 25) as u16 + 1980,
            ((t >> 21) & 15) as u8,
            ((t >> 16) & 31) as u8,
        );
        let (h, mi, s) = (
            ((t >> 11) & 31) as u8,
            ((t >> 5) & 63) as u8,
            ((t & 31) * 2) as u8,
        );
        timeconv::dos_local_to_systemtime(y, mo, d, h, mi, s)
    })
}

/// State the writer threads share with the calling thread.
struct Shared<'a> {
    dest: &'a Path,
    only: &'a Only,
    /// `Options::max_bytes`: the most all the writers may write.
    max: u64,
    done: AtomicU64,
    cancel: AtomicBool,
    stats: Mutex<ExtractStats>,
    current: Mutex<String>,
    /// The first error a writer hit (its own: disk full, cancelled, …).
    error: Mutex<Option<ArchiveError>>,
    /// Folders whose name a link held in `dest`, and the free name each is made under (see `unlinked`); one lock for all the
    /// writers, so two of them never pick different names for one folder.
    relinked: Mutex<std::collections::HashMap<std::path::PathBuf, std::path::PathBuf>>,
}

/// One extraction thread's output: writes its members straight to their final files.
struct DiskSink<'a> {
    sh: &'a Shared<'a>,
    open: Option<OpenFile>,
    /// Solid archives: small members are collected in `small` and written by the pool.
    pool: Option<&'a parwrite::ParWriter>,
    small: Option<SmallFile>,
}

struct SmallFile {
    wanted: PathBuf,
    mtime: Option<std::time::SystemTime>,
    data: Vec<u8>,
}

struct OpenFile {
    w: BufWriter<File>,
    target: PathBuf,
    /// The file it takes the place of once it is whole ([`crate::Taken::Replace`]).
    over: Option<PathBuf>,
    mtime: Option<std::time::SystemTime>,
    written: u64,
}

impl DiskSink<'_> {
    /// Records `e` as the reason extraction stops and returns the error rarchive passes up.
    fn fail(&self, e: ArchiveError) -> io::Error {
        self.sh.error.lock().unwrap().get_or_insert(e);
        io::Error::other("extraction stopped")
    }

    fn check_cancel(&self) -> io::Result<()> {
        if self.sh.cancel.load(Ordering::Relaxed) {
            Err(self.fail(ArchiveError::Cancelled))
        } else {
            Ok(())
        }
    }
}

/// Off Windows there is no wake-up boost to win back; the thread keeps its priority.
#[cfg(not(windows))]
struct IoPriority;

#[cfg(not(windows))]
impl IoPriority {
    fn raise() -> Self {
        IoPriority
    }
}

impl rarchive::Sink for DiskSink<'_> {
    fn begin(&mut self, e: &rarchive::Entry) -> io::Result<bool> {
        self.check_cancel()?;
        let _io = IoPriority::raise();
        let name = display_name(e);
        let rel = match sanitize(&name) {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(false),
            Err(x) => return Err(self.fail(x)),
        };
        if !self.sh.only.wants(&rel) {
            return Ok(false);
        }
        if e.is_link {
            self.sh.stats.lock().unwrap().skipped += 1;
            return Ok(false);
        }
        let at = {
            let mut relinked = self.sh.relinked.lock().unwrap_or_else(|p| p.into_inner());
            match unlinked(self.sh.dest, &rel, e.is_dir, &mut relinked) {
                Ok(r) => r,
                Err(x) => {
                    drop(relinked);
                    return Err(self.fail(x));
                }
            }
        };
        let (wanted, over) = self.sh.only.settle(&rel, self.sh.dest.join(&at));
        if e.is_dir {
            fs::create_dir_all(&wanted)
                .at(&wanted)
                .map_err(|x| self.fail(x))?;
            self.sh.stats.lock().unwrap().dirs += 1;
            return Ok(false);
        }
        // the pool only makes new files: one that takes another's place is written below
        if self.pool.is_some() && !over && e.size <= parwrite::SMALL {
            *self.sh.current.lock().unwrap() = name;
            self.small = Some(SmallFile {
                wanted,
                mtime: mtime(e),
                data: Vec::with_capacity(e.size as usize),
            });
            return Ok(true);
        }
        if let Some(parent) = wanted.parent() {
            fs::create_dir_all(parent)
                .at(parent)
                .map_err(|x| self.fail(x))?;
        }
        // Never overwrite: pick a free name; create_new closes the race window (other
        // threads may be creating files in the same folder).
        let mut target = unique_path(&wanted, true);
        let file = loop {
            match fs::create_new(&target) {
                Ok(f) => break f,
                // (every free name taken: the same one again would loop for ever, a private security report)
                Err(x)
                    if x.kind() == io::ErrorKind::AlreadyExists
                        && unique_path(&wanted, true) != target =>
                {
                    target = unique_path(&wanted, true)
                }
                Err(x) => {
                    return Err(self.fail(failed_at(x, &target)));
                }
            }
        };
        if target != wanted && !over {
            self.sh.stats.lock().unwrap().renamed += 1;
        }
        *self.sh.current.lock().unwrap() = name;
        let over = (over && target != wanted).then_some(wanted);
        self.open = Some(OpenFile {
            w: BufWriter::with_capacity(1 << 20, file),
            target,
            over,
            mtime: mtime(e),
            written: 0,
        });
        Ok(true)
    }

    fn data(&mut self, b: &[u8]) -> io::Result<()> {
        self.check_cancel()?;
        if let Some(s) = self.small.as_mut() {
            s.data.extend_from_slice(b);
        } else if let Some(o) = self.open.as_mut() {
            if let Err(x) = o.w.write_all(b) {
                let target = o.target.clone();
                return Err(self.fail(failed_at(x, &target)));
            }
            o.written += b.len() as u64;
        }
        let done = self.sh.done.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64;
        if done > self.sh.max {
            return Err(self.fail(crate::too_big()));
        }
        Ok(())
    }

    fn end(&mut self, _: &rarchive::Entry) -> io::Result<()> {
        if let (Some(s), Some(pool)) = (self.small.take(), self.pool) {
            return pool
                .submit(s.wanted, s.data, s.mtime)
                .map_err(|x| self.fail(x));
        }
        let Some(o) = self.open.take() else {
            return Ok(());
        };
        // flush + close (+ the antivirus scan) at normal priority; `file` drops before this
        let _io = IoPriority::raise();
        let target = o.target.clone();
        let file = match o.w.into_inner() {
            Ok(f) => f,
            Err(x) => {
                let _ = fs::remove_file(&target);
                return Err(self.fail(failed_at(x.into_error(), &target)));
            }
        };
        if let Some(t) = o.mtime {
            timeconv::set_created(&file, t);
            let _ = file.set_modified(t);
        }
        drop(file);
        if let Some(Err(x)) = o.over.map(|old| crate::place::put_over(&target, &old)) {
            let _ = fs::remove_file(&target);
            return Err(self.fail(x));
        }
        let mut st = self.sh.stats.lock().unwrap();
        st.files += 1;
        st.bytes += o.written;
        Ok(())
    }
}

impl Drop for DiskSink<'_> {
    fn drop(&mut self) {
        // a member that didn't finish (error, cancel, bad checksum): no partial file
        if let Some(o) = self.open.take() {
            drop(o.w);
            let _ = fs::remove_file(&o.target);
        }
    }
}

/// `x` about the file `path`.
fn failed_at(x: io::Error, path: &Path) -> ArchiveError {
    match Err::<(), _>(x).at(path) {
        Err(e) => e,
        Ok(()) => ArchiveError::Damaged(None),
    }
}

/// Free bytes on the drive holding `dir` that this user may write (`None` where unknown: the check is then skipped).
#[cfg(windows)]
fn free_bytes(dir: &Path) -> Option<u64> {
    hold_win::drives::space_of(&fs::system(dir)).map(|(free, _)| free)
}

#[cfg(not(windows))]
fn free_bytes(_: &Path) -> Option<u64> {
    None
}

/// The system's "disk full" when the unpacked size is known to be more than the free space.
fn room(need: u64, free: Option<u64>) -> io::Result<()> {
    if free.is_none_or(|free| need <= free) {
        return Ok(());
    }
    // (ERROR_DISK_FULL, ENOSPC)
    Err(io::Error::from_raw_os_error(if cfg!(windows) {
        112
    } else {
        28
    }))
}

/// Extracts with rarchive: members decode in parallel (low priority, so the machine stays
/// responsive) and go straight to their files; this thread reports progress and relays
/// cancellation.
pub(crate) fn extract(
    a: rarchive::Archive,
    dest: &Path,
    only: &Only,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    // Validate every name before writing anything.
    let (mut total, mut small) = (0u64, 0usize);
    for e in a.entries() {
        let rel = sanitize(&display_name(e))?;
        if !e.is_dir && rel.as_deref().is_some_and(|r| only.wants(r)) {
            total = total.saturating_add(e.size);
            small += (e.size <= parwrite::SMALL) as usize;
        }
    }
    fs::create_dir_all(dest).at(dest)?;
    // (issue 3236) a RAR that unpacks to more than the drive holds failed half way with "could not write"; say it before the first byte
    let free = free_bytes(dest);
    if room(total, free).is_err() {
        // Files already in the destination are written over, and their room comes back: an archive unpacked a second time
        // over its first copy fits where the plain sum says it does not. They are only looked for when the sum says no, so
        // an ordinary extraction asks the disk nothing more.
        let mut taken = 0u64;
        for e in a.entries() {
            if let Ok(Some(rel)) = sanitize(&display_name(e))
                && !e.is_dir
                && only.wants(&rel)
                && let Ok(m) = fs::metadata(dest.join(&rel))
            {
                taken = taken.saturating_add(m.len());
            }
        }
        room(total, free.map(|f| f.saturating_add(taken))).at(dest)?;
    }
    let sh = Shared {
        dest,
        only,
        max: crate::MAX_BYTES.with(|m| m.get()),
        done: AtomicU64::new(0),
        // a cancel that is already pending stops the first member
        cancel: AtomicBool::new(cancelled()),
        stats: Mutex::new(ExtractStats::default()),
        current: Mutex::new(String::new()),
        error: Mutex::new(None),
        relinked: Mutex::new(std::collections::HashMap::new()),
    };
    let report = |progress: &mut dyn FnMut(Progress), sh: &Shared| {
        let current = sh.current.lock().unwrap().clone();
        progress(Progress {
            done_bytes: sh.done.load(Ordering::Relaxed),
            total_bytes: total,
            current,
        });
    };
    // a solid archive decodes on one thread, which would also create every file, one by one
    let pool = (a.is_solid() && small > 1)
        .then(|| parwrite::ParWriter::new(parwrite::threads().min(small)));
    let result = std::thread::scope(|s| {
        let (tx, rx) = std::sync::mpsc::channel();
        let (a, sh) = (&a, &sh);
        s.spawn(move || {
            let mut r = a.extract_parallel(rarchive::threads(), || DiskSink {
                sh,
                open: None,
                pool: pool.as_ref(),
                small: None,
            });
            if let Some(pool) = pool {
                if r.is_err() {
                    pool.abandon();
                }
                match pool.finish() {
                    Ok((files, bytes, renamed)) => {
                        let mut st = sh.stats.lock().unwrap();
                        st.files += files;
                        st.bytes += bytes;
                        st.renamed += renamed;
                    }
                    Err(x) => {
                        sh.error.lock().unwrap().get_or_insert(x);
                        r = r.and(Err(rarchive::Error::Io(io::Error::other(
                            "writing stopped",
                        ))));
                    }
                }
            }
            let _ = tx.send(r);
        });
        loop {
            match rx.recv_timeout(std::time::Duration::from_millis(25)) {
                Ok(r) => break r,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if cancelled() {
                        sh.cancel.store(true, Ordering::Relaxed);
                    }
                    report(progress, sh);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    break Err(rarchive::Error::Corrupt("extraction thread ended"));
                }
            }
        }
    });
    if let Err(e) = result {
        if let Some(own) = sh.error.lock().unwrap().take() {
            return Err(own);
        }
        // (a name rarchive read in code page 437 is shown as the listing shows it)
        return Err(match e {
            rarchive::Error::BadChecksum(name) => {
                let entry = a.entries().iter().find(|e| e.name == name);
                ArchiveError::Damaged(Some(entry.map_or(name, display_name)))
            }
            e => map_err(e),
        });
    }
    *sh.current.lock().unwrap() = String::new();
    report(progress, &sh);
    Ok(sh.stats.into_inner().unwrap())
}

#[cfg(test)]
mod room_tests {
    use super::room;

    #[test]
    fn refuses_only_when_it_is_known_not_to_fit() {
        assert!(room(10, Some(9)).is_err_and(|e| e.kind() == std::io::ErrorKind::StorageFull));
        assert!(room(10, Some(10)).is_ok());
        assert!(
            room(10, None).is_ok(),
            "unknown free space: go ahead as before"
        );
    }
}
