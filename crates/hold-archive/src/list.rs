// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! What an archive holds, and whether it needs a password.

use std::cell::Cell;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result};
use crate::format::{Kind, kind_of, split_name};
use crate::volume::{open_source, source_len};
use crate::{ArchiveEntry, Options, fs, iso, messages, names, own, rar, timeconv};

/// How much is read at once.
pub(crate) const CHUNK: usize = 256 * 1024;

/// The most bytes [`list_with`] decodes to tell the size of a single compressed file (`.xz`, `.bz2`, `.zst`): a small crafted file
/// can decode to terabytes, and listing it read all of them (a private security report). Bigger is shown with no size.
const LIST_DECODE_MAX: u64 = 1 << 30;

/// The most members a tar listing reads.
const LIST_TAR_MAX: usize = 2_000_000;

/// The kind of archive `path` is, or the refusal of what is none.
pub(crate) fn known_kind(path: &Path) -> Result<Kind> {
    kind_of(path).ok_or(ArchiveError::Unsupported(None))
}

struct Counting<R> {
    inner: R,
    n: Rc<Cell<u64>>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let k = self.inner.read(buf)?;
        self.n.set(self.n.get() + k as u64);
        Ok(k)
    }
}

/// Opens the (decompressed) byte stream of a tar / single-file archive.
pub(crate) fn open_stream(
    kind: Kind,
    path: &Path,
    counter: Rc<Cell<u64>>,
) -> Result<Box<dyn Read>> {
    let f = open_source(path).at(path)?;
    let raw = BufReader::with_capacity(
        CHUNK,
        Counting {
            inner: f,
            n: counter,
        },
    );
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
            lzma_rust2::XzReader::new(raw, true),
        )),
        Kind::TarBz2 | Kind::Bz2 => Box::new(BufReader::with_capacity(
            CHUNK,
            bzip2::read::MultiBzDecoder::new(raw),
        )),
        Kind::Zip | Kind::SevenZ | Kind::Rar | Kind::Iso => unreachable!("not a stream format"),
    })
}

pub(crate) fn is_tar(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Tar | Kind::TarGz | Kind::TarZst | Kind::TarXz | Kind::TarBz2
    )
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

pub(crate) fn sz_password(opts: &Options) -> sevenz_rust2::Password {
    match opts.pw() {
        Some(p) => sevenz_rust2::Password::new(p),
        None => sevenz_rust2::Password::empty(),
    }
}

