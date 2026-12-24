// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/fastdelete.rs at 00303a5, adapted for Hold.

//! Hold's own parallel delete: the files of a tree in parallel, then the emptied folders
//! (deepest first), much faster on SSDs than the shell's engine, which removes one file at a
//! time with a lot of bookkeeping per item. Links and junctions are removed as links (their
//! targets are never entered).
//!
//! In Hold: the permanent delete (Maj Suppr, [`delete_permanent`]), which hands what it
//! cannot remove to the shell's engine, the same with no shell window
//! ([`delete_without_shell`]), and the removal of a finished move's sources
//! ([`remove_verified`]).
//!
//! Blocking: call from a worker thread.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::core::HRESULT;

use super::fileops::{NoErrorBox, Tracker, hresult, lock};
use crate::disk::{DiskKind, disk_kind};
use crate::trace::trace;

fn is_reparse(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

/// A link's own directory bit: std reports junctions and folder symlinks as
/// `is_dir() == false` (they are "symlinks"), but they must be removed with RemoveDirectory.
fn dir_attr(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY.0 != 0
}

/// Removes a file, clearing the read-only attribute if that is what stops it.
fn remove_file(p: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            let mut perm = std::fs::symlink_metadata(p)?.permissions();
            if !perm.readonly() {
                return Err(e);
            }
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            std::fs::set_permissions(p, perm)?;
            std::fs::remove_file(p)
        }
        r => r,
    }
}

/// A folder entry: links / junctions to folders are removed with `remove_dir` (the link only).
fn remove_link_or_dir(p: &Path) -> std::io::Result<()> {
    std::fs::remove_dir(p).or_else(|e| {
        // a read-only folder can't be removed either
        let mut perm = std::fs::symlink_metadata(p)?.permissions();
        if !perm.readonly() {
            return Err(e);
        }
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(p, perm)?;
        std::fs::remove_dir(p)
    })
}

/// What a walk of a tree found.
#[derive(Default)]
struct Walked {
    /// Files, links to files included.
    files: Vec<PathBuf>,
    /// Links and junctions to folders.
    links: Vec<PathBuf>,
    /// Real folders in walk order (parents before children).
    dirs: Vec<PathBuf>,
}

/// Walks `root` without following links.
fn walk(root: &Path, out: &mut Walked) -> std::io::Result<()> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let m = e.metadata()?;
            let p = e.path();
            if is_reparse(&m) {
                if dir_attr(&m) {
                    out.links.push(p);
                } else {
                    out.files.push(p);
                }
            } else if m.is_dir() {
                stack.push(p);
            } else {
                out.files.push(p);
            }
        }
        out.dirs.push(d);
    }
    Ok(())
}

/// Deletes `paths` for good, Hold's way first; what that cannot remove (locked, access
/// denied, a folder it cannot list) goes to the shell's engine, which says why in its own
/// window and can ask for administrator rights. `Ok(false)` after a cancel. With no shell
/// window, what is left is a [`PartlyDone`](super::engine_guard::PartlyDone) error. An item that
/// is no longer the one meant ([`Tracker::still`]) stays, in [`Tracker::changed`]. A quiet operation
/// ([`Tracker::quiet`]) never goes to the shell: what is left is in [`Tracker::failures`].
///
/// # Errors
///
/// What the shell's engine said, or `PartlyDone` with no shell.
pub fn delete_permanent(
    paths: &[PathBuf],
    tracker: Arc<Tracker>,
    threads: usize,
) -> anyhow::Result<bool> {
    let Some((mut left, refused)) = delete_own(paths, &tracker, threads) else {
        return Ok(false);
    };
    // (looked at again: the engine takes what is there)
    left.retain(|p| !tracker.no_longer(p));
    if left.is_empty() {
        return Ok(true);
    }
    if tracker.quiet {
        let why = reasons(&left, refused);
        let denied = ERROR_ACCESS_DENIED.to_hresult();
        let failed = left.into_iter().map(|p| {
            let why = why.get(&p).copied().unwrap_or(denied);
            (why, Some(p))
        });
        lock(&tracker.failures).extend(failed);
        return Ok(true);
    }
    trace!("fastdelete: {} item(s) left to the shell", left.len());
    super::fileops::delete_through_engine(&left, true, tracker)
}

