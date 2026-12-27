// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/fastcopy.rs at 00303a5, adapted for Hold.

//! Hold's copy and move engine: many files at once with `CopyFile2` (attributes, times and
//! alternate data streams come along), instead of the shell engine's one-file-at-a-time
//! pipeline. Names that already exist at the destination are handled here too: folders
//! merge, and every clashing file is put to the person once, in one list (replace, skip,
//! keep both or another name).
//!
//! * The plan is made before anything is written.
//! * Moves on one volume are renames (instant); onto another volume a copy, after which each
//!   source file is deleted only once its copy has the same size and time.
//! * "Replace" copies to a temporary name first and swaps it in at the end, so a failed or
//!   cancelled copy never costs the file that was there. Just before the swap the old file
//!   is offered to [`Tracker::on_replaced`], which keeps it in the Recycle Bin
//!   ([`Tracker::keeping_replaced_in_bin`]).
//! * A new file of 256 KB or more too is written under a temporary name (added for Hold): cut by the end of Windows,
//!   it never passes for a whole one. What is left then is a `.holdpart`.
//! * A "Replace" that was answered about one file ([`Resolve::ReplaceOnly`]) replaces no other
//!   (added for Hold): the file is looked at again just before the swap.
//! * A copy into the items' own folder names each copy `name (2).ext` (rustyfiles left this
//!   to the shell's "name - Copy").
//! * Small files are spread over folders: threads writing into the same folder wait on its
//!   lock.
//! * Pause, the speed limit and byte-accurate progress run in CopyFile2's progress callback.
//! * With [`Tracker::verify`], each copy is read back past the cache and compared with its
//!   source; a copy that differs stays, a move keeps its source.
//!
//! Left to the shell engine, so behaviour stays Explorer's where it matters: items containing
//! links or junctions, paths that are not plain file system paths, and files that fail here
//! (access denied, in use, …), retried through the shell at the end, which can ask for
//! elevation. A quiet operation (an agent's, [`Tracker::quiet`]) leaves it only the first two, and
//! only what it can do without a window: what fails here is told with Windows' reason.
//!
//! * Each run is journaled ([`set_journal_dir`]): one cut off by a crash, the end of Windows or
//!   Hold's closing is found at the next start ([`interrupted`]), then carried on ([`resume`]) or
//!   forgotten ([`discard`]). Added for Hold: a run that Hold's closing stops keeps its journal
//!   ([`Tracker::exiting`]), and its temporary files are named after the journal, which finds
//!   them again.
//!
//! Left out of rustyfiles' engine for Hold: the copies restarted midway, the disk kinds chosen by
//! hand and the WSL download marks. Without [`Tracker::verify`], a move still checks size and time
//! before it deletes a source.
//!
//! Blocking: call from a worker thread.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Foundation::{
    E_FAIL, ERROR_ACCESS_DENIED, ERROR_INVALID_NAME, ERROR_SHARING_VIOLATION, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    COPY_FILE_FAIL_IF_EXISTS, COPYFILE_FLAGS, COPYFILE2_CALLBACK_CHUNK_FINISHED,
    COPYFILE2_EXTENDED_PARAMETERS, COPYFILE2_MESSAGE, COPYFILE2_MESSAGE_ACTION,
    COPYFILE2_PROGRESS_CANCEL, COPYFILE2_PROGRESS_CONTINUE, CopyFile2, DELETE,
    FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_MODE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FileRenameInfoEx, GetFileAttributesW, MOVE_FILE_FLAGS, MOVEFILE_REPLACE_EXISTING, MoveFileExW,
    SetFileAttributesW, SetFileInformationByHandle,
};
use windows::core::{HRESULT, PCWSTR};

use super::engine_guard::{self as guard, NoShellEngine, PartlyDone};
use super::fastdelete::{AsCopied, Stay, remove_verified, tell_what_stays};
use super::fileops::{self, Left, NoRoom, Tracker, Transfer, lock, path_key};
use crate::disk::{DiskKind, disk_kind};
use crate::exact;
use crate::trace::trace;
use crate::wide::long_path;

/// Files above this size are started first (they set the pace; small ones fill the gaps).
const BIG: u64 = 8 << 20;
/// A rename counts like this many bytes of progress.
const RENAME_WEIGHT: u64 = 64 << 10;
/// Sources at least this big are held while they are copied ([`hold_source`]).
const HOLD_MIN: u64 = 1 << 20;
/// New files at least this big are written under a temporary name ([`part_name`]). A smaller one is
/// written in one go: the rename added half again to the time of a copy of 4 KB files (4.4 s, then
/// 6.9 s for 4,000), against a cut that would have to fall during that one write (short, but for a
/// slow share).
const PART_MIN: u64 = 256 << 10;

/// A name that already exists at the destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The item that arrives.
    pub src: PathBuf,
    /// The item there.
    pub dst: PathBuf,
    /// Whether the arriving item is a folder.
    pub src_dir: bool,
    /// Whether the item there is a folder.
    pub dst_dir: bool,
    /// The arriving file's size (0 for a folder).
    pub src_size: u64,
    /// The size of the file there (0 for a folder).
    pub dst_size: u64,
    /// The arriving item's modification time.
    pub src_time: Option<SystemTime>,
    /// The modification time of the item there.
    pub dst_time: Option<SystemTime>,
}

impl Conflict {
    /// A file against a folder (or the other way round): it can't replace, only skip or keep
    /// both.
    pub fn mismatched(&self) -> bool {
        self.src_dir != self.dst_dir
    }

    /// What it says of the arriving item.
    pub fn arriving(&self) -> Seen {
        Seen {
            dir: self.src_dir,
            size: self.src_size,
            time: self.src_time,
        }
    }

    /// What it says of the item there.
    pub fn there(&self) -> Seen {
        Seen {
            dir: self.dst_dir,
            size: self.dst_size,
            time: self.dst_time,
        }
    }
}

/// What a conflict shows of an item: enough to see that another one took its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    /// A folder.
    pub dir: bool,
    /// Its size; of no meaning for a folder.
    pub size: u64,
    /// Its modification time.
    pub time: Option<SystemTime>,
}

impl Seen {
    /// What is at `p` now; `None` when nothing is.
    ///
    /// # Errors
    ///
    /// It cannot be looked at.
    pub fn now(p: &Path) -> std::io::Result<Option<Self>> {
        match exact::symlink_metadata(crate::wide::verbatim(p)) {
            Ok(m) => Ok(Some(Self {
                dir: m.is_dir(),
                size: if m.is_dir() { 0 } else { m.len() },
                time: m.modified().ok(),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether both are one item, as far as a conflict tells: times to the millisecond, which is
    /// what a listing and a look at the file agree on everywhere.
    pub fn same(&self, other: &Self) -> bool {
        let ms = |t: Option<SystemTime>| {
            t.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_millis())
        };
        self.dir == other.dir
            && (self.dir || self.size == other.size)
            && ms(self.time) == ms(other.time)
    }
}

/// The answer to one conflict.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Resolve {
    /// The arriving file takes the name; the one there goes ([`Tracker::on_replaced`]).
    Replace,
    /// The same, for this file and no other: one that is no longer it when its turn comes stays,
    /// and is in [`Tracker::changed`].
    ReplaceOnly(Seen),
    /// The arriving item is left where it is.
    Skip,
    /// The arriving item is kept beside under the first free `name (n).ext`.
    KeepBoth,
    /// Kept beside the one there under this name. A name that is taken as well, or that is
    /// not a plain name, is numbered from there as `KeepBoth` numbers: never a replace.
    As(String),
}

/// A name that stays in the folder it is given for: not empty, no separator, no drive or
/// stream colon, not "." or "..".
fn plain_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n != "." && n != ".." && !n.contains(['\\', '/', ':']) && n == name
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Copy,
    Rename,
}

/// One file to copy, or one item to rename into place.
#[derive(Clone, Debug)]
struct Job {
    src: PathBuf,
    dst: PathBuf,
    size: u64,
    op: Op,
    /// The destination exists and is to be replaced.
    replace: bool,
    /// Only if it is still this one.
    only: Option<Seen>,
}

/// What a transfer will do, worked out before anything is written.
#[derive(Default)]
struct Plan {
    /// Folders to create (copies), parents first.
    dirs: Vec<PathBuf>,
    jobs: Vec<Job>,
    conflicts: Vec<(Conflict, Job)>,
    /// (source, destination) of every item this transfer creates, for undo.
    undo: Vec<(PathBuf, PathBuf)>,
    /// (source folder, its new copy): attributes are copied once the contents are in.
    new_dirs: Vec<(PathBuf, PathBuf)>,
    /// Source folders whose contents are taken file by file (moves remove them when empty).
    src_dirs: Vec<PathBuf>,
    /// Top-level sources for the shell engine.
    whole: Vec<PathBuf>,
    /// Destination paths this plan writes (lowercase), so "keep both" picks a free name.
    taken: HashSet<String>,
    /// Bytes of the files that are replaced.
    replaced: u64,
    /// The sources that are what has their name in the destination.
    itself: Vec<PathBuf>,
}

/// The volume serial and file index of `p` (a file or a folder; links are not followed).
fn file_id(p: &Path) -> Option<(u32, u64)> {
    crate::archive_sys::file_id(&look_at(p).ok()?).ok()
}

/// `p` (a file, a folder or a link itself) open for what Windows says of it, not for its bytes.
fn look_at(p: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // (std opens long paths and resolves `..`; no access rights needed, folders too)
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(7)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(exact::exact(p))
}

/// The volume serial and file index of `p` as one number (links are not followed): what
/// tells an item from another that took its name. `None` where the file system gives none.
pub fn file_number(p: &Path) -> Option<u128> {
    number(file_id(p)?)
}

/// What Windows says of `p`, and its [`file_number`], by opening it once.
pub fn look(p: &Path) -> Option<(std::fs::Metadata, Option<u128>)> {
    let p = crate::wide::verbatim(p);
    if let Ok(f) = look_at(&p)
        && let Ok(m) = f.metadata()
    {
        return Some((m, crate::archive_sys::file_id(&f).ok().and_then(number)));
    }
    // (one that does not open can still be listed)
    Some((exact::symlink_metadata(&p).ok()?, None))
}

fn number((volume, index): (u32, u64)) -> Option<u128> {
    (index != 0 && index != u64::MAX).then_some((u128::from(volume) << 64) | u128::from(index))
}

/// Whether two paths are the same file or folder (volume serial and file index): another
/// spelling of its name (case, short name), another hard link, another path to its volume.
pub fn same_file(a: &Path, b: &Path) -> bool {
    matches!((file_id(a), file_id(b)), (Some(x), Some(y)) if x == y)
}

/// A folder's volume serial and, where the file system lists them, its items' file ids by
/// name.
fn listed_ids(dir: &Path) -> Option<(u32, Option<HashMap<OsString, u128>>)> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ID_EXTD_DIR_INFO, FileIdExtdDirectoryInfo,
        FileIdExtdDirectoryRestartInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
    };
    const FILE_LIST_DIRECTORY: u32 = 1;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let f = std::fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(7)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(exact::exact(dir))
        .ok()?;
    let h = HANDLE(f.as_raw_handle());
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `h` is an open handle that outlives the call; `info` is a live out value.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle
    unsafe { GetFileInformationByHandle(h, &mut info) }.ok()?;
    let mut ids = HashMap::new();
    // u64 elements: the records hold 8-byte fields
    let mut buf = vec![0u64; 8 * 1024];
    let mut class = FileIdExtdDirectoryRestartInfo;
    loop {
        // SAFETY: `buf` is writable for the byte count given, and 8-byte aligned as the
        // records need.
        // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex
        if let Err(e) = unsafe {
            GetFileInformationByHandleEx(h, class, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32)
        } {
            let done =
                class == FileIdExtdDirectoryInfo && e.code() == ERROR_NO_MORE_FILES.to_hresult();
            return Some((info.dwVolumeSerialNumber, done.then_some(ids)));
        }
        class = FileIdExtdDirectoryInfo;
        let base = buf.as_ptr().cast::<u8>();
        let mut off = 0;
        loop {
            // SAFETY: Windows wrote a chain of FILE_ID_EXTD_DIR_INFO records into `buf`,
            // each at the offset the one before gives, the name's length in bytes inside
            // the record.
            let next = unsafe {
                let e = &*base.add(off).cast::<FILE_ID_EXTD_DIR_INFO>();
                let name =
                    std::slice::from_raw_parts(e.FileName.as_ptr(), e.FileNameLength as usize / 2);
                ids.insert(
                    OsString::from_wide(name),
                    u128::from_le_bytes(e.FileId.Identifier),
                );
                e.NextEntryOffset
            };
            if next == 0 {
                break;
            }
            off += next as usize;
        }
    }
}

fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// Whether the metadata is a link's or a junction's.
pub(crate) fn is_reparse(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

/// A link or junction somewhere in the tree: the shell copes with those.
struct HasLink;

impl Plan {
    /// Plans one top-level source; on a link inside it, nothing of it is kept and it goes to
    /// the shell whole.
    fn top(&mut self, src: &Path, dest_dir: &Path, rename: bool) {
        let Some(name) = src.file_name() else {
            self.whole.push(src.to_path_buf());
            return;
        };
        let meta = match exact::symlink_metadata(src) {
            Ok(m) if !is_reparse(&m) => m,
            _ => {
                self.whole.push(src.to_path_buf());
                return;
            }
        };
        let mut dst = dest_dir.join(name);
        // Hold: a copy into the items' own folder is a copy beside each, `name (2).ext`
        if !rename && src.parent().is_some_and(|p| key(p) == key(dest_dir)) {
            dst = self.free_name(&dst, meta.is_dir());
        }
        let mut sub = Plan {
            taken: std::mem::take(&mut self.taken),
            ..Default::default()
        };
        match sub.visit(src, &dst, &meta, rename) {
            Ok(()) => {
                self.taken = std::mem::take(&mut sub.taken);
                self.dirs.extend(sub.dirs);
                self.jobs.extend(sub.jobs);
                self.conflicts.extend(sub.conflicts);
                self.undo.extend(sub.undo);
                self.new_dirs.extend(sub.new_dirs);
                self.src_dirs.extend(sub.src_dirs);
                self.itself.extend(sub.itself);
            }
            Err(HasLink) => {
                // drop what it reserved
                let mut taken = std::mem::take(&mut sub.taken);
                for j in sub.jobs.iter().chain(sub.conflicts.iter().map(|c| &c.1)) {
                    taken.remove(&key(&j.dst));
                }
                for d in &sub.dirs {
                    taken.remove(&key(d));
                }
                self.taken = taken;
                self.whole.push(src.to_path_buf());
            }
        }
    }

    fn visit(
        &mut self,
        src: &Path,
        dst: &Path,
        meta: &std::fs::Metadata,
        rename: bool,
    ) -> Result<(), HasLink> {
        self.visit_known(src, dst, meta, rename, None)
    }

    /// [`Plan::visit`] with what a merge's listings said of `dst`: its metadata, and whether
    /// it is `src` itself.
    fn visit_known(
        &mut self,
        src: &Path,
        dst: &Path,
        meta: &std::fs::Metadata,
        rename: bool,
        known: Option<(std::fs::Metadata, bool)>,
    ) -> Result<(), HasLink> {
        // already planned by another source of this transfer (same name from two folders)
        if self.taken.contains(&key(dst)) {
            let free = self.free_name(dst, meta.is_dir());
            return self.visit(src, &free, meta, rename);
        }
        let (there, same) = match known {
            Some((d, same)) => (Some(d), same),
            None => {
                let there = exact::symlink_metadata(dst).ok();
                let same = there.is_some() && same_file(src, dst);
                (there, same)
            }
        };
        // the destination IS the source, reached by another path (Z: and \\nas\share, a
        // junction, subst): nothing to do. As a conflict, "Replace" wrote the file over itself
        // and a move then deleted the "source", the only copy.
        if same {
            self.itself.push(src.into());
            return Ok(());
        }
        match there {
            None if rename => {
                self.taken.insert(key(dst));
                self.jobs.push(Job {
                    src: src.into(),
                    dst: dst.into(),
                    size: RENAME_WEIGHT,
                    op: Op::Rename,
                    replace: false,
                    only: None,
                });
                self.undo.push((src.into(), dst.into()));
            }
            None if meta.is_dir() => {
                self.new_tree(src, dst)?;
                self.undo.push((src.into(), dst.into()));
            }
            None => {
                self.taken.insert(key(dst));
                self.jobs.push(Job {
                    src: src.into(),
                    dst: dst.into(),
                    size: meta.len(),
                    op: Op::Copy,
                    replace: false,
                    only: None,
                });
                self.undo.push((src.into(), dst.into()));
            }
            // folder onto folder: merge, item by item
            Some(d) if meta.is_dir() && d.is_dir() && !is_reparse(&d) => {
                self.merge(src, dst, rename)?;
            }
            Some(d) => {
                use std::os::windows::fs::MetadataExt;
                let c = Conflict {
                    src: src.into(),
                    dst: dst.into(),
                    src_dir: meta.is_dir(),
                    dst_dir: d.is_dir(),
                    src_size: if meta.is_dir() { 0 } else { meta.len() },
                    dst_size: if d.is_dir() { 0 } else { d.file_size() },
                    src_time: meta.modified().ok(),
                    dst_time: d.modified().ok(),
                };
                if meta.is_dir() {
                    // walked now, so a link inside is found before anything is asked
                    check_tree(src)?;
                }
                let size = if rename { RENAME_WEIGHT } else { meta.len() };
                let op = if rename { Op::Rename } else { Op::Copy };
                self.conflicts.push((
                    c,
                    Job {
                        src: src.into(),
                        dst: dst.into(),
                        size,
                        op,
                        replace: false,
                        only: None,
                    },
                ));
            }
        }
        Ok(())
    }

    /// A folder onto a folder of its name: each item planned on its own.
    fn merge(&mut self, src: &Path, dst: &Path, rename: bool) -> Result<(), HasLink> {
        self.src_dirs.push(src.into());
        let items: Vec<(OsString, std::io::Result<std::fs::Metadata>)> = exact::read_dir(src)
            .map_err(|_| HasLink)?
            .flatten()
            .map(|e| (e.file_name(), e.metadata()))
            .collect();
        // each folder listed once instead of up to four opens per item, unless the destination
        // holds far more than comes in; an item the listings can't answer for is looked at on its own
        let most = items.len().saturating_mul(64);
        let listed: HashMap<OsString, std::fs::Metadata> = exact::read_dir(dst)
            .map(|r| {
                r.take(most + 1)
                    .flatten()
                    .filter_map(|e| Some((e.file_name(), e.metadata().ok()?)))
                    .collect()
            })
            .unwrap_or_default();
        let ids = (listed.len() <= most)
            .then(|| listed_ids(src).zip(listed_ids(dst)))
            .flatten();
        let one_file = |name: &OsString| -> Option<bool> {
            let ((sv, s), (dv, d)) = ids.as_ref()?;
            if sv != dv {
                return Some(false);
            }
            let (a, b) = (*s.as_ref()?.get(name)?, *d.as_ref()?.get(name)?);
            // (0 and all ones: no id from this file system)
            let real = |x: u128| x != 0 && x != u128::MAX && x != u128::from(u64::MAX);
            (real(a) && real(b)).then_some(a == b)
        };
        for (name, m) in items {
            let m = m.map_err(|_| HasLink)?;
            if is_reparse(&m) {
                return Err(HasLink);
            }
            let known = listed
                .get(&name)
                .and_then(|d| Some((d.clone(), one_file(&name)?)));
            self.visit_known(&src.join(&name), &dst.join(&name), &m, rename, known)?;
        }
        Ok(())
    }

    /// A whole new folder: its folders and files (copies).
    fn new_tree(&mut self, src: &Path, dst: &Path) -> Result<(), HasLink> {
        self.taken.insert(key(dst));
        self.dirs.push(dst.into());
        self.new_dirs.push((src.into(), dst.into()));
        let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
        while let Some((from, to)) = stack.pop() {
            let rd = exact::read_dir(&from).map_err(|_| HasLink)?;
            for e in rd.flatten() {
                let m = e.metadata().map_err(|_| HasLink)?;
                if is_reparse(&m) {
                    return Err(HasLink);
                }
                let (a, b) = (e.path(), to.join(e.file_name()));
                if m.is_dir() {
                    self.dirs.push(b.clone());
                    self.new_dirs.push((a.clone(), b.clone()));
                    stack.push((a, b));
                } else {
                    self.jobs.push(Job {
                        src: a,
                        dst: b,
                        size: m.len(),
                        op: Op::Copy,
                        replace: false,
                        only: None,
                    });
                }
            }
        }
        Ok(())
    }

    /// Applies the person's answers to the conflicts.
    fn resolve(&mut self, answers: &[Resolve]) {
        let conflicts = std::mem::take(&mut self.conflicts);
        for ((c, mut job), r) in conflicts.into_iter().zip(answers.iter().cloned()) {
            let replaces = |r: &Resolve| matches!(r, Resolve::Replace | Resolve::ReplaceOnly(_));
            // (a file where a folder was, or the other way, since)
            let other_kind = matches!(&r, Resolve::ReplaceOnly(seen) if seen.dir != c.src_dir);
            let mut r = if replaces(&r) && (c.mismatched() || other_kind) {
                Resolve::KeepBoth
            } else {
                r
            };
            // Two sources of one name into one destination (rustyfiles issue 2190): the first
            // "replace" takes the name; a second would write over it, and a move would then
            // delete both sources leaving one file. It is kept beside it, as "keep both" does.
            if replaces(&r) && self.taken.contains(&key(&job.dst)) {
                r = Resolve::KeepBoth;
            }
            match r {
                Resolve::Skip => {}
                Resolve::Replace | Resolve::ReplaceOnly(_) => {
                    job.replace = true;
                    job.only = match r {
                        Resolve::ReplaceOnly(seen) => Some(seen),
                        _ => None,
                    };
                    self.replaced += c.dst_size;
                    self.taken.insert(key(&job.dst));
                    self.undo.push((job.src.clone(), job.dst.clone()));
                    self.jobs.push(job);
                }
                Resolve::KeepBoth | Resolve::As(_) => {
                    let wanted = match &r {
                        Resolve::As(name) if plain_name(name) => Some(c.dst.with_file_name(name)),
                        _ => None,
                    };
                    let dst = match wanted {
                        Some(w)
                            if !self.taken.contains(&key(&w))
                                && exact::symlink_metadata(&w).is_err() =>
                        {
                            w
                        }
                        Some(w) => self.free_name(&w, c.src_dir),
                        None => self.free_name(&c.dst, c.src_dir),
                    };
                    if job.op == Op::Rename || !c.src_dir {
                        self.taken.insert(key(&dst));
                        self.undo.push((job.src.clone(), dst.clone()));
                        self.jobs.push(Job { dst, ..job });
                    } else if self.new_tree(&c.src, &dst).is_ok() {
                        self.undo.push((c.src.clone(), dst));
                    }
                }
            }
        }
    }

    /// "name (2).ext", "name (3).ext", … : the first that neither exists nor is planned.
    fn free_name(&self, dst: &Path, is_dir: bool) -> PathBuf {
        let dir = dst.parent().unwrap_or(Path::new(""));
        let name = dst
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 && !is_dir => (name[..i].to_string(), name[i..].to_string()),
            _ => (name.clone(), String::new()),
        };
        (2..)
            .map(|n| dir.join(format!("{stem} ({n}){ext}")))
            .find(|p| !self.taken.contains(&key(p)) && exact::symlink_metadata(p).is_err())
            .expect("a free name")
    }
}

/// Errors if there is a link or junction anywhere under `dir`.
fn check_tree(dir: &Path) -> Result<(), HasLink> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in exact::read_dir(&d).map_err(|_| HasLink)?.flatten() {
            let m = e.metadata().map_err(|_| HasLink)?;
            if is_reparse(&m) {
                return Err(HasLink);
            }
            if m.is_dir() {
                stack.push(e.path());
            }
        }
    }
    Ok(())
}

/// Plans `sources` into `dest_dir`: what goes where, and what clashes. `taken`: the places other
/// sources of this transfer have already ([`key`]), for which nothing is asked.
fn plan(sources: &[PathBuf], dest_dir: &Path, rename: bool, taken: HashSet<String>) -> Plan {
    let mut p = Plan {
        taken,
        ..Plan::default()
    };
    for s in sources {
        p.top(s, dest_dir, rename);
    }
    p
}

/// Big files first, then the rest taken from each folder in turn.
fn order(jobs: Vec<Job>) -> Vec<Job> {
    let (mut big, small): (Vec<Job>, Vec<Job>) = jobs.into_iter().partition(|j| j.size >= BIG);
    big.sort_by_key(|j| std::cmp::Reverse(j.size));
    let mut folders: Vec<VecDeque<Job>> = Vec::new();
    let mut at: HashMap<PathBuf, usize> = HashMap::new();
    for j in small {
        let parent = j.dst.parent().map(Path::to_path_buf).unwrap_or_default();
        let ix = *at.entry(parent).or_insert_with(|| {
            folders.push(VecDeque::new());
            folders.len() - 1
        });
        folders[ix].push_back(j);
    }
    let mut out = big;
    loop {
        let before = out.len();
        for q in &mut folders {
            if let Some(j) = q.pop_front() {
                out.push(j);
            }
        }
        if out.len() == before {
            break;
        }
    }
    out
}

/// Progress, pause, speed limit and cancel, shared by the copy threads.
struct Run<'a> {
    tracker: &'a Tracker,
    /// The folders where a new file could not be given its name: they take files, and let none be
    /// renamed. Files are written there under their own name.
    no_rename: Mutex<HashSet<PathBuf>>,
    /// The temporary files another program held when they were to go: tried again at the end.
    parts: Mutex<Vec<PathBuf>>,
    total: u64,
    done: AtomicU64,
    /// Turned non-zero to stop CopyFile2 (it removes the partial file).
    cancel: AtomicI32,
    /// The speed limit's clock: since when, the bytes counted since then, and the limit they
    /// count for (another one starts the clock again).
    clock: Mutex<(Instant, u64, u64)>,
    last_report: Mutex<Instant>,
    /// The name of the run's journal, which names its temporary files ([`Run::tag`]).
    stem: Option<String>,
}

