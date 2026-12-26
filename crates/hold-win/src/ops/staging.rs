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
use std::time::Duration;

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_DIR_NOT_EMPTY, ERROR_INVALID_NAME, ERROR_NOT_SAME_DEVICE,
    ERROR_SHARING_VIOLATION, WIN32_ERROR,
};

use super::engine_guard as guard;
use super::fastcopy::{check, leftover_tracker};
use super::fastdelete::{AsCopied, remove_verified, tell_what_stays};
use super::fileops::{
    Landed, Left, Tracker, Transfer, hresult, lock, new_staging, path_key, rename_no_replace,
    told_apart, transfer_through_engine, unique_name, unstage,
};
use crate::exact;
use crate::trace::trace;
use crate::wide::may_name_another;

/// An item for the shell's engine: its source, its name in the destination, what it is.
struct Item {
    src: PathBuf,
    name: OsString,
    tree: Tree,
    /// Each file of a move as it is before the copy.
    was: Vec<Option<AsCopied>>,
}

/// What is in an item, itself included; links are not followed.
#[derive(Default)]
struct Tree {
    /// Each with its size.
    files: Vec<(PathBuf, u64)>,
    /// Those above first.
    dirs: Vec<PathBuf>,
    links: Vec<PathBuf>,
    /// What could not be looked at.
    refused: Vec<(PathBuf, std::io::Error)>,
}

