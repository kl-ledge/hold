// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Where members go on the disk: their names made valid for Windows, or refused, the free name
//! of a file whose own is taken, and the folder an archive is extracted into.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crate::error::{ArchiveError, Result};
use crate::format::split_name;
use crate::{fs, messages};

/// First free `dir\name`, `dir\name (2)`, ... If `keep_ext`, the number goes before the
/// extension (`name (2).ext`, known archive suffixes such as `.tar.gz` count as one extension).
pub(crate) fn unique_path(p: &Path, keep_ext: bool) -> PathBuf {
    if fs::symlink_metadata(p).is_err() {
        return p.to_path_buf();
    }
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, ext) = if keep_ext {
        split_name(&name)
    } else {
        (name.as_str(), "")
    };
    let dir = p.parent().unwrap_or(Path::new(""));
    for n in 2..100_000u32 {
        let cand = dir.join(format!("{stem} ({n}){ext}"));
        if fs::symlink_metadata(&cand).is_err() {
            return cand;
        }
    }
    p.to_path_buf()
}

/// The folder `rel` with every part of it that a link or a file already holds in `dest` made under a free name instead (`sub (2)`),
/// the same name for every member below it (`relinked` remembers them for one extraction). A file's own name is left to
/// `create_new`, which never opens through a link.
///
/// WHY (a private security report): the member names are checked (no `..`, nothing absolute, no link
/// members), but the folders between `dest` and a member were not. An archive member `sub/x.txt` extracted into a folder that
/// holds a link `sub -> <somewhere else>` was written there: `create_dir_all` and `open` follow a link at any of them. "Extract
/// here" reached it, since an archive with one top folder is extracted straight into the current folder. Only a real link counts
/// (a symbolic link; on Windows a junction too): a OneDrive folder is a reparse point as well and must still be merged into.
/// `dest` itself is not looked at: the user chose it, and it may well be reached through a link.
pub(crate) fn unlinked(
    dest: &Path,
    rel: &Path,
    relinked: &mut HashMap<PathBuf, PathBuf>,
) -> Result<PathBuf> {
    let mut out = PathBuf::new();
    for part in rel.components() {
        // (the table lets no other through: a second barrier)
        if !matches!(part, Component::Normal(_)) {
            return Err(ArchiveError::DangerousName);
        }
        out.push(part);
        if let Some(moved) = relinked.get(&out) {
            out = moved.clone();
            continue;
        }
        let full = dest.join(&out);
        if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir()) {
            let free = unique_path(&full, false);
            let moved = free
                .strip_prefix(dest)
                .map(Path::to_path_buf)
                .unwrap_or_default();
            if free == full || moved.as_os_str().is_empty() {
                return Err(ArchiveError::DangerousName);
            }
            relinked.insert(out.clone(), moved.clone());
            out = moved;
        }
    }
    Ok(out)
}

/// Whether the folder of `at` is still a folder of `dest`, and no link on the way to it: what
/// [`unlinked`] saw when `at` was made may have changed since, and nothing outside `dest` is ever
/// to be moved or removed.
pub(crate) fn is_within(dest: &Path, at: &Path) -> bool {
    let Some(dir) = at.strip_prefix(dest).ok().and_then(Path::parent) else {
        return false;
    };
    let mut full = dest.to_path_buf();
    dir.components().all(|part| {
        full.push(part);
        fs::symlink_metadata(&full).is_ok_and(|m| m.is_dir())
    })
}

/// The name of the folder an archive is extracted into: its own without what says its kind
/// (`photos.tar.gz` -> `photos`), as Windows takes it.
pub fn folder_name(archive: &Path) -> String {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match split_name(&name).0 {
        "" => messages::UNNAMED_ARCHIVE.to_string(),
        stem => on_disk(stem),
    }
}

/// A folder that is not there yet, in `into`, named after the archive (`photos.tar.gz` ->
/// `photos`, `photos (2)`).
pub fn named_dir(archive: &Path, into: &Path) -> PathBuf {
    unique_path(&into.join(folder_name(archive)), false)
}

/// A device name of Windows (CON, NUL, COM1… with or without an extension) can't be a file:
/// written as is it vanishes (NUL) or fails. Such a member is kept as `NUL_.txt`.
pub(crate) fn windows_safe(comp: &str) -> String {
    let base = comp
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((base.starts_with("COM") || base.starts_with("LPT"))
        && base.len() == 4
        && matches!(base.as_bytes()[3], b'1'..=b'9'))
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && ["¹", "²", "³"].iter().any(|s| base[3..] == **s));
    if !reserved {
        return comp.to_string();
    }
    match comp.find('.') {
        Some(i) => format!("{}_{}", &comp[..i], &comp[i..]),
        None => format!("{comp}_"),
    }
}

/// A name part with the characters Windows does not allow replaced by `_` (`< > : " | ? *`, control characters, and a dot or space
/// at the end, which Win32 would strip): Explorer and 7-Zip extract such members this way, where we stopped the whole extraction
/// on them (Discord #general, 2026-12-16). The separators are not here: a `/` or `\\` has split the name into parts already.
pub(crate) fn legal_chars(comp: &str) -> String {
    let mut out: String = comp
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let kept = out.trim_end_matches(['.', ' ']).len();
    if kept < out.len() {
        let tail = out.len() - kept;
        out.truncate(kept);
        out.push_str(&"_".repeat(tail));
    }
    out
}

/// The parts of a member's name, both `/` and `\\` separating them; none for the archive's root (`./`, empty). `None` for a name that
/// could leave the destination: absolute, on a drive or a share, or with a `..`.
pub(crate) fn parts(name: &str) -> Option<Vec<&str>> {
    let is_sep = |c: &u8| matches!(c, b'/' | b'\\');
    if let [first, rest @ ..] = name.as_bytes() {
        let drive = first.is_ascii_alphabetic()
            && rest.first() == Some(&b':')
            && rest.get(1).is_none_or(is_sep);
        if is_sep(first) || drive {
            return None;
        }
    }
    let mut out = Vec::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        // Win32 strips trailing dots and spaces: ".. " would be ".."
        if part.contains('\0') || part.trim_end_matches(['.', ' ']).is_empty() {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

/// A part of a member's name as Windows takes it.
pub(crate) fn on_disk(part: &str) -> String {
    windows_safe(&legal_chars(part))
}
