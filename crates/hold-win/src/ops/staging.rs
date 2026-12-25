//! What only the shell's engine can copy or move, for an agent ([`Tracker::quiet`]).
//!
//! The engine asks no question there: each would be answered « yes », and a file created just as it
//! writes would be replaced. So it never writes where anything else is. It copies into a staging
//! folder of Hold's, beside the item's place, and each item then takes its place in one rename,
//! which fails when the name is taken.
//!
//! A move is a rename when it can be. Onto another volume it is a copy, put in its place whole, whose
//! source goes last: so a staging folder only ever holds copies, and can always be removed. Such a
//! move is whole or not at all, and an item that is or holds a link is refused: the engine makes an
//! empty folder of a link.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_NAME, ERROR_NOT_SAME_DEVICE, ERROR_SHARING_VIOLATION,
    WIN32_ERROR,
};

use super::engine_guard as guard;
use super::fastcopy::{check, leftover_tracker};
use super::fastdelete::remove_verified;
use super::fileops::{
    Left, Tracker, Transfer, hresult, lock, path_key, rename_no_replace, told_apart,
    transfer_through_engine, unique_name,
};
use crate::trace::trace;

/// An item for the shell's engine: its source, its name in the destination, what it is.
struct Item {
    src: PathBuf,
    name: OsString,
    tree: Tree,
}

/// What is in an item, itself included; links are not followed.
#[derive(Default)]
struct Tree {
    files: Vec<PathBuf>,
    /// Those above first.
    dirs: Vec<PathBuf>,
    links: Vec<PathBuf>,
    /// A part of it could not be looked at.
    refused: Option<std::io::Error>,
}

impl Tree {
    fn of(src: &Path, stop: &dyn Fn() -> bool) -> Self {
        let mut tree = Self::default();
        let mut stack = vec![(src.to_path_buf(), std::fs::symlink_metadata(src))];
        while let Some((at, meta)) = stack.pop() {
            if stop() {
                break;
            }
            let inside = meta.and_then(|m| {
                if m.file_type().is_symlink() {
                    tree.links.push(at);
                } else if m.is_dir() {
                    tree.dirs.push(at.clone());
                    for e in std::fs::read_dir(&at)? {
                        let e = e?;
                        stack.push((e.path(), e.metadata()));
                    }
                } else {
                    tree.files.push(at);
                }
                Ok(())
            });
            if let Err(e) = inside {
                tree.refused.get_or_insert(e);
            }
        }
        tree
    }
}

/// A folder of Hold's in the destination, on its volume and with its rights. It only ever holds
/// copies, and goes with all it holds.
struct Stage(PathBuf);

impl Stage {
    fn new(dest_dir: &Path) -> std::io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        // (short: the paths in it are longer than those of the place)
        let at = dest_dir.join(format!(".{:x}-{n:x}.holdstage", std::process::id()));
        std::fs::create_dir(&at).map(|()| Self(at))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // (an antivirus may hold a file just written)
        for wait in [0, 50, 150, 400, 1000] {
            std::thread::sleep(Duration::from_millis(wait));
            match std::fs::remove_dir_all(&self.0) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    trace!("staging: {} ({e})", self.0.display());
                }
                _ => return,
            }
        }
    }
}

