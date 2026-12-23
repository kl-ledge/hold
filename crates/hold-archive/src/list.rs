// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! What an archive holds, and whether it needs a password.

use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result, guarded};
use crate::format::{Kind, known_kind, split_name};
use crate::volume::{ReadSeek, open_source, source_len};
use crate::{
    Secret, drive, fs, iso, messages, names, names_on_disk, own, rar, sevenz, timeconv, zipend,
};

/// How much is read at once.
pub(crate) const CHUNK: usize = 256 * 1024;

/// The most bytes decoded to tell the size of a single compressed file (`.xz`, `.bz2`, `.zst`): a small crafted file can decode to
/// terabytes (a private security report). Bigger is shown with no size.
const LIST_DECODE_MAX: u64 = 1 << 30;

/// The most memory an xz file may ask for its dictionary, in KiB (`xz -9` asks for 64 MB, the format allows 4 GB).
const XZ_MEMORY_KB: u32 = 1 << 20;

/// What a member is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    File,
    Folder,
    /// Symbolic, hard, or a junction: never followed, never made.
    Link,
}

/// A member as its archive describes it.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    /// As stored: not checked in any way.
    pub name: String,
    pub what: What,
    pub size: u64,
    /// 0 when the format does not say.
    pub packed: u64,
    pub modified: Option<SystemTime>,
    pub encrypted: bool,
    /// Whether its content has a checksum, its own or that of the whole archive.
    pub checked: bool,
}

/// What the end of an archive says of what was read before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// All of it was read.
    Whole,
    /// Nothing: files may be missing, and it cannot be known.
    Unknown,
    /// Something is missing or was not read, in the words a person reads.
    Wrong(&'static str),
}

/// Counts the bytes read, or for a file read here and there, where the reading is.
struct Counting<R> {
    inner: R,
    n: Arc<AtomicU64>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let k = self.inner.read(buf)?;
        self.n.fetch_add(k as u64, Ordering::Relaxed);
        Ok(k)
    }
}

impl<R: Seek> Seek for Counting<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = self.inner.seek(to)?;
        self.n.store(at, Ordering::Relaxed);
        Ok(at)
    }
}

/// The archive's own bytes; `counter` follows the reading.
pub(crate) fn open_counted(path: &Path, counter: Arc<AtomicU64>) -> Result<impl ReadSeek + use<>> {
    Ok(Counting {
        inner: open_source(path).at(path)?,
        n: counter,
    })
}

/// Opens the (decompressed) byte stream of a tar / single-file archive.
pub(crate) fn open_stream(
    kind: Kind,
    path: &Path,
    counter: Arc<AtomicU64>,
) -> Result<Box<dyn Read>> {
    let raw = BufReader::with_capacity(CHUNK, open_counted(path, counter)?);
    Ok(match kind {
        Kind::Tar => Box::new(raw),
        Kind::TarGz | Kind::Gz => Box::new(BufReader::with_capacity(
            CHUNK,
            flate2::read::MultiGzDecoder::new(raw),
        )),
        Kind::TarZst | Kind::Zst => Box::new(BufReader::with_capacity(
            CHUNK,
            zstd::Decoder::with_buffer(raw)?,
        )),
        Kind::TarXz | Kind::Xz => Box::new(BufReader::with_capacity(
            CHUNK,
            lzma_rust2::XzReader::new_mem_limit(raw, true, XZ_MEMORY_KB),
        )),
        Kind::TarBz2 | Kind::Bz2 => Box::new(BufReader::with_capacity(
            CHUNK,
            bzip2::read::MultiBzDecoder::new(raw),
        )),
        Kind::Zip | Kind::SevenZ | Kind::Rar | Kind::Iso => unreachable!("not a stream format"),
    })
}

pub(crate) fn mtime_ms(t: SystemTime) -> i64 {
    timeconv::unix_ms(t)
}