impl Run<'_> {
    fn new<'a>(tracker: &'a Tracker, total: u64) -> Run<'a> {
        Run {
            stem: None,
            tracker,
            no_rename: Mutex::default(),
            parts: Mutex::default(),
            total: total.max(1),
            done: AtomicU64::new(0),
            cancel: AtomicI32::new(0),
            clock: Mutex::new((Instant::now(), 0, 0)),
            last_report: Mutex::new(
                Instant::now()
                    .checked_sub(Duration::from_secs(1))
                    .unwrap_or_else(Instant::now),
            ),
        }
    }

    /// What tells the temporary file of the job `index` of the journal ([`part_name`]): the
    /// journal's name and the index, which a resume and a discard find again. Without a journal,
    /// another at each call: two files of a run may have names that a disk takes for one.
    fn tag(&self, index: Option<usize>) -> String {
        static N: AtomicUsize = AtomicUsize::new(0);
        match (&self.stem, index) {
            (Some(stem), Some(i)) => format!("{stem}-{i}"),
            _ => format!(
                "{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ),
        }
    }

    fn cancelled(&self) -> bool {
        if self.tracker.cancelled() {
            self.cancel.store(1, Ordering::Relaxed);
        }
        self.cancel.load(Ordering::Relaxed) != 0
    }

    /// Blocks while paused. The speed limit's clock starts again at the resume: the time
    /// paused does not count, however many threads waited it out.
    fn wait_if_paused(&self) {
        if !self.tracker.paused.load(Ordering::Relaxed) {
            return;
        }
        while self.tracker.paused.load(Ordering::Relaxed) && !self.cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut c = lock(&self.clock);
        *c = (Instant::now(), 0, c.2);
    }

    /// `bytes` more copied: counted, then waited for at the speed limit.
    fn add(&self, bytes: u64, name: Option<&Path>) {
        self.throttle(bytes);
        self.count(bytes, name);
    }

    /// `bytes` more done, for the progress only (a rename: no limit, spec l. 447).
    fn count(&self, bytes: u64, name: Option<&Path>) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
        let mut last = lock(&self.last_report);
        if last.elapsed() >= Duration::from_millis(50) {
            *last = Instant::now();
            drop(last);
            self.report(name);
        }
    }

    /// Waits as long as `bytes` more take at the speed limit, whole, in slices that let go on
    /// Annuler, Pause (whose resume starts the clock again) or another limit. A limit changed
    /// starts the clock again, as does none: the bytes before it do not count at the new one.
    fn throttle(&self, bytes: u64) {
        let limit = self.tracker.limit.load(Ordering::Relaxed);
        let wait = self.owe(bytes, limit);
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero()
                || self.cancelled()
                || self.tracker.paused.load(Ordering::Relaxed)
                || self.tracker.limit.load(Ordering::Relaxed) != limit
            {
                return;
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
    }

    /// `bytes` more on the clock of the speed `limit`: how long they are to be waited for.
    fn owe(&self, bytes: u64, limit: u64) -> Duration {
        let mut c = lock(&self.clock);
        if limit != c.2 {
            *c = (Instant::now(), 0, limit);
        }
        if limit == 0 {
            return Duration::ZERO;
        }
        c.1 += bytes;
        let due = Duration::from_secs_f64(c.1 as f64 / limit as f64);
        let wait = due.saturating_sub(c.0.elapsed());
        // (a late clock, after a long stall, gives no burst: at most a second ahead)
        if c.0.elapsed() > due + Duration::from_secs(1) {
            *c = (Instant::now(), 0, limit);
        }
        wait
    }

    fn report(&self, name: Option<&Path>) {
        let d = self.done.load(Ordering::Relaxed).min(self.total);
        let permille = (u128::from(d) * 1000 / u128::from(self.total.max(1))) as u32;
        // the bytes first: the service reads them when the report below reaches it
        self.tracker.bytes.set(d, self.total);
        (self.tracker.on_progress)(
            1000,
            permille,
            name.and_then(|n| n.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
        );
    }
}

/// CopyFile2's per-file callback context.
struct FileCtx<'a> {
    run: &'a Run<'a>,
    name: &'a Path,
    sent: Cell<u64>,
}

unsafe extern "system" fn on_chunk(
    msg: *const COPYFILE2_MESSAGE,
    ctx: *const core::ffi::c_void,
) -> COPYFILE2_MESSAGE_ACTION {
    // SAFETY: CopyFile2 calls back on the copying thread while `ctx` (a FileCtx on that
    // thread's stack) is alive, with a message it owns for the call.
    // https://learn.microsoft.com/windows/win32/api/winbase/nc-winbase-pcopyfile2_progress_routine
    let (msg, ctx) = unsafe { (&*msg, &*ctx.cast::<FileCtx>()) };
    if msg.Type == COPYFILE2_CALLBACK_CHUNK_FINISHED {
        // SAFETY: the union's member is the one `Type` names.
        let total = unsafe { msg.Info.ChunkFinished.uliTotalBytesTransferred };
        let delta = total.saturating_sub(ctx.sent.replace(total));
        ctx.run.add(delta, Some(ctx.name));
    }
    ctx.run.wait_if_paused();
    if ctx.run.cancelled() {
        COPYFILE2_PROGRESS_CANCEL
    } else {
        COPYFILE2_PROGRESS_CONTINUE
    }
}

/// A handle on `src` held while it is copied, that lets it be read and written but not
/// deleted, moved or renamed (rustyfiles issue 608: a source deleted mid-copy was copied on
/// to the end and only then reported missing). `None` when it can't be had, and the copy
/// goes on without it.
fn hold_source(src: &Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ_WRITE: u32 = 1 | 2;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ_WRITE)
        .open(exact::exact(src))
        .ok()
}

fn copy_file(src: &Path, dst: &Path, size: u64, run: &Run) -> windows::core::Result<()> {
    // (let go when this returns: a move deletes the source after it). Only a file big enough
    // to take a while is held: the second handle more than doubled the time of each small
    // file (rustyfiles measured).
    let _held = (size >= HOLD_MIN).then(|| hold_source(src)).flatten();
    let (s, d) = (long_path(src), long_path(dst));
    let ctx = FileCtx {
        run,
        name: src,
        sent: Cell::new(0),
    };
    let params = COPYFILE2_EXTENDED_PARAMETERS {
        dwSize: size_of::<COPYFILE2_EXTENDED_PARAMETERS>() as u32,
        dwCopyFlags: COPYFILE_FLAGS(COPY_FILE_FAIL_IF_EXISTS.0),
        pfCancel: run.cancel.as_ptr().cast::<windows_core::BOOL>(),
        pProgressRoutine: Some(on_chunk),
        pvCallbackContext: std::ptr::from_ref(&ctx).cast_mut().cast(),
    };
    // SAFETY: `s` and `d` are NUL-terminated UTF-16 that outlive the call; `params` and the
    // `ctx` it points at live on this stack until CopyFile2 returns, and `pfCancel` points at
    // an i32 the run owns for as long.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-copyfile2
    let r = unsafe { CopyFile2(PCWSTR(s.as_ptr()), PCWSTR(d.as_ptr()), Some(&params)) };
    // whatever the callback didn't count (an empty file reports no chunk); waited for once the
    // file is noted (`run_jobs`): it is the person's from now on
    let rest = size.max(1).saturating_sub(ctx.sent.get());
    run.owe(rest, run.tracker.limit.load(Ordering::Relaxed));
    run.count(rest, None);
    r
}

/// Moves `from` over `to` (replacing it when asked), clearing a read-only flag in the way.
fn move_into_place(from: &Path, to: &Path, replace: bool) -> windows::core::Result<()> {
    let (f, t) = (long_path(from), long_path(to));
    let flags = if replace {
        MOVEFILE_REPLACE_EXISTING
    } else {
        MOVE_FILE_FLAGS(0)
    };
    // SAFETY: `f` and `t` are NUL-terminated UTF-16 that outlive the calls.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfileattributesw
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileattributesw
    unsafe {
        let r = MoveFileExW(PCWSTR(f.as_ptr()), PCWSTR(t.as_ptr()), flags);
        if r.is_err() && replace {
            let a = GetFileAttributesW(PCWSTR(t.as_ptr()));
            if a != u32::MAX && a & FILE_ATTRIBUTE_READONLY.0 != 0 {
                let _ = SetFileAttributesW(
                    PCWSTR(t.as_ptr()),
                    FILE_FLAGS_AND_ATTRIBUTES(a & !FILE_ATTRIBUTE_READONLY.0),
                );
                return MoveFileExW(PCWSTR(f.as_ptr()), PCWSTR(t.as_ptr()), flags);
            }
        }
        r
    }
}

/// Puts `from` in the place of `to`, which a « Replace » lets go, never losing `to` when the
/// move fails (a source in use, a share that refuses): the old item is first offered to
/// [`Tracker::on_replaced`] (the Recycle Bin) and put back from there if the move then fails;
/// one the bin did not take is replaced in one step (`MoveFileExW` with
/// `MOVEFILE_REPLACE_EXISTING`, or [`replace_open`]), which leaves it as it was on failure. `from` and `to` are
/// on one volume.
///
/// # Errors
///
/// Windows' error for the move; `to` is then still there (unless the bin took it and would
/// not give it back: its place there stays in [`Tracker::binned`], for the undo). With `only`,
/// also when `to` is no longer that file: it is then in [`Tracker::changed`].
pub fn replace_with(
    from: &Path,
    to: &Path,
    only: Option<Seen>,
    tracker: &Tracker,
) -> std::io::Result<()> {
    replace_into(from, to, only, tracker).map_err(|e| match e {
        NotReplaced::Changed => std::io::Error::other("another file is there"),
        NotReplaced::Refused(e) => std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF),
    })
}

/// Whether something is at `to` to be replaced; `None` when it is not `only`, the one that may be:
/// it is then in [`Tracker::changed`]. Without `only`, whatever is there may be.
fn may_replace(to: &Path, only: Option<Seen>, tracker: &Tracker) -> Option<bool> {
    let Some(only) = only else {
        return Some(true);
    };
    match Seen::now(to) {
        Ok(None) => Some(false),
        Ok(Some(now)) if now.same(&only) => Some(true),
        _ => {
            lock(&tracker.changed).push(to.to_path_buf());
            None
        }
    }
}

/// Why an item did not get its place.
#[derive(Debug)]
enum NotReplaced {
    /// The file there is not the one that may be replaced; it is in [`Tracker::changed`].
    Changed,
    /// Windows' error.
    Refused(windows::core::Error),
}

impl From<windows::core::Error> for NotReplaced {
    fn from(e: windows::core::Error) -> Self {
        NotReplaced::Refused(e)
    }
}

fn replace_into(
    from: &Path,
    to: &Path,
    only: Option<Seen>,
    tracker: &Tracker,
) -> Result<(), NotReplaced> {
    let there = || may_replace(to, only, tracker).ok_or(NotReplaced::Changed);
    if !there()? {
        return Ok(move_into_place(from, to, false)?);
    }
    if waited_for(&[from, to], tracker) && !there()? {
        return Ok(move_into_place(from, to, false)?);
    }
    let kept = tracker.replaced(to);
    if kept == fileops::Kept::Refused {
        return Err(windows::core::Error::from(ERROR_INVALID_NAME.to_hresult()).into());
    }
    // (the bin that would not take it may have been long to say so)
    let over = kept == fileops::Kept::No && there()?;
    let r = move_into_place(from, to, over);
    if r.is_err() && kept == fileops::Kept::Elsewhere {
        put_back(to, tracker);
    }
    match r {
        // (not beside a bin: it could take the old file once let go, a new try would delete it)
        Err(e) if over && is_in_use(&e) && tracker.never_keeps(to) => {
            replace_open(from, to, only, e, tracker)
        }
        r => Ok(r?),
    }
}

/// [`replace_into`] for a file `to` that `MoveFileExW` refused to replace (`refused`), as it does
/// while another program has it open, even one that lets it be deleted (an antivirus reads it).
/// Only where no bin would take `to` ([`Tracker::never_keeps`]): the old file goes for good.
/// Tries again a little, and in the way that goes over an open file where the volume knows it
/// (NTFS; not a share): always in one step, so that `to` is one file or the other. Not over a file
/// being written, whose writer would go on into nothing.
fn replace_open(
    from: &Path,
    to: &Path,
    only: Option<Seen>,
    refused: windows::core::Error,
    tracker: &Tracker,
) -> Result<(), NotReplaced> {
    let since = Instant::now();
    let mut free = false;
    loop {
        // (held through the check and the move: nobody starts to write in it)
        let open = is_open(to);
        let held = open.then(|| open_beside(to, FILE_SHARE_READ | FILE_SHARE_DELETE));
        // (it may have changed meanwhile)
        if !may_replace(to, only, tracker).ok_or(NotReplaced::Changed)? {
            return Ok(move_into_place(from, to, false)?);
        }
        let r = match &held {
            Some(Ok(_)) => move_over_open(from, to),
            // (being written, or not to be moved: what is written now would go)
            Some(Err(_)) => Err(refused.clone()),
            None => move_into_place(from, to, true),
        };
        if r.is_ok() {
            return Ok(());
        }
        drop(held);
        // (nobody has either open, twice: no right to it, and no wait gives one)
        let was_free = std::mem::replace(&mut free, !open && !is_open(from));
        let in_vain = Duration::from_millis(tracker.waits.load(Ordering::Relaxed));
        if (free && was_free)
            || since.elapsed() >= REPLACE_WAIT
            || in_vain >= REPLACE_WAIT_ALL
            || tracker.cancelled()
        {
            let ms = since.elapsed().as_millis() as u64;
            tracker.waits.fetch_add(ms, Ordering::Relaxed);
            return Err(refused.into());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Whether Windows refused a move as it does when another program has one of the two files open
/// (« access denied » for the one to be replaced, which can also be a right one does not have).
fn is_in_use(e: &windows::core::Error) -> bool {
    [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION]
        .map(|c| c.to_hresult())
        .contains(&e.code())
}

/// Moves `from` over the file `to` in one step, even while other programs have `to` open and let it
/// be deleted: they keep reading the old one. Only where the volume knows this rename (NTFS).
fn move_over_open(from: &Path, to: &Path) -> windows::core::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let any = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let file = open_beside(from, any)?;
    let name = long_path(to);
    let size = size_of::<FILE_RENAME_INFO>() + size_of_val(&name[..]);
    // (of u64, for the alignment of the header)
    let mut buf = vec![0u64; size.div_ceil(size_of::<u64>())];
    let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: `buf` is zeroed, aligned, and holds the header and the whole name with its NUL; it and
    // the open `file` outlive the call.
    // https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_rename_info
    unsafe {
        (*info).Anonymous.Flags = RENAME_REPLACE_IF_EXISTS | RENAME_POSIX_SEMANTICS;
        (*info).FileNameLength = ((name.len() - 1) * size_of::<u16>()) as u32;
        let at = (&raw mut (*info).FileName).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), at, name.len());
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileRenameInfoEx,
            info.cast(),
            size as u32,
        )
    }
}