/// The shell's engine's part of a quiet transfer (`names`: the new name of each source, if it gets
/// one). Each item is in `tracker.results`, whole, or told in [`Tracker::failures`] or
/// [`Tracker::left`]; one whose name is taken, before or as it takes its place, is
/// [`Left::Taken`], and nothing there is touched.
pub(super) fn transfer_quietly(
    kind: Transfer,
    (sources, names): (&[PathBuf], &[Option<OsString>]),
    dest_dir: &Path,
    flags: u32,
    tracker: &Arc<Tracker>,
) -> anyhow::Result<bool> {
    let refuse = |why: &std::io::Error, src: &Path| {
        lock(&tracker.failures).push((hresult(why), Some(src.to_path_buf())));
    };
    let leave = |why: Left, src: &Path| lock(&tracker.left).push((src.to_path_buf(), why));
    // (a rename to the item's place)
    let placed = |done: std::io::Result<()>, src: &Path, at: PathBuf| match done {
        Ok(()) => lock(&tracker.results).push((src.to_path_buf(), at)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => leave(Left::Taken, src),
        Err(e) => refuse(&e, src),
    };
    let shell = guard::shell_present();
    let mut goes: Vec<Item> = Vec::new();
    let mut places = HashSet::new();
    for (i, src) in sources.iter().enumerate() {
        if tracker.cancelled() {
            return Ok(false);
        }
        if let Err(e) = std::fs::symlink_metadata(src) {
            refuse(&e, src);
            continue;
        }
        let mut name = names.get(i).cloned().flatten();
        if name.is_none() && src.parent() == Some(dest_dir) {
            // (in its own folder it is a copy beside itself)
            name = beside(src).file_name().map(OsStr::to_os_string);
        }
        let Some(name) = name.or_else(|| src.file_name().map(OsStr::to_os_string)) else {
            refuse(&error(ERROR_INVALID_NAME), src);
            continue;
        };
        let at = dest_dir.join(&name);
        if !places.insert(path_key(&at)) || std::fs::symlink_metadata(&at).is_ok() {
            leave(Left::Taken, src);
            continue;
        }
        if kind == Transfer::Move && !far(tracker) {
            let another_volume = match rename_no_replace(src, &at) {
                Err(e) if is(&e, ERROR_NOT_SAME_DEVICE) => true,
                done => {
                    placed(done, src, at);
                    false
                }
            };
            if !another_volume {
                continue;
            }
        }
        if !shell {
            leave(Left::NoShell, src);
            continue;
        }
        let tree = Tree::of(src, &|| tracker.cancelled());
        match &tree.refused {
            _ if kind == Transfer::Copy => {}
            Some(e) => {
                refuse(e, src);
                continue;
            }
            None if !tree.links.is_empty() => {
                leave(Left::HasLink, src);
                continue;
            }
            None => {}
        }
        let src = src.clone();
        goes.push(Item { src, name, tree });
    }
    if goes.is_empty() || tracker.cancelled() {
        return Ok(!tracker.cancelled());
    }
    let stage = match Stage::new(dest_dir) {
        Ok(stage) => stage,
        Err(e) => {
            goes.iter().for_each(|item| refuse(&e, &item.src));
            return Ok(true);
        }
    };
    // (what the engine makes is in the staging folder: no result of the operation yet)
    let staged = leftover_tracker(tracker);
    let from: Vec<PathBuf> = goes.iter().map(|item| item.src.clone()).collect();
    let called: Vec<_> = goes.iter().map(|item| Some(item.name.clone())).collect();
    let done = transfer_through_engine(
        Transfer::Copy,
        (&from, &called),
        &stage.0,
        flags,
        staged.clone(),
    );
    let done = told_apart(done, &from, &staged);
    lock(&staged.results).clear();
    let told = staged.told();
    lock(&tracker.failures).append(&mut lock(&staged.failures));
    lock(&tracker.left).append(&mut lock(&staged.left));
    if !done? {
        return Ok(false);
    }
    for item in &goes {
        if tracker.cancelled() {
            return Ok(false);
        }
        let copy = stage.0.join(&item.name);
        if kind == Transfer::Move && (told.contains(&item.src) || !is_whole(item, &copy, tracker)) {
            if !tracker.cancelled() {
                leave(Left::NotWhole, &item.src);
            }
            continue;
        }
        links_left(item, &copy, &told, tracker);
        if std::fs::symlink_metadata(&copy).is_err() {
            if item.tree.links.first() != Some(&item.src) && !told.contains(&item.src) {
                leave(Left::NotDone, &item.src);
            }
            continue;
        }
        let at = dest_dir.join(&item.name);
        match put(&copy, &at) {
            Ok(()) if kind == Transfer::Move => take_away(item, at, tracker),
            done => placed(done, &item.src, at),
        }
    }
    Ok(!tracker.cancelled())
}

/// Whether a test wants this move to go as onto another volume.
fn far(_tracker: &Tracker) -> bool {
    #[cfg(test)]
    return _tracker.far;
    #[cfg(not(test))]
    false
}

fn error(code: WIN32_ERROR) -> std::io::Error {
    std::io::Error::from_raw_os_error(code.0.cast_signed())
}

fn is(e: &std::io::Error, code: WIN32_ERROR) -> bool {
    e.raw_os_error() == Some(code.0.cast_signed())
}

/// Where the copy of `p`, of the item `src`, is in `copy`, that item's.
fn counterpart(p: &Path, src: &Path, copy: &Path) -> PathBuf {
    match p.strip_prefix(src) {
        Ok(rel) if !rel.as_os_str().is_empty() => copy.join(rel),
        _ => copy.to_path_buf(),
    }
}

/// Whether `copy` has all that `item` has, each file by its size and time, or its bytes when the
/// person asked for that check ([`Tracker::verify`]).
fn is_whole(item: &Item, copy: &Path, tracker: &Tracker) -> bool {
    let of = |p: &PathBuf| counterpart(p, &item.src, copy);
    if !item.tree.dirs.iter().all(|d| of(d).is_dir()) {
        return false;
    }
    let pairs: Vec<_> = item.tree.files.iter().map(|f| (f.clone(), of(f))).collect();
    // (a check that is stopped finds nothing)
    check(&pairs, tracker.verify, Transfer::Move, tracker).is_empty() && !tracker.cancelled()
}

/// Tells the links of `item` its `copy` does not have, and takes away the empty folder the shell's
/// engine makes of one.
fn links_left(item: &Item, copy: &Path, told: &HashSet<PathBuf>, tracker: &Tracker) {
    let above = item.src.parent().unwrap_or(&item.src);
    for link in &item.tree.links {
        let at = counterpart(link, &item.src, copy);
        let left_out = match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => false,
            // (with something in it, it is what the link leads to)
            Ok(_) => std::fs::remove_dir(&at).is_ok(),
            Err(_) => !told.contains(link),
        };
        if left_out {
            let rel = link.strip_prefix(above).unwrap_or(link);
            lock(&tracker.links).push(rel.to_path_buf());
        }
    }
}