pub(crate) fn zip_mtime(dt: Option<zip::DateTime>) -> Option<SystemTime> {
    let d = dt?;
    timeconv::dos_local_to_systemtime(
        d.year(),
        d.month(),
        d.day(),
        d.hour(),
        d.minute(),
        d.second(),
    )
}

pub(crate) fn nt_mtime(e: &sevenz_rust2::ArchiveEntry) -> Option<SystemTime> {
    if !e.has_last_modified_date {
        return None;
    }
    let ticks: u64 = e.last_modified_date.into();
    (ticks > 0)
        .then(|| timeconv::from_filetime(ticks))
        .flatten()
}

pub(crate) fn tar_mtime(secs: u64) -> Option<SystemTime> {
    let secs = i64::try_from(secs).ok().filter(|&s| s > 0)?;
    timeconv::from_unix(secs)
}

pub(crate) fn sz_password(password: Option<&Secret>) -> sevenz_rust2::Password {
    match Secret::given(password) {
        Some(p) => sevenz_rust2::Password::new(p),
        None => sevenz_rust2::Password::empty(),
    }
}

/// Reads the 7z header, once what it asks of memory is known to be reasonable. Header-encrypted
/// archives need the password already here.
pub(crate) fn open_7z_archive(
    path: &Path,
    password: Option<&Secret>,
) -> Result<sevenz_rust2::Archive> {
    let mut src = BufReader::new(open_source(path).at(path)?);
    if !sevenz::header_is_sane(&mut src, password)? {
        // (the crate takes an archive of nothing for a broken one)
        return Ok(sevenz_rust2::Archive::default());
    }
    src.rewind()?;
    let given = Secret::given(password).is_some();
    let ar = sevenz_rust2::Archive::read(&mut src, &sz_password(password))
        .map_err(|e| map_7z_pw(e, given))?;
    Ok(ar)
}

/// Whether any block of the archive uses AES (content encrypted).
pub(crate) fn sz_is_encrypted(ar: &sevenz_rust2::Archive) -> bool {
    ar.blocks.iter().any(|b| {
        b.coders
            .iter()
            .any(|c| c.encoder_method_id() == sevenz_rust2::EncoderMethod::ID_AES256_SHA256)
    })
}

/// Maps a 7z error; password-related failures become [`ArchiveError`]'s two.
pub(crate) fn map_7z_pw(e: sevenz_rust2::Error, given: bool) -> ArchiveError {
    use sevenz_rust2::Error as E;
    match e {
        E::PasswordRequired => ArchiveError::PasswordNeeded,
        E::MaybeBadPassword(_) => {
            if given {
                ArchiveError::PasswordWrong
            } else {
                ArchiveError::PasswordNeeded
            }
        }
        // A wrong password on header-encrypted archives shows up as garbage in the header.
        E::NextHeaderCrcMismatch | E::ChecksumVerificationFailed if given => {
            ArchiveError::PasswordWrong
        }
        e => e.into(),
    }
}