/// `FILE_RENAME_FLAG_REPLACE_IF_EXISTS` and `FILE_RENAME_FLAG_POSIX_SEMANTICS` (winbase.h).
const RENAME_REPLACE_IF_EXISTS: u32 = 1;
const RENAME_POSIX_SEMANTICS: u32 = 2;

/// The old item at `to`, which the bin took for a replace that failed, back in its place.
fn put_back(to: &Path, tracker: &Tracker) {
    let mut binned = lock(&tracker.binned);
    let Some(at) = binned.iter().rposition(|(old, _)| old == to) else {
        return;
    };
    let pair = binned[at].clone();
    if super::recycle::restore_moved(std::slice::from_ref(&pair), &|| false).done == 1 {
        binned.remove(at);
    } else {
        trace!(
            "replace: {} stays in the bin at {}",
            to.display(),
            pair.1.display()
        );
    }
}

/// The longest temporary name, in bytes: NTFS takes 255 UTF-16 units and the ext4 of WSL 255 bytes,
/// but an encrypted share of a NAS some 143 bytes.
const PART_NAME_MAX: usize = 140;

/// The temporary name next to `dst` of a file until it is whole (`.name.<tag>.holdpart`, the tag
/// from [`Run::tag`]). A name too long to be lengthened is told by its CRC-32: the same from one
/// version of Hold to the next, for a journal left by an older one finds its files again.
fn part_name(dst: &Path, tag: &str) -> PathBuf {
    let name = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut part = format!(".{name}.{tag}.holdpart");
    if part.len() > PART_NAME_MAX {
        let utf16: Vec<u8> = (name.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        part = format!(".{:08x}.{tag}.holdpart", crc32fast::hash(&utf16));
    }
    dst.with_file_name(part)
}

/// Removes the temporary file of a copy that did not get its place, read-only as its source or not.
fn remove_part(tmp: &Path) -> std::io::Result<()> {
    if exact::remove_file(tmp).is_err()
        && let Ok(m) = exact::symlink_metadata(tmp)
    {
        let mut perm = m.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        let _ = exact::set_permissions(tmp, perm);
        exact::remove_file(tmp)?;
    }
    Ok(())
}

/// Whether another program holds the file `r` says could not go. (« Access denied » stays so: a
/// folder where nothing may be deleted.)
fn is_held(r: &std::io::Result<()>) -> bool {
    let held = ERROR_SHARING_VIOLATION.0.cast_signed();
    matches!(r, Err(e) if e.raw_os_error() == Some(held))
}

/// [`remove_part`] of what a run that was cut left: tried once.
fn drop_old_part(tmp: &Path) {
    if let Err(e) = remove_part(tmp) {
        trace!("fastcopy: {} is left: {e}", tmp.display());
    }
}

/// [`remove_part`]; one that another program holds waits for [`drop_parts_left`].
fn drop_part(tmp: &Path, run: &Run) {
    let gone = remove_part(tmp);
    if is_held(&gone) {
        lock(&run.parts).push(tmp.to_path_buf());
    } else if let Err(e) = gone {
        trace!("fastcopy: {} is left: {e}", tmp.display());
    }
}

/// How long, in all, the temporary files left are tried again; and once the copies are cancelled,
/// which Hold's end does too, and does not wait for long.
const PARTS_WAIT: Duration = Duration::from_secs(2);
const PARTS_WAIT_CANCELLED: Duration = Duration::from_millis(500);

/// The end of a run: removes the temporary files that could not go when their copy ended.
fn drop_parts_left(run: &Run) {
    let since = Instant::now();
    let mut left = std::mem::take(&mut *lock(&run.parts));
    loop {
        left.retain(|tmp| is_held(&remove_part(tmp)));
        if left.is_empty() {
            return;
        }
        let wait = match run.cancelled() {
            true => PARTS_WAIT_CANCELLED,
            false => PARTS_WAIT,
        };
        if since.elapsed() >= wait {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    for tmp in left {
        trace!("fastcopy: {} is left", tmp.display());
    }
}

/// Copies the file of `j` whole to a temporary name beside its place, which it returns. (One left
/// there by an older process of the same number goes first.)
fn copy_to_part(j: &Job, tag: &str, run: &Run) -> windows::core::Result<PathBuf> {
    let tmp = part_name(&j.dst, tag);
    drop_part(&tmp, run);
    copy_file(&j.src, &tmp, j.size, run).inspect_err(|_| drop_part(&tmp, run))?;
    Ok(tmp)
}

/// Copies the file of `j`, new there. Hold can end in the middle, with Windows: a file under its
/// temporary name does not pass for a whole one. (After a power cut, what Windows had not yet
/// written to the disk is missing all the same: nothing is flushed.)
fn copy_new(j: &Job, tag: &str, run: &Run) -> windows::core::Result<()> {
    let folder = j.dst.parent().unwrap_or(Path::new(""));
    if j.size < PART_MIN || lock(&run.no_rename).contains(folder) {
        return copy_file(&j.src, &j.dst, j.size, run);
    }
    let tmp = copy_to_part(j, tag, run)?;
    let Err(e) = give_name(&tmp, &j.dst, &|| run.cancelled()) else {
        return Ok(());
    };
    drop_part(&tmp, run);
    let denied = e.code() == ERROR_ACCESS_DENIED.to_hresult();
    let held = e.code() == ERROR_SHARING_VIOLATION.to_hresult();
    if !(denied || held) || run.cancelled() || exact::symlink_metadata(&j.dst).is_ok() {
        return Err(e);
    }
    trace!("fastcopy: {} written under its name: {e}", j.dst.display());
    if denied {
        // a folder one may write in and not rename in
        lock(&run.no_rename).insert(folder.to_path_buf());
    }
    // (counted once)
    run.done.fetch_sub(j.size.max(1), Ordering::Relaxed);
    copy_file(&j.src, &j.dst, j.size, run)
}

/// How long a new file is offered its name while another program (an antivirus, a backup) has it
/// open; and how long when Windows says « access denied », which can be the same, or a folder where
/// nothing may be renamed.
const HELD_WAIT: Duration = Duration::from_secs(5);
const DENIED_WAIT: Duration = Duration::from_millis(300);

/// How long a replacement waits for a program that has the old file or the new one open for a moment.
/// Short: one that keeps it (a document being edited) says the same, and then the shell's engine asks
/// the person. (Longer in this crate's tests, for a machine that is slow to let go.)
const REPLACE_WAIT: Duration = Duration::from_millis(if cfg!(test) { 2000 } else { 300 });
/// How long the replacements of one operation wait in vain, in all: where every file is held for good,
/// the first ones alone are waited for.
const REPLACE_WAIT_ALL: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 3 });

/// Whether another program has `p` open and lets nobody move it. (« Access denied » is not that: no
/// wait gives a right.)
fn is_kept_open(p: &Path) -> bool {
    refused_beside(p, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
}

/// Whether the file `p` is open in another program, whatever that one allows meanwhile.
fn is_open(p: &Path) -> bool {
    exact::symlink_metadata(p).is_ok_and(|m| m.is_file()) && refused_beside(p, FILE_SHARE_MODE(0))
}

/// Whether `p` cannot be opened to be moved, `share` being what others may do meanwhile, because
/// another program has it open.
fn refused_beside(p: &Path, share: FILE_SHARE_MODE) -> bool {
    let held = ERROR_SHARING_VIOLATION.0.cast_signed();
    open_beside(p, share).is_err_and(|e| e.raw_os_error() == Some(held))
}

/// `p` itself (a link, not what it leads to) opened to be moved, `share` being what others may do
/// meanwhile, and already do.
fn open_beside(p: &Path, share: FILE_SHARE_MODE) -> std::io::Result<std::fs::File> {
    use std::os::windows::{ffi::OsStringExt, fs::OpenOptionsExt};
    let mut wide = long_path(p);
    wide.pop();
    std::fs::OpenOptions::new()
        .access_mode(DELETE.0)
        .share_mode(share.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(OsString::from_wide(&wide))
}

/// Before a replacement, and before the bin is offered the old file: waits until no other program
/// keeps `files` open, [`REPLACE_WAIT`] at most. Whether it waited.
fn waited_for(files: &[&Path], tracker: &Tracker) -> bool {
    let since = Instant::now();
    let mut waited = false;
    while files.iter().any(|f| is_kept_open(f)) {
        let in_vain = Duration::from_millis(tracker.waits.load(Ordering::Relaxed));
        if since.elapsed() >= REPLACE_WAIT {
            let ms = since.elapsed().as_millis() as u64;
            tracker.waits.fetch_add(ms, Ordering::Relaxed);
            break;
        }
        if in_vain >= REPLACE_WAIT_ALL || tracker.cancelled() {
            break;
        }
        waited = true;
        std::thread::sleep(Duration::from_millis(30));
    }
    waited
}

/// Gives `tmp`, whole, its name `dst`, which nothing has: a file that came there meanwhile stays.
/// `stop` ends the wait.
fn give_name(tmp: &Path, dst: &Path, stop: &dyn Fn() -> bool) -> windows::core::Result<()> {
    let since = Instant::now();
    loop {
        let Err(e) = move_into_place(tmp, dst, false) else {
            return Ok(());
        };
        let wait = match e.code() {
            c if c == ERROR_SHARING_VIOLATION.to_hresult() => HELD_WAIT,
            c if c == ERROR_ACCESS_DENIED.to_hresult() => DENIED_WAIT,
            _ => return Err(e),
        };
        if since.elapsed() >= wait || exact::symlink_metadata(dst).is_ok() || stop() {
            return Err(e);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// One job, its temporary file named by `tag` ([`Run::tag`]); refused by Windows = leave it to the
/// shell.
fn run_job(j: &Job, tag: &str, run: &Run) -> Result<(), NotReplaced> {
    match j.op {
        Op::Rename => {
            let r = if j.replace {
                replace_into(&j.src, &j.dst, j.only, run.tracker)
            } else {
                move_into_place(&j.src, &j.dst, false).map_err(NotReplaced::from)
            };
            run.count(j.size, Some(&j.src));
            r
        }
        Op::Copy if j.replace => {
            let tmp = copy_to_part(j, tag, run)?;
            // the new content is whole beside it: only now is the old one let go
            replace_into(&tmp, &j.dst, j.only, run.tracker).inspect_err(|_| drop_part(&tmp, run))
        }
        Op::Copy => Ok(copy_new(j, tag, run)?),
    }
}

/// A single file that failed here.
struct Failed {
    src: PathBuf,
    dst: PathBuf,
    /// The only file it may replace.
    only: Option<Seen>,
}

/// What a transfer did here: undo pairs, files copied (source, copy), and what is left for
/// the shell.
#[derive(Default)]
struct Outcome {
    undo: Vec<(PathBuf, PathBuf)>,
    /// The single files that failed here, each with its place, whose name can be another.
    failed: Vec<Failed>,
    /// Top-level sources the shell should transfer whole.
    whole: Vec<PathBuf>,
    copied: Vec<(PathBuf, PathBuf)>,
    /// For a move, each source of `copied` as it was before its copy.
    was: Vec<Option<AsCopied>>,
    src_dirs: Vec<PathBuf>,
    cancelled: bool,
    /// Windows' code for each of `failed`, by its place.
    codes: HashMap<PathBuf, HRESULT>,
    /// The folders that could not be made: (source, place, Windows' code), those above first.
    unmade: Vec<(PathBuf, PathBuf, HRESULT)>,
    /// The journal of the run, ended after [`finish`] ([`end_journal`]).
    journal: Option<Jr>,
}

/// Plans, asks about conflicts and room, and runs a transfer with Hold's engine (`moving`: a
/// move, `rename`: on one volume; `taken`: see [`plan`]). Everything it can't do is in the returned
/// leftovers.
fn carry_out(
    sources: &[PathBuf],
    dest_dir: &Path,
    tracker: &Tracker,
    threads: usize,
    (moving, rename): (bool, bool),
    taken: HashSet<String>,
) -> Outcome {
    let mut p = plan(sources, dest_dir, rename, taken);
    lock(&tracker.itself).append(&mut p.itself);
    if !p.conflicts.is_empty() {
        let list: Vec<Conflict> = p.conflicts.iter().map(|c| c.0.clone()).collect();
        let answers = match &tracker.ask {
            Some(ask) => ask(&list),
            None => Some(vec![Resolve::KeepBoth; list.len()]),
        };
        match answers {
            Some(a) => p.resolve(&a),
            None => {
                return Outcome {
                    cancelled: true,
                    ..Default::default()
                };
            }
        }
    }
    let need = p
        .jobs
        .iter()
        .filter(|j| j.op == Op::Copy)
        .map(|j| j.size)
        .sum::<u64>()
        .saturating_sub(p.replaced);
    let ask = |free| {
        tracker
            .no_room
            .as_ref()
            .map_or(NoRoom::Anyway, |ask| ask(dest_dir, need, free))
    };
    if !settle_room(|| short_of_room(need, sources, dest_dir), ask) {
        return Outcome {
            cancelled: true,
            ..Default::default()
        };
    }
    p.jobs = order(std::mem::take(&mut p.jobs));
    let jr = journal_start((moving, rename), tracker.verify, sources, dest_dir, &p);
    let index = (0..p.jobs.len()).collect();
    let mut out = run_jobs(
        p,
        tracker,
        threads,
        moving,
        jr.as_ref().map(|jr| (jr, index)),
        Vec::new(),
    );
    out.journal = jr;
    out
}

/// [`carry_out`] of a move, on one volume (`rename`) or not; or of a copy, which is the same but for
/// what it notes of the sources.
#[cfg(test)]
fn execute(
    sources: &[PathBuf],
    dest_dir: &Path,
    tracker: &Tracker,
    threads: usize,
    rename: bool,
    taken: HashSet<String>,
) -> Outcome {
    let moves = (true, rename);
    let mut out = carry_out(sources, dest_dir, tracker, threads, moves, taken);
    if let Some(jr) = out.journal.take() {
        jr.close();
    }
    out
}

/// Asks until the copies fit (`short` gives the bytes free while they do not), or the person
/// goes on anyway. `false` = cancelled.
fn settle_room(short: impl Fn() -> Option<u64>, ask: impl Fn(u64) -> NoRoom) -> bool {
    while let Some(free) = short() {
        match ask(free) {
            NoRoom::Retry => {}
            NoRoom::Anyway => return true,
            NoRoom::Cancel => return false,
        }
    }
    true
}

/// The bytes free on `dir`'s disk when copies of `need` bytes do not fit there. None too
/// when they may take less room than that: into a compressed folder, and within one ReFS
/// disk (a copy shares its blocks with the original).
fn short_of_room(need: u64, sources: &[PathBuf], dir: &Path) -> Option<u64> {
    use std::os::windows::fs::MetadataExt;
    let (free, total) = crate::drives::space_of(dir)?;
    if free >= need || total == 0 {
        return None;
    }
    let compressed =
        exact::metadata(dir).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_COMPRESSED.0 != 0);
    let root = format!("{}\\", volume_key(dir));
    let shared = sources.iter().all(|s| same_volume(s, dir)) && file_system(&root) == "ReFS";
    (!compressed && !shared).then_some(free)
}

/// The file system of the volume at `root` ("NTFS", "ReFS"…), empty when it cannot be read.
fn file_system(root: &str) -> String {
    use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
    let w = crate::wide::wide(root);
    let mut fs = [0u16; 261];
    // SAFETY: `w` is NUL-terminated UTF-16; `fs` is a writable buffer whose length the
    // slice gives.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
    let ok =
        unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), None, None, None, None, Some(&mut fs)) };
    if ok.is_ok() {
        crate::wide::from_wide(&fs)
    } else {
        String::new()
    }
}

/// Creates the plan's folders and runs its jobs (already ordered) on `threads` threads. `moving`:
/// the sources go at the end. `journal`: where each job that is done is recorded, with each job's
/// index in it. `already`: the files (source, copy) a resumed run found done, which count as copied.
fn run_jobs(
    mut p: Plan,
    tracker: &Tracker,
    threads: usize,
    moving: bool,
    journal: Option<(&Jr, Vec<usize>)>,
    already: Vec<(PathBuf, PathBuf)>,
) -> Outcome {
    let mut unmade = Vec::new();
    for d in &p.dirs {
        match exact::create_dir(d) {
            Ok(()) if !moving => tracker.lands(d),
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                trace!("fastcopy: mkdir {}: {e}", d.display());
                unmade.push((d.clone(), fileops::hresult(&e)));
            }
            _ => {}
        }
    }
    let from: HashMap<&PathBuf, &PathBuf> = match unmade.is_empty() {
        true => HashMap::new(),
        false => p.new_dirs.iter().map(|(src, to)| (to, src)).collect(),
    };
    let unmade = (unmade.into_iter())
        .filter_map(|(to, code)| Some(((*from.get(&to)?).clone(), to, code)))
        .collect();
    let jobs = std::mem::take(&mut p.jobs);
    let mut run = Run::new(tracker, jobs.iter().map(|j| j.size.max(1)).sum::<u64>());
    run.stem = journal.as_ref().map(|(jr, _)| jr.stem());
    let index = |i: usize| journal.as_ref().map(|(_, ix)| ix[i]);
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    let done = Mutex::new(Vec::new());
    // (a folder that is only renamed is undone whole)
    let results: HashSet<&Path> = p.undo.iter().map(|(_, to)| to.as_path()).collect();
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, jobs.len().max(1)) {
            s.spawn(|| {
                let _no_box = fileops::NoErrorBox::when(tracker.quiet);
                loop {
                    run.wait_if_paused();
                    if run.cancelled() {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(j) = jobs.get(i) else { return };
                    // (what is removed at the end is what is copied now)
                    let copies = moving && j.op == Op::Copy;
                    let was = copies.then(|| AsCopied::now(&j.src).ok()).flatten();
                    match run_job(j, &run.tag(index(i)), &run) {
                        Ok(()) => {
                            if j.op == Op::Copy || results.contains(j.dst.as_path()) {
                                tracker.lands(&j.dst);
                            }
                            if let Some((jr, ix)) = &journal {
                                jr.done(ix[i]);
                            }
                            lock(&done).push((i, was));
                        }
                        // (never the shell's: it stays, its source too)
                        Err(NotReplaced::Changed) => {
                            trace!("fastcopy: {} is another file", j.dst.display());
                        }
                        Err(NotReplaced::Refused(e)) => {
                            if !run.cancelled() {
                                trace!("fastcopy: {} → shell ({e})", j.src.display());
                                lock(&failed).push((i, e.code()));
                            }
                        }
                    }
                    if j.op == Op::Copy {
                        // (what the end of the file left to wait for, at the speed limit)
                        run.throttle(0);
                    }
                }
            });
        }
    });
    run.report(None);
    drop_parts_left(&run);
    if let Some((jr, _)) = &journal {
        jr.sync();
    }
    let cancelled = run.cancelled();
    // folder attributes (hidden, read-only, …) once their contents are in
    for (src, dst) in &p.new_dirs {
        if let Ok(m) = exact::metadata(src) {
            use std::os::windows::fs::MetadataExt;
            let w = long_path(dst);
            // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call.
            // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileattributesw
            unsafe {
                let _ = SetFileAttributesW(
                    PCWSTR(w.as_ptr()),
                    FILE_FLAGS_AND_ATTRIBUTES(m.file_attributes()),
                );
            }
        }
    }
    let failed = failed
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let codes = (failed.iter().map(|&(i, code)| (jobs[i].dst.clone(), code))).collect();
    let failed: Vec<Failed> = failed
        .into_iter()
        .map(|(i, _)| Failed {
            src: jobs[i].src.clone(),
            dst: jobs[i].dst.clone(),
            only: jobs[i].only,
        })
        .collect();
    let done_indices = done
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let done_pairs: HashSet<(&Path, &Path)> = done_indices
        .iter()
        .map(|&(i, _)| (jobs[i].src.as_path(), jobs[i].dst.as_path()))
        .collect();
    let job_pairs: HashSet<(&Path, &Path)> = jobs
        .iter()
        .map(|j| (j.src.as_path(), j.dst.as_path()))
        .collect();
    let undo: Vec<(PathBuf, PathBuf)> = p
        .undo
        .into_iter()
        .filter(|(s, d)| {
            if job_pairs.contains(&(s.as_path(), d.as_path())) {
                done_pairs.contains(&(s.as_path(), d.as_path()))
            } else {
                !cancelled
                    || done_indices
                        .iter()
                        .any(|&(i, _)| jobs[i].dst.starts_with(d))
            }
        })
        .collect();
    let (mut copied, mut was): (Vec<_>, Vec<_>) = done_indices
        .into_iter()
        .filter(|&(i, _)| jobs[i].op == Op::Copy)
        .map(|(i, was)| ((jobs[i].src.clone(), jobs[i].dst.clone()), was))
        .unzip();
    for (src, dst) in already {
        was.push(moving.then(|| AsCopied::now(&src).ok()).flatten());
        copied.push((src, dst));
    }
    Outcome {
        undo,
        failed,
        whole: p.whole,
        copied,
        was,
        src_dirs: p.src_dirs,
        cancelled,
        codes,
        unmade,
        journal: None,
    }
}

