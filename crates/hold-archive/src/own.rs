// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/own.rs at 00303a5, adapted for Hold.

//! rarchive, the reader of RAR, and of most zips and 7z: members decode in parallel,
//! each decoding thread with a taker of its own.

use std::borrow::Cow;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::drive::Taker;
use crate::error::{ArchiveError, At, Result};
use crate::format::Kind;
use crate::list::{Found, What, open_7z_archive, open_zip};
use crate::sevenz::Needs;
use crate::{Secret, fs, messages, names, rar, sevenz, timeconv, zipend};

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
/// encrypted names need the password to open). With what its content asks for, when it is a 7z.
pub(crate) fn open(
    path: &Path,
    kind: Kind,
    password: Option<&Secret>,
) -> Result<Option<(rarchive::Archive, Needs)>> {
    let mut needs = Needs::default();
    if kind == Kind::Rar {
        return Ok(Some((rar::open(path, password)?, needs)));
    }
    if !matches!(kind, Kind::Zip | Kind::SevenZ) {
        return Ok(None);
    }
    if kind == Kind::SevenZ {
        // (rarchive gives a header all the memory it asks for: the other reader looks first)
        needs = sevenz::needs(&open_7z_archive(path, password)?);
    }
    let opened = rarchive::Archive::open_with_password(fs::system(path), Secret::given(password));
    match opened {
        Ok(a) if kind == Kind::Zip && a.is_volume() && a.entries().is_empty() => {
            let what = messages::feature("ZIP volume set").map(Into::into);
            Err(ArchiveError::Unsupported(what))
        }
        // (a member of a method rarchive lacks fails alone)
        Ok(a) if kind == Kind::Zip => {
            zipend::all_read(path, a.entries().len())?;
            Ok(Some((a, needs)))
        }
        Ok(a) if a.can_extract() => Ok(Some((a, needs))),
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
        // (a zip has one always: AES' own code when it is not a CRC)
        checked: kind == Kind::Zip || e.size == 0 || e.crc32.is_some() || e.blake2sp.is_some(),
    }
}

/// How rarchive is to read an archive.
pub(crate) struct Way {
    threads: usize,
    /// The members it must not begin, and why.
    refused: Vec<(usize, ArchiveError)>,
}

/// The most memory for the dictionary of a zip's member, or for those of all the coders of a 7z's
/// block (7-Zip's strongest setting asks for 64 MB).
const DICTIONARY_MAX: u64 = 1 << 30;
/// What a block takes when several decode at once, beside its decoders: what is decoded ahead of the
/// writing, in pieces of 1 MB, and what is about to be written.
const PIECES: u64 = 14 << 20;

/// Refuses a dictionary over [`DICTIONARY_MAX`] or over half of the free memory. One that is not
/// known (`None`) may be all that the formats allow, and is held against the latter only.
pub(crate) fn fits(dictionary: Option<u64>, free: Option<u64>) -> Result<()> {
    let refused = |why: &str| Err(ArchiveError::Unsupported(Some(why.into())));
    match dictionary {
        Some(size) if size > DICTIONARY_MAX => refused(messages::HUGE_DICTIONARY),
        size if free.is_some_and(|free| size.unwrap_or(4 << 30) > free / 2) => {
            refused(messages::NO_MEMORY_FOR_IT)
        }
        _ => Ok(()),
    }
}

/// How many blocks of a 7z decode at once, of `memory` each: all together they keep to `budget`, and
/// to what [`fits`] lets one take.
pub(crate) fn at_once(memory: u64, budget: u64, free: Option<u64>, all: usize) -> usize {
    let most = budget.min(DICTIONARY_MAX);
    let most = free.map_or(most, |free| most.min(free / 2));
    (most / memory.max(1)).clamp(1, all as u64) as usize
}

