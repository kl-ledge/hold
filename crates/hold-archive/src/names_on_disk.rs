// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Where members go on the disk: their names made valid for Windows, or refused, the free name
//! of a file whose own is taken, and the folder an archive is extracted into.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{ArchiveError, Result};
use crate::format::split_name;
use crate::{ArchiveEntry, fs, messages};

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

/// `rel` with every folder of it that a link already holds in `dest` made under a free name instead (`sub (2)`), the same name for
/// every member below it (`relinked` remembers them for one extraction). `last` says whether `rel`'s own last part is a folder to look at too (a folder member);
/// a file's last part is left to `create_new`, which never opens through a link.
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
    last: bool,
    relinked: &mut HashMap<PathBuf, PathBuf>,
) -> Result<PathBuf> {
    let parts: Vec<_> = rel.components().collect();
    let checked = if last {
        parts.len()
    } else {
        parts.len().saturating_sub(1)
    };
    let mut out = PathBuf::new();
    for (i, part) in parts.iter().enumerate() {
        out.push(part);
        if i >= checked {
            continue;
        }
        if let Some(moved) = relinked.get(&out) {
            out = moved.clone();
            continue;
        }
        let full = dest.join(&out);
        if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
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

/// Files' "Extract to <name>\" target: a folder next to the archive, named after it without the
/// archive extension (`photos.tar.gz` -> `photos`), made unique (`photos (2)`) if it exists.
pub fn smart_extract_dir(archive: &Path) -> PathBuf {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, _) = split_name(&name);
    let stem = if stem.is_empty() {
        messages::UNNAMED_ARCHIVE
    } else {
        stem
    };
    let dir = archive.parent().unwrap_or(Path::new("")).join(stem);
    unique_path(&dir, false)
}

/// The one top-level name everything in the archive is under (`photos/a.jpg`, `photos/b/c.jpg`
/// -> `photos`), when it is a folder. None for loose members, several top-level names, a
/// single file, or an empty archive.
pub fn single_root(entries: &[ArchiveEntry]) -> Option<String> {
    let mut root: Option<&str> = None;
    let mut is_dir = false;
    for e in entries {
        let p = e.path.trim_matches(|c| c == '/' || c == '\\');
        if p.is_empty() {
            continue;
        }
        let (top, rest) = match p.find(['/', '\\']) {
            Some(i) => (&p[..i], true),
            None => (p, false),
        };
        match root {
            None => root = Some(top),
            Some(r) if r.eq_ignore_ascii_case(top) => {}
            Some(_) => return None,
        }
        is_dir |= rest || e.is_dir;
    }
    root.filter(|_| is_dir).map(str::to_string)
}

/// Where a "smart" extraction into `into` writes, and the folder that then holds the result.
/// An archive whose members are all under one folder is extracted as is (no second wrapper
/// folder around it); one with a single file too; anything else goes into a new folder named
/// after the archive.
pub fn smart_dest(archive: &Path, into: &Path, entries: &[ArchiveEntry]) -> (PathBuf, PathBuf) {
    if let Some(root) = single_root(entries) {
        return (into.to_path_buf(), into.join(windows_safe(&root)));
    }
    let files = entries.iter().filter(|e| !e.is_dir).count();
    if files == 1
        && entries
            .iter()
            .all(|e| !e.path.trim_matches('/').contains(['/', '\\']))
    {
        return (into.to_path_buf(), into.to_path_buf());
    }
    let d = named_dir(archive, into);
    (d.clone(), d)
}

/// A new folder in `into` named after the archive (`photos.tar.gz` -> `photos`, `photos (2)`).
pub fn named_dir(archive: &Path, into: &Path) -> PathBuf {
    unique_path(&own_dir(archive, into), false)
}

/// [`named_dir`] without the number, whether it is there or not.
pub(crate) fn own_dir(archive: &Path, into: &Path) -> PathBuf {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, _) = split_name(&name);
    let stem = if stem.is_empty() {
        messages::UNNAMED_ARCHIVE
    } else {
        stem
    };
    into.join(stem)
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

/// Validates an archive member name and turns it into a relative path. `Ok(None)` for names
/// that denote the archive root (`./`, empty). Errors on anything that could escape the target.
pub(crate) fn sanitize(name: &str) -> Result<Option<PathBuf>> {
    let n = name.replace('\\', "/");
    if n.starts_with('/') {
        return Err(ArchiveError::DangerousName);
    }
    let mut out = PathBuf::new();
    for comp in n.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." || comp.contains('\0') {
            return Err(ArchiveError::DangerousName);
        }
        // Win32 strips trailing dots/spaces, so ".. " would resolve to "..".
        if comp.trim_end_matches(['.', ' ']).is_empty() {
            return Err(ArchiveError::DangerousName);
        }
        out.push(windows_safe(&legal_chars(comp)));
    }
    Ok(if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    })
}