/// Copies or moves `sources` into `dest_dir` with Hold's engine where it can, the shell's
/// engine for the rest. Conflicts are asked with `tracker.ask` (without it both are kept);
/// the pairs (source, result) of what was done land in `tracker.results`.
///
/// `Ok(true)`: everything was done; `Ok(false)`: cancelled, or the shell's engine left
/// something undone.
///
/// # Errors
///
/// [`fileops::IntoOwnFolder`] before anything is touched; [`PartlyDone`] when what Hold's
/// engine could not do needs the shell and no shell window is running (the rest was done);
/// [`NotVerified`] when copies do not match their sources (a move's sources stay, the copies
/// too);
/// what the shell's engine said.
pub fn transfer(
    kind: Transfer,
    sources: &[PathBuf],
    dest_dir: &Path,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    // A folder into itself or one of its own subfolders is refused here, before the
    // destination is made or a byte is read (rustyfiles issue 3283).
    fileops::refuse_into_own_folder(sources, dest_dir)?;
    // A destination that is gone is made again: the undo of a move that merged folders moves
    // files back into the source folder the merge removed once it was empty.
    if exact::metadata(dest_dir).is_err() && local_fs(dest_dir) {
        let _ = exact::create_dir_all(dest_dir);
    }
    let same_dir = sources.iter().all(|s| s.parent() == Some(dest_dir));
    if kind == Transfer::Move && same_dir {
        return Ok(true);
    }
    // anything not on a plain file system path: the shell's way
    if !local_fs(dest_dir) || !sources.iter().all(|s| local_fs(s)) {
        return fileops::transfer_tracked(kind, sources, dest_dir, tracker);
    }
    let (here, there): (Vec<PathBuf>, Vec<PathBuf>) = sources
        .iter()
        .cloned()
        .partition(|s| kind == Transfer::Move && same_volume(s, dest_dir));
    in_parts(kind, &here, &there, dest_dir, &tracker)
}

/// [`transfer`] as from another volume: copies, then, for a move, the sources that go.
#[cfg(test)]
pub(super) fn across(
    kind: Transfer,
    sources: &[PathBuf],
    dest_dir: &Path,
    tracker: &Arc<Tracker>,
) -> anyhow::Result<bool> {
    in_parts(kind, &[], sources, dest_dir, tracker)
}

/// [`transfer`] of the sources moved on one volume (`here`), then of the others. What the first
/// became is not there to be replaced: a source of the same name goes beside it, as when both are
/// in one plan. It would be lost otherwise, its own source being gone.
fn in_parts(
    kind: Transfer,
    here: &[PathBuf],
    there: &[PathBuf],
    dest_dir: &Path,
    tracker: &Arc<Tracker>,
) -> anyhow::Result<bool> {
    let mut ok = true;
    let mut taken = HashSet::new();
    if !here.is_empty() {
        // one thread: renames into one folder from several threads at once wait on each
        // other in NTFS (rustyfiles measured 42.7 s on 4 threads, 0.59 s on 1)
        let mut out = carry_out(here, dest_dir, tracker, 1, (true, true), HashSet::new());
        let mut left: Vec<_> = (out.failed.iter())
            .map(|f| (f.src.clone(), f.dst.clone()))
            .collect();
        if !there.is_empty() {
            for s in &out.whole {
                files_under(s, dest_dir, &mut left);
            }
        }
        let jr = out.journal.take();
        let r = finish(Transfer::Move, here, dest_dir, tracker, out);
        end_journal(jr, tracker);
        ok &= r?;
        taken.extend(lock(&tracker.results).iter().map(|(_, to)| key(to)));
        // (one that was gone before the shell's engine had it took no place)
        let mut never: HashSet<PathBuf> = (lock(&tracker.gone).iter())
            .map(|(p, _)| p.clone())
            .collect();
        if tracker.quiet {
            never.extend(
                lock(&tracker.failures)
                    .iter()
                    .filter_map(|(_, p)| p.clone()),
            );
        }
        left.retain(|(src, _)| !src.ancestors().any(|up| never.contains(up)));
        taken.extend(moved_since(&left));
    }
    if !there.is_empty() && !tracker.cancelled() {
        let threads = threads_for(there, dest_dir);
        let moving = kind == Transfer::Move;
        let mut out = carry_out(there, dest_dir, tracker, threads, (moving, false), taken);
        let jr = out.journal.take();
        let r = finish(kind, there, dest_dir, tracker, out);
        end_journal(jr, tracker);
        ok &= r?;
    }
    Ok(ok && !tracker.cancelled())
}