/// Refuses what cannot be read at all, and tells how to read the rest.
pub(crate) fn prepare(
    a: &mut rarchive::Archive,
    path: &Path,
    kind: Kind,
    needs: &Needs,
    go_on: &dyn Fn() -> Result<()>,
) -> Result<Way> {
    // Its own threads run at the lowest priority without the boost that Windows gives to those that
    // wait for long: while other programs keep all the processors busy they do not run at all, and
    // do not hear a cancel either.
    a.set_priority(rarchive::Priority::Normal);
    // Its count of the memory in use would wait for ever for a thread that panicked: the number of
    // threads given to it keeps to the budget.
    a.set_memory_budget(1 << 50);
    let all = rarchive::threads();
    let budget = rarchive::memory_budget();
    let free = rarchive::available_memory();
    let within = |memory: u64| (budget / memory.max(1)).clamp(1, all as u64) as usize;
    let mut way = Way {
        threads: all,
        refused: Vec::new(),
    };
    match kind {
        Kind::Rar => {
            rar::extractable(a)?;
            let files = || a.entries().iter().filter(|e| !e.is_dir);
            let total = files().fold(0u64, |sum, e| sum.saturating_add(e.size));
            let window = files().map(|e| e.dict_size).max().unwrap_or(0).min(total) + (8 << 20);
            if free.is_some_and(|free| window > free) {
                return Err(ArchiveError::Unsupported(Some(
                    messages::NO_MEMORY_FOR_IT.into(),
                )));
            }
            way.threads = within(window);
        }
        Kind::SevenZ => {
            fits(Some(needs.dictionary), free)?;
            way.threads = match needs.alone {
                true => 1,
                false => at_once(needs.memory + PIECES, budget, free, all),
            };
        }
        _ => {
            if a.is_volume() {
                return Err(ArchiveError::Unsupported(
                    messages::feature("ZIP volume set").map(Into::into),
                ));
            }
            // LZMA, xz and PPMd: a member can ask for gigabytes, which only its data says
            let heavy = |e: &rarchive::Entry| matches!(e.method, LZMA | 95 | 98);
            if a.entries().iter().any(heavy) {
                way.threads = 1;
            }
            // (the readers of the two others know how to refuse, or ask for 256 MB at most)
            if a.entries().iter().any(|e| e.method == LZMA) {
                way.refused = too_heavy(a, path, free, go_on)?;
            }
        }
    }
    Ok(way)
}

/// LZMA, as a zip numbers its methods.
const LZMA: u16 = 14;

/// The LZMA members of a zip that ask for too much.
fn too_heavy(
    a: &rarchive::Archive,
    path: &Path,
    free: Option<u64>,
    go_on: &dyn Fn() -> Result<()>,
) -> Result<Vec<(usize, ArchiveError)>> {
    // (the other reader gives their first bytes; it counts two members of one name once)
    let mut za = open_zip(path)
        .ok()
        .filter(|za| za.len() == a.entries().len());
    let mut refused = Vec::new();
    let lzma = |(_, e): &(usize, &rarchive::Entry)| e.method == LZMA && !e.is_dir;
    for (i, e) in a.entries().iter().enumerate().filter(lzma) {
        go_on()?;
        let raw = za.as_mut().and_then(|za| za.by_index_raw(i).ok());
        let dictionary = raw
            .filter(|f| !e.encrypted && f.name_raw() == e.raw_name)
            .and_then(|mut f| {
                // version, size of the properties, the properties: a byte, the dictionary
                let mut head = [0; 9];
                f.read_exact(&mut head).ok()?;
                let [.., a, b, c, d] = head;
                Some(u32::from_le_bytes([a, b, c, d]).into())
            });
        if let Err(why) = fits(dictionary, free) {
            refused.push((i, why));
        }
    }
    Ok(refused)
}

/// Checks the password on what rarchive finds best for it; gives whether it is known to be right.
pub(crate) fn verify(a: &rarchive::Archive) -> Result<bool> {
    if !a.needs_password() {
        return Ok(true);
    }
    match a.verify_password().map_err(map_err) {
        Ok(()) => Ok(true),
        // (a damaged member says nothing of the password)
        Err(ArchiveError::Damaged(_) | ArchiveError::Unsupported(_)) => Ok(false),
        Err(e) => Err(e),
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
    way: &Way,
    make: &(dyn Fn() -> T + Sync),
) -> Result<Rest> {
    let entries = a.entries();
    if !way.refused.is_empty() {
        let mut t = make();
        for (i, why) in &way.refused {
            if t.wants(*i) {
                t.failed(*i, why.clone())?;
            }
        }
    }
    for _ in 0..MAX_PASSES {
        let pass = Pass {
            base: entries.as_ptr() as usize,
            begun: AtomicUsize::new(0),
            broken: Mutex::default(),
            stop: Mutex::default(),
        };
        let res = a.extract_parallel(way.threads, || Hand {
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
