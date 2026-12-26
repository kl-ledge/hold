//! Where a folder is: on the disk, inside an archive, or the results of a search. A path inside
//! an archive is an ordinary text (`E:\a.zip\photos`); the listing says which it is
//! ([`Core::on_place`](crate::state::Core::on_place)). Nothing here reads an archive: that is
//! `hold-archive`'s, which this crate does not know. A search's results have a path of their
//! own, which no folder can have ([`results_path`]).

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::path;
use crate::search::Advanced;

/// Where the folder a tab shows is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Place {
    /// On the disk.
    #[default]
    Disk,
    /// Inside an archive.
    Archive(ArchivePlace),
    /// The results of an advanced search (Alt F7) or of Ctrl F's Shift Enter, kept in memory.
    Results(ResultsPlace),
}

/// The results of a search, as a tab shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultsPlace {
    /// Their number, in their path ([`results_path`]).
    pub id: u64,
    /// The tab's title: `Recherche : *.pdf`, `Recherche : tous les fichiers`.
    pub title: String,
    /// The search in words, in the path line: `*.pdf · contenu « facture » · dans D:\Projets`.
    pub line: String,
    /// The search, to run it again (Ctrl R) and to fill Alt F7's window.
    pub rule: Advanced,
}

/// The path of the results `id`: `<résultats 42>`. `<` and `>` are in no name of Windows, so no
/// folder has it; the listing service serves it from memory (`hold-engine`'s `ResultsDirs`).
pub fn results_path(id: u64) -> PathBuf {
    PathBuf::from(format!("<résultats {id}>"))
}

/// The number of the results whose path `path` is ([`results_path`]).
pub fn results_id(path: &Path) -> Option<u64> {
    path.to_str()?
        .strip_prefix("<résultats ")?
        .strip_suffix('>')?
        .parse()
        .ok()
}

/// A folder inside an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivePlace {
    /// The archive.
    pub file: PathBuf,
    /// The folder in it, `/` separated; `""` at its root.
    pub inner: String,
    /// The kind of archive as a person reads it: `zip`, `tar.gz`… Empty until it is read.
    pub kind: String,
    /// Hold can change it (lot 8): zip, 7z, tar and its compressed kinds, by the archive's name, as
    /// the engine tells (`hold_archive::is_editable`). False until it tells, and for results.
    pub editable: bool,
}

impl Place {
    /// The archive, for a folder inside one.
    pub fn archive(&self) -> Option<&ArchivePlace> {
        match self {
            Place::Archive(a) => Some(a),
            Place::Disk | Place::Results(_) => None,
        }
    }

    /// The results, for a tab that shows a search's.
    pub fn results(&self) -> Option<&ResultsPlace> {
        match self {
            Place::Results(r) => Some(r),
            Place::Disk | Place::Archive(_) => None,
        }
    }

    /// `path`'s place, when it is this place's archive or is in it.
    pub(crate) fn at(&self, path: &Path) -> Option<ArchivePlace> {
        let a = self.archive()?;
        let inner = path::below(&a.file, path)?;
        Some(ArchivePlace { inner, ..a.clone() })
    }
}

/// Why an archive could not be read. The texts are in [`crate::messages`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFault {
    /// It is encrypted, and no password was given.
    PasswordNeeded,
    /// The password given is not its own.
    PasswordWrong,
    /// It is damaged, incomplete, or no archive.
    Damaged,
    /// A format or a feature Hold does not read.
    Unsupported,
}

/// An archive's password, as typed. No text ever shows it, and it cannot be written: it goes from
/// the view to the engine, which alone keeps it.
#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct Password(String);

impl Password {
    /// The password `typed`.
    pub fn new(typed: impl Into<String>) -> Self {
        Self(typed.into())
    }

    /// Whether nothing was typed.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The password itself, for the reader of the archive.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// The extensions of the archives Enter opens like folders. `hold-archive` has the rule itself
/// (`opens_on_enter`): this one is its copy for the state, and a test of `hold-engine` holds
/// the two together.
const ENTERED: [&str; 14] = [
    "zip", "7z", "rar", "iso", "tar", "gz", "xz", "zst", "bz2", "tgz", "txz", "tzst", "tbz", "tbz2",
];

/// Whether Enter opens a file of this name as a folder. Not a document that happens to be an
/// archive (docx, jar, epub, cbz…), which its own program opens. Reads nothing.
pub fn opens_on_enter(name: &str) -> bool {
    let name = name.to_lowercase();
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    // a set cut in `.001`, `.002`…: by its first part
    if !stem.is_empty()
        && ext.len() >= 3
        && digits(ext)
        && let Ok(part) = ext.parse::<u32>()
    {
        return part == 1;
    }
    // `x.r00`, `x.r01`…: any part of an old RAR set
    let old_rar = ext
        .strip_prefix('r')
        .is_some_and(|d| d.len() >= 2 && digits(d));
    old_rar || (!stem.is_empty() && ENTERED.contains(&ext))
}

/// Whether the change of `changed` is one of the archive `archive`, both names of one folder:
/// it is that file, or another part of the same set (`x.7z.002`, `x.part2.rar`, `x.r00`).
pub(crate) fn same_archive(archive: &str, changed: &str) -> bool {
    set_of(archive) == set_of(changed)
}

/// What the parts of one archive have in common: its name without the part's number, and how
/// the set is numbered.
fn set_of(name: &str) -> (String, &'static str) {
    let name = name.to_lowercase();
    let digits = |s: &str, least: usize| s.len() >= least && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((stem, ext)) = name.rsplit_once('.') {
        if digits(ext, 3) {
            return (stem.to_string(), "001");
        }
        if let Some((base, part)) = stem.rsplit_once(".part")
            && ext == "rar"
            && digits(part, 1)
        {
            return (base.to_string(), "part1.rar");
        }
        if ext == "rar" || ext.strip_prefix('r').is_some_and(|d| digits(d, 2)) {
            return (stem.to_string(), "rar");
        }
    }
    (name, "")
}