/// The places of the files of a move left to the shell's engine, of `left` (source, place), that it
/// did move. The operation's results do not tell: they are without what replaced a file that was
/// there, what is in a folder they have, and what [`as_given`] is not sure of.
fn moved_since(left: &[(PathBuf, PathBuf)]) -> impl Iterator<Item = String> {
    let gone = |src: &Path| {
        exact::symlink_metadata(src).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    (left.iter().filter(move |(src, _)| gone(src))).map(|(_, place)| key(place))
}

/// The files (and links, not followed) of the source `src`, itself or under it, each with its place
/// in `dest_dir`; a folder that does not read stands for what it holds.
fn files_under(src: &Path, dest_dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) {
    let Some(name) = src.file_name() else { return };
    let mut stack = vec![(src.to_path_buf(), dest_dir.join(name))];
    while let Some((at, place)) = stack.pop() {
        let folder = exact::symlink_metadata(&at).is_ok_and(|m| m.is_dir() && !is_reparse(&m));
        if !folder {
            out.push((at, place));
        } else if let Ok(rd) = exact::read_dir(&at) {
            stack.extend((rd.flatten()).map(|e| (e.path(), place.join(e.file_name()))));
        } else {
            // (the shell may have the rights to move it: then its place is taken as a whole)
            out.push((at, place));
        }
    }
}

/// After Hold's engine: the shell for the leftovers, and for moves the check and the removal
/// of what was moved.
fn finish(
    kind: Transfer,
    sources: &[PathBuf],
    dest_dir: &Path,
    tracker: &Arc<Tracker>,
    mut out: Outcome,
) -> anyhow::Result<bool> {
    if tracker.quiet {
        refuse(&mut out, tracker);
    }
    lock(&tracker.results).extend(out.undo.iter().cloned());
    if out.cancelled || tracker.cancelled() {
        return Ok(false);
    }
    // the byte counting is over: what follows reports other units on this tracker
    tracker.bytes.set(0, 0);
    let mut ok = true;
    // Leftovers go to the shell's engine. With no shell it refuses them, and Hold's engine
    // has ALREADY copied the rest: the refusal is counted and the check and (for a move) the
    // removal of the checked sources still happen, then the person is told how many items
    // are left (`PartlyDone`).
    let mut left = 0usize;
    if !out.whole.is_empty() {
        ok &= absorb_no_shell(
            fileops::transfer_tracked(kind, &out.whole, dest_dir, tracker.clone()),
            out.whole.len(),
            &mut left,
        )?;
    }
    // failed single files: one shell call per destination folder
    let mut by_dir: Vec<(&Path, Vec<(PathBuf, PathBuf)>)> = Vec::new();
    for f in &out.failed {
        // (the shell's engine would replace what is there: looked at again)
        let Some(d) = f.dst.parent() else { continue };
        if may_replace(&f.dst, f.only, tracker).is_none() {
            continue;
        }
        let one = (f.src.clone(), f.dst.clone());
        match by_dir.iter_mut().find(|(x, _)| *x == d) {
            Some((_, v)) => v.push(one),
            None => by_dir.push((d, vec![one])),
        }
    }
    let whole: HashSet<&Path> = out.undo.iter().map(|(_, to)| to.as_path()).collect();
    for (d, fs) in by_dir {
        let t = leftover_tracker(tracker);
        let done = fileops::transfer_to_places(kind, &fs, d, t.clone());
        // (the shell's engine may spell `d` otherwise: `RUNNER~1`, or another case; what is in a
        // folder it moved goes with that folder)
        let landed = std::mem::take(&mut *lock(&t.landed));
        let depth = d.components().count() + 1;
        let there = |(p, m, id): fileops::Landed| {
            let name = p.file_name().filter(|_| p.components().count() == depth)?;
            Some((d.join(name), m, id))
        };
        lock(&tracker.landed).extend(landed.into_iter().filter_map(there));
        lock(&tracker.gone).append(&mut lock(&t.gone));
        // (what is in a folder the operation made or moved is undone with it)
        if !d.ancestors().any(|up| whole.contains(up)) {
            let mut its = as_given(&lock(&t.results), &fs, d);
            its.retain(|(_, to)| exact::symlink_metadata(to).is_ok());
            lock(&tracker.results).append(&mut its);
        }
        ok &= absorb_no_shell(done, fs.len(), &mut left)?;
    }
    if kind == Transfer::Copy {
        // (those the shell's engine made for the files in them)
        out.unmade.iter().for_each(|(_, to, _)| tracker.lands(to));
    }
    // the checks: asked for, or a move about to delete its sources (size and time)
    let checked = check(&out.copied, tracker.verify, kind, tracker);
    if tracker.cancelled() {
        return Ok(false);
    }
    if kind == Transfer::Move {
        // only sources whose copy checked out go; skipped and failed ones stay
        let bad_set: HashSet<&PathBuf> = checked.sources().collect();
        let files: Vec<(PathBuf, Option<AsCopied>)> = (out.copied.iter().zip(&out.was))
            .filter(|((s, _), _)| !bad_set.contains(s))
            .map(|((s, _), was)| (s.clone(), *was))
            .collect();
        // folders emptied by the move: merged ones, and whole ones copied across volumes
        let mut dirs: Vec<PathBuf> = out.src_dirs.clone();
        for (s, _) in &out.undo {
            if exact::is_dir(s) && sources.iter().any(|t| s.starts_with(t)) {
                walk_dirs(s, &mut dirs);
            }
        }
        // (a quiet operation asks nobody to copy an empty folder that could not be made: it stays)
        let unmade: HashSet<&Path> = (out.unmade.iter())
            .filter(|_| tracker.quiet)
            .map(|(src, ..)| src.as_path())
            .collect();
        dirs.retain(|d| !d.ancestors().any(|up| unmade.contains(up)));
        dirs.sort_by_key(|d| d.components().count());
        dirs.dedup();
        tracker.sources_go();
        let stay = remove_verified(&files, &dirs);
        if !stay.is_empty() {
            trace!("fastcopy: some sources stay (skipped, failed, refused or changed meanwhile)");
        }
        tell_stays(&out, &dirs, stay, tracker);
    }
    if !checked.is_empty() {
        // (what the shell's engine left is said with the copies)
        return Err(NotVerified { left, ..checked }.into());
    }
    if left > 0 {
        let op = if kind == Transfer::Copy {
            guard::Op::Copy
        } else {
            guard::Op::Move
        };
        return Err(PartlyDone {
            op,
            left: Some(left),
        }
        .into());
    }
    Ok(ok)
}

/// Tells the sources of a move that `stay`: changed since their copy, or that Windows did not let
/// go. Each result `out` gave that one of them is in is no longer that item moved: it is told file by
/// file.
fn tell_stays(out: &Outcome, dirs: &[PathBuf], stay: Stay, tracker: &Tracker) {
    let named: Vec<(PathBuf, Left)> = stay.named().collect();
    if named.is_empty() {
        return;
    }
    // each result with one of them in it, and what it holds
    type Held = (Vec<(PathBuf, PathBuf)>, Vec<PathBuf>);
    let results: HashMap<&Path, &Path> = (out.undo.iter())
        .map(|(from, to)| (from.as_path(), to.as_path()))
        .collect();
    let mut held: HashMap<&Path, Held> = HashMap::new();
    for up in named.iter().flat_map(|(p, _)| p.ancestors()) {
        if let Some((from, _)) = results.get_key_value(up) {
            held.entry(from).or_default();
        }
    }
    // (with those the shell's engine moved)
    let by_shell = out.failed.iter().map(|f| (&f.src, &f.dst));
    let by_shell = by_shell.filter(|(_, to)| exact::symlink_metadata(to).is_ok());
    for (s, t) in out.copied.iter().map(|(s, t)| (s, t)).chain(by_shell) {
        for up in s.ancestors() {
            if let Some((files, _)) = held.get_mut(up) {
                files.push((s.clone(), t.clone()));
            }
        }
    }
    for d in dirs {
        for up in d.ancestors() {
            if let Some((_, dirs)) = held.get_mut(up) {
                dirs.push(d.clone());
            }
        }
    }
    lock(&tracker.results).retain(|(from, to)| {
        let from = from.as_path();
        !(held.contains_key(from) && results.get(from) == Some(&to.as_path()))
    });
    // (in the order of the results)
    for (from, to) in &out.undo {
        if let Some((files, dirs)) = held.remove(from.as_path()) {
            tell_what_stays((from, to), files, &dirs, tracker);
        }
    }
    lock(&tracker.left).extend(named);
}

/// For a quiet operation, tells what Windows refused, which the shell's engine is not asked for: each
/// folder that could not be made, once for all it holds, then each file. Neither counts as a result.
fn refuse(out: &mut Outcome, tracker: &Tracker) {
    let unmade: HashSet<PathBuf> = out.unmade.iter().map(|(_, to, _)| to.clone()).collect();
    let under = |to: &Path| to.ancestors().any(|up| unmade.contains(up));
    let mut failures = lock(&tracker.failures);
    for (src, to, code) in &out.unmade {
        if !to.parent().is_some_and(under) {
            failures.push((*code, Some(src.clone())));
        }
    }
    for f in std::mem::take(&mut out.failed) {
        if !under(&f.dst) && may_replace(&f.dst, f.only, tracker).is_some() {
            let code = out.codes.get(&f.dst).copied().unwrap_or(E_FAIL);
            failures.push((code, Some(f.src)));
        }
    }
    out.undo.retain(|(_, to)| !under(to));
}

/// The `results` of the shell's engine for the files `fs` (source, place), given to it for the folder
/// `d`, spelled as they were given: it may write what is above otherwise (`RUNNER~1`, or another
/// case). Without those in one of `fs`, and those whose source is not known for sure.
fn as_given(
    results: &[(PathBuf, PathBuf)],
    fs: &[(PathBuf, PathBuf)],
    d: &Path,
) -> Vec<(PathBuf, PathBuf)> {
    fn name_key(p: &Path) -> Option<String> {
        Some(p.file_name()?.to_string_lossy().to_lowercase())
    }
    // (`None`: several, as in a folder where case counts)
    fn only_one(
        fs: &[(PathBuf, PathBuf)],
        key: impl Fn(&Path) -> Option<String>,
    ) -> HashMap<String, Option<&Path>> {
        let mut by = HashMap::new();
        for (s, _) in fs {
            let Some(key) = key(s) else { continue };
            by.entry(key)
                .and_modify(|one| *one = None)
                .or_insert(Some(s.as_path()));
        }
        by
    }
    let exact: HashSet<&Path> = fs.iter().map(|(s, _)| s.as_path()).collect();
    let by_path = only_one(fs, |p| Some(path_key(p)));
    let by_name = only_one(fs, name_key);
    let depth = d.components().count() + 1;
    let given = |(from, to): &(PathBuf, PathBuf)| {
        let name = to
            .file_name()
            .filter(|_| to.components().count() == depth)?;
        let of = match exact.get(from.as_path()) {
            Some(of) => of,
            None => match by_path.get(&path_key(from)) {
                Some(of) => (*of)?,
                None => (*by_name.get(&name_key(from)?)?)?,
            },
        };
        Some((of.to_path_buf(), d.join(name)))
    };
    results.iter().filter_map(given).collect()
}

/// The tracker for the single files Hold's engine could not write, handed to the shell's
/// engine. Its results stay its own until [`finish`] takes those that no folder's undo covers; its
/// progress goes to the operation's card and the card's Pause and Stop hold it.
pub(super) fn leftover_tracker(main: &Arc<Tracker>) -> Arc<Tracker> {
    let to = main.clone();
    let mut t = Tracker::new(
        Box::new(move |total, done, name| (to.on_progress)(total, done, name)),
        main.cancel.clone(),
    );
    t.paused = main.paused.clone();
    t.quiet = main.quiet;
    Arc::new(t)
}

/// The answer of a leftover hand-over to the shell's engine, with "no shell is running"
/// turned into a count of items left (`false`: not everything is done) and every other error
/// passed on as it was.
fn absorb_no_shell(
    r: anyhow::Result<bool>,
    items: usize,
    left: &mut usize,
) -> anyhow::Result<bool> {
    match r {
        Err(e) if e.downcast_ref::<NoShellEngine>().is_some() => {
            *left += items;
            Ok(false)
        }
        other => other,
    }
}

// ---------------------------------------------------------------- crash journal (lot 8, PR 12)
//
// One file per running plan in the journal folder, records (see `journal`):
//   B kind(c|m) rename(0|1) verify(0|1) dest sources…   the run (m: the sources go)
//   D dir · N src dst · S src_dir · W whole             the plan's folders and shell items
//   J op(c|r) replace(0|1) size src dst only            one per job, in run order; only: `-` or
//                                                       `dir(0|1):size:ms` (ms `-` without time)
//   P                                                   the plan is complete (synced)
//   F index                                             job `index` finished (batched)
// A journal without P never started copying. Ending a run deletes its journal, but for a run that
// Hold's closing stopped (decision 129): what's left in the folder is the runs that were cut off.

static JOURNAL_DIR: OnceLock<PathBuf> = OnceLock::new();
/// Finished-file records are flushed to disk at most this often (a lost one only means that file is
/// copied again on resume).
const JOURNAL_SYNC: Duration = Duration::from_millis(250);

/// Where journals live; set once at startup, without a look at the disk (the folder is made by
/// the first run journaled). Without it nothing is journaled.
pub fn set_journal_dir(dir: PathBuf) {
    let _ = JOURNAL_DIR.set(dir);
}

/// A run's journal, open while it runs.
struct Jr {
    w: Mutex<(super::journal::Writer, Instant)>,
    path: PathBuf,
}

impl Jr {
    fn done(&self, index: usize) {
        let mut g = lock(&self.w);
        let _ = g.0.record(&["F", &index.to_string()]);
        if g.1.elapsed() >= JOURNAL_SYNC {
            let _ = g.0.sync();
            g.1 = Instant::now();
        }
    }

    fn sync(&self) {
        let _ = lock(&self.w).0.sync();
    }

    /// The journal's name, which names the run's temporary files.
    fn stem(&self) -> String {
        stem_of(&self.path)
    }

    /// The run ended (done, failed or cancelled by the person): nothing to resume.
    fn close(self) {
        let Jr { w, path } = self;
        drop(w);
        let _ = std::fs::remove_file(&path);
    }
}

fn stem_of(journal: &Path) -> String {
    (journal.file_stem()).map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// Ends the journal of a run after [`finish`]: kept when Hold's closing stopped it, to be offered
/// again at the next start (decision 129); removed otherwise.
fn end_journal(jr: Option<Jr>, tracker: &Tracker) {
    let Some(jr) = jr else { return };
    if tracker.cancelled() && tracker.exiting.load(Ordering::Relaxed) {
        jr.sync();
        lock(&KEPT_ON_EXIT).push(jr.path.clone());
    } else {
        jr.close();
    }
}

/// The journals kept by Hold's closing, while it closes ([`forget_kept`]).
static KEPT_ON_EXIT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Hold does not close after all (an update put off): the copies its closing stopped were seen
/// cancelled, so their journals go, as a cancel's do.
pub fn forget_kept() {
    for path in std::mem::take(&mut *lock(&KEPT_ON_EXIT)) {
        if !super::journal::in_use(&path) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn ps(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn flag(x: bool) -> &'static str {
    if x { "1" } else { "0" }
}

/// `only` in a `J` record.
fn only_field(only: Option<Seen>) -> String {
    let Some(s) = only else {
        return "-".into();
    };
    let ms = (s
        .time
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()))
    .map_or_else(|| "-".into(), |d| d.as_millis().to_string());
    format!("{}:{}:{ms}", flag(s.dir), s.size)
}

fn only_of(field: &str) -> Option<Seen> {
    let mut f = field.split(':');
    let (dir, size, ms) = (f.next()?, f.next()?, f.next()?);
    let time = match ms {
        "-" => None,
        ms => Some(SystemTime::UNIX_EPOCH + Duration::from_millis(ms.parse().ok()?)),
    };
    Some(Seen {
        dir: dir == "1",
        size: size.parse().ok()?,
        time,
    })
}

/// Opens the journal of a run about to start (`moving`: its sources go; `rename`: on one volume),
/// its plan written whole and synced. `None` without a journal folder, or when it can't be written:
/// the run goes on, not journaled.
fn journal_start(
    (moving, rename): (bool, bool),
    verify: bool,
    sources: &[PathBuf],
    dest: &Path,
    p: &Plan,
) -> Option<Jr> {
    let dir = JOURNAL_DIR.get()?;
    static N: AtomicUsize = AtomicUsize::new(0);
    let stamp =
        (SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)).map_or(0, |d| d.as_millis());
    let n = N.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{}-{stamp}-{n}.jrn", std::process::id()));
    let _ = std::fs::create_dir_all(dir);
    let mut w = (super::journal::Writer::create(&path))
        .inspect_err(|e| trace!("journal: {}: {e}", path.display()))
        .ok()?;
    let written = (|| -> std::io::Result<()> {
        let kind = if moving { "m" } else { "c" };
        let mut head = vec![
            "B".into(),
            kind.into(),
            flag(rename).into(),
            flag(verify).into(),
        ];
        head.push(ps(dest));
        head.extend(sources.iter().map(|x| ps(x)));
        w.record(&head.iter().map(String::as_str).collect::<Vec<_>>())?;
        for d in &p.dirs {
            w.record(&["D", &ps(d)])?;
        }
        for (a, c) in &p.new_dirs {
            w.record(&["N", &ps(a), &ps(c)])?;
        }
        for d in &p.src_dirs {
            w.record(&["S", &ps(d)])?;
        }
        for x in &p.whole {
            w.record(&["W", &ps(x)])?;
        }
        for j in &p.jobs {
            let op = if j.op == Op::Copy { "c" } else { "r" };
            let size = j.size.to_string();
            let only = only_field(j.only);
            w.record(&[
                "J",
                op,
                flag(j.replace),
                &size,
                &ps(&j.src),
                &ps(&j.dst),
                &only,
            ])?;
        }
        w.record(&["P"])?;
        w.sync()
    })();
    if let Err(e) = written {
        trace!("journal: {}: {e}", path.display());
        drop(w);
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(Jr {
        w: Mutex::new((w, Instant::now())),
        path,
    })
}

/// A copy or a move that was cut off: Hold closed or ended while it ran.
#[derive(Clone, Debug)]
pub struct Interrupted {
    /// Its journal, which names it to [`resume`] and [`discard`].
    pub journal: PathBuf,
    /// A copy, or a move (its sources go once their copies are checked).
    pub kind: Transfer,
    /// Each copy is read back and compared ([`Tracker::verify`]); the resume does it again.
    pub verify: bool,
    /// What it copies or moves.
    pub sources: Vec<PathBuf>,
    /// The folder they go into.
    pub dest: PathBuf,
    /// The files and items of its plan.
    pub files: usize,
    /// How many of them were recorded as done.
    pub done: usize,
    /// When it was cut: the journal's last write.
    pub cut: Option<SystemTime>,
}

/// Why a cut copy was not carried on ([`resume`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotResumed {
    /// A source, or the destination, is not there: a drive not plugged in, a share gone, a folder
    /// renamed. The journal stays, to be resumed later.
    NotThere(PathBuf),
    /// Its journal is open: the copy goes on, in another Hold maybe. The journal stays.
    GoingOn,
    /// Its journal no longer reads: forgotten, as by [`discard`].
    Unreadable,
}

impl NotResumed {
    /// Whether the journal stays, and the cut copy with it.
    pub fn kept(&self) -> bool {
        !matches!(self, Self::Unreadable)
    }
}

impl std::fmt::Display for NotResumed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotThere(p) => write!(f, "{} is not there", p.display()),
            Self::GoingOn => write!(f, "the copy is going on"),
            Self::Unreadable => write!(f, "its journal does not read"),
        }
    }
}

