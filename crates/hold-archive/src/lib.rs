// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Archives: what they hold, extracting them, creating them. Every function blocks (disk and
//! CPU): call it from a worker thread. Paths are absolute.
//!
//! | Format | List / extract | Create | Password |
//! |---|---|---|---|
//! | zip (and jar, apk, nupkg, vsix, cbz) | yes | yes (deflate / store) | read ZipCrypto + AES; write AES-256 |
//! | 7z | yes | yes (LZMA2 / copy) | read + write AES-256 (+ header encryption) |
//! | tar, tar.gz / tgz, tar.zst / tzst, tar.xz / txz, tar.bz2 / tbz2 | yes | tar, tar.gz, tar.zst | no |
//! | gz, xz, zst, bz2 (single file) | yes | no | no |
//! | rar 1.5 - 5 (incl. `.partN.rar`, `.r00` sets) | yes | no | read (RAR 3 - 5) |
//! | iso (ISO 9660 + Rock Ridge + Joliet, UDF 1.02 - 2.01) | yes | no | no |
//!
//! Split volumes (`name.7z.001`, `name.zip.001`, `name.tar.zst.001`, `name.001`, `name.iso.001`)
//! are read through one chained reader; give the first part (`.001`). The inner format comes from
//! the name before `.001` or from the magic bytes (zip / 7z). See [`volume_set`]. RAR sets are
//! followed by rarchive from any part's path.
//!
//! Known gaps:
//! * RAR 1.3 / 1.4, the RAR 1.5 / 2.0 encryption, a set with a part missing and RAR 7
//!   dictionaries over 4 GB are refused (nothing is written); RAR split as `x.rar.001` is not
//!   supported.
//! * UDF 2.50+ (metadata / virtual partitions: Blu-ray, rewritable media) and multi-session ISOs.
//! * Spanned zips in the `.z01` style (only 7-Zip style `.001` splits).
//!
//! # Extraction policy
//! * Entry names are validated before anything is written to disk (zip / 7z / rar / iso) or when
//!   reached (tar streams): absolute paths and `..` components abort the whole extraction with an error
//!   (zip-slip protection). Characters Windows does not allow in a name (`< > : " | ? *`, control
//!   characters, a trailing dot or space) are written as `_`, as Explorer and 7-Zip do, which also
//!   leaves no drive prefix (`C:`) or alternate data stream (`file:stream`) to be written.
//! * **Existing files are never overwritten** unless [`Options::taken`] says so: a colliding file is auto-renamed to
//!   `name (2).ext`, `name (3).ext`, ... Directories merge into existing directories.
//! * Symbolic / hard links inside archives are skipped (counted in [`ExtractStats::skipped`]).
//! * File times are restored from the entry time. Directory times are not. The created time
//!   takes the entry time too since a plain archive entry carries no true created time and
//!   Windows would otherwise stamp the extraction moment.
//!
//! Errors are [`ArchiveError`]s, their French texts in [`messages`]. The Win32 calls are
//! `hold-win`'s (`archive_sys`).
//!
//! Left out of rustyfiles' crate: editing an archive, converting one, and creating RAR through
//! WinRAR.

#![warn(missing_docs)]

mod error;
mod extract;
mod format;
mod fs;
mod iso;
mod list;
pub mod messages;
mod names;
mod names_on_disk;
mod own;
mod pack;
mod pardeflate;
mod parwrite;
mod place;
mod rar;
#[cfg(test)]
mod tests;
mod timeconv;
mod volume;
mod zipwrite;

pub use error::{ArchiveError, Result};
pub use extract::{extract, extract_with};
pub use format::{formats, is_numbered_tar_name, is_supported};
pub use list::{check_password, list, list_with, needs_password};
pub use names_on_disk::{named_dir, single_root, smart_dest, smart_extract_dir};
pub use pack::{DICT_MAX, DICT_MIN, compress, compress_with};
pub use place::{Ask, extract_asking, extract_smart_with};
pub use volume::volume_set;

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Options for reading ([`list_with`], [`extract_with`]).
#[derive(Clone, Default)]
pub struct Options {
    /// The archive's password.
    pub password: Option<String>,
    /// Extraction only: paths inside the archive to write (a folder brings everything under
    /// it); empty = everything. Zip, 7z and RAR skip the other members without decoding them
    /// where the format allows; other formats read past them.
    pub only: Vec<String>,
    /// Extraction only: the most bytes written in all. A member whose stream turns out bigger than its header said stops the
    /// extraction with an error, whatever the header claimed (a private security report: a small crafted archive selected for the
    /// preview could fill the temp folder). `None`: no limit (an extraction the user asked for, with its progress and its Cancel).
    pub max_bytes: Option<u64>,
    /// Extraction only: what becomes of files whose names the destination has already, by their path in it. A file that is not in
    /// here keeps both.
    pub taken: HashMap<PathBuf, Taken>,
}

/// What an extraction does with a file whose name the destination has already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// Both stay, the new one as `name (2).ext`.
    KeepBoth,
    /// Both stay, the new one under this name.
    As(String),
    /// The new one takes the place of the one there, once it is whole.
    Replace,
    /// The new one is not written.
    Skip,
}

/// A file of an archive whose name the destination has already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clash {
    /// Its path in the archive, `/` separated.
    pub name: String,
    /// Its size in the archive.
    pub size: u64,
    /// Unix milliseconds, 0 when unknown.
    pub modified_ms: i64,
    /// The file that is there.
    pub there: PathBuf,
}