/// Gives every member of an archive to `each`, in the order all the readers count them; and what its
/// end says.
/// `cancelled` is asked on this thread, between members or pieces of them.
pub(crate) fn scan(
    kind: Kind,
    path: &Path,
    password: Option<&Secret>,
    cancelled: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Found) -> Result<()>,
) -> Result<End> {
    let go_on = || match cancelled() {
        true => Err(ArchiveError::Cancelled),
        false => Ok(()),
    };
    go_on()?;
    let mut n = 0u32;
    let mut each = |found: Found| {
        if n.is_multiple_of(256) {
            go_on()?;
        }
        n = n.wrapping_add(1);
        each(found)
    };
    if let Some((a, _)) = own::open(path, kind, password)? {
        a.entries()
            .iter()
            .try_for_each(|e| each(own::found(kind, e)))?;
        return match kind {
            Kind::Rar => rar::end(path, &go_on),
            _ => Ok(End::Whole),
        };
    }
    match kind {
        Kind::Zip => {
            let mut za = open_zip(path)?;
            (0..za.len()).try_for_each(|i| each(zip_found(&za.by_index_raw(i)?)?))
        }
        Kind::SevenZ => {
            let ar = open_7z_archive(path, password)?;
            let encrypted = sz_is_encrypted(&ar);
            sevenz::order(&ar)
                .into_iter()
                .try_for_each(|i| each(sevenz::found(&ar.files[i], encrypted)))
        }
        Kind::Iso => iso::list(path, &go_on, &mut each),
        k if k.is_tar() => {
            let checked = has_checksum(k, path)?;
            return drive::list_tar(k, path, &go_on, &mut |found| {
                each(Found { checked, ..found })
            });
        }
        k => {
            // Single compressed file. (its first byte tells whether it is one at all)
            let mut stream = open_stream(k, path, Arc::default())?;
            let mut buf = vec![0; CHUNK];
            let mut size = stream.read(&mut buf)? as u64;
            if k == Kind::Gz {
                size = gzip_isize(path).unwrap_or(0);
            } else {
                while size <= LIST_DECODE_MAX {
                    go_on()?;
                    match stream.read(&mut buf)? {
                        0 => break,
                        n => size += n as u64,
                    }
                }
                if size > LIST_DECODE_MAX {
                    size = 0;
                }
            }
            each(Found {
                size,
                packed: source_len(path).at(path)?,
                checked: has_checksum(k, path)?,
                ..single_found(path)?
            })
        }
    }?;
    Ok(End::Whole)
}

/// Whether the stream of a tar or of a single compressed file has a checksum of what it holds.
fn has_checksum(kind: Kind, path: &Path) -> Result<bool> {
    let mut src = BufReader::new(open_source(path).at(path)?);
    Ok(match kind {
        Kind::TarGz | Kind::Gz | Kind::TarBz2 | Kind::Bz2 => true,
        // (the kind of its checks is in the second byte of its flags)
        Kind::TarXz | Kind::Xz => {
            let mut head = [0; 8];
            src.read_exact(&mut head).is_ok() && head[7] & 15 != 0
        }
        Kind::TarZst | Kind::Zst => zstd_has_checksums(&mut src).unwrap_or(false),
        _ => false,
    })
}

/// Whether every frame of a zstd file has a checksum. Its blocks are passed over by their lengths.
fn zstd_has_checksums<R: Read + Seek>(src: &mut BufReader<R>) -> io::Result<bool> {
    fn bytes<const N: usize>(src: &mut impl Read) -> io::Result<[u8; N]> {
        let mut b = [0; N];
        src.read_exact(&mut b).map(|()| b)
    }
    let mut frames = 0;
    while !src.fill_buf()?.is_empty() {
        let magic = u32::from_le_bytes(bytes(src)?);
        if magic & 0xFFFF_FFF0 == 0x184D_2A50 {
            let len = u32::from_le_bytes(bytes(src)?);
            src.seek_relative(len.into())?;
            continue;
        }
        let [about] = bytes(src)?;
        if magic != 0xFD2F_B528 || about & 4 == 0 {
            return Ok(false);
        }
        let single = about & 0x20 != 0;
        let size = match about >> 6 {
            0 => i64::from(single),
            n => 1 << n,
        };
        let dictionary = [0, 1, 2, 4][usize::from(about & 3)];
        src.seek_relative(i64::from(!single) + dictionary + size)?;
        loop {
            let [a, b, c] = bytes(src)?;
            let block = u32::from_le_bytes([a, b, c, 0]);
            // (one byte, repeated)
            let len = if block >> 1 & 3 == 1 { 1 } else { block >> 3 };
            src.seek_relative(len.into())?;
            if block & 1 != 0 {
                break;
            }
        }
        src.seek_relative(4)?;
        frames += 1;
    }
    Ok(frames > 0)
}