/// Renames `copy` to its place `at`, never over anything. A folder in which an antivirus still
/// reads a file does not go: tried again for a moment.
fn put(copy: &Path, at: &Path) -> std::io::Result<()> {
    let held = |e: &std::io::Error| is(e, ERROR_ACCESS_DENIED) || is(e, ERROR_SHARING_VIOLATION);
    for wait in [50, 150, 400] {
        match rename_no_replace(copy, at) {
            Err(e) if held(&e) => std::thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    rename_no_replace(copy, at)
}

/// Ends the move of `item`, whose whole copy is `at`: its source goes. What of it does not go is
/// told, and only the files that did are results: their undo puts each back.
fn take_away(item: &Item, at: PathBuf, tracker: &Tracker) {
    let Tree { files, dirs, .. } = &item.tree;
    if remove_verified(files, &[]) && remove_verified(&[], dirs) {
        lock(&tracker.results).push((item.src.clone(), at));
        return;
    }
    let gone = files.iter().filter(|f| {
        std::fs::symlink_metadata(f).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    });
    let moved = gone.map(|f| (f.clone(), counterpart(f, &item.src, &at)));
    lock(&tracker.results).extend(moved);
    lock(&tracker.left).push((item.src.clone(), Left::SourceStays));
}

/// A free name beside `src`: `nom (2).ext`.
fn beside(src: &Path) -> PathBuf {
    let name = src.file_name().unwrap_or_default().to_string_lossy();
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 && !src.is_dir() => name.split_at(at),
        _ => (&*name, ""),
    };
    unique_name(src.parent().unwrap_or(src), stem, ext)
}