/// Reads the 7z header. Header-encrypted archives need the password already here.
pub(crate) fn open_7z_archive(path: &Path, opts: &Options) -> Result<sevenz_rust2::Archive> {
    let mut src = BufReader::new(open_source(path).at(path)?);
    sevenz_rust2::Archive::read(&mut src, &sz_password(opts)).map_err(|e| map_7z_pw(e, opts))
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
pub(crate) fn map_7z_pw(e: sevenz_rust2::Error, opts: &Options) -> ArchiveError {
    use sevenz_rust2::Error as E;
    match e {
        E::PasswordRequired => ArchiveError::PasswordNeeded,
        E::MaybeBadPassword(_) => {
            if opts.pw().is_some() {
                ArchiveError::PasswordWrong
            } else {
                ArchiveError::PasswordNeeded
            }
        }
        // A wrong password on header-encrypted archives shows up as garbage in the header.
        E::NextHeaderCrcMismatch | E::ChecksumVerificationFailed if opts.pw().is_some() => {
            ArchiveError::PasswordWrong
        }
        e => e.into(),
    }
}

// ---------------------------------------------------------------- list

/// Lists the archive contents for a preview. zip / 7z read only the central directory; tar
/// streams must be decompressed end to end (can be slow for huge archives).
pub fn list(path: &Path) -> Result<Vec<ArchiveEntry>> {
    list_with(path, &Options::default())
}

/// [`list`] with options (password). Zip names are never encrypted, so a zip lists without a
/// password; a 7z with encrypted headers fails with a password error when none / a wrong one is given.
pub fn list_with(path: &Path, opts: &Options) -> Result<Vec<ArchiveEntry>> {
    list_stored(path, opts).map(without_dot_root)
}

/// Drops the leading "./" of member names, and the bare "./" root entry. Windows' `tar -a -cf x.zip .` writes a zip whose every
/// name begins with "./", as tar does: the tar listing dropped it, the zip and 7z listings did not, so such a zip opened as a
/// lone folder named "." (extraction and editing already skip "." in a name).
fn without_dot_root(entries: Vec<ArchiveEntry>) -> Vec<ArchiveEntry> {
    entries
        .into_iter()
        .filter_map(|mut e| {
            let mut name = e.path.as_str();
            while let Some(rest) = name.strip_prefix("./").or_else(|| name.strip_prefix(".\\")) {
                name = rest;
            }
            if name.is_empty() || name == "." {
                return None;
            }
            if name.len() != e.path.len() {
                e.path = name.to_string();
            }
            Some(e)
        })
        .collect()
}

/// [`list_with`] with the names as the archive stores them.
fn list_stored(path: &Path, opts: &Options) -> Result<Vec<ArchiveEntry>> {
    let kind = known_kind(path)?;
    // opened once: each open reads the archive's whole directory
    let opened = match kind {
        Kind::Zip => own::zip_listing(path),
        Kind::SevenZ => own::sz_listing(path, opts)?,
        _ => None,
    };
    if let Some(entries) = opened {
        return Ok(entries);
    }
    match kind {
        Kind::Zip => {
            let mut za = zip::ZipArchive::new(BufReader::new(open_source(path).at(path)?))?;
            let mut out = Vec::with_capacity(za.len());
            for i in 0..za.len() {
                let f = za.by_index_raw(i)?;
                out.push(ArchiveEntry {
                    path: f
                        .name()
                        .map(|n| names::entry_name(f.name_raw(), n).into_owned())
                        .unwrap_or_default(),
                    size: f.size(),
                    packed: f.compressed_size(),
                    is_dir: f.is_dir(),
                    modified_ms: zip_mtime(f.last_modified()).map_or(0, mtime_ms),
                    encrypted: f.encrypted(),
                });
            }
            Ok(out)
        }
        Kind::SevenZ => {
            let ar = open_7z_archive(path, opts)?;
            Ok(ar
                .files
                .iter()
                .filter(|e| !e.is_anti_item)
                .map(|e| ArchiveEntry {
                    path: e.name.clone(),
                    size: if e.is_directory { 0 } else { e.size },
                    packed: e.compressed_size,
                    is_dir: e.is_directory,
                    modified_ms: nt_mtime(e).map_or(0, mtime_ms),
                    encrypted: false,
                })
                .collect())
        }
        Kind::Rar => rar::list(path, opts),
        Kind::Iso => iso::list(path, opts),
        k if is_tar(k) => {
            let mut out = Vec::new();
            let counter = Rc::new(Cell::new(0));
            let stream = open_stream(k, path, counter)?;
            let mut ar = tar::Archive::new(stream);
            for e in ar.entries()? {
                let e = e?;
                if out.len() >= LIST_TAR_MAX {
                    return Err(ArchiveError::TooBig);
                }
                let h = e.header();
                let t = h.entry_type();
                if !(t.is_file() || t.is_dir() || t.is_contiguous()) {
                    continue;
                }
                // `tar -cf a.tar ./a.log` stores "./a.log" (and a bare "./" root entry): without the "./" the view
                // would show a folder named "." instead of the file
                let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
                let name = name.trim_start_matches("./");
                if name.is_empty() || name == "." {
                    continue;
                }
                out.push(ArchiveEntry {
                    path: name.to_string(),
                    size: if t.is_dir() { 0 } else { h.size().unwrap_or(0) },
                    packed: 0,
                    is_dir: t.is_dir(),
                    modified_ms: h.mtime().ok().and_then(tar_mtime).map_or(0, mtime_ms),
                    encrypted: false,
                });
            }
            Ok(out)
        }
        k => {
            // Single compressed file.
            let meta = fs::metadata(path).at(path)?;
            let packed = source_len(path).at(path)?;
            let size = match k {
                Kind::Gz => gzip_isize(path).unwrap_or(0),
                _ => {
                    let s = open_stream(k, path, Rc::new(Cell::new(0)))?;
                    let n = io::copy(&mut s.take(LIST_DECODE_MAX + 1), &mut io::sink())?;
                    if n > LIST_DECODE_MAX { 0 } else { n }
                }
            };
            Ok(vec![ArchiveEntry {
                path: single_name(path),
                size,
                packed,
                is_dir: false,
                modified_ms: meta.modified().map_or(0, mtime_ms),
                encrypted: false,
            }])
        }
    }
}

/// Cheap probe: does reading this archive's content need a password? Zip: any encrypted entry
/// (central directory only); 7z: encrypted header or an AES coder. Other formats: `false`.
pub fn needs_password(path: &Path) -> Result<bool> {
    let kind = known_kind(path)?;
    match kind {
        Kind::Zip => {
            if let Some(needed) = own::zip_needs_password(path) {
                return Ok(needed);
            }
            let mut za = zip::ZipArchive::new(BufReader::new(open_source(path).at(path)?))?;
            for i in 0..za.len() {
                if za.by_index_raw(i)?.encrypted() {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Kind::SevenZ => match own::sz_needs_password(path) {
            Some(needed) => Ok(needed),
            None => match open_7z_archive(path, &Options::default()) {
                Ok(ar) => Ok(sz_is_encrypted(&ar)),
                Err(ArchiveError::PasswordNeeded | ArchiveError::PasswordWrong) => Ok(true),
                Err(e) => Err(e),
            },
        },
        Kind::Rar => rar::needs_password(path),
        _ => Ok(false),
    }
}

/// Checks a password before anything is extracted: [`ArchiveError::PasswordWrong`] when it does
/// not open the archive. ZIP names are never encrypted, so a listing alone can't tell; this
/// decrypts the start of the first protected entry instead (AES has a verifier, ZipCrypto a
/// check byte — the rare false positive surfaces later as a CRC error mapped to `Wrong`).
pub fn check_password(path: &Path, opts: &Options) -> Result<()> {
    let kind = known_kind(path)?;
    match kind {
        Kind::Zip => {
            if let Some(checked) = own::check_zip_password(path, opts) {
                return checked;
            }
            let Some(pw) = opts.password.as_deref() else {
                return Err(ArchiveError::PasswordNeeded);
            };
            let mut za = zip::ZipArchive::new(BufReader::new(open_source(path).at(path)?))?;
            for i in 0..za.len() {
                if !za.by_index_raw(i)?.encrypted() {
                    continue;
                }
                let mut f = match za.by_index_decrypt(i, pw.as_bytes()) {
                    Ok(f) => f,
                    Err(zip::result::ZipError::InvalidPassword) => {
                        return Err(ArchiveError::PasswordWrong);
                    }
                    Err(e) => return Err(e.into()),
                };
                let mut buf = [0u8; 4096];
                return match f.read(&mut buf) {
                    Ok(_) => Ok(()),
                    Err(_) => Err(ArchiveError::PasswordWrong),
                };
            }
            Ok(())
        }
        Kind::Rar => rar::check_password(path, opts),
        Kind::SevenZ => match own::check_7z_password(path, opts)? {
            Some(checked) => checked,
            None => list_with(path, opts).map(|_| ()),
        },
        _ => list_with(path, opts).map(|_| ()),
    }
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
    if stem.is_empty() {
        messages::UNNAMED_FILE.to_string()
    } else {
        stem.to_string()
    }
}