/// The only file of a compressed one, its size not known.
pub(crate) fn single_found(path: &Path) -> Result<Found> {
    Ok(Found {
        name: single_name(path),
        what: What::File,
        size: 0,
        packed: 0,
        modified: fs::metadata(path).at(path)?.modified().ok(),
        encrypted: false,
        checked: false,
    })
}

pub(crate) type Zip = zip::ZipArchive<BufReader<Box<dyn ReadSeek>>>;

pub(crate) fn open_zip(path: &Path) -> Result<Zip> {
    let src = BufReader::new(open_source(path).at(path)?);
    let za = zip::ZipArchive::new(src)?;
    zipend::found_at(path, za.central_directory_start())?;
    Ok(za)
}

pub(crate) fn zip_found<R: Read>(f: &zip::read::ZipFile<R>) -> Result<Found> {
    Ok(Found {
        name: names::entry_name(f.name_raw(), f.name()?).into_owned(),
        what: match () {
            () if f.is_symlink() => What::Link,
            () if f.is_dir() => What::Folder,
            () => What::File,
        },
        size: f.size(),
        packed: f.compressed_size(),
        modified: zip_mtime(f.last_modified()),
        encrypted: f.encrypted(),
        checked: true,
    })
}

/// Cheap probe: does reading this archive's content need a password? Zip: any encrypted entry
/// (central directory only); 7z: encrypted header or an AES coder. Other formats: `false`.
pub fn needs_password(path: &Path) -> Result<bool> {
    guarded(|| {
        let kind = known_kind(path)?;
        let mut encrypted = false;
        if !matches!(kind, Kind::Zip | Kind::SevenZ | Kind::Rar) {
            return Ok(false);
        }
        let read = scan(kind, path, None, &|| false, &mut |found| {
            encrypted |= found.encrypted;
            Ok(())
        });
        match read {
            Ok(_) => Ok(encrypted),
            Err(ArchiveError::PasswordNeeded | ArchiveError::PasswordWrong) => Ok(true),
            Err(e) => Err(e),
        }
    })
}

/// Checks a password before anything is extracted: [`ArchiveError::PasswordWrong`] when it does
/// not open the archive. ZIP names are never encrypted, so a table alone can't tell; this
/// decrypts the start of the first protected entry instead (AES has a verifier, ZipCrypto a
/// check byte: 1 wrong password in 256 passes it, and shows when the files are read).
pub fn check_password(path: &Path, password: &Secret) -> Result<()> {
    check_password_until(path, password, &|| false)
}

/// [`check_password`], given up with [`ArchiveError::Cancelled`] once `cancelled` says so. It is
/// asked on this thread, between two members or two pieces of one; not while rarchive tries a
/// password on a member (a RAR of the old format, and most 7z), which nothing stops.
pub fn check_password_until(
    path: &Path,
    password: &Secret,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let go_on = || match cancelled() {
        true => Err(ArchiveError::Cancelled),
        false => Ok(()),
    };
    guarded(|| {
        go_on()?;
        let kind = known_kind(path)?;
        if matches!(kind, Kind::Zip | Kind::SevenZ | Kind::Rar) {
            let source = drive::Source::open(path, kind, Some(password), &go_on)?;
            go_on()?;
            source.verify(path, Some(password), &go_on)?;
        }
        go_on()
    })
}

fn gzip_isize(path: &Path) -> Option<u64> {
    let mut f = open_source(path).ok()?;
    f.seek(SeekFrom::End(-4)).ok()?;
    let mut b = [0u8; 4];
    f.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b) as u64)
}

pub(crate) fn single_name(path: &Path) -> String {
    let n = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, _) = split_name(&n);
    if names_on_disk::parts(stem).is_none_or(|p| p.is_empty()) {
        messages::UNNAMED_FILE.to_string()
    } else {
        stem.to_string()
    }
}