/// Where [`extract_asking`] puts what it extracts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Into the folder given.
    Folder,
    /// Into a folder in it named after the archive.
    Named,
    /// Into one of the two, as [`smart_dest`] picks.
    Smart,
}

thread_local! {
    /// [`Options::max_bytes`] of the extraction running on this thread (the writers read it where the options do not reach).
    static MAX_BYTES: Cell<u64> = const { Cell::new(u64::MAX) };
}

/// The error an extraction stops with when it writes more than [`Options::max_bytes`].
fn too_big() -> ArchiveError {
    ArchiveError::TooBig
}

/// The `Options::only` matcher, with the answers of `Options::taken`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Only(Vec<String>, HashMap<PathBuf, Taken>);

impl Only {
    pub(crate) fn new(opts: &Options) -> Only {
        Only(
            opts.only
                .iter()
                .map(|s| only_norm(s))
                .filter(|s| !s.is_empty())
                .collect(),
            opts.taken.clone(),
        )
    }

    /// Where the file `rel` is written when `at` is its place, and whether it replaces the one there.
    pub(crate) fn settle(&self, rel: &Path, at: PathBuf) -> (PathBuf, bool) {
        let over = self.1.get(rel) == Some(&Taken::Replace);
        (place::renamed_as(self.1.get(rel), at), over)
    }

    pub(crate) fn wants(&self, rel: &Path) -> bool {
        if self.1.get(rel) == Some(&Taken::Skip) {
            return false;
        }
        if self.0.is_empty() {
            return true;
        }
        let p = only_norm(&rel.to_string_lossy());
        self.0.iter().any(|s| {
            p == *s
                || (p.len() > s.len() && p.starts_with(s.as_str()) && p.as_bytes()[s.len()] == b'/')
        })
    }
}

fn only_norm(s: &str) -> String {
    s.replace('\\', "/").trim_matches('/').to_lowercase()
}

impl Options {
    /// The password, `None` when absent or empty.
    fn pw(&self) -> Option<&str> {
        self.password.as_deref().filter(|p| !p.is_empty())
    }
}

/// Without the password, which goes into no log.
impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("only", &self.only)
            .field("max_bytes", &self.max_bytes)
            .field("taken", &self.taken)
            .finish()
    }
}

/// Options for creating archives ([`compress_with`]).
#[derive(Clone, Default)]
pub struct CompressOptions {
    /// Encrypts the archive: AES-256 for zip, AES-256 with header encryption for 7z.
    pub password: Option<String>,
    /// 7z only: the LZMA2 dictionary in bytes instead of the level's own (a bigger one finds
    /// repeats further apart and needs about 11 times its size in memory per thread).
    pub dict_size: Option<u64>,
    /// Writes the archive in parts of this many bytes (`name.zip.001`, `.002`, ..., as 7-Zip
    /// does); an archive that fits in one part stays one file.
    pub volume_size: Option<u64>,
}

/// Without the password, which goes into no log.
impl std::fmt::Debug for CompressOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompressOptions")
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("dict_size", &self.dict_size)
            .field("volume_size", &self.volume_size)
            .finish()
    }
}

/// One archive member as shown in the preview list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    /// Name inside the archive, `/` separated, as stored (not sanitized; a tar's leading `./` is dropped).
    pub path: String,
    /// Uncompressed size (0 for directories).
    pub size: u64,
    /// Compressed size when the format records it per entry (zip, 7z); 0 = unknown (tar family).
    pub packed: u64,
    /// Whether it is a folder.
    pub is_dir: bool,
    /// Unix milliseconds, 0 when unknown.
    pub modified_ms: i64,
    /// The member's content is encrypted (a password is needed to read it).
    pub encrypted: bool,
}

/// Progress report. For zip / 7z the unit is uncompressed bytes. For tar-family streams and
/// single-file gz / xz / zst the unit is *compressed* bytes consumed from the archive file
/// (the uncompressed total is not known without a full pass).
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// What is done, in the unit above.
    pub done_bytes: u64,
    /// What there is to do.
    pub total_bytes: u64,
    /// Entry currently being processed (archive-relative name).
    pub current: String,
}

/// What an extraction wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtractStats {
    /// Files.
    pub files: u64,
    /// Folders.
    pub dirs: u64,
    /// Bytes of the files.
    pub bytes: u64,
    /// Files that were auto-renamed because the name already existed.
    pub renamed: u64,
    /// Links / unsupported entry types that were skipped.
    pub skipped: u64,
}

/// The formats an archive is created in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// zip, Deflate or stored.
    Zip,
    /// 7z, LZMA2 or stored.
    SevenZ,
    /// tar compressed with zstd.
    TarZst,
    /// Plain tar: nothing is compressed.
    Tar,
    /// tar compressed with gzip.
    TarGz,
}

impl Format {
    /// Conventional file extension (without dot).
    pub fn extension(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::TarZst => "tar.zst",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
        }
    }

    /// Whether [`CompressOptions::password`] can be used with it.
    pub fn encrypts(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZ)
    }
}

/// What went into a new archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompressStats {
    /// Final archive path (may differ from the requested one if that name was taken).
    pub path: PathBuf,
    /// Files.
    pub files: u64,
    /// Folders.
    pub dirs: u64,
    /// Total uncompressed bytes added.
    pub bytes: u64,
    /// The archive's size, all its parts together.
    pub archive_bytes: u64,
}
