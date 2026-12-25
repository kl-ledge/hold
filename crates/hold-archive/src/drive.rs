// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Reading the members of an archive, whoever wants them: an extraction, a test, or one member
//! read ([`Taker`]). Here is what every format has in common, and the formats that have no module
//! of their own.

use std::cell::Cell;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, SystemTime};

use crate::error::{ArchiveError, At, Result};
use crate::format::Kind;
use crate::list::{
    CHUNK, End, Found, What, Zip, open_counted, open_stream, open_zip, single_found,
    sz_is_encrypted, tar_mtime, zip_found,
};
use crate::sniff::is_tar_header;
use crate::volume::source_len;
use crate::{Secret, iso, messages, own, sevenz, timeconv};

/// Who the members are read for. Members are counted as in the [`Table`](crate::Table). An error
/// from any of these stops the whole reading.
pub(crate) trait Taker {
    /// Blocks during a pause; an error stops.
    fn ask(&self) -> Result<()>;
    /// Whether the member would be taken, without beginning it.
    fn wants(&self, i: usize) -> bool;
    /// A member comes: whether to give its bytes. `found` is what the archive says of it now, when
    /// nothing else made sure that it is the archive of the table.
    fn begin(&mut self, i: usize, found: Option<&Found>) -> Result<bool>;
    /// Its next bytes; none while something else is decoded, to give the taker its word.
    fn data(&mut self, bytes: &[u8]) -> Result<()>;
    /// It is whole.
    fn end(&mut self) -> Result<()>;
    /// It cannot be read, begun or not. Not an error when the others can still be.
    fn failed(&mut self, i: usize, e: ArchiveError) -> Result<()>;
    /// Nothing more is wanted.
    fn finished(&self) -> bool {
        false
    }
}

/// An archive about to be read, found readable and its password checked.
pub(crate) enum Source {
    /// By rarchive, on several threads.
    Own(Box<rarchive::Archive>, Kind, own::Way),
    /// By the other readers, member after member; each opens the file itself.
    Other(Kind),
}

impl Source {
    pub(crate) fn open(
        path: &Path,
        kind: Kind,
        password: Option<&Secret>,
        go_on: &dyn Fn() -> Result<()>,
    ) -> Result<Source> {
        let Some((mut a, needs)) = own::open(path, kind, password)? else {
            if kind == Kind::SevenZ {
                // (what it asks for is refused before anything is written)
                sevenz::open_to_decode(path, password)?;
            }
            return Ok(Source::Other(kind));
        };
        let way = own::prepare(&mut a, path, kind, &needs, go_on)?;
        Ok(Source::Own(Box::new(a), kind, way))
    }

    /// Checks the password on some members: a wrong one is refused before anything is written. Gives
    /// whether it is known to be right: a member that then does not decrypt is a damaged one.
    pub(crate) fn verify(
        &self,
        path: &Path,
        password: Option<&Secret>,
        go_on: &dyn Fn() -> Result<()>,
    ) -> Result<bool> {
        if Secret::given(password).is_none() {
            return Err(ArchiveError::PasswordNeeded);
        }
        match self {
            Source::Own(a, Kind::Zip, _) => match open_zip(path) {
                Ok(za) => zip_verify(za, password, go_on),
                Err(_) => own::verify(a).map(|_| false),
            },
            Source::Own(a, ..) => own::verify(a),
            Source::Other(Kind::Zip) => zip_verify(open_zip(path)?, password, go_on),
            Source::Other(Kind::SevenZ) => {
                // (with encrypted names this alone checks it)
                let ar = sevenz::open_to_decode(path, password)?;
                if sz_is_encrypted(&ar) {
                    sevenz::verify(&ar, path, password, go_on)?;
                }
                Ok(true)
            }
            Source::Other(_) => Ok(true),
        }
    }

    /// Whether many members come one after the other on one thread: small files are then better
    /// written by others.
    pub(crate) fn is_serial(&self) -> bool {
        match self {
            Source::Own(a, ..) => a.is_solid(),
            Source::Other(_) => true,
        }
    }

