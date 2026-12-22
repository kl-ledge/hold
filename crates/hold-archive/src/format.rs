// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Which format a file is, by its name and, where a name does not tell, its first bytes.

use std::io::Read;
use std::path::Path;

use crate::error::{ArchiveError, Result};
use crate::{fs, volume};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarZst,
    TarXz,
    TarBz2,
    Gz,
    Xz,
    Zst,
    Bz2,
    Rar,
    Iso,
}

/// (suffix, kind) — longest suffixes first.
const SUFFIXES: &[(&str, Kind)] = &[
    (".tar.gz", Kind::TarGz),
    (".tar.zst", Kind::TarZst),
    (".tar.xz", Kind::TarXz),
    (".tar.bz2", Kind::TarBz2),
    (".tbz2", Kind::TarBz2),
    (".tbz", Kind::TarBz2),
    (".tgz", Kind::TarGz),
    (".tzst", Kind::TarZst),
    (".txz", Kind::TarXz),
    (".zip", Kind::Zip),
    // zip files by another name, which the file list opens like folders: "Unsupported archive type" for a .jar (Discord, 2026-12-14)
    (".jar", Kind::Zip),
    (".apk", Kind::Zip),
    (".nupkg", Kind::Zip),
    (".vsix", Kind::Zip),
    (".rar", Kind::Rar),
    (".iso", Kind::Iso),
    (".7z", Kind::SevenZ),
    (".tar", Kind::Tar),
    (".gz", Kind::Gz),
    (".xz", Kind::Xz),
    (".zst", Kind::Zst),
    (".bz2", Kind::Bz2),
    // comic book archives
    (".cbz", Kind::Zip),
    (".cbr", Kind::Rar),
    (".cb7", Kind::SevenZ),
    (".cbt", Kind::Tar),
];

impl Kind {
    /// As a person reads it: the usual extension.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Zip => "zip",
            Kind::SevenZ => "7z",
            Kind::Tar => "tar",
            Kind::TarGz => "tar.gz",
            Kind::TarZst => "tar.zst",
            Kind::TarXz => "tar.xz",
            Kind::TarBz2 => "tar.bz2",
            Kind::Gz => "gz",
            Kind::Xz => "xz",
            Kind::Zst => "zst",
            Kind::Bz2 => "bz2",
            Kind::Rar => "rar",
            Kind::Iso => "iso",
        }
    }

    pub(crate) fn is_tar(self) -> bool {
        matches!(
            self,
            Kind::Tar | Kind::TarGz | Kind::TarZst | Kind::TarXz | Kind::TarBz2
        )
    }

    /// One compressed file, which tells neither its name nor, for sure, its size.
    pub(crate) fn is_single(self) -> bool {
        matches!(self, Kind::Gz | Kind::Xz | Kind::Zst | Kind::Bz2)
    }
}

/// Extensions (without dot) of the archives [`Table::read`](crate::Table::read) knows by name.
pub fn formats() -> &'static [&'static str] {
    &[
        "zip", "jar", "apk", "nupkg", "vsix", "7z", "rar", "iso", "tar", "tar.gz", "tgz",
        "tar.zst", "tzst", "tar.xz", "txz", "tar.bz2", "tbz2", "tbz", "gz", "xz", "zst", "bz2",
        "001", "cbz", "cbr", "cb7", "cbt",
    ]
}

/// Whether `path` has an extension we can read.
pub fn is_supported(path: &Path) -> bool {
    kind_of(path).is_some()
}

