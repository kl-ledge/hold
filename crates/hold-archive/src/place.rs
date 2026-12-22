// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Where an extraction ends when names are taken in the destination: the question asked once for
//! all of them, and what each answer does.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result};
use crate::extract::extract_with;
use crate::format::Kind;
use crate::fs::rename_new;
use crate::list::{is_tar, known_kind, list_with, mtime_ms, single_name};
use crate::names_on_disk::{named_dir, own_dir, sanitize, smart_dest, unique_path};
use crate::{
    ArchiveEntry, Clash, ExtractStats, Only, Options, Place, Progress, Taken, fs, only_norm,
};

/// What `ask` says about the files found, by their path in the destination; without the ones that keep both.
fn answers(found: Vec<(PathBuf, Clash)>, ask: Ask) -> Result<HashMap<PathBuf, Taken>> {
    if found.is_empty() {
        return Ok(HashMap::new());
    }
    let (paths, found): (Vec<PathBuf>, Vec<Clash>) = found.into_iter().unzip();
    let given = ask(&found).ok_or(ArchiveError::Cancelled)?;
    Ok(paths
        .into_iter()
        .zip(given)
        .filter(|(_, a)| *a != Taken::KeepBoth)
        .collect())
}

pub(crate) fn keep_both(found: &[Clash]) -> Option<Vec<Taken>> {
    Some(vec![Taken::KeepBoth; found.len()])
}