/// Why each item of `left` stayed: the first of `refused` that is it, or in it.
fn reasons(left: &[PathBuf], refused: Refused) -> HashMap<PathBuf, HRESULT> {
    let tops: HashSet<&Path> = left.iter().map(PathBuf::as_path).collect();
    let mut why = HashMap::new();
    for (p, code) in refused {
        if let Some(top) = p.ancestors().find(|up| tops.contains(up)) {
            why.entry(top.to_path_buf()).or_insert(code);
        }
    }
    why
}

/// Deletes `paths` for good with no shell window to hand anything to (`engine_guard`): what
/// cannot be removed stays where it is and the answer is `false` (also after a cancel: the
/// caller looks at the tracker to tell them apart). An item that is already gone counts as
/// deleted.
pub fn delete_without_shell(paths: &[PathBuf], tracker: &Tracker, threads: usize) -> bool {
    delete_own(paths, tracker, threads).is_some_and(|(left, _)| left.is_empty())
}

/// What Windows refused to remove, and its codes, in the order it was tried.
type Refused = Vec<(PathBuf, HRESULT)>;

/// Hold's own parallel delete: the items of `paths` that are still there afterwards, and, for a
/// quiet operation, what was refused of them (`None` after a cancel). An item that is already gone
/// counts as deleted.
fn delete_own(
    paths: &[PathBuf],
    tracker: &Tracker,
    threads: usize,
) -> Option<(Vec<PathBuf>, Refused)> {
    let refused = Mutex::new(Refused::new());
    let note = |p: &Path, e: &std::io::Error| {
        if tracker.quiet {
            lock(&refused).push((p.to_path_buf(), hresult(e)));
        }
    };
    let mut w = Walked::default();
    let mut trees: Vec<(&PathBuf, Walked)> = Vec::new();
    let mut unlisted = Vec::new();
    for p in paths {
        let m = match std::fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                tracker.no_longer(p);
                continue;
            }
            Err(e) => {
                note(p, &e);
                unlisted.push(p.clone());
                continue;
            }
        };
        if is_reparse(&m) {
            if dir_attr(&m) {
                w.links.push(p.clone());
            } else {
                w.files.push(p.clone());
            }
        } else if m.is_dir() {
            let mut one = Walked::default();
            if let Err(e) = walk(p, &mut one) {
                note(p, &e);
                // can't list it all (access denied somewhere): it stays whole
                unlisted.push(p.clone());
                continue;
            }
            trees.push((p, one));
        } else {
            w.files.push(p.clone());
        }
    }
    // the items asked for, when each is to be looked at before it goes (Hold): the folders now that
    // all is listed, the files and the links at their turn
    let asked: HashSet<&Path> = match tracker.still {
        Some(_) => paths.iter().map(PathBuf::as_path).collect(),
        None => HashSet::new(),
    };
    for (top, one) in trees {
        if !tracker.no_longer(top) {
            w.files.extend(one.files);
            w.links.extend(one.links);
            w.dirs.extend(one.dirs);
        }
    }
    let stays = |p: &Path| asked.contains(p) && tracker.no_longer(p);
    let total = (w.files.len() + w.links.len() + w.dirs.len()).max(1);
    let done = AtomicUsize::new(0);
    let next = AtomicUsize::new(0);
    let report = |name: Option<String>| {
        let d = done.load(Ordering::Relaxed).min(total);
        (tracker.on_progress)(1000, u32::try_from(d * 1000 / total).unwrap_or(1000), name);
    };
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, w.files.len().max(1)) {
            s.spawn(|| {
                let _no_box = NoErrorBox::when(tracker.quiet);
                while !tracker.cancelled() {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = w.files.get(i) else { return };
                    if !stays(f)
                        && let Err(e) = remove_file(f)
                    {
                        trace!("fastdelete: {} ({e})", f.display());
                        note(f, &e);
                    }
                    let n = done.fetch_add(1, Ordering::Relaxed);
                    if n.is_multiple_of(128) {
                        report(f.file_name().map(|n| n.to_string_lossy().into_owned()));
                    }
                }
            });
        }
    });
    if tracker.cancelled() {
        return None;
    }
    for l in &w.links {
        if !stays(l)
            && let Err(e) = remove_link_or_dir(l)
        {
            trace!("fastdelete: link {} ({e})", l.display());
            note(l, &e);
        }
        done.fetch_add(1, Ordering::Relaxed);
    }
    // deepest first: walk order puts parents before their children
    for d in w.dirs.iter().rev() {
        if let Err(e) = remove_link_or_dir(d) {
            trace!("fastdelete: dir {} ({e})", d.display());
            note(d, &e);
        }
        done.fetch_add(1, Ordering::Relaxed);
    }
    report(None);
    let changed: HashSet<PathBuf> = lock(&tracker.changed).iter().cloned().collect();
    let left = paths
        .iter()
        .filter(|p| !changed.contains(*p))
        .filter(|p| unlisted.contains(p) || std::fs::symlink_metadata(p).is_ok())
        .cloned()
        .collect();
    let refused = std::mem::take(&mut *lock(&refused));
    Some((left, refused))
}