    /// Reads the members for the takers `make` gives, one for each decoding thread. `read`
    /// follows the bytes read of a tar or a single compressed file.
    pub(crate) fn drive<T: Taker + Send>(
        &self,
        path: &Path,
        password: Option<&Secret>,
        read: &Arc<AtomicU64>,
        make: &(dyn Fn() -> T + Sync),
    ) -> Result<()> {
        let kind = match self {
            Source::Own(a, kind, way) => {
                match own::drive(a, *kind, way, make)? {
                    own::Rest::Nothing => return Ok(()),
                    // members of a broken 7z that another reader may still have
                    own::Rest::ToRead => return sevenz::drive(path, password, &mut make()),
                }
            }
            Source::Other(kind) => *kind,
        };
        let mut t = make();
        match kind {
            Kind::Zip => zip(path, password, &mut t),
            Kind::SevenZ => sevenz::drive(path, password, &mut t),
            Kind::Iso => iso::drive(path, &mut t),
            Kind::Rar => unreachable!("read by rarchive"),
            kind if kind.is_tar() => tar(kind, path, read, &mut t),
            kind => {
                if t.begin(0, Some(&single_found(path)?))? {
                    let mut stream = open_stream(kind, path, read.clone())?;
                    pour(&mut t, 0, &single_found(path)?.name, &mut stream)?;
                }
                Ok(())
            }
        }
    }
}

/// Gives the taker all of `r`: the member it just began.
pub(crate) fn pour<T: Taker>(t: &mut T, i: usize, name: &str, r: &mut dyn Read) -> Result<()> {
    let mut buf = vec![0; CHUNK];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return t.end(),
            Ok(n) => t.data(&buf[..n])?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return t.failed(i, ArchiveError::from(e).in_member(name)),
        }
    }
}

/// Reads past the rest of `r`, which has to be decoded all the same.
pub(crate) fn drain(r: &mut dyn Read, go_on: &dyn Fn() -> Result<()>) -> Result<()> {
    let mut buf = vec![0; CHUNK];
    loop {
        go_on()?;
        match r.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
}

// ---------------------------------------------------------------- zip

fn zip<T: Taker>(path: &Path, password: Option<&Secret>, t: &mut T) -> Result<()> {
    let mut za = open_zip(path)?;
    for i in 0..za.len() {
        if t.finished() {
            break;
        }
        let found = zip_found(&za.by_index_raw(i)?)?;
        if !t.begin(i, Some(&found))? {
            continue;
        }
        match zip_member(&mut za, i, password) {
            // (what does not decrypt well is most often a wrong password that ZipCrypto let
            // through: the taker tells, by the other members)
            Ok(mut f) if found.encrypted => {
                let mut r = Decrypted(&mut f);
                pour(t, i, &found.name, &mut r)?;
            }
            Ok(mut f) => pour(t, i, &found.name, &mut f)?,
            Err(e) => t.failed(i, e.in_member(&found.name))?,
        }
    }
    Ok(())
}

/// How many members a password is tried on.
const TRIES: usize = 8;

/// Tries a password on the first encrypted members of a zip: a damaged one refuses the right
/// password, and with ZipCrypto one in 256 takes a wrong one. So one that takes it is enough, and
/// it is known to be right when two do. One alone, even the only one, may be that one in 256:
/// reading it decides (what then does not decrypt is a wrong password, see [`Decrypted`]).
fn zip_verify(
    mut za: Zip,
    password: Option<&Secret>,
    go_on: &dyn Fn() -> Result<()>,
) -> Result<bool> {
    let (mut tried, mut taken) = (0, 0);
    for i in 0..za.len() {
        go_on()?;
        // (one whose start cannot be read says nothing)
        if !za.by_index_raw(i).is_ok_and(|f| f.encrypted()) {
            continue;
        }
        match zip_member(&mut za, i, password).map(|_| ()) {
            Ok(()) => taken += 1,
            Err(ArchiveError::PasswordWrong) => {}
            Err(_) => continue,
        }
        tried += 1;
        if tried == TRIES || taken == 2 {
            break;
        }
    }
    match (tried, taken) {
        (0, _) => Ok(false),
        (_, 0) => Err(ArchiveError::PasswordWrong),
        (_, taken) => Ok(taken == 2),
    }
}

struct Decrypted<R>(R);

impl<R: Read> Read for Decrypted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(|e| match ArchiveError::from(e) {
            ArchiveError::Damaged(_) => io::Error::other(ArchiveError::PasswordWrong),
            e => io::Error::other(e),
        })
    }
}