/// [`extract_with`] the smart way ([`smart_dest`]): returns the stats and the folder that then holds the result.
pub fn extract_smart_with(
    archive: &Path,
    into: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(ExtractStats, PathBuf)> {
    extract_asking(
        archive,
        into,
        Place::Smart,
        opts,
        &mut keep_both,
        progress,
        cancelled,
    )
}

/// Asked about every file whose name is taken at once: an answer for each, or `None` to stop.
pub type Ask<'a> = &'a mut dyn FnMut(&[Clash]) -> Option<Vec<Taken>>;

/// Extracts `archive` into `into` as `place` says, and asks about the files whose names are taken there before it touches any of
/// them. Returns the stats and the folder that then holds the result.
pub fn extract_asking(
    archive: &Path,
    into: &Path,
    place: Place,
    opts: &Options,
    ask: Ask,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(ExtractStats, PathBuf)> {
    let kind = known_kind(archive)?;
    let own = own_dir(archive, into);
    let one_file = matches!(kind, Kind::Gz | Kind::Xz | Kind::Zst | Kind::Bz2);
    // nothing there that could hold a name: no need to look into the archive first
    let free = match place {
        Place::Named => fs::symlink_metadata(&own).is_err(),
        _ if one_file => fs::symlink_metadata(into.join(single_name(archive))).is_err(),
        Place::Folder => fs::read_dir(into).map_or(true, |mut d| d.next().is_none()),
        Place::Smart => false,
    };
    if free {
        let dest = if place == Place::Named {
            own
        } else {
            into.to_path_buf()
        };
        return Ok((
            extract_with(archive, &dest, opts, progress, cancelled)?,
            dest,
        ));
    }
    // a tar's listing decodes all of it: a second pass as long as the extraction, with no progress and no cancel
    if is_tar(kind) || one_file {
        return extract_aside(archive, into, place, opts, ask, progress, cancelled);
    }
    // (a wrong password and the like: the extraction below reports it)
    let entries = list_with(archive, opts).unwrap_or_default();
    let (dest, result) = match place {
        Place::Folder => (into.to_path_buf(), into.to_path_buf()),
        Place::Named => (own.clone(), own.clone()),
        Place::Smart => match smart_dest(archive, into, &entries) {
            (d, r) if d == into => (d, r),
            _ => (own.clone(), own.clone()),
        },
    };
    let found = if dest == own && !is_folder(&own) {
        Vec::new()
    } else {
        clashes(&dest, &entries, &Only::new(opts))
    };
    let taken = answers(found, ask)?;
    if dest == own && taken.is_empty() {
        let dest = named_dir(archive, into);
        return Ok((
            extract_with(archive, &dest, opts, progress, cancelled)?,
            dest,
        ));
    }
    Ok((
        extract_with(
            archive,
            &dest,
            &Options {
                taken,
                ..opts.clone()
            },
            progress,
            cancelled,
        )?,
        result,
    ))
}

/// A real folder, not a link to one.
fn is_folder(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// The files of a listing whose names `dest` has already, with their paths in it. What lies behind a link there is never written to
/// (see [`unlinked`]), and a name the archive holds twice would replace its own file: neither is asked about.
fn clashes(dest: &Path, entries: &[ArchiveEntry], only: &Only) -> Vec<(PathBuf, Clash)> {
    fn real(dest: &Path, dir: &Path, seen: &mut HashMap<PathBuf, bool>) -> bool {
        if dir.as_os_str().is_empty() {
            return true;
        }
        if let Some(&r) = seen.get(dir) {
            return r;
        }
        let r =
            real(dest, dir.parent().unwrap_or(Path::new("")), seen) && is_folder(&dest.join(dir));
        seen.insert(dir.to_path_buf(), r);
        r
    }
    let mut seen = HashMap::new();
    let mut names: HashMap<String, usize> = HashMap::new();
    for e in entries {
        *names.entry(only_norm(&e.path)).or_default() += 1;
    }
    let mut found = Vec::new();
    for e in entries
        .iter()
        .filter(|e| !e.is_dir && names[&only_norm(&e.path)] == 1)
    {
        let Ok(Some(rel)) = sanitize(&e.path) else {
            continue;
        };
        if !only.wants(&rel) || !real(dest, rel.parent().unwrap_or(Path::new("")), &mut seen) {
            continue;
        }
        let there = dest.join(&rel);
        if fs::symlink_metadata(&there).is_ok_and(|m| m.is_file()) {
            found.push((
                rel,
                Clash {
                    name: e.path.clone(),
                    size: e.size,
                    modified_ms: e.modified_ms,
                    there,
                },
            ));
        }
    }
    found
}

/// The files under `from` whose names `to` has already; `rel` is the way from the top to both.
fn clashes_under(
    from: &Path,
    to: &Path,
    rel: &Path,
    found: &mut Vec<(PathBuf, Clash)>,
) -> Result<()> {
    for (src, is_dir) in children(from)? {
        let name = src.file_name().unwrap_or_default();
        let (rel, there) = (rel.join(name), to.join(name));
        let Ok(old) = fs::symlink_metadata(&there) else {
            continue;
        };
        if is_dir && old.is_dir() {
            clashes_under(&src, &there, &rel, found)?;
        } else if !is_dir && old.is_file() {
            let new = fs::symlink_metadata(&src)?;
            let name = rel.to_string_lossy().replace('\\', "/");
            found.push((
                rel,
                Clash {
                    name,
                    size: new.len(),
                    modified_ms: new.modified().map_or(0, mtime_ms),
                    there,
                },
            ));
        }
    }
    Ok(())
}

/// The path with the name an answer gives it. A name that would leave the folder is not taken.
pub(crate) fn renamed_as(answer: Option<&Taken>, at: PathBuf) -> PathBuf {
    match answer {
        Some(Taken::As(name)) => match sanitize(name) {
            Ok(Some(n)) if n.components().count() == 1 => at.with_file_name(n),
            _ => at,
        },
        _ => at,
    }
}

/// Puts the finished file `new` in the place of `old`; again for a moment while another program holds one of them.
pub(crate) fn put_over(new: &Path, old: &Path) -> Result<()> {
    // Windows does not replace a read-only file (a copy clears the attribute too)
    #[cfg(windows)]
    if let Ok(mut p) = fs::metadata(old).map(|m| m.permissions())
        && p.readonly()
    {
        // (Windows only: there it is one attribute)
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        let _ = fs::set_permissions(old, p);
    }
    let mut tries = 0;
    loop {
        match fs::rename(new, old) {
            // (ERROR_SHARING_VIOLATION for the new one, ERROR_ACCESS_DENIED for the old one)
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            r => return r.at(old),
        }
    }
}

/// [`extract_asking`] for what has to be unpacked to be known: once into a work folder in `into` (same drive), then moved into place.
fn extract_aside(
    archive: &Path,
    into: &Path,
    place: Place,
    opts: &Options,
    ask: Ask,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(ExtractStats, PathBuf)> {
    fs::create_dir_all(into).at(into)?;
    let work = loop {
        let stamp = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let w = into.join(format!(".hold-extract-{}-{stamp}", std::process::id()));
        match fs::create_dir(&w) {
            Ok(()) => break w,
            // (another archive being extracted into the same folder at the same moment)
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).at(&w),
        }
    };
    let res = extract_with(archive, &work, opts, progress, cancelled).and_then(|mut stats| {
        let result = place_work(&work, archive, into, place, ask, &mut stats.renamed)?;
        Ok((stats, result))
    });
    // stopped: where the result belongs is known only at the end, so what was written goes to the archive's own folder
    if res.is_err() && fs::remove_dir(&work).is_err() && fs::symlink_metadata(&work).is_ok() {
        let _ = place_dir(&work, &named_dir(archive, into), &mut 0);
    }
    res
}

/// Moves what `work` holds to where `place` puts it, after the question about names that are taken; returns the folder that holds the
/// result.
fn place_work(
    work: &Path,
    archive: &Path,
    into: &Path,
    place: Place,
    ask: Ask,
    renamed: &mut u64,
) -> Result<PathBuf> {
    let top = children(work)?;
    let one_folder = top.len() == 1 && top[0].1;
    let one_file = top.iter().filter(|(_, dir)| !dir).count() == 1
        && top
            .iter()
            .all(|(p, dir)| !dir || children(p).is_ok_and(|c| c.is_empty()));
    let named = place == Place::Named || (place == Place::Smart && !one_folder && !one_file);
    let dest = if named {
        own_dir(archive, into)
    } else {
        into.to_path_buf()
    };
    let mut found = Vec::new();
    if !named || is_folder(&dest) {
        clashes_under(work, &dest, Path::new(""), &mut found)?;
    }
    let taken: HashMap<PathBuf, Taken> = match answers(found, ask) {
        Ok(a) => a.into_iter().map(|(rel, a)| (dest.join(rel), a)).collect(),
        // stopped at the question: nothing was put in place, and nothing stays behind
        Err(e) => {
            let _ = fs::remove_dir_all(work);
            return Err(e);
        }
    };
    if named && taken.is_empty() {
        return place_dir(work, &dest, renamed);
    }
    let placed = move_into(work, &dest, &taken, renamed)?;
    let _ = fs::remove_dir(work);
    Ok(match placed.as_slice() {
        [folder] if place == Place::Smart && one_folder => folder.clone(),
        _ => dest,
    })
}

/// The items in `dir`, each with whether it is a folder.
pub(crate) fn children(dir: &Path) -> Result<Vec<(PathBuf, bool)>> {
    let read = || -> io::Result<Vec<(PathBuf, bool)>> {
        fs::read_dir(dir)?
            .map(|e| e.map(|e| (dir.join(e.name), e.kind.is_dir())))
            .collect()
    };
    read().at(dir)
}

/// Moves everything in `from` into `to` as an extraction does: folders merge, a taken name gets a free one unless `taken` (by the
/// path in `to`) says otherwise, no link is followed.
fn move_into(
    from: &Path,
    to: &Path,
    taken: &HashMap<PathBuf, Taken>,
    renamed: &mut u64,
) -> Result<Vec<PathBuf>> {
    let mut placed = Vec::new();
    for (src, is_dir) in children(from)? {
        let dst = to.join(src.file_name().unwrap_or_default());
        let answer = taken.get(&dst);
        let at = if answer == Some(&Taken::Skip) {
            let _ = fs::remove_file(&src);
            continue;
        } else if answer == Some(&Taken::Replace) {
            put_over(&src, &dst)?;
            dst
        } else if !is_dir {
            let dst = renamed_as(answer, dst);
            let at = rename_free(&src, &dst, true).at(&dst)?;
            *renamed += u64::from(at != dst);
            at
        } else if fs::symlink_metadata(&dst)
            .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
        {
            move_into(&src, &dst, taken, renamed)?;
            let _ = fs::remove_dir(&src);
            dst
        } else {
            // (a file or a link holds the name: a free one)
            place_dir(&src, &dst, renamed)?
        };
        placed.push(at);
    }
    Ok(placed)
}

/// Puts the folder `from` at `to` or a free name after it; item by item when Windows refuses the rename (a file in it is open).
pub(crate) fn place_dir(from: &Path, to: &Path, renamed: &mut u64) -> Result<PathBuf> {
    if let Ok(at) = rename_free(from, to, false) {
        return Ok(at);
    }
    let at = unique_path(to, false);
    fs::create_dir(&at).at(&at)?;
    move_into(from, &at, &HashMap::new(), renamed)?;
    let _ = fs::remove_dir(from);
    Ok(at)
}

/// Renames `from` to `to`, or to the first free name after it (`a (2).txt`) when that is taken; never over anything.
pub(crate) fn rename_free(from: &Path, to: &Path, keep_ext: bool) -> io::Result<PathBuf> {
    let mut target = unique_path(to, keep_ext);
    loop {
        match rename_new(from, &target) {
            Ok(()) => return Ok(target),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                // (taken since unique_path looked; the same name again would loop for ever)
                let next = unique_path(to, keep_ext);
                if next == target {
                    return Err(e);
                }
                target = next;
            }
            Err(e) => return Err(e),
        }
    }
}
