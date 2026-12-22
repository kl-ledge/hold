// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/own.rs at 00303a5, adapted for Hold.

//! rarchive, the reader of RAR, and of most zips and 7z: members decode in parallel at low
//! priority, each decoding thread with a taker of its own.

use std::borrow::Cow;
use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(windows)]
pub(crate) use hold_win::archive_sys::IoPriority;

use crate::drive::Taker;
use crate::error::{ArchiveError, At, Result};
use crate::format::Kind;
use crate::list::{Found, What};
use crate::{Secret, fs, messages, names, rar, sevenz, timeconv};

/// rarchive's errors as this crate's. Its English words are never shown.
pub(crate) fn map_err(e: rarchive::Error) -> ArchiveError {
    use rarchive::Error as E;
    match e {
        E::NeedPassword => ArchiveError::PasswordNeeded,
        E::BadPassword => ArchiveError::PasswordWrong,
        E::Io(e) => e.into(),
        E::OldFormat => ArchiveError::Unsupported(Some(messages::OLD_RAR.into())),
        E::Corrupt("member larger than recorded") => ArchiveError::TooBig,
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

/// `x` about the file `path`.
pub(crate) fn failed_at(x: io::Error, path: &Path) -> ArchiveError {
    match Err::<(), _>(x).at(path) {
        Err(e) => e,
        Ok(()) => ArchiveError::Damaged(None),
    }
}

/// The archive, when rarchive is to read it; password problems come back as errors (archives with
/// encrypted names need the password to open).
pub(crate) fn open(
    path: &Path,
    kind: Kind,
    password: Option<&Secret>,
) -> Result<Option<rarchive::Archive>> {
    if kind == Kind::Rar {
        return rar::open(path, password).map(Some);
    }
    if !matches!(kind, Kind::Zip | Kind::SevenZ) {
        return Ok(None);
    }
    let opened = rarchive::Archive::open_with_password(fs::system(path), Secret::given(password));
    match opened {
        // (a zip member of a method rarchive lacks fails alone)
        Ok(a) if kind == Kind::Zip || a.can_extract() => Ok(Some(a)),
        Err(e @ (rarchive::Error::NeedPassword | rarchive::Error::BadPassword)) => Err(map_err(e)),
        _ => Ok(None),
    }
}

/// A member as the table is to know it.
pub(crate) fn found(kind: Kind, e: &rarchive::Entry) -> Found {
    let junction = kind == Kind::SevenZ && e.attributes & u64::from(sevenz::REPARSE_POINT) != 0;
    Found {
        name: display_name(e),
        what: match () {
            () if e.is_link || junction => What::Link,
            () if e.is_dir => What::Folder,
            () => What::File,
        },
        size: if e.is_dir { 0 } else { e.size },
        packed: if e.is_dir { 0 } else { e.packed_size },
        modified: mtime(e),
        encrypted: e.encrypted && !e.is_dir,
    }
}

/// Refuses what cannot be read at all, and gives the number of threads to read the rest with.
pub(crate) fn prepare(
    a: &mut rarchive::Archive,
    path: &Path,
    kind: Kind,
    password: Option<&Secret>,
    go_on: &dyn Fn() -> Result<()>,
) -> Result<usize> {
    let all = rarchive::threads();
    let budget = rarchive::memory_budget();
    let fits = |memory: u64| match rarchive::available_memory() {
        Some(free) if memory > free => Err(ArchiveError::Unsupported(Some(
            messages::NO_MEMORY_FOR_IT.into(),
        ))),
        _ => Ok((budget / memory.max(1)).clamp(1, all as u64) as usize),
    };
    match kind {
        Kind::Rar => {
            rar::extractable(a)?;
            let files = || a.entries().iter().filter(|e| !e.is_dir);
            let total = files().fold(0u64, |sum, e| sum.saturating_add(e.size));
            let window = files().map(|e| e.dict_size).max().unwrap_or(0).min(total);
            let threads = fits(window + (8 << 20))?;
            // (the number of threads keeps to the budget: rarchive's own count of it would wait
            // for ever for a thread that panicked)
            a.set_memory_budget(1 << 50);
            Ok(threads)
        }
        Kind::SevenZ => match sevenz::needs(path, password, go_on) {
            Ok(needs) => {
                let threads = fits(needs.memory)?;
                let ahead = needs.piece + needs.memory <= budget;
                Ok(if ahead { threads } else { 1 })
            }
            Err(ArchiveError::Cancelled) => Err(ArchiveError::Cancelled),
            // (rarchive reads it, the other crate does not: one thread asks for no such buffer)
            Err(_) => Ok(1),
        },
        _ => {
            if a.is_volume() {
                return Err(ArchiveError::Unsupported(
                    messages::feature("ZIP volume set").map(Into::into),
                ));
            }
            // LZMA, xz and PPMd: a member can ask for gigabytes, which only its data says
            let heavy = |e: &rarchive::Entry| matches!(e.method, 14 | 95 | 98);
            Ok(if a.entries().iter().any(heavy) {
                1
            } else {
                all
            })
        }
    }
}

/// Checks the password on what rarchive finds best for it.
pub(crate) fn verify(a: &rarchive::Archive) -> Result<()> {
    if !a.needs_password() {
        return Ok(());
    }
    match a.verify_password().map_err(map_err) {
        // (a damaged member says nothing of the password)
        Err(ArchiveError::Damaged(_) | ArchiveError::Unsupported(_)) => Ok(()),
        r => r,
    }
}

/// The member's name: for ZIP names without the UTF-8 flag, decoded with the user's legacy
/// OEM code page (what Explorer does) instead of rarchive's code page 437.
pub(crate) fn display_name(e: &rarchive::Entry) -> String {
    names::entry_name(&e.raw_name, Cow::Borrowed(&e.name)).into_owned()
}

/// Modification time: the absolute one when stored, else the DOS local time.
fn mtime(e: &rarchive::Entry) -> Option<std::time::SystemTime> {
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

/// Off Windows there is no wake-up boost to win back; the thread keeps its priority.
#[cfg(not(windows))]
pub(crate) struct IoPriority;

#[cfg(not(windows))]
impl IoPriority {
    pub(crate) fn raise() -> Self {
        IoPriority
    }
}

/// What [`drive`] leaves.
pub(crate) enum Rest {
    Nothing,
    /// Members of a 7z that could be read after a damaged one, by a reader that goes on.
    ToRead,
}

/// Passes over an archive with damaged members, at most: each ends at the first one that a thread
/// meets.
const MAX_PASSES: usize = 2000;

/// Hands the members over, those that depend on no other in parallel. rarchive stops at the first
/// damaged member: it is noted, and the others are read by another pass.
pub(crate) fn drive<T: Taker + Send>(
    a: &rarchive::Archive,
    kind: Kind,
    threads: usize,
    make: &(dyn Fn() -> T + Sync),
) -> Result<Rest> {
    let entries = a.entries();
    for _ in 0..MAX_PASSES {
        let pass = Pass {
            base: entries.as_ptr() as usize,
            begun: AtomicUsize::new(0),
            broken: Mutex::default(),
            stop: Mutex::default(),
        };
        let res = a.extract_parallel(threads, || Hand {
            pass: &pass,
            taker: make(),
            at: None,
        });
        if let Some(e) = lock(&pass.stop).take() {
            return Err(e);
        }
        let Err(e) = res else {
            return Ok(Rest::Nothing);
        };
        let broken = std::mem::take(&mut *lock(&pass.broken));
        if broken.is_empty() && pass.begun.load(Ordering::Relaxed) == 0 {
            return Err(map_err(e));
        }
        let mut t = make();
        let name = |i: usize| Some(display_name(&entries[i]));
        let blamed = match e {
            // ZipCrypto lets 1 wrong password in 256 through; its files then fail their checksum
            rarchive::Error::BadChecksum(_)
                if kind == Kind::Zip && broken.iter().any(|&i| entries[i].encrypted) =>
            {
                ArchiveError::PasswordWrong
            }
            // (of several broken members, which one it is about is not said)
            e => map_err(e),
        };
        for &i in &broken {
            let own = match &blamed {
                ArchiveError::Damaged(_) => ArchiveError::Damaged(name(i)),
                e => e.clone(),
            };
            t.failed(i, own)?;
            // nothing after it can be decoded in a solid RAR
            let after = entries.iter().enumerate().skip(i + 1);
            for (j, _) in after.take_while(|(_, e)| kind == Kind::Rar && (e.solid || e.is_dir)) {
                if !entries[j].is_dir && t.wants(j) {
                    t.failed(j, ArchiveError::Damaged(name(j)))?;
                }
            }
        }
        if kind == Kind::SevenZ {
            return Ok(Rest::ToRead);
        }
    }
    Err(ArchiveError::Damaged(None))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// What the threads of one pass share.
struct Pass {
    /// Where the entries are, to tell their numbers.
    base: usize,
    begun: AtomicUsize,
    /// Members that were begun and did not end.
    broken: Mutex<Vec<usize>>,
    /// The error of a taker, which stops all.
    stop: Mutex<Option<ArchiveError>>,
}

/// One decoding thread's taker, as rarchive calls it.
struct Hand<'a, T> {
    pass: &'a Pass,
    taker: T,
    /// The member that is open.
    at: Option<usize>,
}

impl<T> Hand<'_, T> {
    fn told<R>(&self, r: Result<R>) -> io::Result<R> {
        r.map_err(|e| {
            lock(&self.pass.stop).get_or_insert(e);
            io::Error::other("stopped")
        })
    }
}

impl<T: Taker> rarchive::Sink for Hand<'_, T> {
    fn begin(&mut self, e: &rarchive::Entry) -> io::Result<bool> {
        let i = (std::ptr::from_ref(e) as usize - self.pass.base) / size_of::<rarchive::Entry>();
        let r = self.taker.begin(i, None);
        let taken = self.told(r)?;
        if taken {
            self.pass.begun.fetch_add(1, Ordering::Relaxed);
            self.at = Some(i);
        }
        Ok(taken)
    }

    fn data(&mut self, bytes: &[u8]) -> io::Result<()> {
        let r = self.taker.data(bytes);
        self.told(r)
    }

    fn end(&mut self, _: &rarchive::Entry) -> io::Result<()> {
        // (rarchive also ends folders, which are never open)
        if self.at.take().is_none() {
            return Ok(());
        }
        let r = self.taker.end();
        self.told(r)
    }
}

impl<T> Drop for Hand<'_, T> {
    fn drop(&mut self) {
        if let Some(i) = self.at {
            lock(&self.pass.broken).push(i);
        }
    }
}