fn file_name_lower(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn numbered_tar_kind(name: &str) -> Option<Kind> {
    let (stem, ext) = name.rsplit_once('.')?;
    let (tar, number) = stem.strip_suffix(')')?.rsplit_once(" (")?;
    if tar.strip_suffix(".tar")?.is_empty()
        || number.is_empty()
        || !number.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    match ext {
        "gz" => Some(Kind::TarGz),
        "zst" => Some(Kind::TarZst),
        "xz" => Some(Kind::TarXz),
        "bz2" => Some(Kind::TarBz2),
        _ => None,
    }
}

/// Whether a lowercase filename is a compressed tar archive with a download copy number.
pub fn is_numbered_tar_name(name: &str) -> bool {
    numbered_tar_kind(name).is_some()
}

pub(crate) fn kind_of_name(n: &str) -> Option<Kind> {
    if let Some(kind) = numbered_tar_kind(n) {
        return Some(kind);
    }
    if let Some(k) = SUFFIXES
        .iter()
        .find(|(s, _)| n.len() > s.len() && n.ends_with(s))
        .map(|(_, k)| *k)
    {
        return Some(k);
    }
    // Old-style RAR continuation volumes: x.r00, x.r01, ...
    let ext = n.rsplit_once('.').map(|(_, e)| e)?;
    let d = ext.strip_prefix('r')?;
    (d.len() >= 2 && d.bytes().all(|b| b.is_ascii_digit())).then_some(Kind::Rar)
}

/// Format of `path`: by (lowercase) name suffix; for a split set (`x.7z.001`, `x.001`) by the name
/// before `.001`, falling back to the magic bytes of the first part. Only the first part counts.
pub(crate) fn kind_of(path: &Path) -> Option<Kind> {
    let n = file_name_lower(path);
    if let Some((base, num)) = volume::split_number(&n) {
        if num != 1 {
            return None;
        }
        return kind_of_name(base).or_else(|| sniff_kind(path));
    }
    // Comic book archives are often misnamed (a zip called .cbr): trust the content.
    if [".cbz", ".cbr", ".cb7"].iter().any(|s| n.ends_with(s))
        && let Some(k) = sniff_kind(path)
    {
        return Some(k);
    }
    kind_of_name(&n)
}

/// The kind of archive `path` is, or the refusal of what is none. A name that says nothing, or
/// that says one of the three wrongly, gives way to the content (docx, epub, a zip called .rar).
pub(crate) fn known_kind(path: &Path) -> Result<Kind> {
    match kind_of(path) {
        Some(kind @ (Kind::Zip | Kind::SevenZ | Kind::Rar)) => Ok(sniff_kind(path).unwrap_or(kind)),
        Some(kind) => Ok(kind),
        None => crate::sniff::content_kind(path).ok_or(ArchiveError::Unsupported(None)),
    }
}

/// Detects zip / 7z / rar by magic bytes.
pub(crate) fn sniff_kind(path: &Path) -> Option<Kind> {
    let mut f = fs::open(path).ok()?;
    let mut b = [0u8; 6];
    f.read_exact(&mut b).ok()?;
    if &b == b"7z\xBC\xAF\x27\x1C" {
        Some(Kind::SevenZ)
    } else if b[0] == b'P' && b[1] == b'K' && matches!((b[2], b[3]), (3, 4) | (5, 6)) {
        Some(Kind::Zip)
    } else if &b == b"Rar!\x1a\x07" {
        Some(Kind::Rar)
    } else {
        None
    }
}

/// Splits `a.tar.gz` -> (`a`, `.tar.gz`); falls back to the last extension.
pub(crate) fn split_name(name: &str) -> (&str, &str) {
    if let Some((base, _)) = volume::split_number(name) {
        let (stem, _) = split_name(base);
        return (stem, &name[stem.len()..]);
    }
    // x.part1.rar -> stem "x"
    let lower_name = name.to_ascii_lowercase();
    if let Some(stem) = lower_name.strip_suffix(".rar")
        && let Some(i) = stem.rfind(".part")
    {
        let digits = &stem[i + 5..];
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return (&name[..i], &name[i..]);
        }
    }
    let lower = name.to_lowercase();
    for (s, _) in SUFFIXES {
        if lower.len() > s.len() && lower.ends_with(s) {
            // lowercasing can change byte lengths (U+0130): only cut on a real char boundary
            let cut = name.len().saturating_sub(s.len());
            if let (Some(a), Some(b)) = (name.get(..cut), name.get(cut..)) {
                return (a, b);
            }
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}