/// Removes the source of a finished move: exactly the `files` that were verified at the
/// destination, then `dirs` (parents before children in the list) deepest first, and only
/// when empty. Something added to the source meanwhile is never touched; its folder then
/// stays. `true` when everything listed is gone.
pub fn remove_verified(files: &[PathBuf], dirs: &[PathBuf]) -> bool {
    let next = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let threads =
        threads_for(dirs.first().map_or(files, std::slice::from_ref)).min(files.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(e) = remove_file(f) {
                        trace!("move: source {} kept ({e})", f.display());
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    for d in dirs.iter().rev() {
        // remove_dir refuses a folder that isn't empty: whatever appeared there stays
        if remove_link_or_dir(d).is_err() {
            failed.fetch_add(1, Ordering::Relaxed);
        }
    }
    failed.load(Ordering::Relaxed) == 0
}

/// Thread count for deleting under `paths`: SSDs like many at once, spinning disks don't.
pub fn threads_for(paths: &[PathBuf]) -> usize {
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    match paths.first().map(|p| disk_kind(p)) {
        Some(DiskKind::Hdd | DiskKind::UsbStick) => 2,
        Some(DiskKind::NvmeSsd | DiskKind::DramlessSsd | DiskKind::SataSsd) => cores.clamp(2, 16),
        _ => cores.clamp(2, 8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn deletes_tree_but_not_link_targets() {
        let base = std::env::temp_dir().join(format!("hold-fastdel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let victim = base.join("à supprimer");
        let keep = base.join("à garder");
        std::fs::create_dir_all(victim.join("a/b/c")).unwrap();
        std::fs::create_dir_all(&keep).unwrap();
        std::fs::write(keep.join("important.txt"), b"ne pas toucher").unwrap();
        for i in 0..500 {
            std::fs::write(victim.join(format!("a/b/c/f{i}.txt")), b"x").unwrap();
        }
        let ro = victim.join("a/lecture seule.txt");
        std::fs::write(&ro, b"ro").unwrap();
        let mut perm = std::fs::metadata(&ro).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&ro, perm).unwrap();
        // a junction inside the victim pointing at the folder to keep (no admin needed)
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(victim.join("lien"))
            .arg(&keep)
            .output()
            .is_ok_and(|o| o.status.success());
        if !made {
            eprintln!("mklink /J did not run here: the junction is left out");
        }
        let lone = base.join("seul.txt");
        std::fs::write(&lone, b"1").unwrap();
        let t = Tracker::new(Box::new(|_, _, _| {}), Arc::new(AtomicBool::new(false)));
        assert!(delete_without_shell(
            &[victim.clone(), lone.clone(), base.join("absent")],
            &t,
            8
        ));
        assert!(!victim.exists() && !lone.exists());
        assert_eq!(
            std::fs::read(keep.join("important.txt")).unwrap(),
            b"ne pas toucher"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Maj Suppr: a tree goes in parallel; a junction and a file link inside it go as links,
    /// their targets stay whole; read-only files go too.
    #[test]
    fn delete_permanent_parallel_removes_links_as_links() {
        let base = std::env::temp_dir().join(format!("hold-permdel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let victim = base.join("victime");
        let keep = base.join("garder");
        std::fs::create_dir_all(victim.join(r"a\b")).unwrap();
        std::fs::create_dir_all(keep.join("dedans")).unwrap();
        std::fs::write(keep.join(r"dedans\important.txt"), b"garde").unwrap();
        for i in 0..2000 {
            std::fs::write(victim.join(format!(r"a\b\f{i}.txt")), b"x").unwrap();
        }
        let ro = victim.join("lecture seule.txt");
        std::fs::write(&ro, b"ro").unwrap();
        let mut perm = std::fs::metadata(&ro).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&ro, perm).unwrap();
        let junction = victim.join("jonction");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&keep)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(made, "mklink /J needs no rights");
        // a file link needs a right (developer mode or administrator): left out without it
        let file_link = victim.join("lien.txt");
        let linked =
            std::os::windows::fs::symlink_file(keep.join(r"dedans\important.txt"), &file_link)
                .is_ok();
        // a junction given on its own goes as a link too
        let lone_junction = base.join("jonction seule");
        assert!(
            std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&lone_junction)
                .arg(&keep)
                .output()
                .is_ok_and(|o| o.status.success())
        );
        let seen = Arc::new(AtomicUsize::new(0));
        let s2 = seen.clone();
        let t = Arc::new(Tracker::new(
            Box::new(move |_, _, _| {
                s2.fetch_add(1, Ordering::Relaxed);
            }),
            Arc::new(AtomicBool::new(false)),
        ));
        let ok = delete_permanent(&[victim.clone(), lone_junction.clone()], t, 8).unwrap();
        assert!(ok);
        assert!(!victim.exists() && !lone_junction.exists());
        assert_eq!(
            std::fs::read(keep.join(r"dedans\important.txt")).unwrap(),
            b"garde",
            "the link targets stay whole (file link made: {linked})"
        );
        assert!(seen.load(Ordering::Relaxed) > 0, "progress was reported");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A cancel before the start leaves everything and answers `false`.
    /// An item is looked at just before it goes: one that is not what the asker saw stays, whole,
    /// and is not left to the shell's engine either; what is in a folder is not asked about.
    #[test]
    fn delete_permanent_leaves_what_changed() {
        let base = std::env::temp_dir().join(format!("hold-permdel-still-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = ["a.txt", "b.txt", "dossier", "autre", "absent"].map(|n| base.join(n));
        for dir in &paths[2..4] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("dedans.txt"), b"x").unwrap();
        }
        for file in &paths[..2] {
            std::fs::write(file, b"x").unwrap();
        }
        let mut t = Tracker::new(Box::new(|_, _, _| {}), Arc::default());
        let (top, stay) = (paths.clone(), [paths[1].clone(), paths[3].clone()]);
        t.still = Some(Box::new(move |p, _| {
            assert!(top.iter().any(|t| t == p), "asked about {}", p.display());
            !stay.iter().any(|s| s == p)
        }));
        let t = Arc::new(t);
        assert!(delete_permanent(&paths, t.clone(), 4).unwrap());
        assert!(!paths[0].exists() && !paths[2].exists());
        assert!(paths[1].exists() && paths[3].join("dedans.txt").exists());
        let mut changed = lock(&t.changed).clone();
        changed.sort();
        let mut want = [1, 3, 4].map(|i| paths[i].clone());
        want.sort();
        assert_eq!(changed, want);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn delete_permanent_cancelled_touches_nothing() {
        let base = std::env::temp_dir().join(format!("hold-permdel-c-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("a.txt"), b"a").unwrap();
        let t = Arc::new(Tracker::new(
            Box::new(|_, _, _| {}),
            Arc::new(AtomicBool::new(true)),
        ));
        assert!(!delete_permanent(&[base.join("a.txt")], t, 4).unwrap());
        assert!(base.join("a.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
