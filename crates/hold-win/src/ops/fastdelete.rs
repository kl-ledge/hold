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

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
};
use windows::core::HRESULT;

use super::fileops::{Left, NoErrorBox, Tracker, hresult, lock};
use crate::disk::{DiskKind, disk_kind};
use crate::exact;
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
    match exact::remove_file(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            let mut perm = exact::symlink_metadata(p)?.permissions();
            if !perm.readonly() {
                return Err(e);
            }
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            exact::set_permissions(p, perm)?;
            exact::remove_file(p)
        }
        r => r,
    }
}

/// A folder entry: links / junctions to folders are removed with `remove_dir` (the link only).
fn remove_link_or_dir(p: &Path) -> std::io::Result<()> {
    exact::remove_dir(p).or_else(|e| {
        // a read-only folder can't be removed either
        let mut perm = exact::symlink_metadata(p)?.permissions();
        if !perm.readonly() {
            return Err(e);
        }
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        exact::set_permissions(p, perm)?;
        exact::remove_dir(p)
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
        for e in exact::read_dir(&d)? {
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
        let m = match exact::symlink_metadata(p) {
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
        .filter(|p| unlisted.contains(p) || exact::symlink_metadata(p).is_ok())
        .cloned()
        .collect();
    let refused = std::mem::take(&mut *lock(&refused));
    Some((left, refused))
}

/// A file as it was when a move copied it: its size, its time to the last digit, and its number where
/// the file system gives one (an editor may save by putting another file in its place).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsCopied {
    size: u64,
    written: u64,
    id: Option<(u32, u64)>,
}

impl AsCopied {
    /// The file at `p` as it is now, a link not followed.
    ///
    /// # Errors
    ///
    /// Windows' refusal.
    pub fn now(p: &Path) -> std::io::Result<Self> {
        Self::of(&open(p, 0, SHARE_ALL)?)
    }

    /// From a handle: what a folder lists of a file being written can be late.
    fn of(f: &std::fs::File) -> std::io::Result<Self> {
        use std::os::windows::fs::MetadataExt;
        let m = f.metadata()?;
        let id = crate::archive_sys::file_id(f).ok();
        Ok(Self {
            size: m.file_size(),
            written: m.last_write_time(),
            id: id.filter(|(_, index)| *index != 0 && *index != u64::MAX),
        })
    }

    fn same(&self, now: &Self) -> bool {
        let id = self.id.zip(now.id).is_none_or(|(a, b)| a == b);
        id && self.size == now.size && self.written == now.written
    }
}

const SHARE_READ: u32 = 1;
const SHARE_DELETE: u32 = 4;
const SHARE_ALL: u32 = 7;

/// Opens the file `p` itself, not what a link leads to, to look at it and with `rights`.
fn open(p: &Path, rights: u32, share: u32) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | rights)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(exact::exact(p))
}

/// Whether `e` is of a file system that does not know what was asked of it, and refuses nothing.
fn not_known(e: &std::io::Error) -> bool {
    const INVALID_FUNCTION: i32 = 1;
    const NOT_SUPPORTED: i32 = 50;
    const INVALID_PARAMETER: i32 = 87;
    matches!(
        e.raw_os_error(),
        Some(INVALID_FUNCTION | NOT_SUPPORTED | INVALID_PARAMETER)
    )
}

/// Whether `e` says that a program has the file open in a way that keeps it.
fn in_use(e: &std::io::Error) -> bool {
    let codes = [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION];
    let code = e.raw_os_error();
    code.is_some_and(|code| codes.iter().any(|c| c.0.cast_signed() == code))
}

/// Removes the file `p` if it is still as it `was`; `false`, and it stays, when it changed, when a
/// program has it open to write, or when nothing says how it was. It is looked at and removed by one
/// handle, which lets nobody open it to write between the two; where that fails, whatever the
/// reason, it is given the look, then the removal by name, whose error is the one that counts. A
/// file in use is no such failure: it stays.
fn remove_unchanged(p: &Path, was: Option<&AsCopied>) -> std::io::Result<bool> {
    remove_unchanged_by(p, was, &remove_open)
}

/// [`remove_unchanged`], with what removes a file by the handle it is open on.
fn remove_unchanged_by(
    p: &Path,
    was: Option<&AsCopied>,
    by_handle: &dyn Fn(&std::fs::File, &Path) -> std::io::Result<()>,
) -> std::io::Result<bool> {
    const DELETE: u32 = 0x0001_0000;
    let Some(was) = was else { return Ok(false) };
    let f = match open(p, DELETE, SHARE_READ | SHARE_DELETE) {
        Ok(f) => f,
        Err(e) if in_use(&e) => return kept_by_a_writer(p, DELETE, e),
        Err(_) => return remove_by_name(p, was),
    };
    if !AsCopied::of(&f)?.same(was) {
        return Ok(false);
    }
    match by_handle(&f, p) {
        Ok(()) => Ok(true),
        Err(e) if in_use(&e) => Err(e),
        Err(e) => {
            trace!("move: source {} by its name ({e})", p.display());
            drop(f);
            remove_by_name(p, was)
        }
    }
}

/// [`remove_unchanged`] in two steps, for a file system that cannot do it in one.
fn remove_by_name(p: &Path, was: &AsCopied) -> std::io::Result<bool> {
    const FILE_READ_DATA: u32 = 1;
    // (opened to read, which one who writes keeps it from; not merely to look at)
    let now = match open(p, FILE_READ_DATA, SHARE_READ | SHARE_DELETE) {
        Ok(f) => AsCopied::of(&f)?,
        Err(e) if in_use(&e) => return kept_by_a_writer(p, FILE_READ_DATA, e),
        Err(_) => AsCopied::now(p)?,
    };
    match now.same(was) {
        true => remove_file(p).map(|()| true),
        false => Ok(false),
    }
}

/// The file `p` did not open with `rights`, being in use (`e`): `false` when that is only for one
/// who writes it, who may change it; else the error.
fn kept_by_a_writer(p: &Path, rights: u32, e: std::io::Error) -> std::io::Result<bool> {
    match open(p, rights, SHARE_ALL) {
        Ok(_) => Ok(false),
        Err(_) => Err(e),
    }
}

/// `e` by Windows' own code: an `io::Error` made of it directly has another, of no known kind.
fn plain_code(e: windows::core::Error) -> std::io::Error {
    std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

/// Removes the file `f` is open on, at `p`, read-only or not: it goes as `f` closes.
fn remove_open(f: &std::fs::File, p: &Path) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
        FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX,
        FILE_DISPOSITION_INFO_EX_FLAGS, FileDispositionInfo, FileDispositionInfoEx,
        SetFileInformationByHandle,
    };
    let h = HANDLE(f.as_raw_handle());
    let at_once = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0
                | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0
                | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0,
        ),
    };
    // SAFETY: `h` is a handle open for DELETE that outlives the call; `at_once` is the structure of
    // this class, whose size is given.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileinformationbyhandle
    let done = unsafe {
        SetFileInformationByHandle(
            h,
            FileDispositionInfoEx,
            std::ptr::from_ref(&at_once).cast(),
            size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
    };
    let Err(e) = done else { return Ok(()) };
    let e = plain_code(e);
    if !not_known(&e) {
        return Err(e);
    }
    // (FAT, exFAT, some shares)
    let as_it_closes = FILE_DISPOSITION_INFO { DeleteFile: true };
    let plain = || {
        // SAFETY: as above, with the structure of the other class.
        unsafe {
            SetFileInformationByHandle(
                h,
                FileDispositionInfo,
                std::ptr::from_ref(&as_it_closes).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        }
        .map_err(plain_code)
    };
    match plain() {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            let mut perm = f.metadata()?.permissions();
            if !perm.readonly() {
                return Err(e);
            }
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            exact::set_permissions(p, perm)?;
            plain()
        }
        done => done,
    }
}