impl std::error::Error for NotResumed {}

struct Loaded {
    info: Interrupted,
    rename: bool,
    records: Vec<Vec<String>>,
}

fn load(path: &Path) -> Option<Loaded> {
    let records = super::journal::read(path).ok()?;
    let head = records.first().filter(|r| r.len() >= 5 && r[0] == "B")?;
    if !records.iter().any(|r| r[0] == "P") {
        return None;
    }
    let files = records.iter().filter(|r| r[0] == "J").count();
    let done = (records.iter().filter(|r| r[0] == "F"))
        .filter_map(|r| r.get(1)?.parse::<usize>().ok())
        .collect::<HashSet<_>>()
        .len();
    let info = Interrupted {
        journal: path.to_path_buf(),
        kind: if head[1] == "m" {
            Transfer::Move
        } else {
            Transfer::Copy
        },
        verify: head[3] == "1",
        sources: head[5..].iter().map(PathBuf::from).collect(),
        dest: PathBuf::from(&head[4]),
        files,
        done,
        cut: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
    };
    Some(Loaded {
        rename: head[2] == "1",
        info,
        records,
    })
}

/// The copies and moves an earlier Hold left unfinished. Journals that never got past planning
/// (nothing was copied) are removed; journals still open (a run going on, maybe in another Hold)
/// are left alone.
pub fn interrupted() -> Vec<Interrupted> {
    let Some(dir) = JOURNAL_DIR.get() else {
        return Vec::new();
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        let ext = path.extension().and_then(|x| x.to_str());
        if super::journal::in_use(&path) {
            continue;
        }
        if ext == Some("jrn-new") {
            // (a rewrite a crash cut: the journal it was to replace is still whole)
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if ext != Some("jrn") {
            continue;
        }
        match load(&path) {
            Some(l) => out.push(l.info),
            None => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    out.sort_by(|a, b| a.journal.cmp(&b.journal));
    out
}

/// Forgets a run that was cut off: what it copied stays, its temporary files go, then its journal.
/// One still open (going on) is left alone.
pub fn discard(journal: &Path) {
    if super::journal::in_use(journal) {
        return;
    }
    let stem = stem_of(journal);
    let records = super::journal::read(journal).unwrap_or_default();
    for (i, r) in records.iter().filter(|r| r[0] == "J").enumerate() {
        if r.len() >= 6 && r[1] == "c" {
            drop_old_part(&part_name(Path::new(&r[5]), &format!("{stem}-{i}")));
        }
    }
    let _ = std::fs::remove_file(journal);
}

/// Whether the copy `j` is at its place, whole (size and time its source's, which a copy sets
/// last): done, or the swap of a replace made, and not recorded.
fn landed(j: &Job) -> bool {
    let (Ok(Some(s)), Ok(Some(d))) = (Seen::now(&j.src), Seen::now(&j.dst)) else {
        return false;
    };
    !s.dir && s.same(&d)
}

/// Carries on a run that was cut off with its plan: nothing is asked again. A file is not copied
/// again when the journal says it was done, or when its copy is at its place, whole (each is
/// checked in [`finish`] as the others). A file the run wrote in part under its name (written
/// between its start and the cut) is copied again; any other file found at a new file's place came
/// there since: it stays, this one is not copied, and [`Tracker::came`] names it. A temporary file
/// the cut left goes. A move's sources go only after the check. The tracker's
/// [`Tracker::verify`] is the run's ([`Interrupted::verify`]).
///
/// Nothing is done, and the journal stays, while a source or the destination is not there
/// ([`NotResumed`]).
///
/// No undo is kept of a resume (decision 130).
///
/// # Errors
///
/// As [`transfer`]'s; and the journal that cannot be written again.
pub fn resume(journal: &Path, tracker: Arc<Tracker>) -> anyhow::Result<bool> {
    if super::journal::in_use(journal) {
        return Err(NotResumed::GoingOn.into());
    }
    let Some(l) = load(journal) else {
        discard(journal);
        return Err(NotResumed::Unreadable.into());
    };
    let there = |p: &Path| exact::symlink_metadata(crate::wide::verbatim(p)).is_ok();
    // a drive not plugged in, a share gone, a folder renamed: nothing is done, the journal stays
    // (a move's source may be gone, moved before the cut: its name is then in the destination,
    // and its parent where it was; a folder's name is made there first, so the name alone does
    // not tell, while a drive or a share gone takes the parent with it)
    if !there(&l.info.dest) {
        return Err(NotResumed::NotThere(l.info.dest.clone()).into());
    }
    for s in &l.info.sources {
        let moved = l.info.kind == Transfer::Move
            && s.parent().is_some_and(there)
            && s.file_name().is_some_and(|n| there(&l.info.dest.join(n)));
        if !there(s) && !moved {
            return Err(NotResumed::NotThere(s.clone()).into());
        }
    }
    let stem = stem_of(journal);
    // when the run wrote: from its start (in its journal's name) to the cut, give or take the
    // file system's 2 s
    let slack = Duration::from_secs(2);
    let started = (stem.split('-').nth(1))
        .and_then(|ms| ms.parse::<u64>().ok())
        .map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
    let by_the_run = |p: &Path| {
        let (Some(from), Some(to)) = (started, l.info.cut) else {
            return false;
        };
        let written = exact::symlink_metadata(crate::wide::verbatim(p)).and_then(|m| m.modified());
        written.is_ok_and(|w| w + slack >= from && w <= to + slack)
    };
    let mut p = Plan::default();
    let mut finished: HashSet<usize> = HashSet::new();
    let mut jobs: Vec<Job> = Vec::new();
    for r in &l.records {
        match (r[0].as_str(), r.len()) {
            ("D", 2) => p.dirs.push(PathBuf::from(&r[1])),
            ("N", 3) => (p.new_dirs).push((PathBuf::from(&r[1]), PathBuf::from(&r[2]))),
            ("S", 2) => p.src_dirs.push(PathBuf::from(&r[1])),
            ("W", 2) => p.whole.push(PathBuf::from(&r[1])),
            ("J", 7) => jobs.push(Job {
                op: if r[1] == "r" { Op::Rename } else { Op::Copy },
                replace: r[2] == "1",
                size: r[3].parse().unwrap_or(0),
                src: PathBuf::from(&r[4]),
                dst: PathBuf::from(&r[5]),
                only: only_of(&r[6]),
            }),
            ("F", 2) => {
                if let Ok(i) = r[1].parse() {
                    finished.insert(i);
                }
            }
            _ => {}
        }
    }
    let mut already = Vec::new();
    let mut index = Vec::new();
    for (i, j) in jobs.into_iter().enumerate() {
        let (src_there, dst_there) = (there(&j.src), there(&j.dst));
        if j.op == Op::Copy {
            drop_old_part(&part_name(&j.dst, &format!("{stem}-{i}")));
        }
        if !src_there {
            // renamed, or copied and its source removed by the move, before the cut
            continue;
        }
        if j.op == Op::Copy && dst_there {
            // done, its record lost; or the swap of a replace made, and not recorded
            if finished.contains(&i) || landed(&j) {
                already.push((j.src.clone(), j.dst.clone()));
                continue;
            }
            if !j.replace {
                if !by_the_run(&j.dst) {
                    // a file that came there since the cut: it stays, and this one is not copied
                    lock(&tracker.came).push(j.dst.clone());
                    continue;
                }
                // a small file the cut left written in part under its name: copied again
                drop_old_part(&j.dst);
            }
        }
        index.push(i);
        p.jobs.push(j);
    }
    let moving = l.info.kind == Transfer::Move;
    if moving && !l.rename {
        for s in &l.info.sources {
            if exact::is_dir(s) && !p.whole.contains(s) {
                walk_dirs(s, &mut p.src_dirs);
            }
        }
    }
    // (the shell's items it moved before the cut are gone)
    p.whole.retain(|w| there(w));
    // a clean journal (no torn tail) to go on recording into
    let w = super::journal::rewrite(journal, &l.records)?;
    let jr = Jr {
        w: Mutex::new((w, Instant::now())),
        path: journal.to_path_buf(),
    };
    let (sources, dest) = (&l.info.sources, &l.info.dest);
    let threads = if l.rename {
        1
    } else {
        threads_for(sources, dest)
    };
    let out = run_jobs(p, &tracker, threads, moving, Some((&jr, index)), already);
    lock(&tracker.resumed).extend(out.copied.iter().cloned());
    let r = finish(l.info.kind, sources, dest, &tracker, out);
    end_journal(Some(jr), &tracker);
    r
}

/// Copies that did not pass their check: they stay where they are, and a move keeps their
/// sources.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotVerified {
    /// (source, copy) whose bytes, or size and time, differ.
    pub differs: Vec<(PathBuf, PathBuf)>,
    /// (source, copy, Windows' error) of copies that could not be read back.
    pub unreadable: Vec<(PathBuf, PathBuf, i32)>,
    /// Items the shell's engine left in the same operation, as [`PartlyDone`] counts them.
    pub left: usize,
}

impl NotVerified {
    /// Every copy checked out.
    pub fn is_empty(&self) -> bool {
        self.differs.is_empty() && self.unreadable.is_empty()
    }

    /// The sources of the copies that did not check out.
    fn sources(&self) -> impl Iterator<Item = &PathBuf> {
        (self.differs.iter().map(|(s, _)| s)).chain(self.unreadable.iter().map(|(s, _, _)| s))
    }
}

impl std::fmt::Display for NotVerified {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} copies differ from their source, {} could not be read back",
            self.differs.len(),
            self.unreadable.len()
        )
    }
}