impl Tree {
    fn of(src: &Path, stop: &dyn Fn() -> bool) -> Self {
        let mut tree = Self::default();
        let mut stack = vec![(src.to_path_buf(), exact::symlink_metadata(src))];
        while let Some((at, meta)) = stack.pop() {
            if stop() {
                break;
            }
            let inside = meta.and_then(|m| {
                if m.file_type().is_symlink() {
                    tree.links.push(at.clone());
                } else if m.is_dir() {
                    tree.dirs.push(at.clone());
                    for e in exact::read_dir(&at)? {
                        let e = e?;
                        stack.push((e.path(), e.metadata()));
                    }
                } else {
                    tree.files.push((at.clone(), m.len()));
                }
                Ok(())
            });
            if let Err(e) = inside {
                tree.refused.push((at, e));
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
        // (short: the paths in it are longer than those of the place)
        let named = |n| dest_dir.join(format!(".{:x}-{n:x}.holdstage", std::process::id()));
        new_staging(&named).map(Self)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // (an antivirus may hold a file just written)
        for wait in [0, 50, 150, 400, 1000] {
            std::thread::sleep(Duration::from_millis(wait));
            match std::fs::remove_dir_all(exact::exact(&self.0)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    trace!("staging: {} ({e})", self.0.display());
                }
                _ => return,
            }
        }
    }
}

/// The shell's engine's part of a quiet transfer (`names`: the new name of each source, if it gets
/// one). Each item is in `tracker.results`, or told in [`Tracker::failures`] or
/// [`Tracker::left`]; one whose name is taken, before or as it takes its place, is
/// [`Left::Taken`], and nothing there is touched. What a folder's copy has not is told too, each
/// item by its own name.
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
        Ok(()) => {
            tracker.lands(&at);
            lock(&tracker.results).push((src.to_path_buf(), at));
        }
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
        if let Err(e) = exact::symlink_metadata(src) {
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
        if !places.insert(path_key(&at)) || exact::symlink_metadata(&at).is_ok() {
            leave(Left::Taken, src);
            continue;
        }
        let lost_by_the_shell = may_name_another(src) || may_name_another(&at);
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
        // (the shell would take it for the item beside it)
        if lost_by_the_shell {
            refuse(&error(ERROR_INVALID_NAME), src);
            continue;
        }
        if !shell {
            leave(Left::NoShell, src);
            continue;
        }
        let tree = Tree::of(src, &|| tracker.cancelled());
        match tree.refused.first() {
            _ if kind == Transfer::Copy => {}
            Some((_, e)) => {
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
        let files = tree.files.iter().filter(|_| kind == Transfer::Move);
        let was = files.map(|(f, _)| AsCopied::now(f).ok()).collect();
        goes.push(Item {
            src,
            name,
            tree,
            was,
        });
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
    // (what it did not come to is told below, by what the staging folder has)
    let done = told_apart(done, &[], &staged);
    lock(&staged.results).clear();
    // (with the folders each is in, and without)
    let told = staged.told();
    let mut named: HashSet<PathBuf> = lock(&staged.left).iter().map(|(p, _)| p.clone()).collect();
    named.extend(lock(&staged.failures).iter().filter_map(|(_, p)| p.clone()));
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
        let whole = || not_copied(item, &copy, &named).is_empty() && checks(item, &copy, tracker);
        if kind == Transfer::Move && (told.contains(&item.src) || !whole()) {
            // (one of which nothing came is told by its own refusal)
            let said = named.contains(&item.src) && exact::symlink_metadata(&copy).is_err();
            if !tracker.cancelled() && !said {
                leave(Left::NotWhole, &item.src);
            }
            continue;
        }
        if kind == Transfer::Copy {
            links_left(item, &copy, &named, tracker);
            for (p, e) in &item.tree.refused {
                if named.insert(p.clone()) {
                    refuse(e, p);
                }
            }
            let mut whole = true;
            for (p, why) in not_copied(item, &copy, &named) {
                match p == item.src {
                    true => leave(Left::NotDone, &p),
                    false => leave(why, &p),
                }
                whole &= p != item.src;
            }
            if !whole {
                continue;
            }
        }
        if exact::symlink_metadata(&copy).is_err() {
            continue;
        }
        let at = dest_dir.join(&item.name);
        match put(&copy, &at) {
            Ok(()) if kind == Transfer::Move => take_away(item, at, tracker),
            Ok(()) => {
                unstage(&mut lock(&staged.landed), &copy, &at);
                let landed = std::mem::take(&mut *lock(&staged.landed));
                let (its, others) = (landed.into_iter()).partition(|(p, ..)| p.starts_with(&at));
                *lock(&staged.landed) = others;
                lock(&tracker.landed).extend::<Vec<Landed>>(its);
                lock(&tracker.results).push((item.src.clone(), at));
            }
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

/// The folders and files of `item` its `copy` has not, but for those `named` already: a folder once
/// for all it holds. A file that is shorter than its source was is none, and goes, or is told if it
/// cannot; nor is one two files, whose names differ by their case only.
fn not_copied(item: &Item, copy: &Path, named: &HashSet<PathBuf>) -> Vec<(PathBuf, Left)> {
    let mut missing = Vec::new();
    let mut gone: HashSet<&Path> = HashSet::new();
    let mut had: HashSet<String> = HashSet::new();
    let dirs = item.tree.dirs.iter().map(|d| (d, None));
    let files = item.tree.files.iter().map(|(f, size)| (f, Some(*size)));
    for (p, file) in dirs.chain(files) {
        if p.parent().is_some_and(|up| gone.contains(up)) {
            gone.insert(p);
            continue;
        }
        let at = counterpart(p, &item.src, copy);
        let mut why = Left::NotCopied;
        let there = match (exact::symlink_metadata(&at), file) {
            (Ok(m), None) => m.is_dir(),
            (Ok(m), Some(size)) if m.is_file() && m.len() < size => {
                if exact::remove_file(&at).is_err() {
                    why = Left::CutShort;
                }
                false
            }
            (Ok(m), Some(_)) => m.is_file(),
            (Err(_), _) => false,
        };
        let known = named.contains(p);
        if there && (known || had.insert(path_key(&at))) {
            continue;
        }
        gone.insert(p);
        if !known || why == Left::CutShort {
            missing.push((p.clone(), why));
        }
    }
    missing
}

/// Whether each file of `copy` is as in `item` by its size and time, or its bytes when the person
/// asked for that check ([`Tracker::verify`]).
fn checks(item: &Item, copy: &Path, tracker: &Tracker) -> bool {
    let of = |p: &Path| counterpart(p, &item.src, copy);
    let files = item.tree.files.iter();
    let pairs: Vec<_> = files.map(|(f, _)| (f.clone(), of(f))).collect();
    // (a check that is stopped finds nothing)
    check(&pairs, tracker.verify, Transfer::Move, tracker).is_empty() && !tracker.cancelled()
}

/// Tells the links of `item` its `copy` does not have, and takes away the empty folder the shell's
/// engine makes of one.
fn links_left(item: &Item, copy: &Path, named: &HashSet<PathBuf>, tracker: &Tracker) {
    let above = item.src.parent().unwrap_or(&item.src);
    for link in &item.tree.links {
        let at = counterpart(link, &item.src, copy);
        let left_out = match exact::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => false,
            // (with something in it, it is what the link leads to)
            Ok(_) => exact::remove_dir(&at).is_ok(),
            Err(_) => !named.contains(link),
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
/// told ([`tell_what_stays`]).
fn take_away(item: &Item, at: PathBuf, tracker: &Tracker) {
    let Item { src, was, tree, .. } = item;
    let files = tree.files.iter().map(|(f, _)| f.clone());
    // (each: one whose source then stays is undone by itself)
    for f in files.clone() {
        tracker.lands(&counterpart(&f, src, &at));
    }
    tracker.sources_go();
    let files_as_copied: Vec<_> = files.clone().zip(was.iter().copied()).collect();
    let mut stay = remove_verified(&files_as_copied, &[]);
    if stay.is_empty() {
        stay = remove_verified(&[], &tree.dirs);
    }
    if stay.is_empty() {
        lock(&tracker.results).push((src.clone(), at));
        return;
    }
    let mut named: Vec<_> = stay.named().collect();
    if named.is_empty() {
        // (something was added to it meanwhile)
        let why = ERROR_DIR_NOT_EMPTY.to_hresult();
        named.push((src.clone(), Left::SourceStays(why)));
    }
    lock(&tracker.left).extend(named);
    let files = files.map(|f| {
        let copy = counterpart(&f, src, &at);
        (f, copy)
    });
    tell_what_stays((src, &at), files.collect(), &tree.dirs, tracker);
}

/// A free name beside `src`: `nom (2).ext`.
fn beside(src: &Path) -> PathBuf {
    let name = src.file_name().unwrap_or_default().to_string_lossy();
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 && !exact::is_dir(src) => name.split_at(at),
        _ => (&*name, ""),
    };
    unique_name(src.parent().unwrap_or(src), stem, ext)
}

#[cfg(test)]
mod tests {
    use super::super::fastrecycle::testing::Scratch;
    use super::*;

    /// One that cannot be taken out of the copy is said to be there.
    #[test]
    fn a_file_cut_short_that_stays_is_told() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = Scratch::new("staging-short");
        let (src, copy) = (s.0.join("d"), s.0.join("c"));
        std::fs::create_dir(&copy).unwrap();
        std::fs::write(copy.join("court"), "12").unwrap();
        let item = Item {
            src: src.clone(),
            name: "c".into(),
            was: Vec::new(),
            tree: Tree {
                files: [(src.join("court"), 4)].into(),
                dirs: [src.clone()].into(),
                ..Tree::default()
            },
        };
        let mut open = std::fs::OpenOptions::new();
        let _held = open.read(true).share_mode(1).open(copy.join("court"));
        let missing = not_copied(&item, &copy, &HashSet::new());
        assert_eq!(missing, [(src.join("court"), Left::CutShort)]);
    }

    /// A file cut short is not one that was copied, nor is one file two of the source.
    #[test]
    fn a_copy_has_each_file_whole() {
        let s = Scratch::new("staging-whole");
        let (src, copy) = (s.0.join("d"), s.0.join("c"));
        std::fs::create_dir_all(copy.join("sous")).unwrap();
        for (f, text) in [("un", "1234"), ("court", "12"), ("long", "123456")] {
            std::fs::write(copy.join(f), text).unwrap();
        }
        let file = |name: &str| (src.join(name), 4);
        let item = Item {
            src: src.clone(),
            name: "c".into(),
            was: Vec::new(),
            tree: Tree {
                files: ["un", "UN", "court", "long", "absent", "su", r"parti\x"]
                    .map(file)
                    .into(),
                dirs: [src.clone(), src.join("sous"), src.join("parti")].into(),
                ..Tree::default()
            },
        };
        let named = HashSet::from([src.join("su")]);
        let missing = not_copied(&item, &copy, &named);
        let want = ["parti", "UN", "court", "absent"].map(|n| src.join(n));
        let missing: Vec<PathBuf> = missing.into_iter().map(|(p, _)| p).collect();
        assert_eq!(missing, want);
        assert!(!copy.join("court").exists());
        // (the one the engine stopped at is the one that is not there)
        let named = HashSet::from([src.join("un")]);
        let missing = not_copied(&item, &copy, &named);
        assert!(missing.iter().all(|(p, _)| *p != src.join("UN")));
    }
}