/// What [`remove_verified`] left.
#[derive(Debug, Default)]
pub struct Stay {
    /// The files that are no longer as they were copied, or that a program has open to write.
    pub changed: Vec<PathBuf>,
    /// The files, and the empty folders, that Windows did not let go, with its code.
    pub refused: Vec<(PathBuf, HRESULT)>,
    /// A folder stays for what is in it: one of these, or something that is not of the list.
    pub not_empty: bool,
}

impl Stay {
    /// Whether all went.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.refused.is_empty() && !self.not_empty
    }

    /// Each file and folder named, with why, for [`Tracker::left`].
    pub fn named(self) -> impl Iterator<Item = (PathBuf, Left)> {
        let changed = self.changed.into_iter().map(|p| (p, Left::Changed));
        let refused = self.refused.into_iter();
        changed.chain(refused.map(|(p, why)| (p, Left::SourceStays(why))))
    }
}

/// Removes the source of a finished move: exactly the `files` that were verified at the
/// destination, each only if it is still as it was copied ([`AsCopied`]; looked at as it goes, for an
/// edit saved since the check is in no copy), then `dirs` (parents before children in the list)
/// deepest first, and only when empty. Something added to the source meanwhile is never touched; its
/// folder then stays. Gives what stays of what is listed; what is no longer there does not.
pub fn remove_verified(files: &[(PathBuf, Option<AsCopied>)], dirs: &[PathBuf]) -> Stay {
    let next = AtomicUsize::new(0);
    let stay = Mutex::new(Stay::default());
    let absent = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    let first = files.first().map(|(f, _)| f);
    let threads = threads_for(dirs.first().or(first).map_or(&[], std::slice::from_ref))
        .min(files.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((f, was)) = files.get(i) else { return };
                    match remove_unchanged(f, was.as_ref()) {
                        Ok(true) => {}
                        Ok(false) => {
                            trace!("move: source {} changed, kept", f.display());
                            lock(&stay).changed.push(f.clone());
                        }
                        Err(e) if absent(&e) => {}
                        Err(e) => {
                            trace!("move: source {} kept ({e})", f.display());
                            lock(&stay).refused.push((f.clone(), hresult(&e)));
                        }
                    }
                }
            });
        }
    });
    let mut stay = std::mem::take(&mut *lock(&stay));
    for d in dirs.iter().rev() {
        // remove_dir refuses a folder that isn't empty: whatever appeared there stays
        match remove_link_or_dir(d) {
            Err(e) if !absent(&e) => {
                let holds = exact::read_dir(d).is_ok_and(|mut in_it| in_it.next().is_some());
                if holds {
                    stay.not_empty = true;
                } else {
                    trace!("move: source folder {} kept ({e})", d.display());
                    stay.refused.push((d.clone(), hresult(&e)));
                }
            }
            _ => {}
        }
    }
    stay.changed.sort_unstable();
    stay.refused.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    stay
}

