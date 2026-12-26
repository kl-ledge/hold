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
//! # Reading
//! [`Table`] is what an archive holds; [`extract`], [`clashes`], [`read_member`] and [`check`] work
//! with it. A decoder that panics on a crafted file is a [`Damaged`](ArchiveError::Damaged)
//! archive, on whichever thread it was.
//!
//! # Extraction policy
//! * A name that is absolute, on a drive or a share, that has a `..` or that goes through a link of
//!   the archive does not show in the table; when it is part of what is extracted, nothing is
//!   written at all.
//! * Characters Windows does not allow in a name (`< > : " | ? *`, control characters, a dot or a
//!   space at the end) are written as `_`, device names as `CON_`.
//! * **Nothing is written over**: a file whose name is taken becomes `name (2).ext`, unless
//!   [`Extract::taken`] says otherwise; one that is replaced is handed to [`Watcher::replacing`]
//!   first. Folders merge. A link or a file in the way of a folder is left alone: the folder is
//!   `name (2)`.
//! * Links of the archive are skipped and counted ([`Stats::skipped_links`]).
//! * Files take the date of their member, also as their created date, which Windows would
//!   otherwise set to the moment of the extraction. Folders do not.
//!
//! Errors are [`ArchiveError`]s, their French texts in [`messages`]. The Win32 calls are
//! `hold-win`'s (`archive_sys`).
//!
//! Left out of rustyfiles' crate: converting an archive, and creating RAR through WinRAR.

#![warn(missing_docs)]

mod check;
mod disk;
mod drive;
mod edit;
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
mod read;
mod sevenz;
mod sniff;
mod table;
#[cfg(test)]
mod tests;
mod timeconv;
mod volume;
mod zipend;
mod zipwrite;

pub use check::{Checked, check, check_table};
pub use edit::{EditStats, add, create_dir, delete, is_editable, rename, rewrite_process};
pub use error::{ArchiveError, Result};
pub use extract::{Extract, LINKS_NAMED, Stats, clashes, extract};
pub use format::{formats, is_numbered_tar_name, is_supported};
pub use fs::again_while_in_use;
pub use list::{check_password, check_password_until, needs_password};
pub use names_on_disk::{folder_name, named_dir};
pub use pack::create_hidden;
pub use pack::{DICT_MAX, DICT_MIN, compress, compress_with};
pub use read::read_member;
pub use sniff::{opens_on_enter, sniff};
pub use table::Table;
pub use volume::volume_set;

use std::path::{Path, PathBuf};

/// An archive's password. No text ever shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Keeps `password`.
    pub fn new(password: impl Into<String>) -> Secret {
        Secret(password.into())
    }

    /// The password to give a decoder: an empty one is none.
    pub(crate) fn given(secret: Option<&Secret>) -> Option<&str> {
        secret.map(|s| s.0.as_str()).filter(|p| !p.is_empty())
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// Follows an extraction or a test, and holds it back.
///
/// `check` and `finished` are called on every thread at work; the others on the caller's own, one
/// at a time.
pub trait Watcher: Sync {
    /// Called before each piece of work (at most a few hundred kilobytes): blocks for as long as
    /// the operation is paused, and gives an error to stop it.
    fn check(&self) -> Result<()>;
    /// How far it is, several times a second. Only the proportion has a meaning: bytes of the
    /// files, or for a tar and a single compressed file bytes of the archive.
    fn progress(&self, done: u64, total: u64);
    /// Moves away `old`, whose place a finished file is about to take. On an error `old` stays,
    /// the new file is removed, and is one of [`Stats::failed`]. Never called for a file this
    /// extraction wrote. Should the new file not get the place once `old` is gone, it is kept under
    /// another name, told to [`wrote`](Self::wrote), and is one of [`Stats::failed`] too.
    fn replacing(&self, old: &Path) -> std::io::Result<()>;
    /// The file `at` is whole, dated and closed, and has not its name yet: it is hidden beside it.
    /// Here it is given what it must have before anyone can open it.
    fn finished(&self, _at: &Path) {}
    /// The folder `dir` was made, whichever its depth, before anything is in it. It goes again if
    /// nothing comes to stay in it.
    fn made(&self, _dir: &Path) {}
    /// A file has its name, or a folder is made: only the highest of the new folders is told, before
    /// what is in it, once there is something that stays in it. Also called for what was done
    /// before a cancel or an error. `was`: what [`finished`](Self::finished) called the file; for a
    /// folder, `path` itself.
    fn wrote(&self, path: &Path, was: &Path);
}

/// A member that could not be read or written, the others having been.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Its path in the archive.
    pub name: String,
    /// Why, for a person.
    pub message: String,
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
    /// The file that is there: the key of its answer in [`Extract::taken`].
    pub there: PathBuf,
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

/// A file or a folder of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its path in the archive, `/` separated. Its characters are those stored, also the ones
    /// Windows does not allow.
    pub path: String,
    /// Uncompressed size (0 for a folder, and for a compressed file too big to be measured).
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

/// How far a compression is, in bytes of the files.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// What is done, in the unit above.
    pub done_bytes: u64,
    /// What there is to do.
    pub total_bytes: u64,
    /// The file being packed, by its name in the archive.
    pub current: String,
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
    /// Links and junctions left out: they are not followed.
    pub skipped_links: u64,
    /// The names of the first of them, as they would be in the archive, [`LINKS_NAMED`] at most.
    pub links_named: Vec<String>,
    /// Files and folders that could not be read, by their name in the archive, which has not them.
    pub failed: Vec<Failure>,
    /// The folders that were made for it, the highest first.
    pub folders: Vec<PathBuf>,
}