/// Opens one zip member, decrypting when needed; password problems become [`ArchiveError`]'s two.
fn zip_member<'a, R: Read + Seek>(
    za: &'a mut zip::ZipArchive<R>,
    i: usize,
    password: Option<&Secret>,
) -> Result<zip::read::ZipFile<'a, R>> {
    Ok(match Secret::given(password) {
        Some(p) => za.by_index_decrypt(i, p.as_bytes()),
        None => za.by_index(i),
    }?)
}

// ---------------------------------------------------------------- tar

/// The most bytes read between two members: headers with long names, dates… (the tar crate reads
/// them into memory whole, whatever size they say).
const HEADERS_MAX: u64 = 1 << 20;

/// Stops a reading with [`TooBig`](ArchiveError::TooBig) after `left` bytes.
struct Rationed<R> {
    inner: R,
    left: Rc<Cell<u64>>,
}

impl<R: Read> Read for Rationed<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let max = usize::try_from(self.left.get()).unwrap_or(usize::MAX);
        if max == 0 && !buf.is_empty() {
            return Err(io::Error::other(ArchiveError::TooBig));
        }
        let max = max.min(buf.len());
        let n = self.inner.read(&mut buf[..max])?;
        self.left.set(self.left.get() - n as u64);
        Ok(n)
    }
}

impl<R: Seek> Seek for Rationed<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

/// A buffered file the tar crate skips in: a short way stays in the buffer.
struct Skipping<R> {
    inner: BufReader<R>,
    at: u64,
    /// The last read found the end of the file.
    ended: bool,
}

impl<R: Read> Read for Skipping<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.ended = n == 0 && !buf.is_empty();
        self.at += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for Skipping<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let by = match to {
            SeekFrom::Current(by) => by,
            // (the tar crate asks for no other)
            SeekFrom::Start(_) | SeekFrom::End(_) => {
                return Err(io::ErrorKind::Unsupported.into());
            }
        };
        self.at = self
            .at
            .checked_add_signed(by)
            .ok_or(io::ErrorKind::InvalidInput)?;
        self.inner.seek_relative(by)?;
        Ok(self.at)
    }
}

/// What to do with a tar's member, whose content `Read` gives.
type OnMember<'a> = &'a mut dyn FnMut(usize, &Found, &mut dyn Read) -> Result<Then>;

#[derive(PartialEq, Eq)]
enum Then {
    GoOn,
    Stop,
}

/// Goes through a tar; gives what its end says, where the reading went that far. The rest of a member's content is skipped, by decoding it in a compressed
/// one, which is read to its very end: its last checksum is there.
fn tar_members(
    kind: Kind,
    path: &Path,
    read: &Arc<AtomicU64>,
    go_on: &dyn Fn() -> Result<()>,
    each: OnMember,
) -> Result<End> {
    let left = Rc::new(Cell::new(0));
    if kind == Kind::Tar {
        let file = open_counted(path, read.clone())?;
        let inner = Skipping {
            inner: BufReader::with_capacity(CHUNK, file),
            at: 0,
            ended: false,
        };
        let mut ar = tar::Archive::new(Rationed {
            inner,
            left: left.clone(),
        });
        let len = source_len(path).at(path)?;
        if tar_entries(ar.entries_with_seek()?, Some(len), &left, go_on, each)? == Then::Stop {
            return Ok(End::Unknown);
        }
        let mut rest = ar.into_inner().inner;
        return match rest.ended {
            true => Ok(End::Wrong(messages::END_MISSING)),
            false => after_end(&mut rest, go_on),
        };
    }
    let inner = open_stream(kind, path, read.clone())?;
    let mut ar = tar::Archive::new(Rationed {
        inner,
        left: left.clone(),
    });
    if tar_entries(ar.entries()?, None, &left, go_on, each)? == Then::Stop {
        return Ok(End::Unknown);
    }
    left.set(u64::MAX);
    // (one without its mark is whole all the same: the stream has an end of its own)
    after_end(&mut Ending(ar.into_inner().inner), go_on)
}

/// Reads what follows the block of zeros that ends a tar, to the very end. Its reader stops there: a
/// tar joined to it, or whatever follows a header turned to zeros, was not read.
fn after_end(rest: &mut dyn Read, go_on: &dyn Fn() -> Result<()>) -> Result<End> {
    let mut end = End::Whole;
    let mut block = Vec::with_capacity(512);
    for n in 0u64.. {
        if n.is_multiple_of(256) {
            go_on()?;
        }
        block.clear();
        (&mut *rest).take(512).read_to_end(&mut block)?;
        if is_tar_header(&block) {
            end = End::Wrong(messages::MORE_AFTER_END);
            break;
        }
        if block.len() < 512 {
            return Ok(end);
        }
    }
    drain(rest, go_on)?;
    Ok(end)
}