/// Tells a move whose source `from`, copied at `to`, did not all go: of its `files`, each with its
/// copy, those that went are results, which their undo puts back; the copies of the others stay
/// ([`Tracker::copies`]). When nothing went, that is the whole copy.
pub fn tell_what_stays(
    (from, to): (&Path, &Path),
    files: Vec<(PathBuf, PathBuf)>,
    dirs: &[PathBuf],
    tracker: &Tracker,
) {
    let is_gone = |p: &Path| {
        exact::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    let (gone, stay): (Vec<_>, Vec<_>) = files.into_iter().partition(|(f, _)| is_gone(f));
    if gone.is_empty() && !dirs.iter().any(|d| is_gone(d)) {
        lock(&tracker.copies).push((from.to_path_buf(), to.to_path_buf()));
        return;
    }
    lock(&tracker.results).extend(gone);
    lock(&tracker.copies).extend(stay);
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

    /// Only the file that was copied goes: read-only too, but not one edited, not another in its
    /// place that looks the same, nor one nothing is known of.
    #[test]
    fn only_the_file_copied_is_removed() {
        let s = super::super::fastrecycle::testing::Scratch::new("as-copied");
        let at = s.0.join("a.txt");
        let write = |text: &str| std::fs::write(&at, text).unwrap();
        let readonly = |on| {
            let mut perm = std::fs::metadata(&at).unwrap().permissions();
            perm.set_readonly(on);
            std::fs::set_permissions(&at, perm).unwrap();
        };
        write("un");
        let was = AsCopied::now(&at).unwrap();
        assert!(!remove_unchanged(&at, None).unwrap());
        // (as an editor that saves by another file)
        let other = s.0.join("b.txt");
        std::fs::write(&other, "un").unwrap();
        let time = std::fs::metadata(&at).unwrap().modified().unwrap();
        let f = std::fs::File::options().write(true).open(&other).unwrap();
        f.set_modified(time).unwrap();
        drop(f);
        std::fs::rename(&other, &at).unwrap();
        assert!(!remove_unchanged(&at, Some(&was)).unwrap());
        let was = AsCopied::now(&at).unwrap();
        write("deux");
        assert!(!remove_unchanged(&at, Some(&was)).unwrap());
        let was = AsCopied::now(&at).unwrap();
        readonly(true);
        assert!(remove_unchanged(&at, Some(&was)).unwrap());
        assert!(!at.exists());
        assert!(remove_unchanged(&at, Some(&was)).is_err());
    }

    /// A file system that cannot do it by a handle (WSL's, some shares) is known by its code.
    #[test]
    fn a_file_system_that_does_not_know_is_no_refusal() {
        use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, WIN32_ERROR};
        let of = |code: WIN32_ERROR| plain_code(windows::core::Error::from(code.to_hresult()));
        assert!(not_known(&of(ERROR_INVALID_PARAMETER)));
        assert!(!not_known(&of(ERROR_ACCESS_DENIED)));
        let denied = std::io::ErrorKind::PermissionDenied;
        assert_eq!(of(ERROR_ACCESS_DENIED).kind(), denied);
    }

    /// Whatever the removal by the handle answers, the former one is tried, on a file still as it was
    /// copied; but for a file in use, which stays.
    #[test]
    fn a_removal_that_fails_is_tried_the_former_way() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = super::super::fastrecycle::testing::Scratch::new("as-copied-code");
        let at = s.0.join("a.txt");
        let new = || {
            std::fs::write(&at, "un").unwrap();
            AsCopied::now(&at).unwrap()
        };
        let fails = |code: i32| std::io::Error::from_raw_os_error(code);
        // (ERROR_INVALID_LEVEL, which some servers answer, then one nobody expects)
        for code in [124, 1359] {
            let was = new();
            let gone = remove_unchanged_by(&at, Some(&was), &|_, _| Err(fails(code)));
            assert!(gone.unwrap() && !at.exists(), "{code}");
        }
        // changed as soon as the handle that kept others from it is closed
        let was = new();
        let time = std::fs::metadata(&at).unwrap().modified().unwrap();
        let edited = remove_unchanged_by(&at, Some(&was), &|f, _| {
            let later = time + std::time::Duration::from_secs(1);
            let writable = std::fs::File::options()
                .access_mode(0x100)
                .open(&at)
                .unwrap();
            writable.set_modified(later).unwrap();
            let _ = f;
            Err(fails(124))
        });
        assert!(!edited.unwrap() && at.exists());
        // in use
        let was = new();
        let used = remove_unchanged_by(&at, Some(&was), &|_, _| Err(fails(32)));
        assert_eq!(used.unwrap_err().raw_os_error(), Some(32));
        assert!(at.exists());
        // a program opens it to write, and lets it be removed, before the former way
        let was = new();
        let writer = Mutex::new(None);
        let open = std::fs::File::options()
            .write(true)
            .share_mode(SHARE_ALL)
            .open(&at)
            .unwrap();
        *lock(&writer) = Some(open);
        assert!(!remove_unchanged_by(&at, Some(&was), &|_, _| Err(fails(124))).unwrap());
        assert!(!remove_by_name(&at, &was).unwrap());
        assert!(at.exists());
        drop(writer);
        assert!(remove_by_name(&at, &was).unwrap());
    }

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
