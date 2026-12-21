// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/fastdelete.rs at 00303a5, adapted for Hold.

//! Hold's own parallel delete: the files of a tree in parallel, then the emptied folders
//! (deepest first), much faster on SSDs than the shell's engine, which removes one file at a
//! time with a lot of bookkeeping per item. Links and junctions are removed as links (their
//! targets are never entered).
//!
//! Reduced for Hold (lot 3, task 1): the removal of a finished move's sources
//! ([`remove_verified`]) and the delete with no shell window ([`delete_without_shell`]).
//! The permanent delete with the shell's engine for what fails here comes with task 2.
//!
//! Blocking: call from a worker thread.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::fileops::Tracker;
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

/// Deletes `paths` for good with no shell window to hand anything to (`engine_guard`): what
/// cannot be removed stays where it is and the answer is `false` (also after a cancel: the
/// caller looks at the tracker to tell them apart). An item that is already gone counts as
/// deleted.
pub fn delete_without_shell(paths: &[PathBuf], tracker: &Tracker, threads: usize) -> bool {
    let mut w = Walked::default();
    let mut unlisted = false;
    for p in paths {
        let m = match std::fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                unlisted = true;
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
            if walk(p, &mut one).is_err() {
                // can't list it all (access denied somewhere): it stays whole
                unlisted = true;
                continue;
            }
            w.files.extend(one.files);
            w.links.extend(one.links);
            w.dirs.extend(one.dirs);
        } else {
            w.files.push(p.clone());
        }
    }
    let total = (w.files.len() + w.links.len() + w.dirs.len()).max(1);
    let done = AtomicUsize::new(0);
    let next = AtomicUsize::new(0);
    let report = |name: Option<String>| {
        let d = done.load(Ordering::Relaxed).min(total);
        (tracker.on_progress)(1000, (d * 1000 / total) as u32, name);
    };
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, w.files.len().max(1)) {
            s.spawn(|| {
                while !tracker.cancelled() {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = w.files.get(i) else { return };
                    if let Err(e) = remove_file(f) {
                        trace!("fastdelete: {} ({e})", f.display());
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
        return false;
    }
    for l in &w.links {
        if let Err(e) = remove_link_or_dir(l) {
            trace!("fastdelete: link {} ({e})", l.display());
        }
        done.fetch_add(1, Ordering::Relaxed);
    }
    // deepest first: walk order puts parents before their children
    for d in w.dirs.iter().rev() {
        if let Err(e) = remove_link_or_dir(d) {
            trace!("fastdelete: dir {} ({e})", d.display());
        }
        done.fetch_add(1, Ordering::Relaxed);
    }
    report(None);
    !unlisted && !paths.iter().any(|p| std::fs::symlink_metadata(p).is_ok())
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
    use std::sync::Arc;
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
}