impl std::error::Error for NotVerified {}

/// Every folder under `dir` (and `dir`).
fn walk_dirs(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = exact::read_dir(&d) {
            for e in rd.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push(e.path());
                }
            }
        }
        out.push(d);
    }
}

/// The copies that do not check out: same bytes, read back past the cache, when `full`;
/// else (a move's own check) same size and time. Nothing is checked for a copy without
/// `full`.
pub(super) fn check(
    pairs: &[(PathBuf, PathBuf)],
    full: bool,
    kind: Transfer,
    tracker: &Tracker,
) -> NotVerified {
    let out = Mutex::new(NotVerified::default());
    if pairs.is_empty() || (!full && kind == Transfer::Copy) {
        return out.into_inner().unwrap_or_default();
    }
    if full && let Some(tell) = &tracker.on_verify {
        tell(0);
    }
    let next = AtomicUsize::new(0);
    // « Vérification · n % » counts the bytes compared, of the sources' sizes in all
    let size = |p: &Path| exact::metadata(p).map_or(0, |m| m.len());
    let total = pairs.iter().map(|(a, _)| size(a)).sum::<u64>().max(1);
    let done = AtomicU64::new(0);
    // the last value told: held while it is told, so that two threads never tell out of order
    let told = Mutex::new(0u32);
    let tell = |permille: u32| {
        let mut last = lock(&told);
        if permille > *last {
            *last = permille;
            if let Some(tell) = &tracker.on_verify {
                tell(permille);
            }
        }
    };
    let read = |bytes: u64| {
        let d = done.fetch_add(bytes, Ordering::Relaxed) + bytes;
        tell((u128::from(d.min(total)) * 1000 / u128::from(total)) as u32);
    };
    // (as many at once as the copy took, a spinning disk one)
    let threads = pairs
        .first()
        .map_or(2, |(a, b)| threads_for(std::slice::from_ref(a), b))
        .min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    if tracker.cancelled() {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((a, b)) = pairs.get(i) else { return };
                    let mut seen = 0;
                    let same = match full {
                        false => Ok(same_meta(a, b)),
                        true => match same_bytes(a, b, tracker, &mut |n| {
                            seen += n;
                            read(n);
                        }) {
                            // (the source unreadable: its size and time, as without the check)
                            Err(Unread::Source) => Ok(same_meta(a, b)),
                            Err(Unread::Copy(code)) => Err(code),
                            Err(Unread::Cancelled) => return,
                            Ok(same) => Ok(same && same_meta(a, b)),
                        },
                    };
                    match same {
                        Ok(true) => {}
                        Ok(false) => {
                            trace!("fastcopy: {} does not match {}", b.display(), a.display());
                            lock(&out).differs.push((a.clone(), b.clone()));
                        }
                        Err(code) => {
                            trace!("fastcopy: {} not read back ({code})", b.display());
                            lock(&out).unreadable.push((a.clone(), b.clone(), code));
                        }
                    }
                    if full {
                        // (what was not read of it: a copy that differs early, or not read)
                        read(size(a).saturating_sub(seen));
                    }
                }
            });
        }
    });
    if full && !tracker.cancelled() {
        tell(1000);
    }
    out.into_inner().unwrap_or_default()
}

/// What could not be read when a copy was compared with its source.
enum Unread {
    /// The source (changed or locked since): the copy is not blamed.
    Source,
    /// The copy, with Windows' error.
    Copy(i32),
    /// Annuler, meanwhile.
    Cancelled,
}

/// Whether `a` and its copy `b` hold the same bytes; `b` is read past the cache (what the
/// disk holds, not what was just written to memory). Each chunk compared is told to `read`;
/// Pause waits and Annuler stops between two chunks.
fn same_bytes(
    a: &Path,
    b: &Path,
    tracker: &Tracker,
    read: &mut dyn FnMut(u64),
) -> Result<bool, Unread> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    const CHUNK: usize = 1 << 20;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;
    let code = |e: std::io::Error| read_error(&e);
    let mut fa = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN)
        .open(crate::wide::verbatim(a))
        .map_err(|_| Unread::Source)?;
    let mut fb = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(crate::wide::verbatim(b))
        .map_err(|e| Unread::Copy(code(e)))?;
    // (unbuffered reads need a buffer aligned on the sector: 4096 covers them all)
    let mut bb = Aligned::new(CHUNK).ok_or(Unread::Copy(ERROR_NOT_ENOUGH_MEMORY))?;
    let bb = bb.as_mut();
    let mut ba = vec![0u8; CHUNK];
    loop {
        while tracker.paused.load(Ordering::Relaxed) && !tracker.cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        if tracker.cancelled() {
            return Err(Unread::Cancelled);
        }
        let n = fb.read(bb).map_err(|e| Unread::Copy(code(e)))?;
        if n == 0 {
            return Ok(fa.read(&mut ba[..1]).map_err(|_| Unread::Source)? == 0);
        }
        let mut m = 0;
        while m < n {
            let k = fa.read(&mut ba[m..n]).map_err(|_| Unread::Source)?;
            if k == 0 {
                return Ok(false);
            }
            m += k;
        }
        if ba[..n] != bb[..n] {
            return Ok(false);
        }
        read(n as u64);
    }
}

/// Windows' code for a read that failed; one without it is « cannot read from the device »
/// (never 0, which says the operation succeeded).
fn read_error(e: &std::io::Error) -> i32 {
    e.raw_os_error().unwrap_or(ERROR_READ_FAULT)
}

/// Windows' `ERROR_NOT_ENOUGH_MEMORY`.
const ERROR_NOT_ENOUGH_MEMORY: i32 = 8;
/// Windows' `ERROR_READ_FAULT`.
const ERROR_READ_FAULT: i32 = 30;

/// A buffer aligned on 4096 bytes, for unbuffered reads.
struct Aligned(std::ptr::NonNull<u8>, std::alloc::Layout);

impl Aligned {
    fn new(size: usize) -> Option<Aligned> {
        let layout = std::alloc::Layout::from_size_align(size, 4096).ok()?;
        // SAFETY: the layout's size is not zero (a chunk), as `alloc_zeroed` requires.
        let p = unsafe { std::alloc::alloc_zeroed(layout) };
        std::ptr::NonNull::new(p).map(|p| Aligned(p, layout))
    }

    fn as_mut(&mut self) -> &mut [u8] {
        // SAFETY: the block is `self.1.size()` bytes, zeroed by `new` and owned by `self`.
        unsafe { std::slice::from_raw_parts_mut(self.0.as_ptr(), self.1.size()) }
    }
}

impl Drop for Aligned {
    fn drop(&mut self) {
        // SAFETY: allocated by `new` with this very layout, freed once.
        unsafe { std::alloc::dealloc(self.0.as_ptr(), self.1) }
    }
}

/// Same size and modification time (CopyFile2 keeps it; 2 s of slack for FAT and exFAT).
fn same_meta(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (exact::metadata(a), exact::metadata(b)) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    match (ma.modified(), mb.modified()) {
        (Ok(x), Ok(y)) => x
            .duration_since(y)
            .or_else(|_| y.duration_since(x))
            .is_ok_and(|d| d <= Duration::from_secs(2)),
        _ => false,
    }
}

/// `inner` is `outer` or inside it, comparing like Windows does (case-insensitive, either
/// separator).
#[cfg(test)]
fn inside(inner: &Path, outer: &Path) -> bool {
    fileops::name_inside(inner, outer)
}

/// Same drive letter or same `\\server\share`: a move there is a rename.
fn same_volume(a: &Path, b: &Path) -> bool {
    use std::path::Component;
    let root = |p: &Path| match p.components().next() {
        Some(Component::Prefix(x)) => Some(x.as_os_str().to_string_lossy().to_lowercase()),
        _ => None,
    };
    root(a).is_some() && root(a) == root(b)
}

/// How many files at once on a kind of disk, with `cores` processor threads. A spinning disk
/// takes one (two make its head jump between them); so does removable media (one stick has
/// one write queue). Network shares and unknown disks take two; a SATA SSD up to 8; an NVMe
/// SSD up to 16 (rustyfiles measured).
pub fn threads_for_kind(kind: DiskKind, cores: usize) -> usize {
    match kind {
        DiskKind::Hdd | DiskKind::UsbStick => 1,
        DiskKind::Network | DiskKind::Unknown => 2,
        DiskKind::SataSsd => cores.clamp(4, 8),
        DiskKind::NvmeSsd | DiskKind::DramlessSsd => cores.clamp(4, 16),
    }
}

#[cfg(test)]
std::thread_local! {
    /// The test that runs on this thread needs its files copied in their order.
    static ONE_AT_A_TIME: Cell<bool> = const { Cell::new(false) };
}

/// The fewest files at once any side allows, asked once per drive or share.
fn threads_for(sources: &[PathBuf], dest: &Path) -> usize {
    #[cfg(test)]
    if ONE_AT_A_TIME.get() {
        return 1;
    }
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let paths = sources
        .iter()
        .map(PathBuf::as_path)
        .chain(std::iter::once(dest));
    let mut most = cores.clamp(4, 16);
    let mut seen = HashSet::new();
    for p in paths {
        if !seen.insert(volume_key(p)) {
            continue;
        }
        most = most.min(threads_for_kind(disk_kind(p), cores));
    }
    most
}

/// The drive (`C:`) or share (`\\server\share`) a path is on, to ask about each once.
fn volume_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\UNC\").map_or_else(
        || s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
        |r| format!(r"\\{r}"),
    );
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        return s[..2].to_ascii_uppercase();
    }
    if let Some(rest) = s.strip_prefix(r"\\") {
        let mut parts = rest.split('\\');
        return format!(
            r"\\{}\{}",
            parts.next().unwrap_or(""),
            parts.next().unwrap_or("")
        )
        .to_lowercase();
    }
    s
}

/// Whether `p` is on a local or network file system path Hold copies into directly (not a
/// shell namespace).
fn local_fs(p: &Path) -> bool {
    let s = p.to_string_lossy();
    (s.len() >= 3 && s.as_bytes()[1] == b':') || s.starts_with(r"\\") && !s.starts_with(r"\\?\")
}

#[cfg(test)]
mod tests;