/// The end of a compressed tar. Bytes after a gzip file that are none (zeros of a tape, most
/// often) are no damage, as gzip itself says.
struct Ending(Box<dyn Read>);

impl Read for Ending {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf) {
            Err(e) if e.to_string() == "invalid gzip header" => Ok(0),
            r => r,
        }
    }
}

/// `-1000000000.25`: seconds since 1970.
fn pax_date(text: &str) -> Option<SystemTime> {
    let (secs, rest) = text.split_once('.').unwrap_or((text, ""));
    let digits: String = rest.chars().chain("000000000".chars()).take(9).collect();
    let part = Duration::from_nanos(digits.parse::<u32>().ok()?.into());
    let whole = timeconv::from_unix(secs.parse().ok()?)?;
    match secs.starts_with('-') {
        true => whole.checked_sub(part),
        false => whole.checked_add(part),
    }
}

/// `len`: the archive's length, when what is skipped is not read.
fn tar_entries<R: Read>(
    mut entries: tar::Entries<R>,
    len: Option<u64>,
    left: &Cell<u64>,
    go_on: &dyn Fn() -> Result<()>,
    each: OnMember,
) -> Result<Then> {
    let mut i = 0;
    loop {
        go_on()?;
        left.set(HEADERS_MAX);
        let Some(entry) = entries.next() else {
            return Ok(Then::GoOn);
        };
        let mut entry = entry?;
        left.set(u64::MAX);
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let kind = entry.header().entry_type();
        let what = match kind {
            // (an old tar has no other mark for a folder)
            k if k.is_dir() || (k.is_file() && name.ends_with('/')) => Some(What::Folder),
            k if k.is_file() || k.is_contiguous() || k.is_gnu_sparse() => Some(What::File),
            k if k.is_symlink() || k.is_hard_link() => Some(What::Link),
            // devices, and headers the tar crate keeps to itself
            _ => None,
        };
        let stored = match kind.is_gnu_sparse() {
            true => entry.header().entry_size()?,
            false => entry.size(),
        };
        let end = entry.raw_file_position().saturating_add(stored);
        if len.is_some_and(|len| end > len) {
            return Err(ArchiveError::Damaged(Some(name)));
        }
        if let Some(what) = what {
            // (a date before 1970, or with more than seconds, is in a header before the entry's)
            let modified = entry.pax_extensions()?.and_then(|mut all| {
                let date = all.find_map(|e| e.ok().filter(|e| e.key_bytes() == b"mtime"))?;
                pax_date(date.value().ok()?)
            });
            let found = Found {
                size: match what {
                    What::File => entry.size(),
                    _ => 0,
                },
                what,
                packed: 0,
                modified: modified.or_else(|| tar_mtime(entry.header().mtime().ok()?)),
                encrypted: false,
                // (that of a compressed one is its stream's: `scan` says)
                checked: false,
                name,
            };
            if each(i, &found, &mut entry)? == Then::Stop {
                return Ok(Then::Stop);
            }
            i += 1;
        }
        if len.is_none() {
            drain(&mut entry, go_on)?;
        }
    }
}

pub(crate) fn list_tar(
    kind: Kind,
    path: &Path,
    go_on: &dyn Fn() -> Result<()>,
    each: &mut dyn FnMut(Found) -> Result<()>,
) -> Result<End> {
    tar_members(kind, path, &Arc::default(), go_on, &mut |_, found, _| {
        each(found.clone())?;
        Ok(Then::GoOn)
    })
}

fn tar<T: Taker>(kind: Kind, path: &Path, read: &Arc<AtomicU64>, t: &mut T) -> Result<()> {
    let t = std::cell::RefCell::new(t);
    let go_on = || t.borrow().ask();
    tar_members(kind, path, read, &go_on, &mut |i, found, r| {
        let mut t = t.borrow_mut();
        if t.begin(i, Some(found))? {
            pour(&mut **t, i, &found.name, r)?;
        }
        Ok(match t.finished() {
            true => Then::Stop,
            false => Then::GoOn,
        })
    })
    .map(|_| ())
}
