//! The operations carried out on the disk by `hold-win`'s engine (taken from rustyfiles):
//! copy and move ([`fastcopy`]), the recycle bin ([`fastrecycle`]), restore ([`recycle`]),
//! rename and new items ([`fileops`]). What the engine reports is put in the state's words
//! here: its results become [`Done`], its errors French texts ([`words`]) or Windows' own
//! messages.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use hold_archive::{LINKS_NAMED, Secret};
use hold_core::entry::shown_name;
use hold_core::links::{LinkKind, NO_SYMLINK};
use hold_core::listing::ListError;
use hold_core::multi_rename::{self, Stopped};
use hold_core::ops::check::quoted;
use hold_core::ops::dest::{self, Found};
use hold_core::ops::messages;
use hold_core::ops::names;
use hold_core::ops::queue::Lanes;
use hold_core::ops::request::same_volume;
use hold_core::ops::{
    About, CheckFailed, CutCopy, Done, Failure, FlatPart, FromFlat, Mode, OnConflict, Outcome,
    Progress, Resolve, Source, Stamp, Step, SyncAllowed, SyncCopy, Work,
};
use hold_core::paste::Pasted;
use hold_core::path;
use hold_core::state::{Conflict, Facts, RoomChoice};
use hold_win::exact;
use hold_win::ops::engine_guard::{EngineStalled, NoShellEngine, PartlyDone};
use hold_win::ops::fastcopy::{self, NotVerified, Seen};
use hold_win::ops::fastrecycle::NotForBin;
use hold_win::ops::fileops::{self, IntoOwnFolder, Left, NoErrorBox, NoRoom, Tracker, Transfer};
use hold_win::ops::{fastrecycle, recycle, streams};
use hold_win::wide::verbatim;

use crate::archives::{Tables, io_error};
use crate::ops::{BinRefusal, Looked, OpCtl, OpSource, words};
use crate::temp::TempDir;

/// The disk, through `hold-win`, and the archives on it.
pub struct WinOps {
    /// The archives' tables and passwords.
    pub(super) tables: Arc<Tables>,
    /// Where a file of an archive goes to be opened.
    pub(super) temp: Arc<TempDir>,
    /// Set while Hold closes: the copies stopped then keep their journal (lot 8, decision 129).
    exiting: Arc<std::sync::atomic::AtomicBool>,
}

impl WinOps {
    /// Reading the archives through `tables`, and opening their files from `temp`.
    pub fn new(tables: Arc<Tables>, temp: Arc<TempDir>) -> Self {
        Self {
            tables,
            temp,
            exiting: Arc::default(),
        }
    }
}

impl OpSource for WinOps {
    fn lanes(&self, paths: &[PathBuf]) -> Lanes {
        let mut lanes = Lanes::default();
        for p in paths {
            let p = existing(p);
            if hold_win::disk::is_network_path(&p) {
                lanes.network = true;
                continue;
            }
            let disk = hold_win::disk::disk_number(&p).unwrap_or_else(|| volume_lane(&p));
            if !lanes.disks.contains(&disk) {
                lanes.disks.push(disk);
            }
        }
        lanes
    }

    fn run(&self, work: &Work, ctl: &OpCtl) -> Outcome {
        let _no_box = ctl.quiet().then(NoErrorBox::enter);
        let mut run = Run::new(self, ctl);
        ctl.progress(Progress {
            planning: true,
            ..Progress::default()
        });
        // (a share never opened, that refuses the session's account: another is asked for, and
        // the operation starts again)
        if let Some(dest) = destination(work)
            && hold_win::listing::share_refuses_account(&dest)
        {
            run.out.account = hold_core::path::root(&dest);
            // (what an agent's operation, which asks no one, says: ERROR_ACCESS_DENIED)
            run.out.fatal = Some(code_text(5));
            return run.out;
        }
        // (it may have waited long for its turn)
        if ctl.quiet()
            && let Some(dest) = destination(work)
            && let Err(gone) = folder_there(&dest)
        {
            run.out.fatal = Some(gone);
            return run.out;
        }
        match work {
            Work::Transfer {
                mode,
                sources,
                dest,
                flat: Some(from),
                on_conflict,
                answers,
                asked,
                ..
            } => run.transfer_flat(
                *mode,
                (sources, from),
                dest,
                (*on_conflict, &given(asked, answers)),
            ),
            Work::Transfer {
                mode,
                sources,
                dest,
                flat: None,
                folder: _,
                on_conflict,
                answers,
                asked,
            } => run.transfer(*mode, sources, dest, (*on_conflict, &given(asked, answers))),
            Work::Duplicate { sources, name } => run.duplicate(sources, name.as_deref()),
            Work::Recycle { sources } => run.recycle(sources),
            Work::Delete { sources, seen } => run.delete(sources, seen),
            Work::Rename { from, to } => run.rename(from, to),
            Work::MultiRename { dir, names } => run.rename_all(dir, names),
            Work::NewFolder { path } => run.new_folder(path),
            Work::NewFile { path } => run.new_file(path),
            Work::Paste { path, content } => run.paste(path, content),
            Work::CreateLinks { kind, dest, links } => run.create_links(*kind, dest, links),
            Work::Extract {
                archive,
                members,
                base,
                dest,
                folder: _,
                on_conflict,
                answers,
                asked,
            } => {
                let how = (*on_conflict, &given(asked, answers));
                run.extract(archive, members, base, dest, how);
            }
            Work::OpenMember { archive, member } => run.open_member(archive, member),
            Work::Compress {
                sources,
                dest,
                format,
                level,
                ..
            } => run.compress(sources, dest, *format, *level),
            Work::Unpack {
                archives,
                dest,
                on_conflict,
                answers,
                asked,
            } => run.unpack(archives, dest, (*on_conflict, &given(asked, answers))),
            Work::Check { archives } => run.check(archives),
            Work::EditArchive { archive, edit } => run.edit_archive(archive, edit),
            Work::Sync {
                copies,
                bin,
                on_conflict,
                answers,
                asked,
                left,
                right,
                allowed,
            } => {
                let allowed = allowed.as_ref().map(|shown| Allowed {
                    shown,
                    left,
                    right,
                    replaced: answers.iter().map(|(p, _)| p.clone()).collect(),
                });
                let how = (*on_conflict, &given(asked, answers));
                run.sync(copies, bin, how, allowed);
            }
            Work::Steps(steps) => run.steps(steps),
            Work::Resume {
                journal,
                mode,
                sources,
                dest,
                verify,
            } => run.resume(journal, *mode, (sources, dest), *verify),
            // (a server's file: `RemoteOps` receives it before the disk is asked; never here)
            Work::Receive { .. } | Work::ReceiveToEdit { .. } | Work::SendBack { .. } => {
                run.out.fatal = Some("impossible sur ce disque".into());
            }
        }
        run.stamp();
        let unanswered = std::mem::take(&mut *lock(&run.unanswered));
        run.not_answered(&unanswered);
        run.out.skipped += run.skipped.load(Ordering::SeqCst);
        run.out.cancelled |= ctl.cancelled();
        run.out
    }

    fn bin_refused(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let _no_box = NoErrorBox::enter();
        fastrecycle::bin_refused(paths)
    }

    fn not_for_bin(
        &self,
        paths: &[PathBuf],
        stop: &dyn Fn() -> bool,
    ) -> Vec<(PathBuf, BinRefusal)> {
        // (an agent's request)
        let _no_box = NoErrorBox::enter();
        let refused = fastrecycle::not_for_bin(paths, stop).into_iter();
        let why = |why| match why {
            NotForBin::Never => BinRefusal::Never,
            NotForBin::NoRoom => BinRefusal::NoRoom,
            NotForBin::Unmeasured => BinRefusal::Unmeasured,
        };
        refused.map(|(p, refusal)| (p, why(refusal))).collect()
    }

    fn identity(&self, path: &Path) -> Option<Stamp> {
        let _no_box = NoErrorBox::enter();
        // (all that tells a folder from another is its number)
        stamp_of(path).filter(|s| !s.dir || s.id.is_some())
    }

    fn look(&self, path: &Path) -> Result<Looked, ListError> {
        // (an agent's request)
        let _no_box = NoErrorBox::enter();
        let at = verbatim(path);
        let meta = std::fs::symlink_metadata(&at).map_err(io_error)?;
        let to_folder = || std::fs::metadata(&at).is_ok_and(|m| m.is_dir());
        Ok(Looked {
            is_dir: meta.is_dir() || (meta.is_symlink() && to_folder()),
            real: real_of(path),
        })
    }

    fn settled(&self, path: &Path) -> Option<PathBuf> {
        let _no_box = NoErrorBox::enter();
        settled(path)
    }

    /// NTFS finds a name without case: anything there is taken. Its name is given as typed.
    fn link_facts(
        &self,
        sources: &[PathBuf],
        dest: &Path,
        names: &[String],
    ) -> hold_core::links::LinkFacts {
        let _no_box = NoErrorBox::enter();
        hold_win::links::facts(sources, dest, names)
    }

    fn name_taken(&self, path: &Path) -> Option<String> {
        std::fs::symlink_metadata(verbatim(path)).ok()?;
        Some(
            path::file_name(path)
                .map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string()),
        )
    }

    fn exiting(&self, yes: bool) {
        let was = self.exiting.swap(yes, std::sync::atomic::Ordering::Relaxed);
        if was && !yes {
            // (not closing after all: the copies it stopped were seen cancelled — review C4)
            fastcopy::forget_kept();
        }
    }

    fn interrupted(&self) -> Vec<CutCopy> {
        let ms = |t: Option<std::time::SystemTime>| {
            t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
        };
        (fastcopy::interrupted().into_iter())
            .map(|i| CutCopy {
                mode: match i.kind {
                    Transfer::Copy => Mode::Copy,
                    Transfer::Move => Mode::Move,
                },
                cut_ms: ms(i.cut),
                journal: i.journal,
                sources: i.sources,
                dest: i.dest,
                files: i.files,
                done: i.done,
                verify: i.verify,
            })
            .collect()
    }

    fn discard(&self, journal: &Path) {
        fastcopy::discard(journal);
    }
}

/// The folder an agent gave `work` to put things in, which was there when it asked.
fn destination(work: &Work) -> Option<PathBuf> {
    match work {
        Work::Transfer { dest, .. } | Work::Extract { dest, .. } | Work::Unpack { dest, .. } => {
            Some(dest.clone())
        }
        Work::Compress { dest, .. } => path::parent(dest),
        _ => None,
    }
}

/// Refuses a folder that is no longer there.
pub(super) fn folder_there(folder: &Path) -> Result<(), String> {
    match exact::is_dir(folder) {
        true => Ok(()),
        false => Err(format!("Le dossier {} n'existe plus.", quoted(folder))),
    }
}

/// Where the item at `p` is, under the name the disk has for it, a link being itself; `p` when the
/// disk does not say.
fn real_of(p: &Path) -> PathBuf {
    let told = fileops::real_path(&verbatim(p)).and_then(|told| path::clean(told.to_str()?));
    let (Some(name), Some(up)) = (path::file_name(p), path::parent(p)) else {
        return told.unwrap_or_else(|| p.to_path_buf());
    };
    let up = settled(&up).unwrap_or(up);
    let same = |told: &Path| fastcopy::same_file(&verbatim(p), &verbatim(told));
    named(&up, name, told, same)
}

/// Where the folder `path` really is, through every link.
fn settled(path: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(verbatim(path)).ok()?;
    path::clean(real.to_str()?)
}

/// The item given as `name`, whose folder is `up`, where the disk `told` it is. Another name than
/// the one given is a short name's long one, in that folder and of the `same` item; else the given
/// one stays, for a file with several hard links may be told by another of them.
fn named(up: &Path, name: &str, told: Option<PathBuf>, same: impl Fn(&Path) -> bool) -> PathBuf {
    let its = |told: &PathBuf| {
        let Some(its_name) = path::file_name(told) else {
            return false;
        };
        path::parent(told).is_some_and(|its_up| path::same(&its_up, up))
            && (its_name.to_lowercase() == name.to_lowercase() || name.contains('~') && same(told))
    };
    told.filter(its).unwrap_or_else(|| path::join(up, name))
}

/// `p`, or the nearest folder above it that exists (a destination not made yet).
pub(super) fn existing(p: &Path) -> PathBuf {
    let mut cur = p.to_path_buf();
    while exact::symlink_metadata(&cur).is_err() {
        match path::parent(&cur) {
            Some(up) => cur = up,
            None => break,
        }
    }
    cur
}

/// A lane for a volume whose physical disk Windows does not say (a volume over several
/// disks, a RAM disk): its own, by drive letter, so that two operations there still wait
/// for each other.
fn volume_lane(p: &Path) -> u32 {
    let letter = p
        .to_string_lossy()
        .chars()
        .next()
        .map_or(0, |c| u32::from(c.to_ascii_uppercase()));
    10_000 + letter
}

pub(super) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
std::thread_local! {
    /// Set by a test: on this thread, a move under a new name goes by the staging folder, as between
    /// two volumes (the copy itself still sees one).
    static TWO_VOLUMES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set by a test: on this thread, a folder of this name is on a disk that cannot keep files'
    /// extra data.
    static LOSES: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// [`streams::loses_streams`].
fn loses_streams(dir: &Path) -> bool {
    #[cfg(test)]
    if LOSES.get().is_some_and(|name| dir.ends_with(name)) {
        return true;
    }
    streams::loses_streams(dir)
}

/// The disk of `folder`, which may not be made yet, as [`streams::disk_name`] says it.
fn disk_of(folder: &Path) -> String {
    streams::disk_name(&existing(folder)).unwrap_or_else(|| drive_of(folder))
}

/// Whether a move from `a` to `b` is a rename.
fn one_volume(a: &Path, b: &Path) -> bool {
    #[cfg(test)]
    if TWO_VOLUMES.get() {
        return false;
    }
    same_volume(a, b)
}

/// Whether nothing is at `p` any more (one that cannot be looked at may be there).
fn is_gone(p: &Path) -> bool {
    std::fs::symlink_metadata(verbatim(p)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

pub(super) fn exists(p: &Path) -> bool {
    exact::symlink_metadata(p).is_ok()
}

pub(super) fn name_of(p: &Path) -> String {
    path::file_name(p).unwrap_or_default().to_string()
}

/// What is at `p` now, for an undo to know it later ([`Stamp`]).
pub(super) fn stamp_of(p: &Path) -> Option<Stamp> {
    let (m, id) = fastcopy::look(p)?;
    Some(stamp_from(&m, id))
}

/// [`stamp_of`] each of `all`, several at once: most of the time goes in waiting for the disk.
fn stamps_of(all: &[PathBuf]) -> Vec<Option<Stamp>> {
    const THREADS: usize = 8;
    /// Fewer are looked at before a thread begins.
    const EACH: usize = 16;
    let each = all.len().div_ceil(THREADS).max(EACH);
    std::thread::scope(|s| {
        let parts: Vec<_> = (all.chunks(each).skip(1))
            .map(|some| {
                s.spawn(move || {
                    let _no_box = NoErrorBox::enter();
                    some.iter().map(|p| stamp_of(p)).collect::<Vec<_>>()
                })
            })
            .collect();
        let first = all.iter().take(each).map(|p| stamp_of(p));
        let mut stamps: Vec<_> = first.collect();
        for (part, some) in parts.into_iter().zip(all.chunks(each).skip(1)) {
            // (what could not be looked at is not known: it stays)
            stamps.extend(part.join().unwrap_or_else(|_| vec![None; some.len()]));
        }
        stamps
    })
}

fn stamp_from(m: &std::fs::Metadata, id: Option<u128>) -> Stamp {
    Stamp {
        dir: m.is_dir(),
        size: if m.is_dir() { 0 } else { m.len() },
        modified_ms: ms(m.modified().ok()),
        id,
    }
}

/// Whether `p` is a folder itself, not a link to one.
fn is_folder(p: &Path) -> bool {
    std::fs::symlink_metadata(verbatim(p)).is_ok_and(|m| m.is_dir())
}

/// Whether `p` is still the item an operation left there (no stamp: nothing to compare).
fn unchanged(p: &Path, seen: Option<&Stamp>) -> bool {
    seen.is_none_or(|s| stamp_of(p).is_some_and(|now| s.same_item(&now)))
}

/// What of the folder `top` is still as it was `made` (by its path from it): the highest folders
/// that hold nothing else, and the files beside something else. And how many items are something
/// else; a folder counts for all that is in it. No link is gone through.
fn untouched(
    top: &Path,
    made: &HashMap<&Path, &Stamp>,
    stop: &dyn Fn() -> bool,
) -> (Vec<PathBuf>, u32) {
    struct Item {
        rel: PathBuf,
        above: usize,
        dir: bool,
        /// Nothing else is in it.
        ours: bool,
    }
    let mut items = vec![Item {
        rel: PathBuf::new(),
        above: 0,
        dir: true,
        ours: true,
    }];
    let mut others = 0;
    let mut at = 0;
    while at < items.len() && !stop() {
        if items[at].dir {
            let rel = items[at].rel.clone();
            let mut other = 0;
            match std::fs::read_dir(verbatim(&top.join(&rel))) {
                Ok(inside) => {
                    let mut there = Vec::new();
                    for e in inside {
                        match e {
                            Ok(e) => there.push(e.path()),
                            Err(_) => other += 1,
                        }
                    }
                    for (p, now) in there.iter().zip(stamps_of(&there)) {
                        let rel = rel.join(p.file_name().unwrap_or_default());
                        match (made.get(rel.as_path()), now) {
                            (Some(then), Some(now)) if then.same_item(&now) => items.push(Item {
                                rel,
                                above: at,
                                dir: now.dir,
                                ours: true,
                            }),
                            _ => other += 1,
                        }
                    }
                }
                // (what it holds is not known)
                Err(_) => other += 1,
            }
            others += other;
            let mut up = at;
            while other > 0 && items[up].ours {
                items[up].ours = false;
                up = items[up].above;
            }
        }
        at += 1;
    }
    let ours = items
        .iter()
        .enumerate()
        .filter(|(i, item)| item.ours && (*i == 0 || !items[item.above].ours))
        .map(|(i, item)| match i {
            0 => top.to_path_buf(),
            _ => top.join(&item.rel),
        })
        .collect();
    (ours, others)
}

/// Milliseconds since 1970, for a conflict's dates.
fn ms(t: Option<SystemTime>) -> i64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// `E:` for a path on E:, `\\serveur\partage` for a share.
pub(super) fn drive_of(p: &Path) -> String {
    path::root(p).map_or_else(String::new, |r| {
        r.to_string_lossy().trim_end_matches('\\').to_string()
    })
}

/// The first free `name (n).ext` beside `name` in `folder` (`name` itself when free).
pub(super) fn free_path(folder: &Path, name: &str, is_dir: bool) -> PathBuf {
    let (stem, ext) = split_name(name, is_dir);
    fileops::unique_name(folder, &stem, &ext)
}

/// `rapport.pdf` → (`rapport`, `.pdf`); a folder, or a name without a dot after its first
/// letter, keeps its whole name.
fn split_name(name: &str, is_dir: bool) -> (String, String) {
    match name.rfind('.') {
        Some(at) if !is_dir && at > 0 => (name[..at].to_string(), name[at..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

/// Windows' message for an error code (an `HRESULT` or a Win32 code).
pub(super) fn code_text(code: i32) -> String {
    let text = words::os_text(&hold_win::open::system_message(code as u32));
    if !text.is_empty() {
        return text;
    }
    let text = words::os_text(&hold_win::open::system_message((code & 0xFFFF) as u32));
    if text.is_empty() {
        format!("erreur 0x{code:08X}")
    } else {
        text
    }
}

/// [`code_text`] for an agent's operation: the refusals the shell's engine has codes of its own for,
/// which Windows has no message for, and one sentence for a want of rights, which it is not to ask.
fn quiet_text(code: i32) -> String {
    const ELEVATION_REQUIRED: i32 = 740;
    const SHARING_VIOLATION: i32 = 32;
    const ALREADY_EXISTS: i32 = 183;
    // (`COPYENGINE_E_*`, 0x8027xxxx)
    let shell_s = (code as u32 >> 16 == 0x8027).then_some(code & 0xFFFF);
    match (shell_s, code & 0xFFFF) {
        (Some(0x02 | 0x21 | 0x22 | 0x3F), _) | (None, 5 | ELEVATION_REQUIRED) => {
            words::ACCESS_DENIED.into()
        }
        (Some(0x27 | 0x28), _) => code_text(SHARING_VIOLATION),
        (Some(0x29..=0x2C), _) => code_text(ALREADY_EXISTS),
        (Some(0x35..=0x3A), _) => words::BIN_REFUSES.into(),
        (Some(_), _) => format!("Windows a refusé cet élément (erreur 0x{code:08X})."),
        (None, _) => code_text(code),
    }
}

/// Windows' message for an engine error, without Rust's code.
fn error_text(e: &anyhow::Error) -> String {
    if let Some(io) = e.downcast_ref::<std::io::Error>()
        && let Some(code) = io.raw_os_error()
    {
        return code_text(code);
    }
    words::os_text(&e.to_string())
}

/// A folder made with those above it that were missing: the highest one made (`None` when
/// it existed).
fn make_dirs(folder: &Path) -> std::io::Result<Option<PathBuf>> {
    if exact::is_dir(folder) {
        return Ok(None);
    }
    let mut highest = folder.to_path_buf();
    while let Some(up) = path::parent(&highest) {
        if exact::is_dir(&up) || up == highest {
            break;
        }
        highest = up;
    }
    exact::create_dir_all(folder)?;
    Ok(Some(highest))
}

/// The new folder `top` and those made in it down to `folder`, for the undo: it takes them away,
/// but not what else is in them by then.
fn folder_made(top: PathBuf, folder: &Path) -> Done {
    let inside = folder.ancestors().take_while(|p| *p != top);
    let made = inside.filter_map(|p| {
        let rel = p.strip_prefix(&top).ok()?.to_path_buf();
        Some((rel, stamp_of(p)?))
    });
    Done::Unpacked {
        made: made.collect(),
        path: top,
    }
}

/// Where what goes to `dest` goes, by what is there; `single`: one entry, which may take a new name.
pub(super) fn target_at(dest: &Path, single: bool) -> dest::Target {
    let found = match exact::metadata(dest) {
        Ok(m) if m.is_dir() => Found::Folder,
        Ok(_) => Found::File,
        Err(_) => Found::Nothing {
            parent: path::parent(dest).is_some_and(|p| exact::is_dir(&p)),
        },
    };
    dest::target(dest, single, found)
}

/// Folder and the names under it, `a\b\c`, for the highest folder of `path` that is missing.
fn split_existing(p: &Path) -> (PathBuf, String) {
    let mut dir = path::parent(p).unwrap_or_else(|| p.to_path_buf());
    while !exact::is_dir(&dir) {
        match path::parent(&dir) {
            Some(up) if up != dir => dir = up,
            _ => break,
        }
    }
    let full = p.to_string_lossy();
    let base = dir.to_string_lossy();
    let rest = full
        .get(base.trim_end_matches('\\').len()..)
        .unwrap_or_default()
        .trim_start_matches('\\')
        .to_string();
    (dir, rest)
}

/// Whether all that is in `copy`, a file or a folder, is at `original` and reads: some of each file
/// is read, for an error, or a file emptied since, is no original. A link is not followed, and is no
/// original either. False once `stop` says so.
fn still_there(original: &Path, copy: &Path, stop: &dyn Fn() -> bool) -> bool {
    use std::io::Read as _;
    let mut stack = vec![(original.to_path_buf(), copy.to_path_buf())];
    while let Some((original, copy)) = stack.pop() {
        if stop() {
            return false;
        }
        let look = |p: &Path| std::fs::symlink_metadata(verbatim(p));
        let (Ok(there), Ok(here)) = (look(&original), look(&copy)) else {
            return false;
        };
        if here.is_dir() {
            let Ok(all) = std::fs::read_dir(verbatim(&copy)) else {
                return false;
            };
            if !there.is_dir() || std::fs::read_dir(verbatim(&original)).is_err() {
                return false;
            }
            for e in all {
                let Ok(e) = e else { return false };
                stack.push((original.join(e.file_name()), copy.join(e.file_name())));
            }
            continue;
        }
        let read =
            std::fs::File::open(verbatim(&original)).and_then(|mut f| f.read(&mut [0; 4096]));
        match read {
            Ok(n) if there.is_file() && (n > 0 || here.len() == 0) => {}
            _ => return false,
        }
    }
    true
}

/// How many items go to the bin at once.
const TOGETHER: usize = 500;

/// Windows' code for an item that is not there.
const ERROR_FILE_NOT_FOUND: i32 = 2;

/// The files at the start of `steps` that go to the bin one after the other, at most
/// [`TOGETHER`]. Not a folder, which may hold others of them, nor a file told twice.
fn files_together(steps: &[Step]) -> Vec<(&Path, &Stamp)> {
    let mut known = HashSet::new();
    steps
        .iter()
        .take(TOGETHER)
        .map_while(|step| match step {
            Step::Recycle(p, Some(seen)) if !seen.dir => Some((p.as_path(), seen)),
            _ => None,
        })
        .take_while(|(p, _)| known.insert(*p))
        .collect()
}

/// A part of an undo, in the items of its card.
#[derive(Debug, Clone, Copy)]
struct Part {
    /// Those before it.
    before: u64,
    /// Its own.
    items: u64,
    /// Those of the whole undo.
    all: u64,
}

impl Part {
    /// How many items of the undo are done when `done` of `total` of this part are.
    fn at(self, done: u64, total: u64) -> u64 {
        let own = u128::from(self.items) * u128::from(done.min(total)) / u128::from(total.max(1));
        self.before + own as u64
    }
}

/// How many items an undo's step counts for: those an extraction made are looked at one by one.
fn items_of(step: &Step) -> u64 {
    match step {
        Step::RecycleMade { made, .. } => made.len().max(1) as u64,
        Step::RenameAll { names, .. } => names.len().max(1) as u64,
        _ => 1,
    }
}

/// Where a part of a synchronisation is in its card: the bytes and items before it, and those of
/// the whole synchronisation.
#[derive(Debug, Clone, Copy, Default)]
struct Span {
    bytes: u64,
    all_bytes: u64,
    items: u64,
    all_items: u64,
}

/// How many items `p` counts for, itself and all under it, and its bytes. No link is gone through.
fn weight(p: &Path) -> (u64, u64) {
    let (mut items, mut bytes) = (0, 0);
    let mut todo = vec![verbatim(p)];
    while let Some(at) = todo.pop() {
        let Ok(m) = std::fs::symlink_metadata(&at) else {
            continue;
        };
        items += 1;
        if m.is_dir() {
            if let Ok(inside) = std::fs::read_dir(&at) {
                todo.extend(inside.flatten().map(|e| e.path()));
            }
        } else {
            bytes += m.len();
        }
    }
    (items, bytes)
}

/// An agent's synchronisation, as the person allowed it.
struct Allowed<'a> {
    shown: &'a SyncAllowed,
    left: &'a Path,
    right: &'a Path,
    /// The files its copies replace.
    replaced: Vec<PathBuf>,
}

/// What an operation in several parts weighs: where its first part is, of all of them and of the
/// `more` items after them, and the items and bytes of each.
fn span_of<'a>(parts: impl Iterator<Item = &'a [Source]>, more: u64) -> (Span, Vec<(u64, u64)>) {
    let weights: Vec<(u64, u64)> = parts
        .map(|sources| {
            (sources.iter().map(|s| weight(&s.path))).fold((0, 0), |(i, b), (j, c)| (i + j, b + c))
        })
        .collect();
    let span = Span {
        all_bytes: weights.iter().map(|w| w.1).sum(),
        all_items: weights.iter().map(|w| w.0).sum::<u64>() + more,
        ..Span::default()
    };
    (span, weights)
}

/// One operation being carried out, and what it did so far.
pub(super) struct Run<'a> {
    pub(super) on: &'a WinOps,
    pub(super) ctl: &'a OpCtl,
    pub(super) out: Outcome,
    /// Where what it extracts, or tests, is in the whole operation: the bytes before it, and those
    /// of all. No bytes in all: it is alone.
    pub(super) span: (u64, u64),
    /// Where the items that go to the bin now are in the whole undo; `None`: they are alone.
    part: Option<Part>,
    /// Where the part of a synchronisation under way is in all of it; `None`: it is alone.
    whole: Option<Span>,
    /// Files this extraction never replaces: the archives it reads.
    pub(super) kept: Vec<PathBuf>,
    /// What the archives before it wrote, by [`path::key`], for a redo ([`ask`]).
    pub(super) wrote: HashMap<String, Stamp>,
    /// What a question of the copies' engine got no answer for.
    unanswered: Arc<Mutex<Vec<PathBuf>>>,
    /// How many items its answers left out.
    skipped: Arc<AtomicU64>,
    /// Its rule is to leave the names taken.
    skips: bool,
    /// The files copied without their extra data so far (a synchronisation copies in several parts).
    no_streams: u64,
    /// The person already let a move in several parts go without the files' extra data.
    streams_let_go: bool,
}

impl<'a> Run<'a> {
    pub(super) fn new(on: &'a WinOps, ctl: &'a OpCtl) -> Self {
        Self {
            on,
            ctl,
            out: Outcome::default(),
            span: (0, 0),
            part: None,
            whole: None,
            kept: Vec::new(),
            wrote: HashMap::new(),
            unanswered: Arc::default(),
            skipped: Arc::default(),
            skips: false,
            no_streams: 0,
            streams_let_go: false,
        }
    }

    /// The password of `archive` the person gave, but for an agent: it is not its to use.
    pub(super) fn password(&self, archive: &Path) -> Option<Secret> {
        match self.ctl.quiet() {
            true => None,
            false => self.on.tables.passwords().get(archive),
        }
    }

    /// The password of `archive` did not serve: it is asked for the next time. That of the person
    /// had no part in an agent's failure.
    pub(super) fn forget_password(&self, archive: &Path) {
        if !self.ctl.quiet() {
            self.on.tables.passwords().forget(archive);
        }
    }

    /// Windows' message for the error code of what this operation did.
    fn code(&self, code: i32) -> String {
        match self.ctl.quiet() {
            true => quiet_text(code),
            false => code_text(code),
        }
    }

    /// Windows' message for an error of this operation.
    fn why(&self, e: &anyhow::Error) -> String {
        let io = e.downcast_ref::<std::io::Error>();
        match io.and_then(std::io::Error::raw_os_error) {
            Some(code) => self.code(code),
            None => error_text(e),
        }
    }

    /// What the operation left at each of its results, for its undo. (An extraction, which lasts,
    /// has looked at its own as it made them.)
    fn stamp(&mut self) {
        self.stamp_since((0, 0));
    }

    /// [`stamp`](Self::stamp) for what was done, and seen, since there were so many of each.
    fn stamp_since(&mut self, (done, seen): (usize, usize)) {
        let seen: HashSet<&Path> = (self.out.seen[seen..].iter())
            .map(|(p, _)| p.as_path())
            .collect();
        let left: Vec<PathBuf> = self.out.done[done..]
            .iter()
            .flat_map(|d| match d {
                Done::Copied { to, .. }
                | Done::Stayed { to, .. }
                | Done::Moved { to, .. }
                | Done::Renamed { to, .. } => vec![to.clone()],
                Done::Created { path } | Done::Unpacked { path, .. } => vec![path.clone()],
                Done::RenamedAll { dir, names } => {
                    (names.iter()).map(|(_, to)| path::join(dir, to)).collect()
                }
                // (what came back was looked at then: it may have changed since)
                Done::Restored { .. } | Done::Binned { .. } => vec![],
            })
            .filter(|p| !seen.contains(p.as_path()))
            .collect();
        for p in left {
            if let Some(s) = stamp_of(&p) {
                self.out.seen.push((p, s));
            }
        }
    }

    /// Names what a question got no answer for: it was left.
    pub(super) fn not_answered(&mut self, left: &[PathBuf]) {
        for p in left {
            self.fail(name_of(p), words::NOT_ANSWERED);
        }
    }

    /// [`target_at`], but for an agent's operation: it gave a folder that was there, and nothing is
    /// made in its place, nor under its name, once it is gone. The error says so.
    pub(super) fn target(&self, dest: &Path, single: bool) -> Result<dest::Target, String> {
        if !self.ctl.quiet() {
            return Ok(target_at(dest, single));
        }
        folder_there(dest)?;
        Ok(dest::Target {
            folder: dest.to_path_buf(),
            name: None,
            create: false,
        })
    }

    /// Notes the links an archive's making, or its extraction, left out.
    pub(super) fn left_out(&mut self, links: u64, named: Vec<String>) {
        self.out.links = links;
        self.out.links_named = named.into_iter().map(|n| n.replace('/', "\\")).collect();
    }

    pub(super) fn fail(&mut self, name: impl Into<String>, message: impl Into<String>) {
        self.out.failed.push(Failure {
            name: name.into(),
            message: message.into(),
            check: None,
        });
    }

    /// A copy that did not pass its check.
    fn failed(&mut self, name: &str, message: String, check: CheckFailed) {
        self.out.failed.push(Failure {
            name: name.to_string(),
            message,
            check: Some(check),
        });
    }

    /// A tracker for the engine: the operation's flags, its progress, and (for a copy) its
    /// questions, every file a « Replace » writes over kept in the recycle bin.
    fn tracker(&mut self, questions: Option<(OnConflict, &Given)>) -> Arc<Tracker> {
        self.skips = matches!(questions, Some((OnConflict::Skip, _)));
        let mut t = Tracker::new(Box::new(|_, _, _| {}), self.ctl.cancel_flag());
        t.exiting = self.on.exiting.clone();
        t.paused = self.ctl.pause_flag();
        t.limit = self.ctl.limit_flag();
        t.verify = self.ctl.verify();
        t.quiet = self.ctl.quiet();
        let ctl = self.ctl.clone();
        t.on_verify = Some(Box::new(move |permille| {
            ctl.progress(Progress {
                verifying: Some(permille.min(1000) as u16),
                ..Progress::default()
            });
        }));
        let (bytes, ctl, part, whole) = (t.bytes.clone(), self.ctl.clone(), self.part, self.whole);
        // (several threads tell, and the shell's engine counts what is left from nothing again)
        let furthest = Mutex::new(0);
        t.on_progress = Box::new(move |total, done, _| {
            let (b, tb) = bytes.get();
            // (each part of a synchronisation counts from nothing: the card goes over all of it)
            if let Some(w) = whole {
                ctl.progress(Progress {
                    bytes: (w.bytes + b).min(w.all_bytes),
                    total_bytes: w.all_bytes,
                    items: (w.items + u64::from(done)).min(w.all_items),
                    total_items: w.all_items,
                    ..Progress::default()
                });
                return;
            }
            if let Some(part) = part
                && tb == 0
            {
                let mut furthest = lock(&furthest);
                *furthest = part.at(u64::from(done), u64::from(total)).max(*furthest);
                ctl.progress(Progress {
                    items: *furthest,
                    total_items: part.all,
                    ..Progress::default()
                });
                return;
            }
            ctl.progress(Progress {
                planning: false,
                bytes: b,
                total_bytes: tb,
                items: u64::from(done),
                total_items: u64::from(total),
                verifying: None,
            });
        });
        let Some((rule, answers)) = questions else {
            return Arc::new(t);
        };
        let (ctl, answers) = (self.ctl.clone(), answers.clone());
        let (unanswered, skipped) = (self.unanswered.clone(), self.skipped.clone());
        t.ask = Some(Box::new(move |list| {
            let asked = ask(
                &ctl,
                rule,
                &answers,
                list,
                Arriving::OnDisk,
                &HashMap::new(),
            )?;
            lock(&unanswered).extend(asked.unanswered);
            skipped.fetch_add(asked.skipped, Ordering::SeqCst);
            Some(asked.answers)
        }));
        let ctl = self.ctl.clone();
        t.no_room = Some(Box::new(move |dest, need, free| {
            match ctl.room(need, free, &drive_of(dest)) {
                Some(RoomChoice::Retry) => NoRoom::Retry,
                Some(RoomChoice::Anyway) => NoRoom::Anyway,
                None => NoRoom::Cancel,
            }
        }));
        Arc::new(t.keeping_replaced_in_bin())
    }

    /// What the engine did and said: the files replaced (to the bin) first, then the copies
    /// or the items moved, so that the undo takes the copies away before it brings the old
    /// files back.
    fn collect(
        &mut self,
        t: &Tracker,
        mode: Mode,
        result: anyhow::Result<bool>,
        sources: &[Source],
    ) {
        self.take_binned(t);
        let first = self.out.done.len();
        for (from, to) in lock(&t.results).iter().cloned() {
            self.out.done.push(match mode {
                Mode::Copy => Done::Copied {
                    from,
                    to,
                    made: None,
                },
                Mode::Move => Done::Moved { from, to },
            });
        }
        self.take_copies(t);
        self.take_landed(t, first);
        self.result(t, result, sources);
    }

    /// The items as they were once in place, those that are still there: what was done to them
    /// since, while the others came, is not the operation's. Those in a folder that was copied are
    /// noted with it. `first`: where what `t` did starts in what was done. (What came before, the
    /// other folders of a synchronisation, is not looked at again for each.)
    fn take_landed(&mut self, t: &Tracker, first: usize) {
        let its = self.out.done.split_off(first);
        let before = std::mem::replace(&mut self.out.done, its);
        let mut landed = std::mem::take(&mut *lock(&t.landed));
        // (the shell's engine tells each item of a folder: they are undone with it)
        let whole: HashSet<PathBuf> = (self.out.done.iter())
            .filter_map(|d| match d {
                Done::Copied { to, .. } if is_folder(to) => Some(to.clone()),
                _ => None,
            })
            .collect();
        self.out.done.retain(|d| match d {
            Done::Copied { to, .. } => !to.ancestors().skip(1).any(|up| whole.contains(up)),
            _ => true,
        });
        let mut folders: HashMap<PathBuf, Vec<(PathBuf, Stamp)>> = (self.out.done.iter())
            .filter_map(|d| match d {
                Done::Copied { to, made: None, .. } if is_folder(to) => {
                    Some((to.clone(), Vec::new()))
                }
                _ => None,
            })
            .collect();
        if !folders.is_empty() {
            landed.retain(|(p, m, id)| {
                let top = (p.ancestors().skip(1)).find(|up| folders.contains_key(*up));
                let Some(top) = top.map(Path::to_path_buf) else {
                    return true;
                };
                if let (Ok(rel), Some(made)) = (p.strip_prefix(&top), folders.get_mut(&top)) {
                    made.push((rel.to_path_buf(), stamp_from(m, *id)));
                }
                false
            });
            for d in &mut self.out.done {
                if let Done::Copied { to, made, .. } = d
                    && let Some(its) = folders.remove(to)
                {
                    *made = Some(its.into());
                }
            }
        }
        let results: HashSet<&Path> = (self.out.done.iter())
            .filter_map(|d| match d {
                Done::Copied { to, .. } | Done::Stayed { to, .. } | Done::Moved { to, .. } => {
                    Some(to.as_path())
                }
                _ => None,
            })
            .collect();
        let there =
            (landed.into_iter()).filter(|(p, ..)| results.contains(p.as_path()) && exists(p));
        let seen: Vec<_> = there.map(|(p, m, id)| (p, stamp_from(&m, id))).collect();
        self.out.seen.extend(seen);
        let its = std::mem::replace(&mut self.out.done, before);
        self.out.done.extend(its);
    }

    /// The copies a move made of what then stayed where it was: what they are, for its undo too.
    fn take_copies(&mut self, t: &Tracker) {
        for (from, to) in lock(&t.copies).drain(..) {
            self.out.done.push(Done::Stayed { from, to });
        }
    }

    fn take_binned(&mut self, t: &Tracker) {
        for (from, bin) in lock(&t.binned).drain(..) {
            self.out.done.push(Done::Binned { from, bin });
        }
    }

    /// An engine's answer: its errors, and what the shell's engine could not do.
    fn result(&mut self, t: &Tracker, result: anyhow::Result<bool>, sources: &[Source]) {
        self.not_replaced(t);
        for p in std::mem::take(&mut *lock(&t.itself)) {
            self.fail(name_of(&p), words::LOOKS_THE_SAME);
        }
        for p in std::mem::take(&mut *lock(&t.came)) {
            self.fail(name_of(&p), words::CAME_SINCE);
        }
        let gone = std::mem::take(&mut *lock(&t.gone));
        for (p, hr) in &gone {
            self.fail(name_of(p), self.code(hr.0));
        }
        for (hr, item) in lock(&t.failures).iter() {
            let name = item.as_deref().map(name_of).unwrap_or_default();
            self.fail(name, self.code(hr.0));
        }
        for (p, why) in std::mem::take(&mut *lock(&t.left)) {
            let why = match why {
                Left::Taken if self.skips => {
                    self.out.skipped += 1;
                    continue;
                }
                Left::Taken => words::TAKEN,
                Left::Bin(NotForBin::Never) => words::BIN_REFUSES,
                Left::Bin(NotForBin::NoRoom) => words::BIN_FULL,
                Left::Bin(NotForBin::Unmeasured) => words::BIN_UNMEASURED,
                Left::NotDone => words::NOT_DONE,
                Left::NotCopied => words::NOT_COPIED,
                Left::CutShort => words::CUT_SHORT,
                Left::Changed => words::CHANGED_MEANWHILE,
                Left::HasLink => words::HAS_LINK,
                Left::NotWhole => words::NOT_WHOLE,
                Left::SourceStays(hr) => &format!("{} {}", words::SOURCE_STAYS, self.code(hr.0)),
                Left::NoShell => words::NEEDS_EXPLORER,
            };
            self.fail(name_of(&p), why);
        }
        for link in std::mem::take(&mut *lock(&t.links)) {
            self.out.links += 1;
            if self.out.links_named.len() < LINKS_NAMED {
                let link = link.to_string_lossy().into_owned();
                self.out.links_named.push(link);
            }
        }
        match result {
            Ok(true) => {}
            Ok(false) => {
                if !self.ctl.cancelled() && lock(&t.failures).is_empty() {
                    // the shell's engine left them: its window for the rights was declined
                    for s in sources {
                        if gone.iter().any(|(p, _)| *p == s.path) {
                            continue;
                        }
                        self.fail(&s.name, words::ACCESS_DENIED);
                    }
                }
            }
            Err(e) => {
                // (what the shell was not to have is told already)
                let told = |s: &&Source| !gone.iter().any(|(p, _)| *p == s.path);
                let sources: Vec<Source> = sources.iter().filter(told).cloned().collect();
                self.error(&e, &sources);
            }
        }
    }

    /// Names the files a « Remplacer » left, being no longer those it was about; whether there are.
    fn not_replaced(&mut self, t: &Tracker) -> bool {
        let changed = std::mem::take(&mut *lock(&t.changed));
        for p in &changed {
            self.fail(name_of(p), words::NOT_REPLACED);
        }
        !changed.is_empty()
    }

    fn error(&mut self, e: &anyhow::Error, sources: &[Source]) {
        if e.downcast_ref::<IntoOwnFolder>().is_some() {
            self.out.fatal = Some(words::INTO_ITSELF.into());
        } else if e.downcast_ref::<NoShellEngine>().is_some() {
            for s in sources {
                self.fail(&s.name, words::NO_SHELL);
            }
        } else if let Some(p) = e.downcast_ref::<PartlyDone>() {
            let left = p.left.unwrap_or(sources.len());
            self.fail(words::left(left), words::NO_SHELL);
        } else if let Some(n) = e.downcast_ref::<NotVerified>() {
            for (_, copy) in &n.differs {
                let name = name_of(copy);
                self.failed(&name, messages::copy_differs(&name), CheckFailed::Differs);
            }
            for (_, copy, code) in &n.unreadable {
                let name = name_of(copy);
                let why = code_text(*code);
                let message = messages::copy_unreadable(&name, &why);
                self.failed(&name, message, CheckFailed::Unreadable);
            }
            if n.left > 0 {
                self.fail(words::left(n.left), words::NO_SHELL);
            }
        } else if e.downcast_ref::<EngineStalled>().is_some() {
            self.out.fatal = Some(words::STALLED.into());
        } else if let Some(n) = e.downcast_ref::<fastcopy::NotResumed>() {
            self.out.fatal = Some(match n {
                fastcopy::NotResumed::NotThere(p) => words::cut_not_there(&p.to_string_lossy()),
                fastcopy::NotResumed::GoingOn => words::CUT_GOING_ON.into(),
                fastcopy::NotResumed::Unreadable => words::CUT_UNREADABLE.into(),
            });
            self.out.cut_kept = n.kept();
        } else {
            self.out.fatal = Some(self.why(e));
        }
    }

    /// Carries on a copy or a move an earlier Hold left cut off (lot 8): nothing is asked, each copy
    /// checked as when it started (`verify`).
    fn resume(&mut self, journal: &Path, mode: Mode, what: (&[Source], &Path), verify: bool) {
        let (sources, dest) = what;
        let t = resume_tracker(self.tracker(None), verify);
        let result = fastcopy::resume(journal, t.clone());
        self.collect(&t, mode, result, sources);
        if mode == Mode::Copy && loses_streams(dest) {
            // (`out.done` has only what the shell's engine finished)
            let ours = lock(&t.resumed);
            let n = ours.iter().map(|(from, to)| streams::left_behind(from, to));
            self.without_streams(n.sum(), dest);
            self.streams_not_copied(0, dest);
        }
    }

    fn transfer(&mut self, mode: Mode, sources: &[Source], dest: &Path, how: (OnConflict, &Given)) {
        self.transfer_into(mode, sources, dest, how, sources.len() == 1);
    }

    /// [`transfer`](Self::transfer); `single`: one item, which a `dest` that is not a folder names.
    fn transfer_into(
        &mut self,
        mode: Mode,
        sources: &[Source],
        dest: &Path,
        how: (OnConflict, &Given),
        single: bool,
    ) {
        let target = match self.target(dest, single) {
            Ok(target) => target,
            Err(gone) => {
                self.out.fatal = Some(gone);
                return;
            }
        };
        let loses = loses_streams(&existing(&target.folder));
        if loses && mode == Mode::Move && !self.moves_without_streams(sources, &target.folder) {
            return;
        }
        let first = self.out.done.len();
        if target.create {
            match make_dirs(&target.folder) {
                Ok(Some(made)) => self.out.done.push(folder_made(made, &target.folder)),
                Ok(None) => {}
                Err(e) => {
                    self.out.fatal = Some(code_text(e.raw_os_error().unwrap_or(0)));
                    return;
                }
            }
        }
        let t = self.tracker(Some(how));
        let kind = match mode {
            Mode::Copy => Transfer::Copy,
            Mode::Move => Transfer::Move,
        };
        match (&target.name, sources) {
            // (another name, or the same in another case: `rapport.pdf` → `Rapport.pdf`)
            (Some(name), [one]) if *name != one.name => {
                self.transfer_as(mode, one, &target.folder, name, &t);
            }
            _ => {
                let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
                let result = fastcopy::transfer(kind, &paths, &target.folder, t.clone());
                if !self.ctl.quiet() {
                    // (among others, what is plainly in that folder already: nothing to tell)
                    lock(&t.itself).retain(|p| !dest::is_in(p, &target.folder));
                }
                self.collect(&t, mode, result, sources);
            }
        }
        if loses && mode == Mode::Copy {
            self.streams_not_copied(first, &target.folder);
        }
    }

    /// Copies or moves the files of a flat view (Ctrl B), each to the folder it goes to
    /// ([`FromFlat::parts`]), as one operation. A folder that cannot be made fails its files, not
    /// the others.
    fn transfer_flat(
        &mut self,
        mode: Mode,
        (sources, from): (&[Source], &FromFlat),
        dest: &Path,
        how: (OnConflict, &Given),
    ) {
        // (once for all of them)
        if mode == Mode::Move && loses_streams(&existing(dest)) {
            if !self.moves_without_streams(sources, dest) {
                return;
            }
            self.streams_let_go = true;
        }
        let parts = from.parts(sources, dest);
        let Some(answers) = self.asked_at_once(&parts, how) else {
            self.out.cancelled = true;
            return;
        };
        let how = (how.0, &answers);
        match make_dirs(dest) {
            Ok(Some(made)) => self.out.done.push(folder_made(made, dest)),
            Ok(None) => {}
            Err(e) => {
                self.out.fatal = Some(code_text(e.raw_os_error().unwrap_or(0)));
                return;
            }
        }
        let (mut span, weights) = span_of(parts.iter().map(|p| &p.sources[..]), 0);
        for (part, (items, bytes)) in parts.iter().zip(weights) {
            if self.ctl.cancelled() || self.out.fatal.is_some() {
                return;
            }
            self.whole = Some(span);
            match make_dirs(&part.folder) {
                Ok(made) => {
                    if let Some(made) = made {
                        self.out.done.push(folder_made(made, &part.folder));
                    }
                    let how = (part.rule(how.0), how.1);
                    let first = (self.out.done.len(), self.out.seen.len());
                    self.transfer_into(mode, &part.sources, &part.folder, how, false);
                    // (now: a part after it may replace what this one brought)
                    self.stamp_since(first);
                }
                Err(e) => {
                    let why = code_text(e.raw_os_error().unwrap_or(0));
                    for s in &part.sources {
                        self.fail(&s.name, &why);
                    }
                }
            }
            span.items += items;
            span.bytes += bytes;
        }
    }

    /// The names the parts find taken, asked about in one question before anything is written, not
    /// folder by folder; a file whose name another of them takes first is asked about in its turn.
    /// The answers, with those `how` had; `None`: cancelled.
    fn asked_at_once(
        &mut self,
        parts: &[FlatPart],
        (rule, given): (OnConflict, &Given),
    ) -> Option<Given> {
        if !matches!(rule, OnConflict::Ask | OnConflict::ReplaceSame) {
            return Some(given.clone());
        }
        let list: Vec<fastcopy::Conflict> = (parts.iter())
            .filter(|p| !p.again)
            .flat_map(|p| {
                p.sources
                    .iter()
                    .map(|s| (s, path::join(&p.folder, &s.name)))
            })
            .filter(|(s, dst)| !path::same(&s.path, dst))
            .filter_map(|(s, dst)| {
                let there = Seen::now(&dst).ok()??;
                let new = Seen::now(&s.path).ok()??;
                Some(fastcopy::Conflict {
                    src: s.path.clone(),
                    dst,
                    src_dir: new.dir,
                    dst_dir: there.dir,
                    src_size: new.size,
                    dst_size: there.size,
                    src_time: new.time,
                    dst_time: there.time,
                })
            })
            .collect();
        if list.is_empty() {
            return Some(given.clone());
        }
        let asked = ask(
            self.ctl,
            rule,
            given,
            &list,
            Arriving::OnDisk,
            &HashMap::new(),
        )?;
        // (what is left is counted as each part leaves it)
        lock(&self.unanswered).extend(asked.unanswered);
        let mut before = Before {
            answers: given.0.answers.clone(),
            replaced: given.0.replaced.clone(),
        };
        for (c, answer) in list.iter().zip(asked.answers) {
            let answer = match answer {
                fastcopy::Resolve::Skip => Resolve::Skip,
                fastcopy::Resolve::KeepBoth => Resolve::KeepBoth,
                fastcopy::Resolve::As(name) => Resolve::As(name),
                fastcopy::Resolve::Replace | fastcopy::Resolve::ReplaceOnly(_) => Resolve::Replace,
            };
            // (replaced only while it is what was shown)
            let shown = match numbers_of(&[(0, c.clone())]).first() {
                Some(id) => stamp_there(c, *id),
                None => stamp_there(c, None),
            };
            let both = (path::key(&c.src), path::key(&c.dst));
            before.answers.insert(both, vec![(answer, shown)]);
        }
        Some(Given(Arc::new(before)))
    }

    /// Whether a move into `folder`, whose disk cannot keep the files' extra data, goes on: the
    /// person is asked when some have any, an agent refused.
    fn moves_without_streams(&mut self, sources: &[Source], folder: &Path) -> bool {
        if self.streams_let_go {
            return true;
        }
        let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        let Some(with) = streams::with_streams(&paths, || self.ctl.cancelled()) else {
            self.out.cancelled = true;
            return false;
        };
        let (n, drive) = (with.len() as u64, disk_of(folder));
        if n == 0 {
            return true;
        }
        if self.ctl.quiet() {
            self.out.fatal = Some(messages::streams_kept_from_agent(n, &drive));
            return false;
        }
        let on = self.ctl.streams(n, &drive);
        self.out.cancelled |= !on;
        on
    }

    /// Says how many files, of what was copied from `first` on, are without the extra data their
    /// originals have: `folder`'s disk cannot keep it. A cancelled copy's that arrived too.
    fn streams_not_copied(&mut self, first: usize, folder: &Path) {
        let made = self.out.done[first..].iter().filter_map(|d| match d {
            Done::Copied { from, to, .. } => Some(streams::left_behind(from, to)),
            _ => None,
        });
        let n = made.sum();
        self.without_streams(n, folder);
    }

    /// `n` more files copied to `folder` without their extra data.
    fn without_streams(&mut self, n: u64, folder: &Path) {
        if n > 0 {
            self.no_streams += n;
            let said = messages::streams_not_copied(self.no_streams, &disk_of(folder));
            self.out.no_streams = Some(said);
        }
    }

    /// One entry copied or moved into `folder` under another name: through a staging
    /// folder there (the engine keeps names), then renamed into place. A name taken asks
    /// first, as the engine asks its own conflicts. A name that is the entry itself (another
    /// case, a short name, another hard link) is no conflict: a move renames it, a copy goes
    /// beside it. Nothing that was there goes before the new item is in its place.
    fn transfer_as(
        &mut self,
        mode: Mode,
        src: &Source,
        folder: &Path,
        name: &str,
        t: &Arc<Tracker>,
    ) {
        let mut to = path::join(folder, name);
        let mut replace = false;
        let mut only = None;
        if exists(&to) && fastcopy::same_file(&src.path, &to) {
            if mode == Mode::Move {
                // (a change of case: Windows renames a file onto its own name)
                match fileops::rename_no_replace(&src.path, &to) {
                    Ok(()) => self.out.done.push(Done::Renamed {
                        from: src.path.clone(),
                        to,
                    }),
                    Err(e) => self.fail(&src.name, code_text(e.raw_os_error().unwrap_or(0))),
                }
                return;
            }
            to = free_path(folder, name, src.is_dir);
        } else if exists(&to) {
            let there = exact::symlink_metadata(&to).ok();
            let here = exact::symlink_metadata(&src.path).ok();
            let conflict = fastcopy::Conflict {
                src: src.path.clone(),
                dst: to.clone(),
                src_dir: src.is_dir,
                dst_dir: there.as_ref().is_some_and(std::fs::Metadata::is_dir),
                src_size: here.as_ref().map_or(0, std::fs::Metadata::len),
                dst_size: there.as_ref().map_or(0, std::fs::Metadata::len),
                src_time: here.as_ref().and_then(|m| m.modified().ok()),
                dst_time: there.as_ref().and_then(|m| m.modified().ok()),
            };
            let mismatched = conflict.mismatched();
            let answer = t.ask.as_ref().and_then(|ask| ask(&[conflict]));
            let Some(answer) = answer.and_then(|a| a.into_iter().next()) else {
                self.out.cancelled = true;
                return;
            };
            match answer {
                fastcopy::Resolve::Skip => return,
                fastcopy::Resolve::Replace if !mismatched => replace = true,
                fastcopy::Resolve::ReplaceOnly(seen) if !mismatched && seen.dir == src.is_dir => {
                    (replace, only) = (true, Some(seen));
                }
                fastcopy::Resolve::As(other) => {
                    to = path::join(folder, &other);
                    if exists(&to) {
                        to = free_path(folder, &other, src.is_dir);
                    }
                }
                _ => to = free_path(folder, name, src.is_dir),
            }
        }
        // `from` into the place `to`: what was there goes only once the new item is in it
        // (put back from the bin, or replaced in one step, when the move fails)
        let place = |run: &mut Self, from: &Path, to: &Path| -> bool {
            let r = if replace {
                fastcopy::replace_with(from, to, only, t)
            } else {
                fileops::rename_no_replace(from, to)
            };
            run.take_binned(t);
            match r {
                Ok(()) => true,
                Err(_) if run.not_replaced(t) => false,
                Err(e) => {
                    run.fail(&src.name, code_text(e.raw_os_error().unwrap_or(0)));
                    false
                }
            }
        };
        if mode == Mode::Move && one_volume(&src.path, folder) {
            if place(self, &src.path, &to) {
                self.out.done.push(Done::Moved {
                    from: src.path.clone(),
                    to,
                });
            }
            return;
        }
        let named = |n| folder.join(format!(".{name}.{}-{n}.holdstage", std::process::id()));
        let stage = match fileops::new_staging(&named) {
            Ok(stage) => stage,
            Err(e) => {
                self.out.fatal = Some(code_text(e.raw_os_error().unwrap_or(0)));
                return;
            }
        };
        let kind = match mode {
            Mode::Copy => Transfer::Copy,
            Mode::Move => Transfer::Move,
        };
        let result = fastcopy::transfer(kind, std::slice::from_ref(&src.path), &stage, t.clone());
        let staged = path::join(&stage, &src.name);
        let placed = exists(&staged) && !self.ctl.cancelled() && place(self, &staged, &to);
        let stays = !lock(&t.copies).is_empty();
        if placed && stays {
            // (a move whose source did not all go: each by its place, no longer the staging one)
            let at = |p: &mut PathBuf| {
                let inside = p.strip_prefix(&staged).map(Path::to_path_buf);
                *p = match inside {
                    Ok(inside) if !inside.as_os_str().is_empty() => to.join(inside),
                    _ => to.clone(),
                };
            };
            lock(&t.copies).iter_mut().for_each(|(_, p)| at(p));
            for (from, mut to) in std::mem::take(&mut *lock(&t.results)) {
                at(&mut to);
                self.out.done.push(Done::Moved { from, to });
            }
            self.take_copies(t);
        } else if placed {
            self.out.done.push(match mode {
                Mode::Copy => {
                    fileops::unstage(&mut lock(&t.landed), &staged, &to);
                    Done::Copied {
                        from: src.path.clone(),
                        to,
                        made: None,
                    }
                }
                Mode::Move => Done::Moved {
                    from: src.path.clone(),
                    to,
                },
            });
            if mode == Mode::Copy {
                self.take_landed(t, self.out.done.len() - 1);
            }
        }
        self.result(t, result, std::slice::from_ref(src));
        if !placed && mode == Mode::Move && exists(&staged) {
            self.move_back(src, &staged, &stage);
        }
        // (a copy cut short is only a copy: it goes; what a move left there is the item
        // itself, and stays)
        if exact::remove_dir(&stage).is_err() && mode == Mode::Copy {
            let _ = std::fs::remove_dir_all(exact::exact(&stage));
        }
    }

    /// A move onto another volume that reached its staging folder but not its place (the
    /// name in use, cancelled at the end): the item goes back where it was. When even that
    /// fails it stays in the staging folder, which the error names, and the undo knows it.
    /// (With its source still there, what the staging folder holds is a copy: it is named,
    /// and left.)
    fn move_back(&mut self, src: &Source, staged: &Path, stage: &Path) {
        if !exists(&src.path) {
            let back = path::parent(&src.path).unwrap_or_default();
            // (its own tracker: the operation's may be cancelled, and nothing is asked)
            let mut t = Tracker::new(Box::new(|_, _, _| {}), Arc::default());
            t.quiet = self.ctl.quiet();
            let staged = [staged.to_path_buf()];
            let _ = fastcopy::transfer(Transfer::Move, &staged, &back, Arc::new(t));
            let [staged] = &staged;
            if exists(&src.path) && !exists(staged) {
                return;
            }
            self.out.done.push(Done::Moved {
                from: src.path.clone(),
                to: staged.to_path_buf(),
            });
        }
        self.fail(&src.name, words::staged(stage));
    }

    fn duplicate(&mut self, sources: &[Source], name: Option<&str>) {
        let t = self.tracker(Some((OnConflict::Ask, &Given::default())));
        if let (Some(name), [one]) = (name, sources) {
            let folder = path::parent(&one.path).unwrap_or_default();
            self.transfer_as(Mode::Copy, one, &folder, name, &t);
            return;
        }
        // each in its own folder, under its free name (`nom (2).ext`)
        let mut folders: Vec<(PathBuf, Vec<Source>)> = Vec::new();
        for s in sources {
            let folder = path::parent(&s.path).unwrap_or_default();
            match folders.iter_mut().find(|(f, _)| path::same(f, &folder)) {
                Some((_, v)) => v.push(s.clone()),
                None => folders.push((folder, vec![s.clone()])),
            }
        }
        for (folder, group) in folders {
            if self.ctl.cancelled() {
                break;
            }
            let paths: Vec<PathBuf> = group.iter().map(|s| s.path.clone()).collect();
            lock(&t.results).clear();
            lock(&t.failures).clear();
            let result = fastcopy::transfer(Transfer::Copy, &paths, &folder, t.clone());
            let mut sub = Run::new(self.on, self.ctl);
            sub.collect(&t, Mode::Copy, result, &group);
            self.merge(sub.out);
        }
    }

    fn merge(&mut self, other: Outcome) {
        crate::ops::merge(&mut self.out, other);
    }

    /// What has each name when its turn comes: an item that another replaced while the operation
    /// waited in the queue is not told from it, for a copy or a move too, for the person as for an
    /// agent. What goes by mistake is in the bin; only a deletion for good has what it asked for
    /// (`seen` of [`Work::Delete`]).
    fn recycle(&mut self, sources: &[Source]) {
        self.recycle_seen(sources, None);
    }

    /// [`recycle`](Self::recycle) for an undo: an item gone, or a file that is no longer as it was
    /// `seen`, when its turn comes, is counted as changed. Without `seen` (F8), what is there goes
    /// and an item gone is an error, named.
    fn recycle_seen(&mut self, sources: &[Source], seen: Option<&HashMap<&Path, &Stamp>>) {
        self.recycle_in(sources, seen, false);
    }

    /// [`recycle_seen`](Self::recycle_seen); `never_for_good`: the engine goes the quiet way, as for
    /// an agent, whatever the operation's: what the bin does not take stays where it is, an error
    /// ([`Left::Bin`]), and nothing is ever deleted for good, even after a question of Windows.
    fn recycle_in(
        &mut self,
        sources: &[Source],
        seen: Option<&HashMap<&Path, &Stamp>>,
        never_for_good: bool,
    ) {
        let mut t = self.tracker(None);
        if let Some(t) = Arc::get_mut(&mut t) {
            t.quiet |= never_for_good;
            if let Some(seen) = seen {
                let seen: HashMap<PathBuf, Stamp> = (sources.iter())
                    .filter_map(|s| Some((s.path.clone(), **seen.get(s.path.as_path())?)))
                    .collect();
                t.still = Some(Box::new(move |p, now| {
                    // (one that cannot be looked at is the engine's to say: the bin gives it back)
                    let (Some(then), Some(now)) = (seen.get(p), now) else {
                        return true;
                    };
                    then.same_item(&stamp_from(now, None))
                }));
            }
        }
        let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        let result = fileops::delete_tracked(&paths, false, t.clone());
        for (from, bin) in lock(&t.results).iter().cloned() {
            self.out.done.push(Done::Binned { from, bin });
        }
        // (an error is about those that did not go)
        let changed = std::mem::take(&mut *lock(&t.changed));
        self.out.changed += u32::try_from(changed.len()).unwrap_or(u32::MAX);
        let mut gone: HashSet<PathBuf> = changed.into_iter().collect();
        gone.extend(lock(&t.results).iter().map(|(p, _)| p.clone()));
        let left: Vec<Source> = sources
            .iter()
            .filter(|s| !gone.contains(&s.path))
            .cloned()
            .collect();
        self.result(&t, result, &left);
    }

    /// A synchronisation of « Comparer les dossiers »: the copies, one folder after the other in the
    /// order they first come, every conflict answered as the person did (each file the comparison
    /// saw is replaced while it is the same: [`OnConflict::ReplaceSame`]); then the items of the
    /// right side to the recycle bin, each while it is as the comparison saw it. Never deleted for
    /// good: what the bin does not take stays, named ([`recycle_in`](Self::recycle_in)). The card
    /// goes over the whole of it. A cancel, or a folder that cannot be had, stops it.
    ///
    /// `allowed`: an agent's, which is looked at again first
    /// ([`still_allowed`](Self::still_allowed)), and throws nothing away once a copy failed.
    fn sync(
        &mut self,
        copies: &[SyncCopy],
        bin: &[(Source, Stamp)],
        how: (OnConflict, &Given),
        allowed: Option<Allowed>,
    ) {
        let still;
        let agents = allowed.is_some();
        let bin = match allowed {
            Some(allowed) => {
                let Some(kept) = self.still_allowed(bin, allowed) else {
                    return;
                };
                still = kept;
                &still[..]
            }
            None => bin,
        };
        let failed = self.out.failed.len();
        let mut groups: Vec<(&Path, Vec<Source>)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for c in copies {
            let i = *at.entry(path::key(&c.dest)).or_insert_with(|| {
                groups.push((&c.dest, Vec::new()));
                groups.len() - 1
            });
            groups[i].1.push(c.source.clone());
        }
        let (mut span, weights) = span_of(groups.iter().map(|(_, s)| &s[..]), bin.len() as u64);
        for ((dest, sources), (items, bytes)) in groups.iter().zip(weights) {
            if self.ctl.cancelled() || self.out.fatal.is_some() {
                return;
            }
            self.whole = Some(span);
            // (each is a folder: one that is gone since is made again, never a name for the item)
            self.transfer_into(Mode::Copy, sources, dest, how, false);
            span.items += items;
            span.bytes += bytes;
        }
        if bin.is_empty() || self.ctl.cancelled() || self.out.fatal.is_some() {
            return;
        }
        if agents && !bin.is_empty() && self.out.failed.len() > failed {
            self.fail("", hold_core::messages::SYNC_NOT_ALL_COPIED);
            return;
        }
        // (the folders are no longer what was compared: nothing goes to the bin for it)
        if copies.iter().any(|c| is_gone(&c.source.path)) {
            self.out.fatal = Some(self.code(ERROR_FILE_NOT_FOUND));
            return;
        }
        span.bytes = span.all_bytes;
        self.whole = Some(span);
        let sources: Vec<Source> = bin.iter().map(|(s, _)| s.clone()).collect();
        let seen: HashMap<&Path, &Stamp> =
            (bin.iter()).map(|(s, st)| (s.path.as_path(), st)).collect();
        self.recycle_in(&sources, Some(&seen), true);
    }

    /// Of `bin`, what is still as the person was shown it, the others named; `None`, said, when the
    /// recycle bin would no longer keep all that goes there, the files `replaced` too: nothing is then
    /// done.
    fn still_allowed(
        &mut self,
        bin: &[(Source, Stamp)],
        Allowed {
            shown: allowed,
            left,
            right,
            replaced,
        }: Allowed,
    ) -> Option<Vec<(Source, Stamp)>> {
        let ctl = self.ctl;
        let stop = || ctl.cancelled();
        let folders: HashMap<String, (u64, u64)> = (allowed.folders.iter())
            .map(|(p, files, bytes)| (path::key(p), (*files, *bytes)))
            .collect();
        let same = |s: &Source, seen: &Stamp| {
            // (the left has it by now: it is no longer only on the right)
            let twin = path::below(right, &s.path).map(|inner| path::join(left, &inner));
            if twin.is_some_and(|twin| exists(&verbatim(&twin))) {
                return false;
            }
            if !s.is_dir {
                return stamp_of(&s.path).is_some_and(|now| seen.same_item(&now));
            }
            let find = super::WinFind;
            let (tree, gone) = crate::disk_usage::measure(&find, &s.path, &stop, &mut |_| {});
            let holds = (u64::from(tree.files(0)), tree.size(0));
            !gone && folders.get(&path::key(&s.path)) == Some(&holds)
        };
        let (kept, changed): (Vec<_>, Vec<_>) =
            bin.iter().cloned().partition(|(s, seen)| same(s, seen));
        let mut going: Vec<PathBuf> = kept.iter().map(|(s, _)| s.path.clone()).collect();
        going.extend(replaced);
        let (never, unsure) = crate::agents::syncs::bin_verdict(self.on, going, &stop);
        if stop() {
            self.out.cancelled = true;
            return None;
        }
        let erased: HashSet<String> = allowed.erased.iter().map(|p| path::key(p)).collect();
        let shown = never.iter().all(|p| erased.contains(&path::key(p)));
        if !shown || !unsure.is_empty() {
            self.out.fatal = Some(hold_core::messages::SYNC_NO_ROOM.into());
            return None;
        }
        for (s, _) in &changed {
            self.fail(&s.name, hold_core::messages::SYNC_CHANGED);
        }
        Some(kept)
    }

    /// Deletes `sources` for good. With `seen` (an agent's), an item goes only if it is still the
    /// one the person was shown: another under its name stays, as does one that nothing tells any
    /// more, and is named.
    fn delete(&mut self, sources: &[Source], seen: &[(PathBuf, Stamp)]) {
        let mut t = self.tracker(None);
        if let (Some(t), false) = (Arc::get_mut(&mut t), seen.is_empty()) {
            let seen: HashMap<PathBuf, Stamp> = seen.iter().cloned().collect();
            t.still = Some(Box::new(move |p, _| {
                let now = stamp_of(p);
                (seen.get(p).zip(now)).is_some_and(|(then, now)| then.surely(&now))
            }));
        }
        let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        let result = fileops::delete_tracked(&paths, true, t.clone());
        let changed: HashSet<PathBuf> = lock(&t.changed).drain(..).collect();
        // (an error is about the others)
        let (stayed, left): (Vec<_>, Vec<_>) =
            (sources.iter().cloned()).partition(|s| changed.contains(&s.path));
        for s in &stayed {
            self.fail(&s.name, words::NOT_DELETED);
        }
        self.result(&t, result, &left);
    }

    fn rename(&mut self, from: &Path, to: &Path) {
        let renamed = match self.ctl.quiet() {
            true => (fileops::rename_quietly(from, &name_of(to)))
                .map(|()| true)
                .map_err(Into::into),
            false => fileops::rename(from, &name_of(to)),
        };
        match renamed {
            Ok(true) => self.out.done.push(Done::Renamed {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
            }),
            Ok(false) => self.fail(name_of(from), words::ACCESS_DENIED),
            Err(e) => self.fail(name_of(from), self.why(&e)),
        }
    }

    /// A multi-rename: all of it or nothing ([`rename_all`](crate::multi_rename::rename_all)),
    /// never through the shell (no elevation is asked) and never over an item. What could not
    /// be put back is said as single renames, for the undo.
    fn rename_all(&mut self, dir: &Path, names: &[(String, String)]) {
        let at = |name: &str| path::join(dir, name);
        let ran = crate::multi_rename::rename_all(
            names,
            |name| exists(&at(name)),
            // (in its own folder: a flat view's names have their subfolder in front)
            |from, to| fileops::rename_quietly(&at(from), shown_name(to)),
        );
        let stuck = match ran {
            Ok(()) => {
                self.out.done.push(Done::RenamedAll {
                    dir: dir.to_path_buf(),
                    names: names.to_vec(),
                });
                return;
            }
            Err(stuck) => stuck,
        };
        let why = match stuck.error.raw_os_error() {
            // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
            Some(32 | 33) => Stopped::InUse,
            // ERROR_ACCESS_DENIED
            Some(5) => Stopped::Denied,
            Some(code) => Stopped::Other(self.code(code)),
            None => Stopped::Other(stuck.error.to_string()),
        };
        let message = multi_rename::stopped(shown_name(&stuck.name), &why);
        self.fail(stuck.name, message);
        for (was, now) in stuck.left {
            self.out.done.push(Done::Renamed {
                from: at(&was),
                to: at(&now),
            });
        }
    }

    /// The undo of a multi-rename: nothing is done when one of its items changed since, or when
    /// an old name is taken by something that is not of it.
    fn undo_rename_all(&mut self, dir: &Path, names: &[(String, String)], seen: &[Option<Stamp>]) {
        let at = |name: &str| path::join(dir, name);
        let ours: HashSet<String> = names.iter().map(|(now, _)| now.to_lowercase()).collect();
        let still = (names
            .iter()
            .zip(seen.iter().chain(std::iter::repeat(&None))))
        .all(|((now, _), seen)| exists(&at(now)) && unchanged(&at(now), seen.as_ref()));
        let free = names
            .iter()
            .all(|(_, old)| ours.contains(&old.to_lowercase()) || !exists(&at(old)));
        if !still || !free {
            self.out.changed += u32::try_from(names.len()).unwrap_or(u32::MAX);
            return;
        }
        self.rename_all(dir, names);
    }

    fn new_folder(&mut self, at: &Path) {
        let (dir, names) = split_existing(at);
        let made = match self.ctl.quiet() {
            true => fileops::new_folder_quietly(&dir, &names),
            false => fileops::new_folder(&dir, &names),
        };
        match made {
            Ok(made) => self.out.done.push(folder_made(made.made, &made.path)),
            Err(e) => self.fail(name_of(at), self.why(&e)),
        }
    }

    fn new_file(&mut self, at: &Path) {
        let dir = path::parent(at).unwrap_or_default();
        let made = match self.ctl.quiet() {
            true => fileops::new_text_file_quietly(&dir, &name_of(at)).map_err(Into::into),
            false => fileops::new_text_file(&dir, &name_of(at)),
        };
        match made {
            Ok(p) => self.out.done.push(Done::Created { path: p }),
            Err(e) => self.fail(name_of(at), self.why(&e)),
        }
    }

    /// A text or a picture of the clipboard written as the new file `at` (lot 8), or as the first
    /// free one of `nom (2).ext`, `nom (3).ext`… beside it: each name is taken by the creation
    /// itself, so that nothing that is there, or comes meanwhile, is ever written over. No shell,
    /// no rights asked for: Windows' refusal is the card's error.
    fn paste(&mut self, at: &Path, content: &Pasted) {
        /// Names tried before giving up.
        const TRIES: u32 = 10_000;
        let wanted = name_of(at);
        let dir = path::parent(at).unwrap_or_default();
        if let Err(gone) = folder_there(&dir) {
            self.fail(wanted, gone);
            return;
        }
        let (stem, ext) = names::stem_and_ext(&wanted, false);
        let candidates = std::iter::once(wanted.clone())
            .chain((2..=TRIES).map(|i| format!("{stem} ({i}){ext}")));
        for name in candidates {
            match fileops::new_file_with(&dir, &name, content.bytes()) {
                Ok(made) => {
                    self.out.done.push(Done::Created { path: made });
                    return;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    let why = self.why(&e.into());
                    self.fail(name, why);
                    return;
                }
            }
        }
        // ERROR_FILE_EXISTS
        let why = self.code(80);
        self.fail(wanted, why);
    }

    /// Ctrl Maj F5: each link in turn; a name taken meanwhile is not replaced, that link fails.
    /// Each one made is undone by sending it to the recycle bin.
    fn create_links(&mut self, kind: LinkKind, dest: &Path, links: &[(Source, String)]) {
        let total = links.len() as u64;
        for (i, (source, name)) in links.iter().enumerate() {
            if self.ctl.cancelled() {
                break;
            }
            self.ctl.progress(Progress {
                items: i as u64,
                total_items: total,
                ..Progress::default()
            });
            let at = path::join(dest, name);
            match hold_win::links::create(kind, &source.path, &at) {
                Ok(()) => self.out.done.push(Done::Created { path: at }),
                Err(e) => {
                    let why = match e.raw_os_error() {
                        Some(hold_win::links::PRIVILEGE_NOT_HELD) => NO_SYMLINK.to_string(),
                        Some(code) => self.code(code),
                        None => e.to_string(),
                    };
                    self.fail(name.clone(), why);
                }
            }
        }
    }

    /// An undo: each step on what is there now; an item changed since (gone, its place
    /// taken) is skipped and counted. Nothing is deleted for good: what the recycle bin
    /// does not take is left.
    fn steps(&mut self, steps: &[Step]) {
        let all: u64 = steps.iter().map(items_of).sum();
        let mut before = 0;
        let mut i = 0;
        while let Some(step) = steps.get(i)
            && !self.ctl.cancelled()
        {
            self.ctl.progress(Progress {
                items: before,
                total_items: all,
                ..Progress::default()
            });
            let files = files_together(&steps[i..]);
            let items = match files.len() {
                0 | 1 => items_of(step),
                n => n as u64,
            };
            self.part = Some(Part { before, items, all });
            before += items;
            if files.len() > 1 {
                i += files.len();
                self.undo_files(&files);
                continue;
            }
            i += 1;
            match step {
                Step::Recycle(p, seen) => self.undo_recycle(p, seen.as_ref()),
                Step::RecycleCopy {
                    path,
                    seen,
                    original,
                } => self.undo_copy(path, seen.as_ref(), original),
                Step::RecycleMade { path, seen, made } => {
                    self.undo_unpacked(path, seen.as_ref(), made);
                }
                Step::Restore { bin, to } => {
                    let was = stamp_of(bin);
                    let back = recycle::restore_moved(&[(to.clone(), bin.clone())], &|| {
                        self.ctl.cancelled()
                    });
                    if back.done == 1 {
                        // (some file systems give another number to an item that moves; and one
                        // changed as soon as it is back is not what came back)
                        if let Some(was) = was {
                            let same = |now: &Stamp| Stamp { id: None, ..was }.same_item(now);
                            let now = stamp_of(to).filter(same).unwrap_or(was);
                            self.out.seen.push((to.clone(), now));
                        }
                        self.out.done.push(Done::Restored {
                            bin: bin.clone(),
                            to: to.clone(),
                        });
                    } else {
                        self.out.changed += 1;
                    }
                }
                Step::Move { from, to, seen } => self.undo_move(from, to, seen.as_ref()),
                Step::RenameAll { dir, names, seen } => self.undo_rename_all(dir, names, seen),
                Step::Rename { from, to, seen } => {
                    let case_only = path::same(from, to);
                    if !exists(from)
                        || (exists(to) && !case_only)
                        || !unchanged(from, seen.as_ref())
                    {
                        self.out.changed += 1;
                    } else {
                        self.rename(from, to);
                    }
                }
            }
        }
    }

    /// [`undo_recycle`](Self::undo_recycle) for several files at once: the bin is looked at, and
    /// told, once for all.
    fn undo_files(&mut self, files: &[(&Path, &Stamp)]) {
        let (ours, others): (Vec<_>, Vec<_>) = files
            .iter()
            .partition(|(p, seen)| exists(p) && unchanged(p, Some(seen)));
        self.out.changed += u32::try_from(others.len()).unwrap_or(u32::MAX);
        let seen = ours.iter().copied().collect();
        let ours: Vec<PathBuf> = ours.into_iter().map(|(p, _)| p.to_path_buf()).collect();
        let refused = fastrecycle::bin_refused(&ours);
        for p in &refused {
            self.fail(name_of(p), words::BIN_REFUSES);
        }
        self.bin_together(ours, &refused, &seen);
    }

    /// Sends to the bin, in groups, those of `items` that are not `refused`, each file if it is
    /// still as it was `seen`.
    fn bin_together(
        &mut self,
        items: Vec<PathBuf>,
        refused: &[PathBuf],
        seen: &HashMap<&Path, &Stamp>,
    ) {
        let refused: HashSet<&Path> = refused.iter().map(PathBuf::as_path).collect();
        let sources: Vec<Source> = items
            .into_iter()
            .filter(|p| !refused.contains(p.as_path()))
            .map(|path| Source {
                name: name_of(&path),
                is_dir: exact::is_dir(&path),
                path,
            })
            .collect();
        let (whole, total) = (self.part, sources.len() as u64);
        let mut done = 0;
        for some in sources.chunks(TOGETHER) {
            if self.ctl.cancelled() {
                return;
            }
            self.part = whole.map(|w| {
                let before = w.at(done, total);
                done += some.len() as u64;
                Part {
                    before,
                    items: w.at(done, total) - before,
                    all: w.all,
                }
            });
            self.recycle_seen(some, Some(seen));
        }
    }

    /// [`undo_recycle`](Self::undo_recycle) for the copy `p` of what a move left at `original`: it
    /// may since be the last there is, and then stays, named.
    fn undo_copy(&mut self, p: &Path, seen: Option<&Stamp>, original: &Path) {
        if exists(p) && !still_there(original, p, &|| self.ctl.cancelled()) {
            if !self.ctl.cancelled() {
                self.fail(name_of(p), words::LAST_COPY);
            }
            return;
        }
        self.undo_recycle(p, seen);
    }

    fn undo_recycle(&mut self, p: &Path, seen: Option<&Stamp>) {
        // (by its very name: Windows takes `photos.` for `photos`, which is another)
        if !exists(&verbatim(p)) || !unchanged(p, seen) {
            self.out.changed += 1;
            return;
        }
        if fastrecycle::bin_refuses_any(&[p.to_path_buf()]) {
            self.fail(name_of(p), words::BIN_REFUSES);
            return;
        }
        let source = Source {
            path: p.to_path_buf(),
            name: name_of(p),
            is_dir: exact::is_dir(p),
        };
        let seen = seen.map(|s| (p, s)).into_iter().collect();
        self.recycle_seen(&[source], Some(&seen));
    }

    /// The folder `p` an extraction or a copy made goes to the bin with what it wrote there and nobody
    /// touched. What the person put or changed in it stays, in the folders it is in, and is
    /// counted; what they took away is theirs too.
    fn undo_unpacked(&mut self, p: &Path, seen: Option<&Stamp>, made: &[(PathBuf, Stamp)]) {
        if !exists(p) || !unchanged(p, seen) {
            self.out.changed += 1;
            return;
        }
        let made: HashMap<&Path, &Stamp> = made.iter().map(|(p, s)| (p.as_path(), s)).collect();
        let (ours, others) = untouched(p, &made, &|| self.ctl.cancelled());
        if self.ctl.cancelled() {
            return;
        }
        self.out.changed += others;
        let refused = fastrecycle::bin_refused(&ours);
        if !refused.is_empty() {
            self.fail(name_of(p), words::BIN_REFUSES);
        }
        let of = |item: &PathBuf| Some(*made.get(item.strip_prefix(p).ok()?)?);
        let paths = ours.clone();
        let seen = (paths.iter())
            .filter_map(|item| Some((item.as_path(), of(item)?)))
            .collect();
        self.bin_together(ours, &refused, &seen);
    }

    fn undo_move(&mut self, from: &Path, to: &Path, seen: Option<&Stamp>) {
        if !exists(from) || exists(to) || !unchanged(from, seen) {
            self.out.changed += 1;
            return;
        }
        let Some(folder) = path::parent(to) else {
            self.out.changed += 1;
            return;
        };
        if one_volume(from, to) {
            let _ = exact::create_dir_all(&folder);
            match fileops::rename_no_replace(from, to) {
                Ok(()) => self.out.done.push(Done::Moved {
                    from: from.to_path_buf(),
                    to: to.to_path_buf(),
                }),
                Err(e) => self.fail(name_of(from), code_text(e.raw_os_error().unwrap_or(0))),
            }
            return;
        }
        let source = Source {
            path: from.to_path_buf(),
            name: name_of(from),
            is_dir: exact::is_dir(from),
        };
        let t = self.tracker(Some((OnConflict::KeepBoth, &Given::default())));
        let _ = make_dirs(&folder);
        let name = name_of(to);
        if name.eq_ignore_ascii_case(&source.name) {
            let result =
                fastcopy::transfer(Transfer::Move, &[from.to_path_buf()], &folder, t.clone());
            self.take_binned(&t);
            if !exists(from) && exists(to) {
                self.out.done.push(Done::Moved {
                    from: from.to_path_buf(),
                    to: to.to_path_buf(),
                });
            }
            self.result(&t, result, std::slice::from_ref(&source));
        } else {
            self.transfer_as(Mode::Move, &source, &folder, &name, &t);
        }
    }
}

/// Where the arriving items of a conflict are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Arriving {
    /// Files, which can change while a question waits.
    OnDisk,
    /// In an archive.
    InArchive,
}

/// The answers of the operation done again; made once for all its questions.
#[derive(Clone, Default)]
pub(super) struct Given(Arc<Before>);

#[derive(Default)]
struct Before {
    /// Those given for a file and its place, by the [`path::key`] of each, in the order they were
    /// given, with what each was about.
    answers: HashMap<(String, String), Vec<(Resolve, Stamp)>>,
    /// The files a rule replaced ([`OnConflict::ReplaceSame`]), by the [`path::key`] of their place.
    replaced: HashMap<String, Stamp>,
}

impl Given {
    pub(super) fn is_empty(&self) -> bool {
        self.0.answers.is_empty() && self.0.replaced.is_empty()
    }
}

/// The answers of an operation, each with what it was given for.
fn given(asked: &[About], answers: &[(PathBuf, Resolve)]) -> Given {
    let mut before = Before::default();
    for (it, (dst, r)) in asked.iter().zip(answers) {
        let place = path::key(dst);
        if path::same(&it.source, dst) {
            before.replaced.insert(place, it.there);
            continue;
        }
        let its = (before.answers.entry((path::key(&it.source), place))).or_default();
        its.push((r.clone(), it.there));
    }
    Given(Arc::new(before))
}

/// The engine's conflicts answered: those given before (a redo's), those the rule « Si un
/// fichier existe » settles, then the rest asked of the view; `None` cancels the copy.
///
/// A « Remplacer » of the view is for what it showed: a file that changed while the question waited
/// is asked about again, with what is there now, and one that changes later is not replaced
/// ([`fastcopy::Resolve::ReplaceOnly`]). « Faire de même pour les autres » answers for the files of
/// that one question, each looked at in the same way.
///
/// Several sources can go to one place (the results of a search): the view answers in the order it
/// is asked, and each source has the answer given for it. An answer given before serves its own
/// source only, whatever the questions (a move from two volumes asks one for each, and each
/// archive has its own): a source that has none follows the rule. And « Remplacer » serves for the
/// file it was about only: when another is there, or it changed since, it is asked about as any
/// other. So does « Remplacer » chosen beforehand and done again ([`OnConflict::ReplaceSame`]), for
/// whichever file comes. `ours`: what this operation wrote itself until now, by [`path::key`]; it is
/// not the file of the first time, but it is what that one was.
pub(super) fn ask(
    ctl: &OpCtl,
    rule: OnConflict,
    given: &Given,
    list: &[fastcopy::Conflict],
    arriving: Arriving,
    ours: &HashMap<String, Stamp>,
) -> Option<Asked> {
    // how many of the answers for one file and its place are used
    let mut used: HashMap<(String, String), usize> = HashMap::new();
    // the « Remplacer » given before, by their place in `list`, with what each was about; none for
    // the rule
    let mut again: Vec<(usize, Option<Stamp>)> = Vec::new();
    let mut preset = |i: usize, c: &fastcopy::Conflict| -> Option<Resolve> {
        let both = (path::key(&c.src), path::key(&c.dst));
        if let Some(its) = given.0.answers.get(&both) {
            let used = used.entry(both).or_default();
            *used += 1;
            match its.get(*used - 1) {
                Some((Resolve::Replace, there)) => {
                    again.push((i, Some(*there)));
                    return None;
                }
                Some((given, _)) => return Some(given.clone()),
                None => {}
            }
        }
        match rule {
            OnConflict::Ask => None,
            OnConflict::Replace | OnConflict::ReplaceSame if c.mismatched() => {
                Some(Resolve::KeepBoth)
            }
            OnConflict::ReplaceSame => {
                again.push((i, None));
                None
            }
            OnConflict::Replace => Some(Resolve::Replace),
            OnConflict::Skip => Some(Resolve::Skip),
            OnConflict::KeepBoth => Some(Resolve::KeepBoth),
        }
    };
    let engine_s = |r: Resolve| match r {
        Resolve::Replace => fastcopy::Resolve::Replace,
        Resolve::Skip => fastcopy::Resolve::Skip,
        Resolve::KeepBoth => fastcopy::Resolve::KeepBoth,
        Resolve::As(name) => fastcopy::Resolve::As(name),
    };
    let mut answers: Vec<Option<fastcopy::Resolve>> = (list.iter().enumerate())
        .map(|(i, c)| preset(i, c).map(engine_s))
        .collect();
    let mut now: Vec<(usize, fastcopy::Conflict)> =
        (again.iter()).map(|&(i, _)| (i, list[i].clone())).collect();
    look_again(&mut now, arriving);
    let numbers = numbers_of(&now);
    for (((i, then), (_, c)), id) in again.into_iter().zip(now).zip(numbers) {
        let (there, place) = (stamp_there(&c, id), path::key(&c.dst));
        let own = ours.get(&place).is_some_and(|own| own.surely(&there));
        let same = match then {
            Some(then) if own => Stamp { id: None, ..then }.surely(&there),
            Some(then) => then.surely(&there),
            None => own || (given.0.replaced.get(&place)).is_some_and(|then| then.surely(&there)),
        };
        if same && !c.mismatched() {
            answers[i] = Some(fastcopy::Resolve::ReplaceOnly(c.there()));
        }
    }
    // those to ask about, by their place in `list`, as they are now (a folder's listing can be late
    // on the sizes and times of its files: they would seem to change)
    let mut open: Vec<(usize, fastcopy::Conflict)> = (0..list.len())
        .filter(|&i| answers[i].is_none())
        .map(|i| (i, list[i].clone()))
        .collect();
    look_again(&mut open, arriving);
    let mut unanswered = Vec::new();
    while !open.is_empty() {
        let numbers = numbers_of(&open);
        let shown = (open.iter().zip(numbers))
            .map(|((i, c), id)| Conflict {
                mismatched: c.mismatched() || list[*i].mismatched(),
                ..conflict_of(c, id)
            })
            .collect();
        let mut given = by_place(&ctl.ask(shown)?);
        let mut replaced = Vec::new();
        for (i, c) in open {
            let its = given.get_mut(&path::key(&c.dst));
            match its.and_then(VecDeque::pop_front) {
                Some(Resolve::Replace) => replaced.push((i, c)),
                Some(r) => answers[i] = Some(engine_s(r)),
                None => unanswered.push(c.dst),
            }
        }
        let mut now = replaced.clone();
        look_again(&mut now, arriving);
        open = Vec::new();
        for ((i, shown), (_, now)) in replaced.into_iter().zip(now) {
            if now.there().same(&shown.there()) && now.arriving().same(&shown.arriving()) {
                answers[i] = Some(fastcopy::Resolve::ReplaceOnly(shown.there()));
            } else {
                open.push((i, now));
            }
        }
    }
    let ignored = |a: &&Option<fastcopy::Resolve>| **a == Some(fastcopy::Resolve::Skip);
    Some(Asked {
        skipped: answers.iter().filter(ignored).count() as u64,
        // (without an answer it stays, and is told)
        answers: (answers.into_iter())
            .map(|a| a.unwrap_or(fastcopy::Resolve::Skip))
            .collect(),
        unanswered,
    })
}

/// What [`ask`] was answered.
pub(super) struct Asked {
    /// An answer for each conflict, in their order.
    pub(super) answers: Vec<fastcopy::Resolve>,
    /// The places of those nobody answered for: they are left, and are to be told
    /// ([`Run::not_answered`]).
    pub(super) unanswered: Vec<PathBuf>,
    /// How many are left by « Ignorer », or by the rule.
    pub(super) skipped: u64,
}

/// The answers for each place, by [`path::key`], in the order they were given.
fn by_place(answers: &[(PathBuf, Resolve)]) -> HashMap<String, VecDeque<Resolve>> {
    let mut by: HashMap<String, VecDeque<Resolve>> = HashMap::new();
    for (p, r) in answers {
        by.entry(path::key(p)).or_default().push_back(r.clone());
    }
    by
}

/// How many threads look at the files of a question: on a share each look is a round trip.
const LOOKERS: usize = 8;

/// Puts in each conflict what its files are now. One that is gone, or cannot be looked at, stays as
/// it was told: nothing is replaced in its place without another look.
fn look_again(list: &mut [(usize, fastcopy::Conflict)], arriving: Arriving) {
    let look = |c: &mut fastcopy::Conflict| {
        if let Ok(Some(now)) = Seen::now(&c.dst) {
            (c.dst_dir, c.dst_size, c.dst_time) = (now.dir, now.size, now.time);
        }
        if arriving == Arriving::OnDisk
            && let Ok(Some(now)) = Seen::now(&c.src)
        {
            (c.src_dir, c.src_size, c.src_time) = (now.dir, now.size, now.time);
        }
    };
    together(list, |(_, c)| look(c));
}

/// The number of the file there for each conflict, where the file system gives one.
fn numbers_of(list: &[(usize, fastcopy::Conflict)]) -> Vec<Option<u128>> {
    let mut all: Vec<(&Path, Option<u128>)> = (list.iter())
        .map(|(_, c)| (c.dst.as_path(), None))
        .collect();
    together(&mut all, |(p, id)| {
        *id = fastcopy::file_number(&verbatim(p))
    });
    all.into_iter().map(|(_, id)| id).collect()
}

/// Does `look` for each of `list`, several at once when they are many.
fn together<T: Send>(list: &mut [T], look: impl Fn(&mut T) + Sync) {
    if list.len() < LOOKERS {
        list.iter_mut().for_each(look);
        return;
    }
    let (each, look) = (list.len().div_ceil(LOOKERS), &look);
    std::thread::scope(|s| {
        for part in list.chunks_mut(each) {
            s.spawn(move || part.iter_mut().for_each(look));
        }
    });
}

/// The file there, as a conflict tells it, whose number is `id`.
fn stamp_there(c: &fastcopy::Conflict, id: Option<u128>) -> Stamp {
    Stamp {
        dir: c.dst_dir,
        size: if c.dst_dir { 0 } else { c.dst_size },
        modified_ms: ms(c.dst_time),
        id,
    }
}

/// The engine's conflict, as the state shows it; `id`: the number of the file there.
fn conflict_of(c: &fastcopy::Conflict, id: Option<u128>) -> Conflict {
    let folder = path::parent(&c.dst).unwrap_or_default();
    let name = name_of(&c.dst);
    let free = free_path(&folder, &name, c.dst_dir);
    Conflict {
        source: c.src.clone(),
        free_name: name_of(&free),
        name,
        folder,
        new: Facts {
            size: c.src_size,
            modified_ms: ms(c.src_time),
        },
        existing: Facts {
            size: c.dst_size,
            modified_ms: ms(c.dst_time),
        },
        there: stamp_there(c, id),
        mismatched: c.mismatched(),
        // (the disk and SMB replace on condition)
        limit: None,
    }
}

/// The tracker of a resume: `t`, without questions (the choices were made), checking as the copy
/// did (`verify`), and the files a « Remplacer » writes over sent to the bin, as in any copy.
fn resume_tracker(t: Arc<Tracker>, verify: bool) -> Arc<Tracker> {
    match Arc::try_unwrap(t) {
        Ok(mut t) => {
            t.verify = verify;
            Arc::new(t.keeping_replaced_in_bin())
        }
        // (never: the tracker was just made)
        Err(t) => t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A resume keeps the files it replaces in the bin, as the copy it carries on (review C1).
    #[test]
    fn a_resume_sends_what_it_replaces_to_the_bin() {
        let fresh = || Arc::new(Tracker::new(Box::new(|_, _, _| {}), Arc::default()));
        let t = resume_tracker(fresh(), true);
        assert!(t.on_replaced.is_some(), "the bin takes the replaced files");
        assert!(t.verify);
        assert!(!resume_tracker(fresh(), false).verify);
    }

    #[test]
    fn names_split_at_their_last_dot() {
        assert_eq!(
            split_name("rapport.pdf", false),
            ("rapport".into(), ".pdf".into())
        );
        assert_eq!(
            split_name(".gitignore", false),
            (".gitignore".into(), String::new())
        );
        assert_eq!(split_name("v1.2", true), ("v1.2".into(), String::new()));
    }

    #[test]
    fn a_new_folder_s_missing_part_is_split_from_what_exists() {
        let root = std::env::temp_dir();
        let at = root.join("hold-missing-a").join("b").join("c");
        let (dir, rest) = split_existing(&at);
        assert!(path::same(&dir, &root), "{}", dir.display());
        assert_eq!(rest, r"hold-missing-a\b\c");
    }

    #[test]
    fn the_drive_of_a_path() {
        assert_eq!(drive_of(Path::new(r"E:\Sauvegarde")), "E:");
        assert_eq!(
            drive_of(Path::new(r"\\serveur\partage\x")),
            r"\\serveur\partage"
        );
    }

    /// What each part of an operation says is in what the whole says.
    #[test]
    fn the_parts_of_an_operation_lose_nothing() {
        let part = |n: usize| Outcome {
            done: vec![Done::Created {
                path: PathBuf::from(n.to_string()),
            }],
            failed: vec![Failure {
                name: n.to_string(),
                message: String::new(),
                check: None,
            }],
            cancelled: n == 1,
            fatal: (n == 1).then(|| "fatal".into()),
            changed: 1,
            seen: Vec::new(),
            locked: (n == 1).then_some(true),
            archive: (n == 1).then(|| "a.zip".into()),
            files: 2,
            unverified: n == 1,
            open_ended: n == 1,
            unread: 4,
            links: 15,
            links_named: (0..15).map(|i| format!("{n}-{i}")).collect(),
            skipped: 3,
            no_streams: (n == 1).then(|| "sans".into()),
            copy: (n == 1).then(|| "copie".into()),
            program: n == 1,
            cut_kept: n == 1,
            verified: n == 1,
            kept_sources: vec![PathBuf::from(format!("source {n}"))],
            kept_old: vec![PathBuf::from(format!("ancien {n}"))],
            restarted: 1,
            absent: vec![PathBuf::from(format!("absent {n}"))],
            send_back: (n == 1).then_some(hold_core::ops::SendBackEnd::Nothing),
            account: (n == 1).then(|| r"\\nas\photos".into()),
        };
        let mut all = Outcome::default();
        crate::ops::merge(&mut all, part(1));
        crate::ops::merge(&mut all, part(2));
        let one = part(1);
        assert_eq!((all.done.len(), all.failed.len()), (2, 2));
        assert_eq!((all.changed, all.files, all.skipped), (2, 4, 6));
        assert_eq!(all.unread, 8);
        assert_eq!((all.links, all.links_named.len()), (30, LINKS_NAMED));
        assert_eq!(all.links_named[..15], one.links_named);
        assert!(all.cancelled && all.unverified && all.open_ended && all.program && all.cut_kept);
        assert!(all.verified);
        assert_eq!(all.no_streams, one.no_streams);
        assert_eq!(
            (
                all.kept_sources.len(),
                all.kept_old.len(),
                all.restarted,
                all.absent.len()
            ),
            (2, 2, 2, 2)
        );
        let once = (
            all.fatal,
            all.locked,
            all.archive,
            all.copy,
            all.send_back,
            all.account,
        );
        assert_eq!(
            once,
            (
                one.fatal,
                one.locked,
                one.archive,
                one.copy,
                one.send_back,
                one.account
            )
        );
    }

    /// The real engine on folders of the test's own; the bin keeps nothing of them.
    mod on_disk {
        use hold_core::ops::undo::{inverse, left_to_undo};

        use super::*;
        use crate::ops::OpCtl;

        /// The folders of a name are on a disk that cannot keep extra data ([`LOSES`]), for a while.
        struct Loses;

        impl Loses {
            fn on(name: &'static str) -> Self {
                LOSES.set(Some(name));
                Self
            }
        }

        impl Drop for Loses {
            fn drop(&mut self) {
                LOSES.set(None);
            }
        }

        struct Scratch(PathBuf);

        impl Scratch {
            fn new(name: &str) -> Self {
                Self::under(&std::env::temp_dir(), name)
            }

            fn under(root: &Path, name: &str) -> Self {
                let b = root.join(format!("hold-winops-{name}-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&b);
                std::fs::create_dir_all(&b).unwrap();
                Scratch(b)
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        /// A folder on a network path (`\\localhost\C$\…\Temp`), or `None` and why: the
        /// share's tests run only with `HOLD_TEST_NETWORK`.
        fn network(test: &str) -> Option<PathBuf> {
            let dir = std::env::var_os("HOLD_TEST_NETWORK").map(PathBuf::from);
            if dir.is_none() {
                eprintln!("NOT RUN: {test} needs HOLD_TEST_NETWORK, a folder on a network path");
            }
            dir
        }

        fn source(p: &Path) -> Source {
            Source {
                path: p.to_path_buf(),
                name: name_of(p),
                is_dir: p.is_dir(),
            }
        }

        /// Removes for good what `out` sent to the bin (the test's own items only).
        fn out_of_bin(out: &Outcome) {
            for d in &out.done {
                if let Done::Binned { bin, .. } = d {
                    if bin.is_dir() {
                        let _ = std::fs::remove_dir_all(bin);
                    } else {
                        let _ = std::fs::remove_file(bin);
                    }
                    if let Some(info) = recycle::info_record_of(bin) {
                        let _ = std::fs::remove_file(info);
                    }
                }
            }
        }

        /// The engine, with nothing of an archive.
        fn engine() -> WinOps {
            let nowhere = std::env::temp_dir().join("hold-winops-nowhere");
            WinOps::new(Tables::new(), TempDir::new(nowhere, 0, 0))
        }

        /// The disk may tell a file with several hard links by another of its names.
        #[test]
        fn a_short_name_gives_way_to_the_same_item_s_only() {
            let up = Path::new(r"D:\x");
            let is = |name: &str, told: &str, same: bool| {
                let real = named(up, name, Some(told.into()), |_| same);
                real.to_string_lossy().into_owned()
            };
            assert_eq!(
                is("RAPPOR~1.TXT", r"D:\x\Rapport long.txt", true),
                r"D:\x\Rapport long.txt"
            );
            assert_eq!(is("a~1.txt", r"D:\y\autre.txt", true), r"D:\x\a~1.txt");
            assert_eq!(is("a~1.txt", r"D:\x\autre.txt", false), r"D:\x\a~1.txt");
            assert_eq!(is("A.TXT", r"D:\x\a.txt", true), r"D:\x\a.txt");
            assert_eq!(is("a.txt", r"D:\x\autre.txt", true), r"D:\x\a.txt");
            assert_eq!(is("a.txt", r"D:\y\a.txt", true), r"D:\x\a.txt");
            assert_eq!(named(up, "a.txt", None, |_| true), Path::new(r"D:\x\a.txt"));
        }

        /// `from` copied or moved to `dest`, every conflict answered `answer`.
        fn transfer(mode: Mode, from: &Path, dest: &Path, answer: Resolve) -> Outcome {
            let ctl = OpCtl::answering(move |list| {
                list.iter()
                    .map(|c| (path::join(&c.folder, &c.name), answer.clone()))
                    .collect()
            });
            let work = Work::Transfer {
                mode,
                sources: vec![source(from)],
                dest: dest.to_path_buf(),
                folder: false,
                on_conflict: OnConflict::Ask,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            };
            let out = engine().run(&work, &ctl);
            out_of_bin(&out);
            out
        }

        /// `photos.` beside `photos`, as WSL or Git can make them: a folder, and a file, of each name,
        /// each with its own name for a text.
        fn twins(at: &Path) -> [PathBuf; 2] {
            for n in ["photos", "photos."] {
                std::fs::create_dir_all(verbatim(&at.join(n))).unwrap();
                std::fs::write(verbatim(&at.join(n).join("dedans.txt")), n).unwrap();
            }
            for n in ["a.txt", "a.txt."] {
                std::fs::write(verbatim(&at.join(n)), n).unwrap();
            }
            ["photos.", "a.txt."].map(|n| at.join(n))
        }

        /// Every file under `dir` and its text, by its path in it.
        fn all_under(dir: &Path) -> Vec<(String, String)> {
            let mut found = Vec::new();
            let mut todo = vec![verbatim(dir)];
            let top = verbatim(dir);
            while let Some(d) = todo.pop() {
                for e in std::fs::read_dir(&d).unwrap() {
                    let e = e.unwrap();
                    match e.file_type().unwrap().is_dir() {
                        true => todo.push(e.path()),
                        false => found.push((
                            (e.path().strip_prefix(&top).unwrap().to_str().unwrap()).to_string(),
                            std::fs::read_to_string(e.path()).unwrap(),
                        )),
                    }
                }
            }
            found.sort();
            found
        }

        fn holds(all: &[(String, String)], wanted: &[(&str, &str)]) {
            let all: Vec<_> = (all.iter().map(|(a, b)| (a.as_str(), b.as_str()))).collect();
            assert_eq!(all, wanted);
        }

        /// What stays of [`twins`] when the two that end in a dot are gone.
        const PLAIN: [(&str, &str); 2] = [("a.txt", "a.txt"), (r"photos\dedans.txt", "photos")];
        const BOTH: [(&str, &str); 4] = [
            ("a.txt", "a.txt"),
            ("a.txt.", "a.txt."),
            (r"photos.\dedans.txt", "photos."),
            (r"photos\dedans.txt", "photos"),
        ];

        /// What a scratch folder holds of such names does not go with `remove_dir_all` of a plain path.
        struct Dotted(PathBuf);
        impl Drop for Dotted {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(verbatim(&self.0));
            }
        }

        /// A deletion for good takes the item asked for, never the one beside it: the person's, and an
        /// agent's; of a folder with both in it, all; and with nothing beside it, it goes too.
        #[test]
        fn a_deletion_takes_the_name_that_ends_in_a_dot_itself() {
            let b = Scratch::new("dots-delete");
            let top = Dotted(b.0.join("d"));
            let ops = engine();
            let ctl = OpCtl::answering(|_| Vec::new());
            for agents in [false, true] {
                let two = twins(&top.0);
                let sources: Vec<Source> = two.iter().map(|p| source(p)).collect();
                let seen = match agents {
                    true => (two.iter())
                        .map(|p| (p.clone(), ops.identity(p).unwrap()))
                        .collect(),
                    false => Vec::new(),
                };
                let out = ops.run(&Work::Delete { sources, seen }, &ctl);
                assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
                holds(&all_under(&top.0), &PLAIN);
            }
            // alone
            let alone = top.0.join("seul.");
            std::fs::write(verbatim(&alone), "x").unwrap();
            let sources = vec![source(&alone)];
            let seen = Vec::new();
            let out = ops.run(&Work::Delete { sources, seen }, &ctl);
            assert!(out.failed.is_empty() && !exists(&alone), "{out:?}");
            // both in a folder
            twins(&top.0);
            let sources = vec![source(&top.0)];
            let seen = Vec::new();
            let out = ops.run(&Work::Delete { sources, seen }, &ctl);
            assert!(out.failed.is_empty() && !exists(&top.0), "{out:?}");
        }

        /// A junction `photos.` beside a folder `photos`: the link goes, and nothing of either folder.
        #[test]
        fn a_deletion_of_a_link_with_a_dot_leaves_what_it_leads_to() {
            let b = Scratch::new("dots-link");
            let top = Dotted(b.0.join("d"));
            let (target, plain, link) =
                (b.0.join("but"), top.0.join("photos"), top.0.join("photos."));
            for d in [&target, &plain] {
                std::fs::create_dir_all(d).unwrap();
                std::fs::write(d.join("x.txt"), "x").unwrap();
            }
            // (made under a plain name, then renamed)
            let made = top.0.join("lien");
            hold_win::links::create(LinkKind::Junction, &target, &made).unwrap();
            fileops::rename_no_replace(&made, &link).unwrap();
            let sources = vec![source(&link)];
            let seen = Vec::new();
            let ctl = OpCtl::answering(|_| Vec::new());
            let out = engine().run(&Work::Delete { sources, seen }, &ctl);
            assert!(out.failed.is_empty() && !exists(&link), "{out:?}");
            assert_eq!(
                (names(&target), names(&plain)),
                (names(&plain), vec!["x.txt".into()])
            );
        }

        /// Copied, or moved, itself: with others, into a folder of such a name, onto another volume
        /// and under a new name; and Ctrl Z takes back the copy, or puts the item back, and nothing
        /// beside it.
        #[test]
        fn a_name_that_ends_in_a_dot_is_copied_moved_and_undone_itself() {
            let ctl = OpCtl::answering(|_| Vec::new());
            for mode in [Mode::Copy, Mode::Move] {
                for (far, dotted) in [(false, false), (true, false), (false, true), (true, true)] {
                    let b = Scratch::new("dots-transfer");
                    let share = by_share(&b.0).unwrap_or_default();
                    if far && share.as_os_str().is_empty() {
                        eprintln!("NOT RUN: from another volume, no administrative share");
                        continue;
                    }
                    let top = Dotted(b.0.join("d"));
                    let (from, to) = (top.0.join("de"), top.0.join("vers"));
                    let dest = to.join(if dotted { "x." } else { "x" });
                    std::fs::create_dir_all(verbatim(&dest)).unwrap();
                    // (what is there already, and is no part of it)
                    std::fs::create_dir_all(to.join("x")).unwrap();
                    twins(&to.join("x").join("autre"));
                    let two = twins(&from);
                    let given = |p: &PathBuf| match far {
                        true => share.join(p.strip_prefix(&b.0).unwrap()),
                        false => p.clone(),
                    };
                    let work = Work::Transfer {
                        mode,
                        sources: two.iter().map(|p| source(&given(p))).collect(),
                        dest: dest.clone(),
                        folder: true,
                        on_conflict: OnConflict::Ask,
                        answers: Vec::new(),
                        asked: Vec::new(),
                        flat: None,
                    };
                    let case = format!("{mode:?} {far} {dotted}");
                    let out = engine().run(&work, &ctl);
                    assert!(
                        out.failed.is_empty() && out.fatal.is_none(),
                        "{case} {out:?}"
                    );
                    assert_eq!(out.done.len(), 2, "{case} {out:?}");
                    let read = |p: PathBuf| std::fs::read_to_string(verbatim(&p)).unwrap();
                    assert_eq!(read(dest.join("a.txt.")), "a.txt.", "{case}");
                    assert_eq!(read(dest.join("photos.").join("dedans.txt")), "photos.");
                    assert!(!exists(&dest.join("a.txt")) && !exists(&dest.join("photos")));
                    let stays: &[_] = if mode == Mode::Copy { &BOTH } else { &PLAIN };
                    holds(&all_under(&from), stays);
                    let beside = all_under(&to.join("x").join("autre"));
                    // Ctrl Z
                    let back = engine().run(&Work::Steps(inverse(&out.done, &out.seen)), &ctl);
                    out_of_bin(&back);
                    assert_eq!((back.changed, back.failed.len()), (0, 0), "{case} {back:?}");
                    holds(&all_under(&from), &BOTH);
                    assert!(
                        !exists(&dest.join("a.txt.")) && !exists(&dest.join("photos.")),
                        "{case}"
                    );
                    assert_eq!(all_under(&to.join("x").join("autre")), beside, "{case}");
                }
            }
        }

        /// `photos.` to another volume as `photos`, the way to be rid of the dot: it is there, and not
        /// left in the folder it goes through.
        #[test]
        fn a_dot_is_dropped_by_a_move_or_a_copy_under_a_new_name() {
            let ctl = OpCtl::answering(|_| Vec::new());
            for mode in [Mode::Copy, Mode::Move] {
                for far in [false, true] {
                    let b = Scratch::new("dots-new-name");
                    let top = Dotted(b.0.join("d"));
                    let (from, dest) = (top.0.join("de"), top.0.join("vers"));
                    let two = twins(&from);
                    std::fs::create_dir(&dest).unwrap();
                    TWO_VOLUMES.set(far);
                    for (p, name) in two.iter().zip(["images", "b.txt"]) {
                        let work = Work::Transfer {
                            mode,
                            sources: vec![source(p)],
                            dest: dest.join(name),
                            folder: false,
                            on_conflict: OnConflict::Ask,
                            answers: Vec::new(),
                            asked: Vec::new(),
                            flat: None,
                        };
                        let out = engine().run(&work, &ctl);
                        assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
                        assert_eq!(out.done.len(), 1, "{mode:?} {far} {out:?}");
                    }
                    holds(
                        &all_under(&dest),
                        &[("b.txt", "a.txt."), (r"images\dedans.txt", "photos.")],
                    );
                    assert_eq!(names(&dest), ["b.txt", "images"]);
                    TWO_VOLUMES.set(false);
                    let stays: &[_] = if mode == Mode::Copy { &BOTH } else { &PLAIN };
                    holds(&all_under(&from), stays);
                }
            }
        }

        /// F8, then Ctrl Z; and « Remplacer », then Ctrl Z: the item of that very name goes to the bin
        /// and comes back, under a name there that Windows reads as it is.
        #[test]
        fn a_name_that_ends_in_a_dot_goes_to_the_bin_and_comes_back() {
            let b = Scratch::new("dots-bin");
            let top = Dotted(b.0.join("d"));
            let two = twins(&top.0);
            let ctl = OpCtl::answering(|_| Vec::new());
            let probe = b.0.join("sonde.txt");
            std::fs::write(&probe, "sonde").unwrap();
            // (an ordinary name, by Hold's own way alone: the shell's would ask where there is no bin)
            let t = Arc::new(Tracker::new(Box::new(|_, _, _| {}), Arc::default()));
            let rest = fastrecycle::recycle(std::slice::from_ref(&probe), &t);
            for (_, bin) in lock(&t.results).iter() {
                let _ = std::fs::remove_file(recycle::info_record_of(bin).unwrap());
                std::fs::remove_file(bin).unwrap();
            }
            if !rest.is_empty() {
                eprintln!("NOT RUN: no recycle bin for {}", b.0.display());
                return;
            }
            let sources = two.iter().map(|p| source(p)).collect();
            let out = engine().run(&Work::Recycle { sources }, &ctl);
            assert_eq!(out.done.len(), 2, "{out:?}");
            let left = all_under(&top.0);
            for d in &out.done {
                let Done::Binned { bin, .. } = d else {
                    panic!("{d:?}")
                };
                let name = name_of(bin);
                assert!(!name.ends_with(['.', ' ']), "{name}");
                assert!(exists(&recycle::info_record_of(bin).unwrap()));
            }
            let back = engine().run(&Work::Steps(inverse(&out.done, &out.seen)), &ctl);
            out_of_bin(&out);
            holds(&left, &PLAIN);
            assert_eq!((back.changed, back.failed.len()), (0, 0), "{back:?}");
            holds(&all_under(&top.0), &BOTH);

            let new = top.0.join("neuf");
            std::fs::create_dir(&new).unwrap();
            std::fs::write(verbatim(&new.join("a.txt.")), "neuf").unwrap();
            let out = transfer(Mode::Copy, &new.join("a.txt."), &top.0, Resolve::Replace);
            // (`transfer` takes what it sent to the bin away: the undo is tried apart below)
            assert!(out.failed.is_empty(), "{out:?}");
            assert!(
                out.done.iter().any(|d| matches!(d, Done::Binned { .. })),
                "{out:?}"
            );
            let read = |n: &str| std::fs::read_to_string(verbatim(&top.0.join(n))).unwrap();
            assert_eq!(
                (read("a.txt"), read("a.txt.")),
                ("a.txt".into(), "neuf".into())
            );

            std::fs::write(verbatim(&new.join("a.txt.")), "encore").unwrap();
            let work = Work::Transfer {
                mode: Mode::Copy,
                sources: vec![source(&new.join("a.txt."))],
                dest: top.0.clone(),
                folder: true,
                on_conflict: OnConflict::Replace,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            };
            let out = engine().run(&work, &ctl);
            assert_eq!(read("a.txt."), "encore");
            let back = engine().run(&Work::Steps(inverse(&out.done, &out.seen)), &ctl);
            out_of_bin(&out);
            out_of_bin(&back);
            assert_eq!((back.changed, back.failed.len()), (0, 0), "{back:?}");
            assert_eq!(
                (read("a.txt"), read("a.txt.")),
                ("a.txt".into(), "neuf".into())
            );
        }

        /// An item that is gone is named, the others are copied; all of them gone, each is named.
        #[test]
        fn a_copy_names_an_item_that_is_gone() {
            let b = Scratch::new("copy-gone");
            let dest = b.0.join("cible");
            std::fs::create_dir(&dest).unwrap();
            std::fs::write(b.0.join("a.txt"), "a").unwrap();
            let copy = |given: &[&str]| {
                let work = Work::Transfer {
                    mode: Mode::Copy,
                    sources: given.iter().map(|n| source(&b.0.join(n))).collect(),
                    dest: dest.clone(),
                    folder: true,
                    on_conflict: OnConflict::Ask,
                    answers: Vec::new(),
                    asked: Vec::new(),
                    flat: None,
                };
                engine().run(&work, &OpCtl::answering(|_| Vec::new()))
            };
            // (without the shell's engine, nothing goes on from there: another error says so)
            if hold_win::ops::engine_guard::not_run_without_shell(
                "a_copy_names_an_item_that_is_gone",
            ) {
                return;
            }
            let out = copy(&["parti.txt", "a.txt"]);
            assert_eq!((out.fatal, names(&dest)), (None, vec!["a.txt".into()]));
            assert_eq!(out.failed.len(), 1);
            assert_eq!(out.failed[0].name, "parti.txt");
            assert!(!out.failed[0].message.is_empty());
            let out = copy(&["parti.txt", "aussi.txt"]);
            assert!(out.fatal.is_none() && out.done.is_empty());
            let told: Vec<_> = out.failed.iter().map(|f| f.name.as_str()).collect();
            assert_eq!(told, ["parti.txt", "aussi.txt"]);
            // each source folder is a transfer of its own: one with nothing left stops no other
            std::fs::create_dir(b.0.join("d")).unwrap();
            let sources = vec![source(&b.0.join("d").join("x")), source(&b.0.join("a.txt"))];
            let work = Work::Duplicate {
                sources,
                name: None,
            };
            let out = engine().run(&work, &OpCtl::answering(|_| Vec::new()));
            assert_eq!((out.fatal, out.done.len()), (None, 1));
            assert_eq!(out.failed.len(), 1);
            assert_eq!(out.failed[0].name, "x");
        }

        /// A synchronisation whose left side lost an item since it was compared: it is named, the
        /// others are copied, in every folder, and nothing of the right side goes to the bin.
        #[test]
        fn a_sync_with_an_item_gone_sends_nothing_to_the_bin() {
            let name = "a_sync_with_an_item_gone_sends_nothing_to_the_bin";
            if hold_win::ops::engine_guard::not_run_without_shell(name) {
                return;
            }
            let b = Scratch::new("sync-gone");
            let (left, right) = (b.0.join("gauche"), b.0.join("droite"));
            for dir in [left.join("sous"), right.join("sous")] {
                std::fs::create_dir_all(dir).unwrap();
            }
            std::fs::write(left.join("sous").join("a.txt"), "a").unwrap();
            std::fs::write(right.join("droite.txt"), "d").unwrap();
            let ops = engine();
            let seen = ops.identity(&right.join("droite.txt")).unwrap();
            let work = Work::Sync {
                left: left.clone(),
                right: right.clone(),
                copies: vec![
                    copy_to(&left.join("parti.txt"), &right),
                    copy_to(&left.join("sous").join("a.txt"), &right.join("sous")),
                ],
                bin: vec![(source(&right.join("droite.txt")), seen)],
                on_conflict: OnConflict::ReplaceSame,
                answers: Vec::new(),
                asked: Vec::new(),
                allowed: None,
            };
            let out = ops.run(&work, &OpCtl::answering(|_| Vec::new()));
            assert!(out.fatal.is_some());
            let told: Vec<_> = out.failed.iter().map(|f| f.name.as_str()).collect();
            assert_eq!(told, ["parti.txt"]);
            assert_eq!(names(&right.join("sous")), ["a.txt"]);
            assert_eq!(names(&right), ["droite.txt", "sous"]);
        }

        /// F5 and F6 from a flat view: with « Garder les sous-dossiers », each file in its own
        /// folder, made again, and one Ctrl Z takes it all back; without it, all in one folder, the
        /// second of a name asked about once the first is there. « Remplacer » chosen beforehand
        /// does not lose the first.
        #[test]
        fn the_files_of_a_flat_view_go_where_the_window_said() {
            let b = Scratch::new("flat");
            let (root, to) = (b.0.join("plat"), b.0.join("cible"));
            let work = |mode, keep, on_conflict| {
                let _ = std::fs::remove_dir_all(&root);
                let _ = std::fs::remove_dir_all(&to);
                let mut sources = Vec::new();
                for (dir, name) in [
                    ("a\\b", "x.txt"),
                    ("c", "x.txt"),
                    ("c", "y.txt"),
                    ("", "z.txt"),
                ] {
                    let folder = path::join(&root, dir);
                    std::fs::create_dir_all(&folder).unwrap();
                    let file = folder.join(name);
                    std::fs::write(&file, dir).unwrap();
                    sources.push(source(&file));
                }
                Work::Transfer {
                    mode,
                    sources,
                    dest: to.clone(),
                    folder: true,
                    on_conflict,
                    answers: Vec::new(),
                    asked: Vec::new(),
                    flat: Some(FromFlat {
                        root: root.clone(),
                        keep,
                    }),
                }
            };
            for mode in [Mode::Copy, Mode::Move] {
                let (out, asked) = asked_twice(&work(mode, true, OnConflict::Ask), |_| {});
                assert!(out.fatal.is_none() && out.failed.is_empty(), "{out:#?}");
                assert!(asked.is_empty(), "no name is taken: {asked:?}");
                assert_eq!(names(&to), ["a", "c", "z.txt"]);
                assert_eq!(names(&to.join("a").join("b")), ["x.txt"]);
                assert_eq!(names(&to.join("c")), ["x.txt", "y.txt"]);
                assert!(root.join("a").join("b").is_dir(), "its folders stay");
                let steps = hold_core::ops::undo::inverse(&out.done, &out.seen);
                let undo = engine().run(&Work::Steps(steps), &OpCtl::answering(|_| Vec::new()));
                assert!(undo.failed.is_empty() && undo.changed == 0, "{undo:#?}");
                assert!(!to.exists(), "what it made goes: {undo:#?}");
                assert_eq!(names(&root.join("c")), ["x.txt", "y.txt"]);
                out_of_bin(&undo);

                // (the first stays in the bin, for Ctrl Z)
                let (out, asked) = asked_and_binned(&work(mode, false, OnConflict::Ask), |_| {});
                assert_eq!(asked, [["x.txt"]], "the usual question, for the second");
                assert_eq!(names(&to), ["x.txt", "y.txt", "z.txt"]);
                assert_eq!(std::fs::read_to_string(to.join("x.txt")).unwrap(), "c");
                // each of the two is back, or gone, by its own stamp
                let steps = hold_core::ops::undo::inverse(&out.done, &out.seen);
                let undo = engine().run(&Work::Steps(steps), &OpCtl::answering(|_| Vec::new()));
                assert!(undo.failed.is_empty() && undo.changed == 0, "{undo:#?}");
                assert!(!to.exists(), "{undo:#?}");
                assert_eq!(names(&root.join("a").join("b")), ["x.txt"]);
                assert_eq!(names(&root.join("c")), ["x.txt", "y.txt"]);
                out_of_bin(&undo);

                // names taken in several folders: one question
                let again = work(mode, true, OnConflict::Ask);
                for dir in [to.join("a").join("b"), to.join("c")] {
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::write(dir.join("x.txt"), "avant").unwrap();
                }
                let (out, asked) = asked_twice(&again, |_| {});
                assert_eq!(asked, [["x.txt", "x.txt"]], "once for all the folders");
                let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
                assert_eq!(read(to.join("c").join("x.txt")), "c");
                out_of_bin(&out);

                let (out, asked) = asked_twice(&work(mode, false, OnConflict::Replace), |_| {});
                assert!(asked.is_empty() && out.failed.is_empty(), "{out:#?}");
                assert_eq!(names(&to), ["x (2).txt", "x.txt", "y.txt", "z.txt"]);
            }
        }

        /// A file that became a folder since it was shown, and the reverse, stay: all that a folder
        /// holds would go under the name of a file.
        #[test]
        fn a_deletion_allowed_leaves_an_item_that_changed_kind() {
            let b = Scratch::new("delete-kind");
            let at = |n: &str| b.0.join(n);
            std::fs::write(at("a"), "x").unwrap();
            std::fs::create_dir(at("d")).unwrap();
            let sources = vec![source(&at("a")), source(&at("d"))];
            let engine = engine();
            let seen: Vec<(PathBuf, Stamp)> = (sources.iter())
                .map(|s| (s.path.clone(), engine.identity(&s.path).unwrap()))
                .collect();
            assert_eq!((seen[0].1.dir, seen[1].1.dir), (false, true));
            std::fs::remove_file(at("a")).unwrap();
            std::fs::create_dir(at("a")).unwrap();
            std::fs::remove_dir(at("d")).unwrap();
            std::fs::write(at("d"), "x").unwrap();
            let work = Work::Delete { sources, seen };
            let out = engine.run(&work, &OpCtl::answering(|_| Vec::new()));
            assert_eq!(names(&b.0), ["a", "d"]);
            assert!(out.failed.iter().all(|f| f.message == words::NOT_DELETED));
            assert_eq!(out.failed.len(), 2);
        }

        /// An agent's deletion takes the items the person was shown: another file, or folder, that
        /// took a name since stays and is named, as is one that is gone. What was added in a folder
        /// shown goes with it. The person's own deletion takes what is there.
        #[test]
        fn a_deletion_allowed_takes_only_what_was_shown() {
            let b = Scratch::new("delete-shown");
            let at = |n: &str| b.0.join(n);
            for theirs in [true, false] {
                for name in ["a.txt", "b.txt", "c.txt"] {
                    std::fs::write(at(name), "x").unwrap();
                }
                for name in ["plein", "autre"] {
                    std::fs::create_dir(at(name)).unwrap();
                    std::fs::write(at(name).join("dedans.txt"), "x").unwrap();
                }
                let all = ["a.txt", "b.txt", "c.txt", "plein", "autre"];
                let sources: Vec<Source> = all.iter().map(|n| source(&at(n))).collect();
                let engine = engine();
                let seen: Vec<(PathBuf, Stamp)> = (sources.iter())
                    .map(|s| (s.path.clone(), engine.identity(&s.path).unwrap()))
                    .collect();
                assert_eq!(engine.identity(&at("absent")), None);
                // (the same size and time: only its number tells it)
                std::fs::write(at("neuf.txt"), "y").unwrap();
                let then = std::fs::metadata(at("b.txt")).unwrap().modified().unwrap();
                let file = std::fs::File::options().write(true).open(at("neuf.txt"));
                file.unwrap().set_modified(then).unwrap();
                std::fs::remove_file(at("b.txt")).unwrap();
                std::fs::rename(at("neuf.txt"), at("b.txt")).unwrap();
                std::fs::remove_file(at("c.txt")).unwrap();
                std::fs::write(at("plein").join("ajout.txt"), "x").unwrap();
                std::fs::rename(at("autre"), at("range")).unwrap();
                std::fs::create_dir(at("autre")).unwrap();
                std::fs::write(at("autre").join("precieux.txt"), "x").unwrap();

                let seen = if theirs { seen } else { Vec::new() };
                let work = Work::Delete { sources, seen };
                let out = engine.run(&work, &OpCtl::answering(|_| Vec::new()));
                assert_eq!(out.fatal, None);
                let mut failed: Vec<_> = out.failed.iter().map(|f| f.name.as_str()).collect();
                failed.sort_unstable();
                if theirs {
                    assert_eq!(names(&b.0), ["autre", "b.txt", "range"]);
                    assert!(at("autre").join("precieux.txt").exists());
                    assert_eq!(failed, ["autre", "b.txt", "c.txt"]);
                    assert!(out.failed.iter().all(|f| f.message == words::NOT_DELETED));
                } else {
                    assert_eq!(names(&b.0), ["range"]);
                    assert!(failed.is_empty(), "{out:?}");
                }
                for name in ["autre", "range"] {
                    let _ = std::fs::remove_dir_all(at(name));
                }
                let _ = std::fs::remove_file(at("b.txt"));
            }
        }

        /// `from` copied or moved to `dest`: `meanwhile` runs while each
        /// question waits, given how many came before; every conflict is answered « Remplacer ».
        /// With the names each question told.
        fn asked_and_binned(
            work: &Work,
            meanwhile: impl Fn(usize) + Send + Sync + 'static,
        ) -> (Outcome, Vec<Vec<String>>) {
            let asked = Arc::new(Mutex::new(Vec::new()));
            let told = asked.clone();
            let ctl = OpCtl::answering(move |list| {
                let mut told = lock(&told);
                meanwhile(told.len());
                told.push(list.iter().map(|c| c.name.clone()).collect());
                list.iter()
                    .map(|c| (path::join(&c.folder, &c.name), Resolve::Replace))
                    .collect()
            });
            let out = engine().run(work, &ctl);
            let asked = lock(&asked).clone();
            (out, asked)
        }

        /// [`asked_and_binned`], and nothing of it left in the bin: its undo brings back nothing
        /// from there.
        fn asked_twice(
            work: &Work,
            meanwhile: impl Fn(usize) + Send + Sync + 'static,
        ) -> (Outcome, Vec<Vec<String>>) {
            let (out, asked) = asked_and_binned(work, meanwhile);
            out_of_bin(&out);
            (out, asked)
        }

        fn asking(mode: Mode, sources: Vec<Source>, dest: &Path) -> Work {
            Work::Transfer {
                mode,
                sources,
                dest: dest.to_path_buf(),
                folder: false,
                on_conflict: OnConflict::Ask,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            }
        }

        /// « Remplacer » is for the file shown: another one under its name since is asked about
        /// again, alone, and so is a source that changed. Each file of « Faire de même pour les
        /// autres » is looked at. Nothing changed: one question.
        #[test]
        fn a_file_changed_during_the_question_is_asked_again() {
            let b = Scratch::new("asked-again");
            let (src, dst) = (b.0.join("source"), b.0.join("cible"));
            for mode in [Mode::Copy, Mode::Move] {
                for changed in ["", "dst", "src"] {
                    for dir in [&src, &dst] {
                        let _ = std::fs::remove_dir_all(dir);
                        std::fs::create_dir_all(dir).unwrap();
                    }
                    for name in ["a.txt", "b.txt", "c.txt"] {
                        std::fs::write(src.join(name), "neuf").unwrap();
                        std::fs::write(dst.join(name), "ancien").unwrap();
                    }
                    let sources = ["a.txt", "b.txt", "c.txt"].map(|n| source(&src.join(n)));
                    let at = match changed {
                        "dst" => Some(dst.join("b.txt")),
                        "src" => Some(src.join("b.txt")),
                        _ => None,
                    };
                    let work = asking(mode, sources.into(), &dst);
                    let (out, asked) = asked_twice(&work, move |n| {
                        if let (0, Some(at)) = (n, &at) {
                            std::fs::write(at, "un autre contenu").unwrap();
                        }
                    });
                    assert!(out.failed.is_empty(), "{mode:?} {changed}: {out:?}");
                    let all = vec!["a.txt", "b.txt", "c.txt"];
                    let want = match changed {
                        "" => vec![all],
                        _ => vec![all, vec!["b.txt"]],
                    };
                    assert_eq!(asked, want, "{mode:?} {changed}");
                }
            }
        }

        /// `a.txt` of each folder of `from`, holding that folder's name, copied or moved together to
        /// `dest`, which has one. `answers`: those of each question, in the order asked; `meanwhile`
        /// runs while each waits, given how many came before; a question past them is cancelled. With
        /// the operation as a redo has it,
        /// the files then in `dest`, and how many each question showed.
        fn of_one_name_while(
            (mode, rule): (Mode, OnConflict),
            from: &[PathBuf],
            dest: &Path,
            given: &[Option<Resolve>],
            answers: Vec<Vec<Resolve>>,
            meanwhile: impl Fn(usize) + Send + Sync + 'static,
        ) -> (Work, Outcome, Vec<(String, String)>, Vec<usize>) {
            for dir in from.iter().map(PathBuf::as_path).chain([dest]) {
                let _ = std::fs::remove_dir_all(dir);
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join("a.txt"), name_of(dir)).unwrap();
            }
            let mut work = Work::Transfer {
                mode,
                sources: from.iter().map(|d| source(&d.join("a.txt"))).collect(),
                dest: dest.to_path_buf(),
                folder: true,
                on_conflict: rule,
                answers: (given.iter().flatten())
                    .map(|r| (dest.join("a.txt"), r.clone()))
                    .collect(),
                asked: (from.iter().zip(given))
                    .filter(|(_, r)| r.is_some())
                    .map(|(d, _)| About {
                        source: d.join("a.txt"),
                        there: stamp_of(&dest.join("a.txt")).unwrap(),
                    })
                    .collect(),
                flat: None,
            };
            let asked = Arc::new(Mutex::new(Vec::new()));
            let (told, again) = (asked.clone(), Arc::new(Mutex::new(work.clone())));
            let kept = again.clone();
            let stop = Arc::new(std::sync::OnceLock::<Arc<std::sync::atomic::AtomicBool>>::new());
            let cancel = stop.clone();
            let ctl = OpCtl::answering(move |list| {
                let mut told = lock(&told);
                let n = told.len();
                meanwhile(n);
                told.push(list.len());
                // (the answers are kept as the state does)
                let about: Vec<_> = (list.iter())
                    .map(|c| (c.source.clone(), path::join(&c.folder, &c.name)))
                    .collect();
                lock(&kept).asking(&about);
                if n == answers.len() {
                    cancel.get().unwrap().store(true, Ordering::SeqCst);
                    return Vec::new();
                }
                let (about, given): (Vec<_>, Vec<_>) = (list.iter().zip(&answers[n]))
                    .map(|(c, r)| {
                        (
                            About {
                                source: c.source.clone(),
                                there: c.there,
                            },
                            (path::join(&c.folder, &c.name), r.clone()),
                        )
                    })
                    .unzip();
                lock(&kept).answered(&given, about);
                given
            });
            stop.set(ctl.cancel_flag()).unwrap();
            let out = engine().run(&work, &ctl);
            out_of_bin(&out);
            work.clone_from(&lock(&again));
            let text = |n: &String| std::fs::read_to_string(dest.join(n)).unwrap();
            let there = names(dest).iter().map(|n| (n.clone(), text(n))).collect();
            let asked = lock(&asked).clone();
            (work, out, there, asked)
        }

        /// [`of_one_name_while`] with nothing meanwhile, every question answered whole.
        fn of_one_name(
            mode: Mode,
            from: &[PathBuf],
            dest: &Path,
            rule: OnConflict,
            given: &[Option<Resolve>],
            answers: Vec<Vec<Resolve>>,
        ) -> (Outcome, Vec<(String, String)>, Vec<usize>) {
            let sizes: Vec<usize> = answers.iter().map(Vec::len).collect();
            let (_, out, there, asked) =
                of_one_name_while((mode, rule), from, dest, given, answers, |_| {});
            assert_eq!(asked, sizes[..asked.len()]);
            (out, there, asked)
        }

        fn is(there: &[(String, String)], want: &[(&str, &str)]) -> bool {
            let there: Vec<_> = (there.iter())
                .map(|(n, t)| (n.as_str(), t.as_str()))
                .collect();
            there == want
        }

        /// Sources of one name onto a file of that name: each gets the answer given for it. A second
        /// « Remplacer » does not replace the source that has just come: it is kept beside it.
        #[test]
        fn sources_of_one_name_each_get_their_answer() {
            use Resolve::{As, KeepBoth, Replace, Skip};
            let b = Scratch::new("one-name");
            let from = ["un", "deux", "trois"].map(|n| b.0.join(n));
            type Case<'a> = (&'a [Resolve], &'a [(&'a str, &'a str)]);
            let c = As("c.txt".into());
            let cases: &[Case] = &[
                (
                    &[Replace, Replace],
                    &[("a (2).txt", "deux"), ("a.txt", "un")],
                ),
                (
                    &[KeepBoth, KeepBoth],
                    &[
                        ("a (2).txt", "un"),
                        ("a (3).txt", "deux"),
                        ("a.txt", "cible"),
                    ],
                ),
                (&[Skip, Replace], &[("a.txt", "deux")]),
                (&[Replace, Skip], &[("a.txt", "un")]),
                (
                    &[KeepBoth, Replace],
                    &[("a (2).txt", "un"), ("a.txt", "deux")],
                ),
                (&[Skip, Skip], &[("a.txt", "cible")]),
                (
                    &[Replace, Skip, KeepBoth],
                    &[("a (2).txt", "trois"), ("a.txt", "un")],
                ),
                (
                    &[Skip, Replace, Replace],
                    &[("a (2).txt", "trois"), ("a.txt", "deux")],
                ),
                (
                    &[Replace, Replace, Replace],
                    &[
                        ("a (2).txt", "deux"),
                        ("a (3).txt", "trois"),
                        ("a.txt", "un"),
                    ],
                ),
                (&[c, Skip, Replace], &[("a.txt", "trois"), ("c.txt", "un")]),
            ];
            for mode in [Mode::Copy, Mode::Move] {
                for (answers, want) in cases {
                    let from = &from[..answers.len()];
                    // given to the question, or again by a redo
                    for redo in [false, true] {
                        let (given, asked) = match redo {
                            true => (answers.iter().cloned().map(Some).collect(), vec![]),
                            false => (vec![], vec![answers.to_vec()]),
                        };
                        let to = b.0.join("cible");
                        let (out, there, asked) =
                            of_one_name(mode, from, &to, OnConflict::Ask, &given, asked);
                        let what = format!("{mode:?} {answers:?} {redo}: {there:?} {out:?}");
                        assert!(is(&there, want), "{what}");
                        assert!(out.failed.is_empty(), "{what}");
                        assert_eq!(asked.len(), usize::from(!redo), "{what}");
                        for (name, answer) in from.iter().zip(*answers) {
                            let stays = mode == Mode::Copy || *answer == Skip;
                            let at = name.join("a.txt");
                            assert_eq!(at.exists(), stays, "{at:?}: {what}");
                        }
                    }
                }
            }
        }

        /// The file there changed: every « Remplacer » about it is asked again, in the same order.
        #[test]
        fn sources_of_one_name_are_asked_again_in_order() {
            use Resolve::{Replace, Skip};
            let b = Scratch::new("one-name-again");
            let at = b.0.join("cible").join("a.txt");
            let from = ["un", "deux", "trois"].map(|n| b.0.join(n));
            let answers = vec![vec![Replace, Skip, Replace], vec![Skip, Replace]];
            let how = (Mode::Copy, OnConflict::Ask);
            let (_, out, there, asked) =
                of_one_name_while(how, &from, &b.0.join("cible"), &[], answers, move |n| {
                    if n == 0 {
                        std::fs::write(&at, "un autre").unwrap();
                    }
                });
            assert_eq!(asked, [3, 2]);
            assert!(is(&there, &[("a.txt", "trois")]), "{there:?} {out:?}");
        }

        /// A question answered for some only: the others stay, and are named.
        #[test]
        fn a_source_without_an_answer_is_named() {
            let b = Scratch::new("no-answer");
            for (from, answers) in [
                (vec!["un", "deux"], vec![Resolve::Replace]),
                (vec!["un"], vec![]),
            ] {
                let given = answers.len();
                let from: Vec<PathBuf> = from.iter().map(|n| b.0.join(n)).collect();
                let (how, to) = ((Mode::Move, OnConflict::Ask), b.0.join("cible"));
                let (_, out, there, _) =
                    of_one_name_while(how, &from, &to, &[], vec![answers], |_| {});
                let text = if given == 0 { "cible" } else { "un" };
                assert!(is(&there, &[("a.txt", text)]), "{there:?}");
                let left = from.last().unwrap();
                assert!(left.join("a.txt").exists());
                let failed: Vec<_> = out.failed.iter().map(|f| f.name.as_str()).collect();
                assert_eq!(failed, ["a.txt"], "{out:?}");
            }
            // (under another name too)
            std::fs::write(b.0.join("b.txt"), "ancien").unwrap();
            let one = source(&b.0.join("cible").join("a.txt"));
            let work = asking(Mode::Copy, vec![one], &b.0.join("b.txt"));
            let out = engine().run(&work, &OpCtl::answering(|_| Vec::new()));
            assert_eq!(out.failed.len(), 1, "{out:?}");
        }

        /// An item that cannot be looked at is not deleted for an agent, nor left to the shell's
        /// engine: it is named.
        #[test]
        fn a_deletion_allowed_leaves_what_cannot_be_looked_at() {
            let b = Scratch::new("delete-unseen");
            let sources = ["a.txt", "b?.txt"].map(|n| Source {
                path: b.0.join(n),
                name: n.into(),
                is_dir: false,
            });
            std::fs::write(&sources[0].path, "x").unwrap();
            let engine = engine();
            let stamp = engine.identity(&sources[0].path).unwrap();
            let seen = sources.iter().map(|s| (s.path.clone(), stamp)).collect();
            let work = Work::Delete {
                sources: sources.to_vec(),
                seen,
            };
            let out = engine.run(&work, &OpCtl::answering(|_| Vec::new()));
            let failed: Vec<_> = (out.failed.iter())
                .map(|f| (f.name.as_str(), f.message.as_str()))
                .collect();
            assert_eq!(failed, [("b?.txt", words::NOT_DELETED)]);
            assert_eq!(out.fatal, None);
            assert!(names(&b.0).is_empty());
        }

        /// The same under another name (`transfer_as`).
        #[test]
        fn a_file_changed_is_asked_again_under_another_name() {
            let b = Scratch::new("asked-again-as");
            let (a, to) = (b.0.join("a.txt"), b.0.join("b.txt"));
            for (mode, change) in [(Mode::Copy, true), (Mode::Move, true), (Mode::Copy, false)] {
                std::fs::write(&a, "neuf").unwrap();
                std::fs::write(&to, "ancien").unwrap();
                let at = to.clone();
                let work = asking(mode, vec![source(&a)], &to);
                let (out, asked) = asked_twice(&work, move |n| {
                    if n == 0 && change {
                        std::fs::write(&at, "un autre contenu").unwrap();
                    }
                });
                assert!(out.failed.is_empty(), "{out:?}");
                assert_eq!(asked.len(), 1 + usize::from(change), "{mode:?}");
                assert_eq!(std::fs::read_to_string(&to).unwrap(), "neuf");
            }
        }

        /// Changed once the answer is given, while the new file is on its way: it stays, and is named.
        #[test]
        fn a_file_changed_after_the_answer_is_not_replaced() {
            let b = Scratch::new("changed-late");
            let (a, to) = (b.0.join("a.txt"), b.0.join("b.txt"));
            std::fs::write(&a, "neuf").unwrap();
            std::fs::write(&to, "ancien").unwrap();
            let answered = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (told, at) = (answered.clone(), to.clone());
            let ctl = OpCtl::answering(move |_| {
                told.store(true, Ordering::SeqCst);
                vec![(at.clone(), Resolve::Replace)]
            });
            // (the progress of the copy beside it comes before it takes the name)
            let at = to.clone();
            ctl.watch(move |_| {
                if answered.load(Ordering::SeqCst) {
                    std::fs::write(&at, "un autre").unwrap();
                }
            });
            let out = engine().run(&asking(Mode::Copy, vec![source(&a)], &to), &ctl);
            out_of_bin(&out);
            assert_eq!(std::fs::read_to_string(&to).unwrap(), "un autre");
            assert_eq!(names(&b.0), ["a.txt", "b.txt"], "no copy left aside");
            let failed: Vec<_> = (out.failed.iter())
                .map(|f| (f.name.as_str(), f.message.as_str()))
                .collect();
            assert_eq!(failed, [("b.txt", words::NOT_REPLACED)]);
            assert!(out.done.is_empty(), "{out:?}");

            // (what the copies' engine left, whichever way it went)
            let (ops, ctl) = (engine(), OpCtl::answering(|_| Vec::new()));
            let mut run = Run::new(&ops, &ctl);
            let t = run.tracker(None);
            lock(&t.changed).push(to);
            run.result(&t, Ok(true), &[]);
            assert_eq!(run.out.failed[0].message, words::NOT_REPLACED);
        }

        /// An original that Windows keeps from a move is named, for the person too, with where it is
        /// and Windows' reason.
        #[test]
        fn a_source_that_stays_is_named_with_windows_reason() {
            let (ops, ctl) = (engine(), OpCtl::answering(|_| Vec::new()));
            let mut run = Run::new(&ops, &ctl);
            let t = run.tracker(None);
            // (E_ACCESSDENIED: its type is of a crate that is not used here)
            let denied = 0x8007_0005_u32.cast_signed();
            let mut why = Left::SourceStays(Default::default());
            if let Left::SourceStays(hr) = &mut why {
                hr.0 = denied;
            }
            lock(&t.left).push((PathBuf::from(r"C:\d\a.txt"), why));
            run.result(&t, Ok(true), &[]);
            let [told] = &run.out.failed[..] else {
                panic!("{:?}", run.out.failed)
            };
            assert_eq!(told.name, "a.txt");
            let reason = told.message.strip_prefix(words::SOURCE_STAYS).unwrap();
            assert_eq!(reason, format!(" {}", code_text(denied)));
        }

        /// What the two looks at the files of one question cost (`--ignored --nocapture`).
        #[test]
        #[ignore = "a measure, not a check"]
        fn measure_the_looks_of_a_question() {
            let root = std::env::var_os("HOLD_TEST_NETWORK")
                .map_or_else(std::env::temp_dir, PathBuf::from);
            let b = Scratch::under(&root, "looks");
            let mut list = Vec::new();
            for i in 0..5000 {
                let (src, dst) = (b.0.join(format!("{i}.a")), b.0.join(format!("{i}.b")));
                std::fs::write(&src, "x").unwrap();
                std::fs::write(&dst, "x").unwrap();
                list.push((
                    i,
                    fastcopy::Conflict {
                        src,
                        dst,
                        src_dir: false,
                        dst_dir: false,
                        src_size: 0,
                        dst_size: 0,
                        src_time: None,
                        dst_time: None,
                    },
                ));
            }
            for _ in 0..2 {
                let from = std::time::Instant::now();
                look_again(&mut list, Arriving::OnDisk);
                eprintln!("5000 conflicts: {:?}", from.elapsed());
            }
        }

        /// A share says sizes and dates another way: nothing changed there is one question too.
        #[test]
        fn nothing_changed_on_a_share_asks_once() {
            let Some(net) = network("nothing_changed_on_a_share_asks_once") else {
                return;
            };
            let b = Scratch::under(&net, "asked-once-share");
            let (src, dst) = (b.0.join("d"), b.0.join("cible"));
            // (folders that merge: the destination is read as a listing)
            for dir in [&src, &dst.join("d")] {
                std::fs::create_dir_all(dir).unwrap();
                for i in 0..20 {
                    std::fs::write(
                        dir.join(format!("{i}.txt")),
                        dir.to_string_lossy().as_bytes(),
                    )
                    .unwrap();
                }
            }
            let (out, asked) = asked_twice(&asking(Mode::Copy, vec![source(&src)], &dst), |_| {});
            assert!(out.failed.is_empty(), "{out:?}");
            assert_eq!(asked.len(), 1);
        }

        /// Two files of one name, and the one there changes during the question: « Remplacer » is
        /// asked again, for its file only. A redo asks nothing: each has its own last answer.
        #[test]
        fn a_redo_gives_each_file_its_last_answer() {
            use Resolve::{KeepBoth, Replace, Skip};
            let b = Scratch::new("last-answer");
            let from = ["un", "deux"].map(|n| b.0.join(n));
            let to = b.0.join("cible");
            type Case<'a> = ([Resolve; 2], Resolve, &'a [(&'a str, &'a str)]);
            let cases: &[Case] = &[
                (
                    [Replace, KeepBoth],
                    Skip,
                    &[("a (2).txt", "deux"), ("a.txt", "*")],
                ),
                (
                    [Skip, Replace],
                    KeepBoth,
                    &[("a (2).txt", "deux"), ("a.txt", "*")],
                ),
                (
                    [KeepBoth, Replace],
                    Replace,
                    &[("a (2).txt", "un"), ("a.txt", "deux")],
                ),
                ([Replace, Skip], Replace, &[("a.txt", "un")]),
            ];
            for mode in [Mode::Copy, Mode::Move] {
                for (first, second, want) in cases {
                    let what = format!("{mode:?} {first:?} then {second:?}");
                    let there_is = |old: &str| -> Vec<(String, String)> {
                        let text = |t: &str| t.replace('*', old);
                        want.iter().map(|(n, t)| (n.to_string(), text(t))).collect()
                    };
                    let (at, kept) = (to.join("a.txt"), b.0.join("kept.txt"));
                    let keep = kept.clone();
                    let (work, out, there, asked) = of_one_name_while(
                        (mode, OnConflict::Ask),
                        &from,
                        &to,
                        &[],
                        vec![first.to_vec(), vec![second.clone()]],
                        move |n| {
                            if n == 0 {
                                std::fs::write(&at, "un autre").unwrap();
                                // (the file itself, for the undo to bring back)
                                std::fs::hard_link(&at, &keep).unwrap();
                            }
                        },
                    );
                    assert_eq!(asked, [2, 1], "{what}");
                    assert_eq!(there, there_is("un autre"), "{what}: {out:?}");
                    // Ctrl Z, by hand, then Ctrl Y
                    let _ = std::fs::remove_dir_all(&to);
                    for dir in from.iter().chain([&to]) {
                        std::fs::create_dir_all(dir).unwrap();
                        std::fs::write(dir.join("a.txt"), name_of(dir)).unwrap();
                    }
                    std::fs::rename(&kept, to.join("a.txt")).unwrap();
                    let ctl = OpCtl::answering(|list| panic!("asked again: {list:?}"));
                    let out = engine().run(&work, &ctl);
                    out_of_bin(&out);
                    let text = |n: &String| std::fs::read_to_string(to.join(n)).unwrap();
                    let there: Vec<_> = names(&to).iter().map(|n| (n.clone(), text(n))).collect();
                    assert_eq!(there, there_is("un autre"), "{what}, redone: {out:?}");
                }
            }
        }

        /// « Remplacer » given again replaces the very file it was about: one written since, of the
        /// same size too, or another of the same size and date, is asked about. The other answers
        /// replace nothing, whatever is there.
        #[test]
        fn a_redo_replaces_only_what_the_answer_was_about() {
            use Resolve::{KeepBoth, Replace, Skip};
            #[derive(Clone, Copy, Debug, PartialEq)]
            enum Since {
                Nothing,
                Longer,
                SameSize,
                Another,
            }
            let b = Scratch::new("redo-about");
            let (from, to) = ([b.0.join("un")], b.0.join("cible"));
            let (at, kept) = (to.join("a.txt"), b.0.join("kept.txt"));
            let all = [
                Since::Nothing,
                Since::Longer,
                Since::SameSize,
                Since::Another,
            ];
            for mode in [Mode::Copy, Mode::Move] {
                for (first, since) in [Replace, KeepBoth, Skip]
                    .iter()
                    .flat_map(|r| all.map(|s| (r, s)))
                {
                    let what = format!("{mode:?} {first:?} {since:?}");
                    let (there, keep) = (at.clone(), kept.clone());
                    let (work, ..) = of_one_name_while(
                        (mode, OnConflict::Ask),
                        &from,
                        &to,
                        &[],
                        vec![vec![first.clone()]],
                        // (the file itself, for the undo to bring back)
                        move |_| std::fs::hard_link(&there, &keep).unwrap(),
                    );
                    // Ctrl Z, by hand
                    let _ = std::fs::remove_dir_all(&to);
                    std::fs::create_dir_all(&to).unwrap();
                    std::fs::rename(&kept, &at).unwrap();
                    std::fs::write(from[0].join("a.txt"), "un").unwrap();
                    // what the person does since
                    let was = at.metadata().unwrap().modified().unwrap();
                    let dated = |t: SystemTime| {
                        let f = std::fs::File::options().write(true).open(&at).unwrap();
                        f.set_modified(t).unwrap();
                    };
                    let text = match since {
                        Since::Nothing => "cible",
                        Since::Longer => "bien plus long",
                        Since::SameSize | Since::Another => "autre",
                    };
                    match since {
                        Since::Nothing => {}
                        Since::Longer => {
                            std::fs::write(&at, text).unwrap();
                            dated(was);
                        }
                        Since::SameSize => {
                            std::fs::write(&at, text).unwrap();
                            dated(was + std::time::Duration::from_secs(5));
                        }
                        Since::Another => {
                            // (the first one stays, so that its number is not given again)
                            std::fs::rename(&at, &kept).unwrap();
                            std::fs::write(&at, text).unwrap();
                            dated(was);
                        }
                    }
                    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
                    let count = asked.clone();
                    let ctl = OpCtl::answering(move |list| {
                        count.fetch_add(list.len(), Ordering::SeqCst);
                        (list.iter())
                            .map(|c| (path::join(&c.folder, &c.name), Skip))
                            .collect()
                    });
                    let out = engine().run(&work, &ctl);
                    out_of_bin(&out);
                    let _ = std::fs::remove_file(&kept);
                    let replaces = *first == Replace;
                    let asks = replaces && since != Since::Nothing;
                    assert_eq!(asked.load(Ordering::SeqCst), usize::from(asks), "{what}");
                    let want = if replaces && !asks { "un" } else { text };
                    assert_eq!(
                        std::fs::read_to_string(&at).unwrap(),
                        want,
                        "{what}: {out:?}"
                    );
                }
            }
        }

        /// A file the undo has brought back, and that the person changes while the others are still to
        /// come: the redo asks about it, and replaces the other.
        #[test]
        fn a_file_changed_while_the_undo_runs_is_asked_about() {
            for mode in [Mode::Copy, Mode::Move] {
                let b = Scratch::new("undo-runs");
                let (de, vers) = (b.0.join("de"), b.0.join("vers"));
                for d in [&de, &vers] {
                    std::fs::create_dir_all(d).unwrap();
                    for name in ["a.txt", "b.txt"] {
                        std::fs::write(d.join(name), name_of(d)).unwrap();
                    }
                }
                let from = ["a.txt", "b.txt"].map(|n| source(&de.join(n))).to_vec();
                let mut work = asking(mode, from, &vers);
                let Work::Transfer { on_conflict, .. } = &mut work else {
                    unreachable!()
                };
                *on_conflict = OnConflict::Replace;
                let none = || OpCtl::answering(|list| panic!("asked: {list:?}"));
                let out = engine().run(&work, &none());
                if !out.done.iter().any(|d| matches!(d, Done::Binned { .. })) {
                    eprintln!("NOT RUN: a_file_changed_while_the_undo_runs..., no recycle bin");
                    return;
                }
                let ctl = none();
                let changed = Arc::new(Mutex::new(None));
                let (told, at) = (changed.clone(), vers.clone());
                ctl.watch(move |_| {
                    let mut told = lock(&told);
                    let back = ["a.txt", "b.txt"].into_iter().find(|n| {
                        std::fs::read_to_string(at.join(n)).is_ok_and(|text| text == "vers")
                    });
                    if let (None, Some(name)) = (*told, back) {
                        std::fs::write(at.join(name), "de la personne").unwrap();
                        *told = Some(name);
                    }
                });
                let undo = engine().run(&Work::Steps(inverse(&out.done, &out.seen)), &ctl);
                out_of_bin(&out);
                out_of_bin(&undo);
                let name = lock(&changed).expect("one came back before the other");
                work.undone(&undo);
                let asked = Arc::new(Mutex::new(Vec::new()));
                let told = asked.clone();
                let ctl = OpCtl::answering(move |list| {
                    lock(&told).extend(list.iter().map(|c| c.name.clone()));
                    (list.iter())
                        .map(|c| (path::join(&c.folder, &c.name), Resolve::Skip))
                        .collect()
                });
                let again = engine().run(&work, &ctl);
                out_of_bin(&again);
                assert_eq!(*lock(&asked), [name], "{mode:?}");
                let there = |n: &str| std::fs::read_to_string(vers.join(n)).unwrap();
                assert_eq!(there(name), "de la personne", "{mode:?}");
                let other = if name == "a.txt" { "b.txt" } else { "a.txt" };
                assert_eq!(there(other), "de", "{mode:?}");
            }
        }

        /// What has the number of the item of its name there (another path to it, or a cloned disk) is
        /// left, and told: a file, a folder whole, the items of a folder merged. Not what is plainly in
        /// the folder it goes to, beside other items: nothing is said of it.
        #[test]
        fn what_looks_like_itself_is_told_to_the_person() {
            let b = Scratch::new("looks-same");
            let far = by_share(&b.0);
            if far.is_none() {
                eprintln!("NOT RUN: part of what_looks_like_itself..., no administrative share");
            }
            for mode in [Mode::Copy, Mode::Move] {
                for case in ["file", "folder", "merged", "plain"] {
                    let (de, vers) = (b.0.join("de"), b.0.join("vers"));
                    for d in [&de, &vers] {
                        let _ = std::fs::remove_dir_all(d);
                        std::fs::create_dir_all(d.join("Photos")).unwrap();
                    }
                    let photos = de.join("Photos");
                    std::fs::write(photos.join("a.txt"), "un").unwrap();
                    std::fs::write(photos.join("b.txt"), "deux").unwrap();
                    std::fs::write(de.join("r.txt"), "r").unwrap();
                    std::fs::write(vers.join("v.txt"), "v").unwrap();
                    let far = far.as_ref().map(|f| f.join("de"));
                    let (from, to, told) = match (case, far) {
                        ("file", Some(far)) => (vec![de.join("r.txt")], far, vec!["r.txt"]),
                        ("folder", Some(far)) => (vec![photos.clone()], far, vec!["Photos"]),
                        ("merged", _) => {
                            let there = vers.join("Photos").join("a.txt");
                            std::fs::hard_link(photos.join("a.txt"), there).unwrap();
                            (vec![photos.clone()], vers.clone(), vec!["a.txt"])
                        }
                        ("plain", _) => {
                            let from = vec![de.join("r.txt"), vers.join("v.txt")];
                            (from, vers.clone(), vec![])
                        }
                        _ => continue,
                    };
                    let ctl = OpCtl::answering(|list| panic!("asked: {list:?}"));
                    let from: Vec<Source> = (from.iter())
                        .map(|p| Source {
                            is_dir: p.is_dir(),
                            ..source(p)
                        })
                        .collect();
                    let out = engine().run(&asking(mode, from, &to), &ctl);
                    out_of_bin(&out);
                    let what = format!("{mode:?} {case}: {out:?}");
                    let failed: Vec<&str> = out.failed.iter().map(|f| f.name.as_str()).collect();
                    assert_eq!(failed, told, "{what}");
                    let same = |f: &Failure| f.message == words::LOOKS_THE_SAME;
                    assert!(out.failed.iter().all(same), "{what}");
                    assert!(photos.join("a.txt").exists(), "{what}");
                    let rest = match case {
                        "merged" => Some(vers.join("Photos").join("b.txt")),
                        "plain" => Some(vers.join("r.txt")),
                        _ => None,
                    };
                    assert!(rest.is_none_or(|p| p.exists()), "{what}");
                }
            }
        }

        /// A move from two volumes: « Remplacer » for the second's file, which is asked about again
        /// because the one there changed, and cancelled. A redo asks about it, and only about it.
        #[test]
        fn a_redo_asks_about_a_file_whose_second_question_was_cancelled() {
            use Resolve::{KeepBoth, Replace, Skip};
            let b = Scratch::new("cancelled-again");
            let Some(far) = by_share(&b.0) else {
                eprintln!("NOT RUN: a_redo_asks_about_a_file_whose..., no administrative share");
                return;
            };
            let from = [b.0.join("un"), far.join("deux")];
            let to = b.0.join("cible");
            let at = to.join("a.txt");
            let (work, out, there, asked) = of_one_name_while(
                (Mode::Move, OnConflict::Ask),
                &from,
                &to,
                &[],
                vec![vec![KeepBoth], vec![Replace]],
                move |n| {
                    if n == 1 {
                        std::fs::write(&at, "un autre").unwrap();
                    }
                },
            );
            assert_eq!(asked, [1, 1, 1]);
            assert!(out.cancelled, "{out:?}");
            assert!(is(&there, &[("a (2).txt", "un"), ("a.txt", "un autre")]));
            // Ctrl Z, by hand (the file there stays as it changed), then Ctrl Y
            std::fs::rename(to.join("a (2).txt"), from[0].join("a.txt")).unwrap();
            let asked = Arc::new(Mutex::new(Vec::new()));
            let told = asked.clone();
            let ctl = OpCtl::answering(move |list| {
                lock(&told).extend(list.iter().map(|c| c.source.clone()));
                (list.iter())
                    .map(|c| (path::join(&c.folder, &c.name), Skip))
                    .collect()
            });
            let out = engine().run(&work, &ctl);
            out_of_bin(&out);
            assert_eq!(*lock(&asked), [from[1].join("a.txt")]);
            let text = |n: &str| std::fs::read_to_string(to.join(n)).unwrap();
            assert_eq!([text("a.txt"), text("a (2).txt")], ["un autre", "un"]);
            assert!(from[1].join("a.txt").exists());
        }

        /// A redo asks again for the files that had no answer, and for them only: a file that came
        /// since is not given another's.
        #[test]
        fn a_redo_asks_for_the_files_nobody_answered() {
            use Resolve::{Replace, Skip};
            let b = Scratch::new("redo-doubt");
            let from = ["un", "deux"].map(|n| b.0.join(n));
            for (given, answers, want) in [
                ([None, Some(Replace)], vec![vec![Skip]], "deux"),
                ([Some(Replace), None], vec![vec![Skip]], "un"),
                ([None, None], vec![vec![Skip, Replace]], "deux"),
                ([Some(Skip), Some(Skip)], vec![], "cible"),
            ] {
                let (to, questions) = (b.0.join("cible"), answers.len());
                let (_, there, asked) =
                    of_one_name(Mode::Copy, &from, &to, OnConflict::Ask, &given, answers);
                assert_eq!(asked.len(), questions, "{given:?}");
                assert!(is(&there, &[("a.txt", want)]), "{given:?}: {there:?}");
            }
        }

        /// The answer recorded for one file serves that file only: the other part of the move is asked
        /// about its own, or follows the rule.
        #[test]
        fn a_redo_of_a_move_from_two_volumes_asks_for_the_other_file() {
            let b = Scratch::new("two-volumes-redo");
            let Some(far) = by_share(&b.0) else {
                eprintln!("NOT RUN: a_redo_of_a_move_from_two_volumes..., no administrative share");
                return;
            };
            let from = [b.0.join("un"), far.join("deux")];
            let to = b.0.join("cible");
            let mut wrong = Vec::new();
            for (rule, given, questions, want) in [
                (
                    OnConflict::Ask,
                    [Some(Resolve::Skip), None],
                    1,
                    [("a.txt", "deux")].as_slice(),
                ),
                (
                    OnConflict::Ask,
                    [Some(Resolve::KeepBoth), None],
                    1,
                    &[("a (2).txt", "un"), ("a.txt", "deux")],
                ),
                (
                    OnConflict::Replace,
                    [Some(Resolve::Skip), None],
                    0,
                    &[("a.txt", "deux")],
                ),
                (
                    OnConflict::Replace,
                    [None, Some(Resolve::Skip)],
                    0,
                    &[("a (2).txt", "deux"), ("a.txt", "un")],
                ),
            ] {
                let answers = vec![vec![Resolve::Replace]];
                let (out, there, asked) =
                    of_one_name(Mode::Move, &from, &to, rule, &given, answers);
                if asked.len() != questions || !is(&there, want) || !out.failed.is_empty() {
                    wrong.push(format!("{rule:?} {given:?}: asked {asked:?}, {there:?}"));
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        }

        /// Ctrl Z after a move in two parts: each file is back, and the one replaced too.
        #[test]
        fn a_move_from_two_volumes_is_undone() {
            let b = Scratch::new("two-volumes-undo");
            let Some(far) = by_share(&b.0) else {
                eprintln!("NOT RUN: a_move_from_two_volumes_is_undone, no administrative share");
                return;
            };
            let at = |n: &str| b.0.join(n).join("a.txt");
            for n in ["un", "deux", "cible"] {
                std::fs::create_dir_all(b.0.join(n)).unwrap();
                std::fs::write(at(n), n).unwrap();
            }
            let work = Work::Transfer {
                mode: Mode::Move,
                sources: vec![source(&at("un")), source(&far.join("deux").join("a.txt"))],
                dest: b.0.join("cible"),
                folder: true,
                on_conflict: OnConflict::Replace,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            };
            let ctl = OpCtl::answering(|_| Vec::new());
            let out = engine().run(&work, &ctl);
            assert_eq!(names(&b.0.join("cible")), ["a (2).txt", "a.txt"]);
            let binned = |d: &&Done| matches!(d, Done::Binned { .. });
            if out.done.iter().filter(binned).count() != 1 {
                eprintln!("NOT RUN: no recycle bin for {}", b.0.display());
                return;
            }
            let back = engine().run(&Work::Steps(inverse(&out.done, &out.seen)), &ctl);
            assert_eq!((back.changed, back.failed.len()), (0, 0), "{back:?}");
            for n in ["un", "deux", "cible"] {
                assert_eq!(names(&b.0.join(n)), ["a.txt"]);
                assert_eq!(std::fs::read_to_string(at(n)).unwrap(), n);
            }
        }

        /// `dir` by its drive's administrative share: the same folder, and another volume to the
        /// engine. `None` where it cannot be reached (it takes an administrator's account).
        fn by_share(dir: &Path) -> Option<PathBuf> {
            let text = dir.to_str()?;
            let far = PathBuf::from(format!(r"\\localhost\{}${}", &text[..1], &text[2..]));
            far.is_dir().then_some(far)
        }

        /// A move from two volumes goes in two parts: the file the first has just moved is not
        /// replaced by the second's of the same name, which goes beside it. Onto a drive that has a
        /// bin, then onto a share, which has none. (Everywhere: `fastcopy`'s
        /// `the_second_part_of_a_move_goes_beside_the_first`.)
        #[test]
        fn a_move_from_two_volumes_loses_neither_file() {
            let b = Scratch::new("two-volumes");
            let Some(far) = by_share(&b.0) else {
                eprintln!(
                    "NOT RUN: a_move_from_two_volumes_loses_neither_file, no administrative share"
                );
                return;
            };
            let mut wrong = Vec::new();
            for (first, second) in [(&b.0, &far), (&far, &b.0)] {
                let to = first.join("cible");
                for rule in [OnConflict::Replace, OnConflict::Ask] {
                    let from = [first.join("un"), second.join("deux")];
                    let answers = vec![vec![Resolve::Replace]; 2];
                    let (out, there, asked) =
                        of_one_name(Mode::Move, &from, &to, rule, &[], answers);
                    let gone = from.iter().all(|d| !d.join("a.txt").exists());
                    if !is(&there, &[("a (2).txt", "deux"), ("a.txt", "un")])
                        || !gone
                        || !out.failed.is_empty()
                        || asked.len() != usize::from(rule == OnConflict::Ask)
                    {
                        let to = to.display();
                        wrong.push(format!(
                            "{to} {rule:?}, asked {asked:?}: {there:?} {out:#?}"
                        ));
                    }
                }
            }
            for w in &wrong {
                eprintln!("{w}");
            }
            assert!(wrong.is_empty());
        }

        fn names(dir: &Path) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }

        /// Copies that did not check out, in an operation that also left items to a shell
        /// that is not there: both are said, the copies and the count of items left.
        #[test]
        fn a_copy_not_verified_still_says_what_the_shell_left() {
            let ops = engine();
            let ctl = OpCtl::answering(|_| Vec::new());
            let mut run = Run::new(&ops, &ctl);
            let (src, copy) = (PathBuf::from(r"C:\a\x.txt"), PathBuf::from(r"D:\b\x.txt"));
            let e = anyhow::Error::from(NotVerified {
                differs: vec![(src, copy)],
                unreadable: Vec::new(),
                left: 2,
            });
            run.error(&e, &[]);
            let said: Vec<(&str, &str)> = run
                .out
                .failed
                .iter()
                .map(|f| (f.name.as_str(), f.message.as_str()))
                .collect();
            assert!(
                said.iter().any(|(n, _)| *n == "x.txt"),
                "the copy: {said:?}"
            );
            let left = words::left(2);
            assert!(
                said.contains(&(left.as_str(), words::NO_SHELL)),
                "the items left: {said:?}"
            );
        }

        /// `p` opened for reading and writing but not deleting: a rename of it fails.
        fn held_open(p: &Path) -> std::fs::File {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1 | 2)
                .open(p)
                .unwrap()
        }

        /// F6 to the same name in another case renames, whatever the conflict's answer,
        /// and never takes the item for a file in its way.
        fn case_only(dir: &Path) {
            for (old, new) in [("rapport.pdf", "Rapport.pdf"), ("été.txt", "Été.txt")] {
                std::fs::write(dir.join(old), old).unwrap();
                let out = transfer(Mode::Move, &dir.join(old), &dir.join(new), Resolve::Replace);
                assert_eq!(names(dir), [new], "{out:?}");
                assert_eq!(std::fs::read_to_string(dir.join(new)).unwrap(), old);
                assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
                // a copy under the other case is a copy beside it
                let out = transfer(Mode::Copy, &dir.join(new), &dir.join(old), Resolve::Replace);
                assert_eq!(
                    std::fs::read_to_string(dir.join(new)).unwrap(),
                    old,
                    "{out:?}"
                );
                assert_eq!(names(dir).len(), 2, "{out:?}");
                for n in names(dir) {
                    assert_eq!(std::fs::read_to_string(dir.join(&n)).unwrap(), old);
                    std::fs::remove_file(dir.join(n)).unwrap();
                }
            }
        }

        #[test]
        fn a_change_of_case_alone_renames_and_never_deletes() {
            let b = Scratch::new("case");
            case_only(&b.0);
        }

        #[test]
        fn a_change_of_case_alone_on_a_share_never_deletes() {
            let Some(net) = network("a_change_of_case_alone_on_a_share_never_deletes") else {
                return;
            };
            let b = Scratch::under(&net, "case-share");
            case_only(&b.0);
        }

        /// A destination that is another hard link of the source: nothing is lost, whatever
        /// the answer.
        #[test]
        fn a_hard_link_as_the_destination_loses_nothing() {
            let b = Scratch::new("hardlink");
            let (a, l) = (b.0.join("a.txt"), b.0.join("lien.txt"));
            std::fs::write(&a, b"contenu").unwrap();
            std::fs::hard_link(&a, &l).unwrap();
            for mode in [Mode::Copy, Mode::Move] {
                let out = transfer(mode, &a, &l, Resolve::Replace);
                let left = names(&b.0);
                assert!(!left.is_empty(), "{mode:?}: {out:?}");
                for n in &left {
                    assert_eq!(std::fs::read(b.0.join(n)).unwrap(), b"contenu", "{n}");
                }
                assert!(left.contains(&"lien.txt".to_string()), "{mode:?}: {left:?}");
                if mode == Mode::Copy {
                    assert!(left.contains(&"a.txt".to_string()), "{left:?}");
                    assert_eq!(left.len(), 3, "a copy beside them: {left:?}");
                }
            }
        }

        /// The source in use: the move fails and the file that was in its way is still there.
        fn replace_fails(src_dir: &Path, dst_dir: &Path) {
            let (a, old) = (src_dir.join("a.txt"), dst_dir.join("b.txt"));
            std::fs::write(&a, b"neuf").unwrap();
            std::fs::write(&old, b"ancien").unwrap();
            let held = held_open(&a);
            let out = transfer(Mode::Move, &a, &old, Resolve::Replace);
            drop(held);
            assert!(!out.failed.is_empty(), "the move failed: {out:?}");
            assert_eq!(std::fs::read(&old).unwrap(), b"ancien", "{out:?}");
            assert_eq!(std::fs::read(&a).unwrap(), b"neuf");
        }

        #[test]
        fn a_move_that_fails_keeps_the_file_it_would_replace() {
            let b = Scratch::new("replacefails");
            replace_fails(&b.0, &b.0);
        }

        #[test]
        fn a_move_that_fails_on_a_share_keeps_the_file_it_would_replace() {
            let Some(net) = network("a_move_that_fails_on_a_share_keeps_the_file_it_would_replace")
            else {
                return;
            };
            let b = Scratch::under(&net, "replacefails-share");
            replace_fails(&b.0, &b.0);
        }

        /// Onto another volume (a share), the move's last step fails (the file in its way is
        /// in use): the item goes back where it was, not left in the hidden staging folder.
        #[test]
        fn a_move_to_another_volume_that_fails_puts_the_item_back() {
            let Some(net) = network("a_move_to_another_volume_that_fails_puts_the_item_back")
            else {
                return;
            };
            let here = Scratch::new("staged");
            let there = Scratch::under(&net, "staged-there");
            let (a, old) = (here.0.join("a.txt"), there.0.join("b.txt"));
            std::fs::write(&a, b"neuf").unwrap();
            std::fs::write(&old, b"ancien").unwrap();
            let held = held_open(&old);
            let out = transfer(Mode::Move, &a, &old, Resolve::Replace);
            drop(held);
            assert_eq!(
                std::fs::read(&a).unwrap(),
                b"neuf",
                "back in place: {out:?}"
            );
            assert_eq!(std::fs::read(&old).unwrap(), b"ancien");
            assert_eq!(
                names(&there.0),
                ["b.txt"],
                "no staging folder left: {out:?}"
            );
            assert!(!out.failed.is_empty(), "{out:?}");
            assert!(
                !out.done.iter().any(|d| matches!(d, Done::Moved { .. })),
                "{out:?}"
            );
        }

        /// The same, when the item can't go back either (its folder refuses new files): it
        /// stays in the staging folder, which the error names, and the undo knows it.
        #[test]
        fn a_move_that_can_neither_land_nor_go_back_is_named_and_undoable() {
            let Some(net) =
                network("a_move_that_can_neither_land_nor_go_back_is_named_and_undoable")
            else {
                return;
            };
            let here = Scratch::new("stuck");
            let there = Scratch::under(&net, "stuck-there");
            let (a, old) = (here.0.join("a.txt"), there.0.join("b.txt"));
            std::fs::write(&a, b"neuf").unwrap();
            std::fs::write(&old, b"ancien").unwrap();
            let icacls = |args: &[&std::ffi::OsStr]| {
                std::process::Command::new("icacls")
                    .args(args)
                    .output()
                    .is_ok_and(|o| o.status.success())
            };
            // Everyone (S-1-1-0) refused new files in the source's folder
            let folder = here.0.as_os_str();
            if !icacls(&[folder, "/deny".as_ref(), "*S-1-1-0:(WD)".as_ref()]) {
                eprintln!("icacls did not run here: skipped");
                return;
            }
            let held = held_open(&old);
            let out = hold_win::ops::engine_guard::with_no_shell(|| {
                transfer(Mode::Move, &a, &old, Resolve::Replace)
            });
            drop(held);
            let _ = icacls(&[folder, "/remove:d".as_ref(), "*S-1-1-0".as_ref()]);
            assert_eq!(std::fs::read(&old).unwrap(), b"ancien");
            let stage = std::fs::read_dir(&there.0)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| name_of(p).ends_with(".holdstage"))
                .unwrap_or_else(|| panic!("the staging folder stays: {out:?}"));
            let staged = stage.join("a.txt");
            assert_eq!(std::fs::read(&staged).unwrap(), b"neuf", "{out:?}");
            assert!(
                out.done.contains(&Done::Moved {
                    from: a.clone(),
                    to: staged.clone()
                }),
                "{out:?}"
            );
            assert!(
                out.failed
                    .iter()
                    .any(|f| f.message.contains(&stage.display().to_string())),
                "{out:?}"
            );
        }

        /// The copy of what a move left where it was goes to the bin only while its original is
        /// there and reads: it may be all that is left.
        #[test]
        fn an_undo_keeps_a_copy_that_may_be_the_last() {
            let b = Scratch::new("last-copy");
            let at = |n: &str| b.0.join(n);
            let undo = |from: &str, to: &str| {
                let done = [Done::Stayed {
                    from: at(from),
                    to: at(to),
                }];
                let seen = [(at(to), stamp_of(&at(to)).unwrap())];
                let back = quietly(Work::Steps(inverse(&done, &seen)));
                out_of_bin(&back);
                back
            };
            let fresh = |all: &[&str]| {
                for f in all {
                    std::fs::create_dir_all(at(f).parent().unwrap()).unwrap();
                    std::fs::write(at(f), "x").unwrap();
                }
            };
            let named = |out: &Outcome| {
                said(out)
                    .iter()
                    .map(|s| s.1.to_string())
                    .collect::<Vec<_>>()
            };
            // both there
            fresh(&[r"a\f.txt", r"b\f.txt"]);
            let back = undo(r"a\f.txt", r"b\f.txt");
            assert!(
                back.failed.is_empty() && !at(r"b\f.txt").exists(),
                "{back:?}"
            );
            // gone since, then emptied
            fresh(&[r"b\f.txt"]);
            for original in [None, Some("")] {
                let _ = std::fs::remove_file(at(r"a\f.txt"));
                if let Some(text) = original {
                    std::fs::write(at(r"a\f.txt"), text).unwrap();
                }
                let back = undo(r"a\f.txt", r"b\f.txt");
                assert_eq!(named(&back), [words::LAST_COPY]);
                assert!(at(r"b\f.txt").exists());
            }
            // there, and it does not read
            fresh(&[r"a\f.txt"]);
            refusing(&[(&at(r"a\f.txt"), "RD")], || {
                let back = undo(r"a\f.txt", r"b\f.txt");
                assert_eq!(named(&back), [words::LAST_COPY]);
                assert!(at(r"b\f.txt").exists());
            });
            // a folder: all that is in the copy
            fresh(&[
                r"d\un.txt",
                r"d\sous\deux.txt",
                r"e\un.txt",
                r"e\sous\deux.txt",
            ]);
            std::fs::remove_file(at(r"d\sous\deux.txt")).unwrap();
            let back = undo("d", "e");
            assert_eq!(named(&back), [words::LAST_COPY]);
            assert!(at(r"e\sous\deux.txt").exists());
            fresh(&[r"d\sous\deux.txt"]);
            assert!(undo("d", "e").failed.is_empty());
            assert!(!at("e").exists());
        }

        /// Ctrl Z leaves an item that is no longer the one the operation left (another file
        /// took its name): it is counted as changed, not sent to the bin nor moved back.
        #[test]
        fn an_undo_leaves_an_item_changed_since() {
            let b = Scratch::new("changed");
            let (src, dst) = (b.0.join("source"), b.0.join("cible"));
            std::fs::create_dir_all(&src).unwrap();
            std::fs::create_dir_all(&dst).unwrap();
            for mode in [Mode::Copy, Mode::Move] {
                std::fs::write(src.join("a.txt"), b"neuf").unwrap();
                let out = transfer(mode, &src.join("a.txt"), &dst, Resolve::Skip);
                assert_eq!(out.done.len(), 1, "{mode:?}: {out:?}");
                // another file under its name since
                std::fs::remove_file(dst.join("a.txt")).unwrap();
                std::fs::write(dst.join("a.txt"), "plus récent").unwrap();
                let undo = Work::Steps(hold_core::ops::undo::inverse(&out.done, &out.seen));
                let back = engine().run(&undo, &OpCtl::answering(|_| Vec::new()));
                out_of_bin(&back);
                assert_eq!(back.changed, 1, "{mode:?}: {back:?}");
                assert_eq!(
                    std::fs::read(dst.join("a.txt")).unwrap(),
                    "plus récent".as_bytes(),
                    "{mode:?}"
                );
                std::fs::remove_file(dst.join("a.txt")).unwrap();
                let _ = std::fs::remove_file(src.join("a.txt"));
            }
        }

        /// A file already copied that the person changes while the others are still to come stays,
        /// with its change; the others go.
        #[test]
        fn an_undo_leaves_a_file_changed_while_the_others_came() {
            changed_while_the_others_came(false);
        }

        /// The same in a folder that is copied.
        #[test]
        fn an_undo_leaves_a_file_changed_while_its_folder_came() {
            changed_while_the_others_came(true);
        }

        fn changed_while_the_others_came(folder: bool) {
            use std::os::windows::fs::OpenOptionsExt;
            let b = Scratch::new(&format!("changed-meanwhile-{folder}"));
            let src = b.0.join("source");
            let to = b.0.join("cible");
            let dst = if folder {
                to.join("source")
            } else {
                to.clone()
            };
            for d in [&src, &to] {
                std::fs::create_dir_all(d).unwrap();
            }
            // (the small one comes first, however many threads copy: the others are under the size
            // of those that go before it)
            let big = (8 << 20) - 1;
            let sizes = [("a.txt", 5), ("gros.bin", big), ("gros 2.bin", big)];
            for (name, size) in sizes {
                let f = std::fs::File::create(src.join(name)).unwrap();
                f.set_len(size).unwrap();
            }
            let from = match folder {
                true => vec![source(&src)],
                false => sizes.map(|(name, _)| source(&src.join(name))).to_vec(),
            };
            let ctl = OpCtl::answering(|list| panic!("asked: {list:?}"));
            // (some 2 s)
            ctl.limit_flag().store(8 << 20, Ordering::SeqCst);
            // The first one there is changed a little later, once Hold is done with it, if another
            // is still to come.
            let changed = Arc::new(Mutex::new(None));
            let (told, at) = (changed.clone(), dst.clone());
            let first = Mutex::new(None);
            ctl.watch(move |_| {
                // (nobody has it open any more)
                let whole = |(name, _): &(&'static str, u64)| {
                    let mut alone = std::fs::File::options();
                    alone.read(true).share_mode(0).open(at.join(name)).is_ok()
                };
                let here: Vec<_> = sizes.into_iter().filter(whole).collect();
                let (Some((name, _)), true) = (here.first(), here.len() < sizes.len()) else {
                    return;
                };
                let (name, since) = *lock(&first).get_or_insert((*name, std::time::Instant::now()));
                let mut told = lock(&told);
                if told.is_none() && since.elapsed() > std::time::Duration::from_millis(300) {
                    std::fs::write(at.join(name), "de la personne").unwrap();
                    *told = Some(name);
                }
            });
            let out = engine().run(&asking(Mode::Copy, from, &to), &ctl);
            assert_eq!(out.done.len(), if folder { 1 } else { 3 }, "{out:?}");
            let changed = lock(&changed).expect("one came before the others");
            let undo = Work::Steps(inverse(&out.done, &out.seen));
            let back = engine().run(&undo, &OpCtl::answering(|_| Vec::new()));
            out_of_bin(&back);
            assert_eq!(back.changed, 1, "{back:?}");
            let left: Vec<_> = (std::fs::read_dir(&dst).unwrap())
                .map(|e| e.unwrap().file_name())
                .collect();
            assert_eq!(left, [changed]);
            let kept = std::fs::read_to_string(dst.join(changed)).unwrap();
            assert_eq!(kept, "de la personne");
        }

        /// `d` with files, some in folders, and a link if it is the shell's to copy.
        fn folder_to_copy(d: &Path, link: bool) {
            std::fs::create_dir_all(d.join("sous")).unwrap();
            std::fs::create_dir_all(d.join("sous 2").join("vide")).unwrap();
            for name in ["a.txt", "b.txt", r"sous\c.txt", r"sous 2\d.txt"] {
                std::fs::write(d.join(name), "1").unwrap();
            }
            if link {
                let mut mklink = std::process::Command::new("cmd");
                let mklink = mklink.args(["/c", "mklink", "/J"]);
                let made = mklink.arg(d.join("lien")).arg(d.join("sous"));
                assert!(made.output().is_ok_and(|o| o.status.success()));
            }
        }

        /// What the person did in a folder since it was copied stays, in its folders; the rest goes,
        /// and a copy nobody touched goes whole. Whoever asks, by either engine, under any name.
        #[test]
        fn an_undo_leaves_what_changed_in_a_folder_that_was_copied() {
            for (case, quiet, link) in [
                ("copie", false, false),
                ("copie", false, true),
                ("copie", true, false),
                ("copie", true, true),
                ("nom", false, false),
                ("nom", false, true),
                ("double", false, false),
                ("double", true, true),
            ] {
                let b = Scratch::new("folder-changed");
                let (d, to) = (b.0.join("d"), b.0.join("cible"));
                std::fs::create_dir_all(&to).unwrap();
                folder_to_copy(&d, link);
                let one = vec![source(&d)];
                // (the shell's engine tells the name the disk has, not the one it was given)
                let to = if link { b.0.join("CIBLE") } else { to };
                let work = match case {
                    "copie" => asking(Mode::Copy, one, &to),
                    "nom" => asking(Mode::Copy, one, &to.join("autre")),
                    _ => Work::Duplicate {
                        sources: one,
                        name: None,
                    },
                };
                let run = |work: &Work| match quiet {
                    true => quietly(work.clone()),
                    false => engine().run(work, &OpCtl::answering(|_| Vec::new())),
                };
                for changed in [false, true] {
                    let case = format!("{case}, quiet {quiet}, link {link}, changed {changed}");
                    let out = run(&work);
                    let [Done::Copied { to: at, made, .. }] = out.done.as_slice() else {
                        panic!("{case}: {out:?}");
                    };
                    assert!(
                        made.as_ref().is_some_and(|m| m.len() >= 7),
                        "{case}: {out:?}"
                    );
                    if changed {
                        // (as long as before)
                        std::fs::write(at.join("b.txt"), "2").unwrap();
                        std::fs::write(at.join("sous").join("perso.txt"), "3").unwrap();
                    }
                    let back = run(&Work::Steps(inverse(&out.done, &out.seen)));
                    out_of_bin(&back);
                    assert!(back.failed.is_empty(), "{case}: {back:?}");
                    if changed {
                        assert_eq!(back.changed, 2, "{case}: {back:?}");
                        assert_eq!(names(at), ["b.txt", "sous"], "{case}");
                        assert_eq!(names(&at.join("sous")), ["perso.txt"], "{case}");
                    } else {
                        assert_eq!((back.changed, back.done.len()), (0, 1), "{case}: {back:?}");
                        assert!(!at.exists(), "{case}");
                    }
                    assert_eq!(names(&d).len(), 4 + usize::from(link), "{case}");
                }
            }
        }

        /// Windows drops the dot a plain name ends with: the undo of a copy `photos.` that is not there
        /// leaves the folder `photos`, which is another.
        #[test]
        fn an_undo_does_not_take_another_name_for_the_copy() {
            let b = Scratch::new("folder-dot");
            let other = b.0.join("photos");
            std::fs::create_dir_all(&other).unwrap();
            std::fs::write(other.join("a.txt"), "de la personne").unwrap();
            let copy = Done::Copied {
                from: b.0.join("ailleurs").join("photos."),
                to: b.0.join("photos."),
                made: None,
            };
            let back = engine().run(
                &Work::Steps(inverse(&[copy], &[])),
                &OpCtl::answering(|_| Vec::new()),
            );
            out_of_bin(&back);
            assert_eq!((back.changed, back.done.len()), (1, 0), "{back:?}");
            assert!(other.join("a.txt").exists());
        }

        /// An undo that is stopped on its way leaves the rest to another; what was changed stays, and
        /// the copy done again (Ctrl Y) does not write over it without asking.
        #[test]
        fn a_folder_s_undo_that_was_stopped_goes_on_then_is_done_again() {
            let b = Scratch::new("folder-stopped");
            let (d, to) = (b.0.join("d"), b.0.join("cible"));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::create_dir_all(&to).unwrap();
            let all = 3 * TOGETHER;
            for i in 0..all {
                std::fs::write(d.join(format!("{i:04}.txt")), "1").unwrap();
            }
            let work = asking(Mode::Copy, vec![source(&d)], &to);
            let out = engine().run(&work, &OpCtl::answering(|_| Vec::new()));
            let at = to.join("d");
            std::fs::write(at.join("0000.txt"), "de la personne").unwrap();
            // (stopped once some are gone)
            let ctl = OpCtl::answering(|_| Vec::new());
            let (stop, there) = (ctl.cancel_flag(), at.clone());
            ctl.watch(move |_| {
                if names(&there).len() < all {
                    stop.store(true, Ordering::SeqCst);
                }
            });
            let first = engine().run(&Work::Steps(inverse(&out.done, &out.seen)), &ctl);
            let still = names(&at).len();
            assert!(
                first.cancelled && still > 1 && still < all,
                "{still}: {first:?}"
            );
            let left = left_to_undo(&out.done, &out.seen, &first);
            assert!(!left.lost && left.done.len() == 1, "{left:?}");
            let rest = Work::Steps(inverse(&left.done, &left.seen));
            let second = engine().run(&rest, &OpCtl::answering(|_| Vec::new()));
            assert_eq!(second.changed, 1, "{second:?}");
            assert_eq!(names(&at), ["0000.txt"]);
            let asked = Arc::new(Mutex::new(Vec::new()));
            let told = asked.clone();
            let ctl = OpCtl::answering(move |list| {
                lock(&told).extend(list.iter().map(|c| c.name.clone()));
                (list.iter())
                    .map(|c| (path::join(&c.folder, &c.name), Resolve::Skip))
                    .collect()
            });
            let again = engine().run(&work, &ctl);
            assert_eq!(*lock(&asked), ["0000.txt"]);
            assert_eq!(names(&at).len(), all);
            let kept = || std::fs::read_to_string(at.join("0000.txt")).unwrap();
            assert_eq!(kept(), "de la personne");
            let undo = Work::Steps(inverse(&again.done, &again.seen));
            let third = engine().run(&undo, &OpCtl::answering(|_| Vec::new()));
            for out in [&first, &second, &third] {
                out_of_bin(out);
            }
            assert_eq!(
                (names(&at), kept()),
                (vec!["0000.txt".into()], "de la personne".into())
            );
        }

        /// Where there is no recycle bin the whole copy stays, and the undo says why.
        #[test]
        fn a_folder_copied_where_there_is_no_bin_stays_whole() {
            let Some(root) = network("a_folder_copied_where_there_is_no_bin_stays_whole") else {
                return;
            };
            let (b, far) = (Scratch::new("no-bin"), Scratch::under(&root, "no-bin"));
            let d = b.0.join("d");
            folder_to_copy(&d, false);
            let at = far.0.join("d");
            for quiet in [false, true] {
                let run = |work: Work| match quiet {
                    true => quietly(work),
                    false => engine().run(&work, &OpCtl::answering(|_| Vec::new())),
                };
                let out = run(asking(Mode::Copy, vec![source(&d)], &far.0));
                assert_eq!(out.done.len(), 1, "{out:?}");
                for changed in [false, true] {
                    if changed {
                        std::fs::write(at.join("b.txt"), "de la personne").unwrap();
                    }
                    let back = run(Work::Steps(inverse(&out.done, &out.seen)));
                    assert!(back.done.is_empty(), "{back:?}");
                    let said = |f: &Failure| f.message == words::BIN_REFUSES;
                    assert!(
                        !back.failed.is_empty() && back.failed.iter().all(said),
                        "{back:?}"
                    );
                    assert_eq!(back.changed, u32::from(changed), "{back:?}");
                    assert_eq!(names(&at), ["a.txt", "b.txt", "sous", "sous 2"]);
                    assert_eq!(names(&at.join("sous")), ["c.txt"]);
                }
                std::fs::remove_dir_all(&at).unwrap();
            }
        }

        /// The copy of a folder of many small files, and its undo, nobody having touched it then with
        /// one file changed. `HOLD_MEASURE_FILES` says how many (20 000 without it).
        #[test]
        #[ignore = "a measure, in release"]
        fn measure_the_undo_of_a_folder() {
            let b = Scratch::new("measure-folder");
            let (d, to) = (b.0.join("d"), b.0.join("cible"));
            std::fs::create_dir_all(&to).unwrap();
            let all = std::env::var("HOLD_MEASURE_FILES").ok();
            let all = all.and_then(|n| n.parse().ok()).unwrap_or(20_000);
            for i in 0..all {
                let folder = d.join(format!("dossier {:03}", i / 200));
                if i % 200 == 0 {
                    std::fs::create_dir_all(&folder).unwrap();
                }
                std::fs::write(folder.join(format!("un nom de fichier {i:06}.txt")), "Hold")
                    .unwrap();
            }
            for changed in [false, true, false, true] {
                let start = std::time::Instant::now();
                let work = asking(Mode::Copy, vec![source(&d)], &to);
                let out = engine().run(&work, &OpCtl::answering(|_| Vec::new()));
                let copy = start.elapsed().as_millis();
                assert_eq!(out.done.len(), 1);
                let at = to.join("d");
                if changed {
                    let one = at.join("dossier 000").join("un nom de fichier 000000.txt");
                    std::fs::write(one, "de la personne").unwrap();
                }
                let start = std::time::Instant::now();
                let undo = Work::Steps(inverse(&out.done, &out.seen));
                let back = engine().run(&undo, &OpCtl::answering(|_| Vec::new()));
                let took = start.elapsed().as_millis();
                println!(
                    "{all} files, changed {changed}: copy {copy} ms, undo {took} ms, {} to the bin",
                    back.done.len()
                );
                out_of_bin(&back);
                let _ = std::fs::remove_dir_all(&at);
            }
        }

        /// `sources` copied to `dst` till Hold closes, once `first` is there and before the rest is;
        /// `then` is what the person does before Hold starts again and carries the copy on. What the
        /// resume gives, its undo already tried.
        fn cut_then_resumed(
            sources: &[PathBuf],
            dst: &Path,
            first: &Path,
            then: impl FnOnce(),
        ) -> Outcome {
            use std::os::windows::fs::OpenOptionsExt;
            let journals = std::env::temp_dir().join(format!("hold-cut-{}", std::process::id()));
            fastcopy::set_journal_dir(journals.clone());
            let from: Vec<Source> = sources.iter().map(|p| source(p)).collect();
            let hold = engine();
            hold.exiting(true);
            let ctl = OpCtl::answering(|list| panic!("asked: {list:?}"));
            // (some 2 s)
            ctl.limit_flag().store(8 << 20, Ordering::SeqCst);
            let (stop, at) = (ctl.cancel_flag(), first.to_path_buf());
            ctl.watch(move |_| {
                // (whole: nobody has it open any more)
                let mut alone = std::fs::File::options();
                if alone.read(true).share_mode(0).open(&at).is_ok() {
                    stop.store(true, Ordering::SeqCst);
                }
            });
            let cut = hold.run(&asking(Mode::Copy, from.clone(), dst), &ctl);
            assert!(cut.cancelled && first.exists(), "{cut:?}");
            then();
            // Hold starts again
            let hold = engine();
            let found = (hold.interrupted().into_iter()).find(|c| c.dest == dst);
            let found = found.expect("the cut copy is found");
            assert!(found.done > 0 && found.done < found.files, "{found:?}");
            let resume = Work::Resume {
                journal: found.journal,
                mode: found.mode,
                sources: from,
                dest: found.dest,
                verify: found.verify,
            };
            let out = hold.run(&resume, &OpCtl::answering(|_| panic!("nothing is asked")));
            assert!(out.fatal.is_none() && out.failed.is_empty(), "{out:?}");
            // (Hold offers no undo of a resume; were it asked, it would not take the person's)
            let undo = Work::Steps(inverse(&out.done, &out.seen));
            let back = engine().run(&undo, &OpCtl::answering(|_| Vec::new()));
            println!("resumed: {} done; its undo: {back:?}", out.done.len());
            out_of_bin(&back);
            let _ = std::fs::remove_dir(journals);
            out
        }

        /// A copy that Hold's closing cut, a file already there changed and another added by the
        /// person, then the copy carried on: both stay as they are, the sources too.
        #[test]
        fn a_resumed_copy_leaves_what_the_person_did_meanwhile() {
            let b = Scratch::new("cut-resumed");
            let src = b.0.join("source");
            std::fs::create_dir_all(&src).unwrap();
            // (under the size of the big ones, which a disk copied to by one thread takes first)
            let size = (8 << 20) - 1;
            for (name, size) in [("a.txt", 5), ("gros.bin", size), ("gros 2.bin", size)] {
                let f = std::fs::File::create(src.join(name)).unwrap();
                f.set_len(size).unwrap();
            }
            for name in ["gros.bin", "gros 2.bin"] {
                std::fs::write(src.join(format!("{name}:note")), "note").unwrap();
            }
            let names = ["a.txt", "gros.bin", "gros 2.bin"];
            let whole =
                |dir: &Path| names.map(|n| std::fs::metadata(dir.join(n)).map(|m| m.len()).ok());
            let was = whole(&src);
            let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
            // each file by itself, then their folder
            let files: Vec<PathBuf> = names.map(|n| src.join(n)).to_vec();
            for (sources, dst, into) in [
                (files, b.0.join("cible"), b.0.join("cible")),
                (
                    vec![src.clone()],
                    b.0.join("cible 2"),
                    b.0.join("cible 2").join("source"),
                ),
            ] {
                std::fs::create_dir_all(&dst).unwrap();
                let mine = into.join("a.txt");
                let _loses = Loses::on(if dst.ends_with("cible") {
                    "cible"
                } else {
                    "cible 2"
                });
                let out = cut_then_resumed(&sources, &dst, &mine, || {
                    std::fs::write(&mine, "de la personne").unwrap();
                    std::fs::write(into.join("ajouté.txt"), "ajouté").unwrap();
                });
                assert_eq!(read(mine), "de la personne");
                assert_eq!(read(into.join("ajouté.txt")), "ajouté");
                let told = messages::streams_not_copied(2, &drive_of(&dst));
                assert_eq!(out.no_streams, Some(told), "both parts of the copy");
                assert_eq!(whole(&src), was, "the sources are whole");
            }
        }

        /// An undo in part, then another for the rest: what the first brought back stays, though
        /// nothing says what the operation had left there.
        #[test]
        fn a_second_undo_leaves_what_the_first_brought_back() {
            let b = Scratch::new("rest");
            let (src, dst) = (b.0.join("source"), b.0.join("cible"));
            let text = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
            for mode in [Mode::Copy, Mode::Move] {
                std::fs::create_dir_all(&src).unwrap();
                std::fs::create_dir_all(&dst).unwrap();
                for name in ["a.txt", "b.txt", "c.txt"] {
                    std::fs::write(src.join(name), "neuf").unwrap();
                }
                for name in ["a.txt", "b.txt"] {
                    std::fs::write(dst.join(name), "ancien").unwrap();
                }
                let work = Work::Transfer {
                    mode,
                    sources: ["a.txt", "b.txt", "c.txt"]
                        .map(|n| source(&src.join(n)))
                        .into(),
                    dest: dst.clone(),
                    folder: true,
                    on_conflict: OnConflict::Replace,
                    answers: Vec::new(),
                    asked: Vec::new(),
                    flat: None,
                };
                let run = |work: &Work| engine().run(work, &OpCtl::answering(|_| Vec::new()));
                let out = run(&work);
                let replaced = |d: &&Done| matches!(d, Done::Binned { .. });
                if out.done.iter().filter(replaced).count() != 2 {
                    out_of_bin(&out);
                    eprintln!("NOT RUN: no recycle bin for {}", dst.display());
                    return;
                }
                // the new a.txt gone before the end: no stamp; c.txt put aside for a while
                let a = dst.join("a.txt");
                std::fs::remove_file(&a).unwrap();
                let mut seen = out.seen.clone();
                seen.retain(|(p, _)| !path::same(p, &a));
                std::fs::rename(dst.join("c.txt"), b.0.join("aside")).unwrap();
                let first = run(&Work::Steps(inverse(&out.done, &seen)));
                assert_eq!(first.changed, 2, "{mode:?}: {first:?}");
                assert_eq!(text(&a), "ancien", "{mode:?}: {first:?}");
                std::fs::rename(b.0.join("aside"), dst.join("c.txt")).unwrap();

                let left = left_to_undo(&out.done, &seen, &first);
                assert!(left.lost && left.done.len() == 1, "{mode:?}: {left:?}");
                let second = run(&Work::Steps(inverse(&left.done, &left.seen)));
                for out in [&out, &first, &second] {
                    out_of_bin(out);
                }
                assert_eq!(
                    (second.changed, second.done.len()),
                    (0, 1),
                    "{mode:?}: {second:?}"
                );
                assert_eq!(names(&dst), ["a.txt", "b.txt"], "{mode:?}");
                for name in ["a.txt", "b.txt"] {
                    assert_eq!(text(&dst.join(name)), "ancien", "{mode:?} {name}");
                }
                assert_eq!(text(&src.join("c.txt")), "neuf", "{mode:?}");
                std::fs::remove_dir_all(&src).unwrap();
                std::fs::remove_dir_all(&dst).unwrap();
            }
        }

        /// To a disk that cannot keep files' extra data (what a disk keeps is `hold-win`'s to tell): a
        /// move asks the person and is refused to an agent, only when some have any; a copy counts
        /// those that arrived.
        #[test]
        fn extra_data_that_would_be_lost_is_told() {
            let b = Scratch::new("streams");
            let (src, dst) = (b.0.join("src"), b.0.join("dst"));
            std::fs::create_dir_all(src.join("d")).unwrap();
            std::fs::create_dir_all(dst.join("d")).unwrap();
            let file = |name: &str, stream: &str| {
                let p = src.join(name);
                std::fs::write(&p, "x").unwrap();
                std::fs::write(format!("{}:{stream}", p.display()), "note").unwrap();
                p
            };
            let noted = file("a.txt", "note");
            file(r"d\b.txt", "note");
            file(r"d\c.txt", "note");
            let web = file("web.txt", "Zone.Identifier");
            let all = [&noted, &src.join("d"), &web].map(|p| source(p));
            let drive = drive_of(&dst);
            let on = engine();
            for quiet in [false, true] {
                let ctl = OpCtl::answering_as(quiet, |_| Vec::new());
                let mut run = Run::new(&on, &ctl);
                assert!(run.moves_without_streams(&[source(&web)], &dst));
                assert_eq!(run.moves_without_streams(&all, &dst), !quiet);
                let why = quiet.then(|| messages::streams_kept_from_agent(3, &drive));
                assert_eq!((run.out.fatal, run.out.cancelled), (why, false));
            }

            let ctl = OpCtl::answering(|_| Vec::new());
            ctl.cancel_flag().store(true, Ordering::SeqCst);
            let mut run = Run::new(&on, &ctl);
            assert!(!run.moves_without_streams(&all, &dst));
            assert!(run.out.cancelled);

            let ctl = OpCtl::answering(|_| Vec::new());
            let mut run = Run::new(&on, &ctl);
            // (`d\c.txt` did not arrive; what was done before is another copy's)
            std::fs::write(dst.join("a.txt"), "x").unwrap();
            std::fs::write(dst.join(r"d\b.txt"), "x").unwrap();
            for name in ["a.txt", "a.txt", "d", "web.txt"] {
                run.out.done.push(Done::Copied {
                    from: src.join(name),
                    to: dst.join(name),
                    made: None,
                });
            }
            run.streams_not_copied(1, &dst);
            let said = |n| Some(messages::streams_not_copied(n, &drive));
            assert_eq!(run.out.no_streams, said(2));
            run.streams_not_copied(3, &dst);
            assert_eq!(run.out.no_streams, said(2), "the mark alone is not told");
            run.streams_not_copied(2, &dst);
            assert_eq!(
                run.out.no_streams,
                said(3),
                "a synchronisation's parts add up"
            );

            ctl.cancel_flag().store(true, Ordering::SeqCst);
            let mut run = Run::new(&on, &ctl);
            run.out.done.push(Done::Copied {
                from: noted.clone(),
                to: dst.join("a.txt"),
                made: None,
            });
            run.streams_not_copied(0, &dst);
            assert_eq!(run.out.no_streams, said(1), "a cancelled copy's are told");
        }

        /// The whole way, `perd` being on a disk that cannot keep the extra data: a copy tells, an
        /// agent's move does nothing, the person's goes on once answered; elsewhere nothing is said.
        #[test]
        fn a_transfer_asks_the_disk_about_extra_data() {
            let _loses = Loses::on("perd");
            let b = Scratch::new("streams-way");
            let (src, perd, garde) = (b.0.join("a.txt"), b.0.join("perd"), b.0.join("garde"));
            std::fs::create_dir(&perd).unwrap();
            std::fs::create_dir(&garde).unwrap();
            std::fs::write(&src, "x").unwrap();
            std::fs::write(format!("{}:note", src.display()), "note").unwrap();
            let go = |mode, dest: &Path, quiet| {
                let work = Work::Transfer {
                    mode,
                    sources: vec![source(&src)],
                    dest: dest.to_path_buf(),
                    folder: false,
                    on_conflict: OnConflict::KeepBoth,
                    answers: Vec::new(),
                    asked: Vec::new(),
                    flat: None,
                };
                engine().run(&work, &OpCtl::answering_as(quiet, |_| Vec::new()))
            };
            let drive = drive_of(&src);
            let told = Some(messages::streams_not_copied(1, &drive));
            // (a folder, and a new name in it)
            assert_eq!(go(Mode::Copy, &perd, true).no_streams, told);
            assert_eq!(go(Mode::Copy, &perd.join("b.txt"), false).no_streams, told);
            assert_eq!(go(Mode::Copy, &garde, false).no_streams, None);

            let out = go(Mode::Move, &perd.join("neuf"), true);
            assert!(out.done.is_empty() && src.exists() && !perd.join("neuf").exists());
            let out = go(Mode::Move, &perd, true);
            assert_eq!(
                out.fatal,
                Some(messages::streams_kept_from_agent(1, &drive))
            );
            assert!(out.done.is_empty() && src.exists());
            let out = go(Mode::Move, &perd, false);
            assert_eq!((out.fatal, out.done.len()), (None, 1));
            assert!(!src.exists());
        }

        /// `work` as an agent's, which Windows is to refuse without a window. Should one open all
        /// the same, the test fails after 30 s, and the window goes with the program.
        fn quietly(work: Work) -> Outcome {
            let (send, done) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let ctl = OpCtl::answering_as(true, |_| panic!("the person is asked"));
                let _ = send.send(engine().run(&work, &ctl));
            });
            let done = done.recv_timeout(std::time::Duration::from_secs(30));
            done.expect("the operation waits: a window is open")
        }

        /// Ctrl Maj F5: each kind made in one operation, one `Done::Created` per link; a name
        /// taken meanwhile fails that link and is not replaced. The stamp the undo compares is the
        /// link's own: a junction is told from its folder, so Ctrl Z sends the link, not what it
        /// points to. (The recycle bin itself is not used here: never the person's.)
        #[test]
        fn links_are_made_never_replacing_and_stamped_as_links() {
            use hold_core::links::LinkKind;
            let b = Scratch::new("links");
            let at = |n: &str| b.0.join(n);
            std::fs::create_dir(at("Photos")).unwrap();
            std::fs::write(at("Photos").join("a.jpg"), "a").unwrap();
            std::fs::write(at("budget.xlsx"), "x").unwrap();
            std::fs::create_dir(at("dest")).unwrap();
            std::fs::write(at("dest").join("budget - Raccourci.lnk"), "pris").unwrap();
            let ctl = OpCtl::answering(|_| Vec::new());
            let make = |kind, links: Vec<(&str, &str)>| {
                let links = (links.into_iter())
                    .map(|(from, to)| (source(&at(from)), to.to_string()))
                    .collect();
                let work = Work::CreateLinks {
                    kind,
                    dest: at("dest"),
                    links,
                };
                engine().run(&work, &ctl)
            };
            let out = make(
                LinkKind::Shortcut,
                vec![
                    ("Photos", "Photos - Raccourci.lnk"),
                    ("budget.xlsx", "budget - Raccourci.lnk"),
                ],
            );
            assert_eq!(
                out.done,
                [Done::Created {
                    path: at("dest").join("Photos - Raccourci.lnk")
                }]
            );
            assert_eq!(out.failed.len(), 1, "{:?}", out.failed);
            assert_eq!(out.failed[0].name, "budget - Raccourci.lnk");
            let kept = at("dest").join("budget - Raccourci.lnk");
            assert_eq!(std::fs::read_to_string(&kept).unwrap(), "pris");
            let out = make(LinkKind::Junction, vec![("Photos", "Photos")]);
            assert!(out.failed.is_empty(), "{:?}", out.failed);
            let link = at("dest").join("Photos");
            assert_eq!(std::fs::read_to_string(link.join("a.jpg")).unwrap(), "a");
            let (of_link, of_folder) = (stamp_of(&link).unwrap(), stamp_of(&at("Photos")).unwrap());
            assert!(!of_link.same_item(&of_folder), "{of_link:?} {of_folder:?}");
            assert!(unchanged(&link, Some(&of_link)));
            let out = make(LinkKind::Hard, vec![("budget.xlsx", "budget.xlsx")]);
            assert!(out.failed.is_empty(), "{:?}", out.failed);
            std::fs::write(at("budget.xlsx"), "y").unwrap();
            assert_eq!(
                std::fs::read_to_string(at("dest").join("budget.xlsx")).unwrap(),
                "y"
            );
            // the junction goes first, so that taking the scratch away never goes through it
            std::fs::remove_dir(&link).unwrap();
            assert!(at("Photos").join("a.jpg").exists());
        }

        /// Refuses `rights` on `at` to everyone while `f` runs; false, said, when icacls does not
        /// run here.
        fn refusing(all: &[(&Path, &str)], f: impl FnOnce()) -> bool {
            struct Allow(Vec<PathBuf>);
            impl Drop for Allow {
                fn drop(&mut self) {
                    for at in &self.0 {
                        let mut icacls = std::process::Command::new("icacls");
                        let _ = icacls.arg(at).args(["/remove:d", "*S-1-1-0"]).output();
                    }
                }
            }
            let mut shut = Allow(Vec::new());
            for (at, rights) in all {
                let rights = format!("*S-1-1-0:({rights})");
                let mut icacls = std::process::Command::new("icacls");
                let ran = icacls.arg(at).args(["/deny", &rights]).output();
                shut.0.push(at.to_path_buf());
                if !ran.is_ok_and(|o| o.status.success()) {
                    eprintln!("NOT RUN: icacls did not run here");
                    return false;
                }
            }
            f();
            true
        }

        fn said(out: &Outcome) -> Vec<(&str, &str)> {
            let said = out.failed.iter();
            said.map(|f| (f.name.as_str(), f.message.as_str()))
                .collect()
        }

        #[test]
        fn a_quiet_rename_refused_says_so() {
            let b = Scratch::new("quiet-rename");
            let at = |n: &str| b.0.join(n);
            std::fs::write(at("a.txt"), "x").unwrap();
            refusing(&[(&at("a.txt"), "DE"), (&b.0, "DC,WD,AD")], || {
                let (from, to) = (at("a.txt"), at("b.txt"));
                let out = quietly(Work::Rename { from, to });
                assert_eq!(said(&out), [("a.txt", words::ACCESS_DENIED)]);
                for work in [
                    Work::NewFolder { path: at("neuf") },
                    Work::NewFile { path: at("neuf") },
                ] {
                    let out = quietly(work);
                    assert_eq!(said(&out), [("neuf", words::ACCESS_DENIED)]);
                    assert!(out.done.is_empty() && out.fatal.is_none());
                }
                assert_eq!(names(&b.0), ["a.txt"]);
            });
        }

        /// The files, a folder, and one with a link in it, which is the shell's to copy.
        #[test]
        fn a_quiet_copy_into_a_refused_folder_says_so() {
            let b = Scratch::new("quiet-copy");
            let at = |n: &str| b.0.join(n);
            for d in ["cible", "loin", "plein", "avec-lien"] {
                std::fs::create_dir(at(d)).unwrap();
                std::fs::write(at(d).join("dedans.txt"), "x").unwrap();
            }
            std::fs::write(at("a.txt"), "x").unwrap();
            let mut mklink = std::process::Command::new("cmd");
            let mklink = mklink.args(["/c", "mklink", "/J"]);
            let made = mklink.arg(at("avec-lien").join("lien")).arg(at("loin"));
            assert!(made.output().is_ok_and(|o| o.status.success()));
            let work = |all: &[&str], on_conflict| Work::Transfer {
                mode: Mode::Copy,
                sources: all.iter().map(|n| source(&at(n))).collect(),
                dest: at("cible"),
                folder: true,
                on_conflict,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            };
            refusing(&[(&at("cible"), "WD,AD")], || {
                let out = quietly(work(&["a.txt", "plein", "avec-lien"], OnConflict::Ask));
                let mut said = said(&out);
                said.sort_unstable();
                let want = ["a.txt", "avec-lien", "plein"].map(|n| (n, words::ACCESS_DENIED));
                assert_eq!(said, want);
                assert!(out.done.is_empty() && out.fatal.is_none(), "{out:?}");
                assert_eq!(names(&at("cible")), ["dedans.txt"]);
            });
            // the shell's, whose name is taken: left and named, or skipped as was asked
            std::fs::create_dir(at("cible").join("avec-lien")).unwrap();
            for rule in [OnConflict::Ask, OnConflict::KeepBoth] {
                let out = quietly(work(&["avec-lien"], rule));
                assert_eq!(said(&out), [("avec-lien", words::TAKEN)]);
                assert_eq!((out.skipped, out.done.len()), (0, 0));
            }
            let out = quietly(work(&["avec-lien"], OnConflict::Skip));
            assert_eq!((out.skipped, out.failed.len(), out.done.len()), (1, 0, 0));
            assert!(names(&at("cible").join("avec-lien")).is_empty());
        }

        /// A folder with a link in it is the shell's to copy, which makes an empty folder of the
        /// link: it is counted and named as left out, and the undo takes the copy away. Moved on one
        /// volume it goes as it is, and comes back.
        #[test]
        fn a_quiet_transfer_of_a_link_tells_it_and_is_undone() {
            let b = Scratch::new("quiet-lien");
            let at = |n: &str| b.0.join(n);
            for d in ["cible", "loin", "d"] {
                std::fs::create_dir(at(d)).unwrap();
                std::fs::write(at(d).join("dedans.txt"), "x").unwrap();
            }
            let mut mklink = std::process::Command::new("cmd");
            let mklink = mklink.args(["/c", "mklink", "/J"]);
            let made = mklink.arg(at("d").join("lien")).arg(at("loin"));
            assert!(made.output().is_ok_and(|o| o.status.success()));
            for mode in [Mode::Copy, Mode::Move] {
                let out = quietly(Work::Transfer {
                    mode,
                    sources: vec![source(&at("d"))],
                    dest: at("cible"),
                    folder: true,
                    on_conflict: OnConflict::Ask,
                    answers: Vec::new(),
                    asked: Vec::new(),
                    flat: None,
                });
                assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
                assert_eq!(out.done.len(), 1, "{out:?}");
                let there = at("cible").join("d");
                assert!(there.join("dedans.txt").exists());
                let copied = mode == Mode::Copy;
                let links = if copied { vec![r"d\lien"] } else { Vec::new() };
                assert_eq!(out.links_named, links, "{mode:?}");
                assert_eq!(out.links, links.len() as u64);
                assert_eq!(there.join("lien").join("dedans.txt").exists(), !copied);
                assert_eq!(at("d").exists(), copied);
                let back = quietly(Work::Steps(inverse(&out.done, &out.seen)));
                out_of_bin(&back);
                assert!(back.failed.is_empty() && back.fatal.is_none(), "{back:?}");
                assert_eq!(names(&at("cible")), ["dedans.txt"], "{mode:?}");
                assert!(at("d").join("lien").join("dedans.txt").exists());
            }
        }

        /// An agent's copy beside itself is a copy as another: what it leaves out is told.
        #[test]
        fn a_quiet_duplicate_tells_the_links_it_leaves_out() {
            let b = Scratch::new("quiet-double");
            let at = |n: &str| b.0.join(n);
            let folders = [at("d"), at("autre").join("e")];
            for d in &folders {
                std::fs::create_dir_all(d).unwrap();
                std::fs::write(d.join("dedans.txt"), "x").unwrap();
                let mut mklink = std::process::Command::new("cmd");
                let mklink = mklink.args(["/c", "mklink", "/J"]);
                let made = mklink.arg(d.join("lien")).arg(&b.0);
                assert!(made.output().is_ok_and(|o| o.status.success()));
            }
            // (each in its own folder: two parts)
            let out = quietly(Work::Duplicate {
                sources: folders.iter().map(|d| source(d)).collect(),
                name: None,
            });
            assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
            assert_eq!(out.done.len(), 2, "{out:?}");
            assert_eq!(out.links, 2);
            assert_eq!(out.links_named, [r"d\lien", r"e\lien"]);
        }

        /// A copy under another name, where a killed Hold left its staging folders.
        #[test]
        fn a_staging_folder_left_there_is_not_ours() {
            let b = Scratch::new("left-there");
            let at = |n: &str| b.0.join(n);
            std::fs::create_dir(at("cible")).unwrap();
            std::fs::write(at("a.txt"), "x").unwrap();
            let old = |n| at("cible").join(format!(".b.txt.{}-{n}.holdstage", std::process::id()));
            for n in 0..200 {
                std::fs::create_dir(old(n)).unwrap();
                std::fs::write(old(n).join("a.txt"), "avant").unwrap();
            }
            let out = engine().run(
                &Work::Transfer {
                    mode: Mode::Copy,
                    sources: vec![source(&at("a.txt"))],
                    dest: at("cible").join("b.txt"),
                    folder: false,
                    on_conflict: OnConflict::Ask,
                    answers: Vec::new(),
                    asked: Vec::new(),
                    flat: None,
                },
                &OpCtl::answering(|_| panic!("nothing is taken")),
            );
            assert!(out.fatal.is_none() && out.failed.is_empty(), "{out:?}");
            assert_eq!(std::fs::read(at("cible").join("b.txt")).unwrap(), b"x");
            for n in 0..200 {
                assert_eq!(std::fs::read(old(n).join("a.txt")).unwrap(), b"avant");
            }
        }

        /// Deleted for good or to the bin: what Windows refuses stays, by its name.
        #[test]
        fn a_quiet_deletion_refused_says_so() {
            let b = Scratch::new("quiet-delete");
            let at = |n: &str| b.0.join(n);
            for name in ["ferme.txt", "libre.txt"] {
                std::fs::write(at(name), "x").unwrap();
            }
            refusing(&[(&at("ferme.txt"), "DE"), (&b.0, "DC")], || {
                let sources = vec![source(&at("ferme.txt"))];
                let bin = quietly(Work::Recycle {
                    sources: sources.clone(),
                });
                out_of_bin(&bin);
                let out = quietly(Work::Delete {
                    sources: vec![source(&at("ferme.txt")), source(&at("libre.txt"))],
                    seen: Vec::new(),
                });
                for out in [&bin, &out] {
                    assert_eq!(said(out), [("ferme.txt", words::ACCESS_DENIED)]);
                    assert!(out.done.is_empty() && out.fatal.is_none(), "{out:?}");
                }
                assert_eq!(names(&b.0), ["ferme.txt"]);
            });
        }

        /// A pasted text is written as its bytes, without a BOM; a name taken gets « (2) », then
        /// « (3) », and nothing there is written over; a picture keeps its PNG's bytes. Its undo is
        /// one step to the bin (not run: the real bin is not used here).
        #[test]
        fn a_pasted_text_or_picture_is_written_whole_under_a_free_name() {
            let b = Scratch::new("paste");
            let at = |n: &str| b.0.join(n);
            let text = "été\r\nligne 2";
            let work = Work::Paste {
                path: at("Texte collé 2026-12-25 11-40.txt"),
                content: Pasted::Text(text.into()),
            };
            let ctl = OpCtl::answering(|_| Vec::new());
            let made: Vec<Outcome> = (0..3).map(|_| engine().run(&work, &ctl)).collect();
            let names_made: Vec<String> = made
                .iter()
                .map(|out| match out.done.as_slice() {
                    [Done::Created { path }] => name_of(path),
                    other => panic!("{other:?} {:?}", out.failed),
                })
                .collect();
            assert_eq!(
                names_made,
                [
                    "Texte collé 2026-12-25 11-40.txt",
                    "Texte collé 2026-12-25 11-40 (2).txt",
                    "Texte collé 2026-12-25 11-40 (3).txt",
                ]
            );
            for name in &names_made {
                let bytes = std::fs::read(at(name)).unwrap();
                assert_eq!(
                    bytes,
                    text.as_bytes(),
                    "{name}: the bytes as they are, no BOM"
                );
            }
            // a picture
            let png: Arc<[u8]> = Arc::from(&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..]);
            let work = Work::Paste {
                path: at("Image collée 2026-12-25 11-40.png"),
                content: Pasted::Png(png.clone()),
            };
            let out = engine().run(&work, &ctl);
            assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
            let bytes = std::fs::read(at("Image collée 2026-12-25 11-40.png")).unwrap();
            assert_eq!(bytes, &*png);
            // Ctrl Z: one step, to the bin
            let steps = inverse(&out.done, &out.seen);
            assert!(
                matches!(steps.as_slice(), [Step::Recycle(p, Some(_))]
                    if *p == at("Image collée 2026-12-25 11-40.png")),
                "{steps:?}"
            );
        }

        /// A folder gone meanwhile: the paste is refused with the file's name, nothing is made.
        #[test]
        fn a_paste_into_a_folder_gone_is_refused_with_its_name() {
            let b = Scratch::new("paste-gone");
            let gone = b.0.join("parti");
            let work = Work::Paste {
                path: gone.join("Texte collé 2026-12-25 11-40.txt"),
                content: Pasted::Text("x".into()),
            };
            let out = engine().run(&work, &OpCtl::answering(|_| Vec::new()));
            assert!(out.done.is_empty(), "{out:?}");
            let said = said_of(&out);
            assert_eq!(said.len(), 1, "{said:?}");
            assert_eq!(said[0].0, "Texte collé 2026-12-25 11-40.txt");
            assert!(said[0].1.contains("parti"), "{said:?}");
            assert!(!gone.exists());
            assert!(names(&b.0).is_empty());
        }

        fn said_of(out: &Outcome) -> Vec<(String, String)> {
            (out.failed.iter())
                .map(|f| (f.name.clone(), f.message.clone()))
                .collect()
        }

        /// The shell's own codes for its refusals, which Windows has no words for.
        #[test]
        fn the_shell_s_codes_have_their_sentence() {
            for denied in [5, 0x8007_0005_u32 as i32, 0x8027_0002_u32 as i32, 740] {
                assert_eq!(quiet_text(denied), words::ACCESS_DENIED);
            }
            assert_eq!(quiet_text(0x8027_0022_u32 as i32), words::ACCESS_DENIED);
            assert_eq!(quiet_text(0x8027_0027_u32 as i32), code_text(32));
            assert_eq!(quiet_text(0x8027_0037_u32 as i32), words::BIN_REFUSES);
            assert!(quiet_text(0x8027_0099_u32 as i32).contains("0x80270099"));
            assert_eq!(quiet_text(2), code_text(2));
        }

        /// A folder of the test's own on a share, `\\localhost\C$\…\Temp\hold-winops-…`: no
        /// recycle bin there, the person's no more than any other. `None`, said, when this machine
        /// does not give it.
        fn shared(test: &str) -> Option<Scratch> {
            let temp = std::env::temp_dir().to_string_lossy().into_owned();
            let temp = temp.strip_prefix(r"\\?\").unwrap_or(&temp).to_string();
            let (drive, rest) = temp.split_once(":\\").filter(|(d, _)| d.len() == 1)?;
            let share = PathBuf::from(format!(r"\\localhost\{drive}$\{rest}"));
            let b = share.join(format!("hold-winops-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&b);
            if std::fs::create_dir_all(&b).is_err() {
                eprintln!(
                    "NOT RUN: {test} needs {}, a share of this machine",
                    share.display()
                );
                return None;
            }
            Some(Scratch(b))
        }

        fn read(p: &Path) -> String {
            std::fs::read_to_string(p).unwrap()
        }

        fn copy_to(from: &Path, dest: &Path) -> SyncCopy {
            SyncCopy {
                source: source(from),
                dest: dest.to_path_buf(),
            }
        }

        /// A synchronisation where no recycle bin is: the copies both ways and into a folder they
        /// share, a file replaced as the comparison saw it, one changed since asked about and
        /// left, and the item to the bin that the bin refuses: it stays, named, never deleted for
        /// good. Nor does Ctrl Z delete anything for good there.
        #[test]
        fn a_sync_where_the_bin_refuses_deletes_nothing_for_good() {
            let Some(b) = shared("sync-share") else {
                return;
            };
            let (left, right) = (b.0.join("gauche"), b.0.join("droite"));
            let (l, r) = (|n: &str| left.join(n), |n: &str| right.join(n));
            for dir in [left.join("sous"), right.join("sous")] {
                std::fs::create_dir_all(dir).unwrap();
            }
            std::fs::write(l("seul-gauche.txt"), "g").unwrap();
            std::fs::write(l("plus-recent.txt"), "neuf").unwrap();
            std::fs::write(l(r"sous\commun.txt"), "s").unwrap();
            std::fs::write(l("change.txt"), "gauche").unwrap();
            std::fs::write(r("plus-recent.txt"), "ancien").unwrap();
            std::fs::write(r("change.txt"), "vu").unwrap();
            std::fs::write(r("seul-droite.txt"), "d").unwrap();
            std::fs::write(r("seul-gauche-a.txt"), "x").unwrap();
            std::fs::create_dir(l("dossier")).unwrap();
            std::fs::write(l(r"dossier\dedans.txt"), "dd").unwrap();
            let ops = engine();
            let seen_replaced = ops.identity(&r("plus-recent.txt")).unwrap();
            let seen_changed = ops.identity(&r("change.txt")).unwrap();
            // (changed since the comparison)
            std::fs::write(r("change.txt"), "changé depuis").unwrap();
            let seen_bin = ops.identity(&r("seul-droite.txt")).unwrap();
            let both = [r("plus-recent.txt"), r("change.txt")];
            let work = Work::Sync {
                left: left.clone(),
                right: right.clone(),
                copies: vec![
                    copy_to(&l("seul-gauche.txt"), &right),
                    copy_to(&l("plus-recent.txt"), &right),
                    copy_to(&l(r"sous\commun.txt"), &right.join("sous")),
                    copy_to(&l("change.txt"), &right),
                    copy_to(&l("dossier"), &right),
                    copy_to(&r("seul-gauche-a.txt"), &left),
                ],
                bin: vec![(source(&r("seul-droite.txt")), seen_bin)],
                on_conflict: OnConflict::ReplaceSame,
                answers: both.iter().map(|p| (p.clone(), Resolve::Replace)).collect(),
                asked: vec![
                    About {
                        source: both[0].clone(),
                        there: seen_replaced,
                    },
                    About {
                        source: both[1].clone(),
                        there: seen_changed,
                    },
                ],
                allowed: None,
            };
            let asked = Arc::new(Mutex::new(Vec::new()));
            let told = asked.clone();
            let ctl = OpCtl::answering(move |list| {
                (list.iter())
                    .map(|c| {
                        lock(&told).push(c.name.clone());
                        (path::join(&c.folder, &c.name), Resolve::Skip)
                    })
                    .collect()
            });
            let out = ops.run(&work, &ctl);
            assert_eq!(
                *lock(&asked),
                ["change.txt"],
                "only the file changed since: {out:?}"
            );
            assert_eq!(read(&r("seul-gauche.txt")), "g");
            assert_eq!(read(&r("plus-recent.txt")), "neuf");
            assert_eq!(read(&r(r"sous\commun.txt")), "s");
            assert_eq!(read(&r(r"dossier\dedans.txt")), "dd");
            assert_eq!(read(&r("change.txt")), "changé depuis", "not replaced");
            assert_eq!(read(&l("seul-gauche-a.txt")), "x");
            assert_eq!(
                read(&r("seul-droite.txt")),
                "d",
                "the bin refuses it: it stays"
            );
            let failed: Vec<_> = (out.failed.iter())
                .map(|f| (f.name.as_str(), f.message.as_str()))
                .collect();
            assert_eq!(failed, [("seul-droite.txt", words::BIN_REFUSES)]);
            assert!(out.fatal.is_none(), "{out:?}");
            assert!(
                !out.done.iter().any(|d| matches!(d, Done::Binned { .. })),
                "no bin here: {out:?}"
            );
            let copied = (out.done.iter()).filter(|d| matches!(d, Done::Copied { .. }));
            assert_eq!(copied.count(), 5, "{out:?}");

            // (Ctrl Z: the bin takes nothing here, so the copies stay; nothing goes for good)
            let back = ops.run(&Work::Steps(inverse(&out.done, &out.seen)), &ctl);
            assert_eq!(read(&r("seul-gauche.txt")), "g", "{back:?}");
            assert_eq!(read(&r("plus-recent.txt")), "neuf");
            assert_eq!(read(&l("seul-gauche-a.txt")), "x");
            assert_eq!(read(&r("seul-droite.txt")), "d");
        }

        /// The undo of a synchronisation leaves what was changed or added since in the folders it
        /// copied, whatever side each went to, and takes the rest.
        #[test]
        fn an_undo_of_a_sync_leaves_what_changed_in_its_folders() {
            let b = Scratch::new("sync-undo");
            let (left, right) = (b.0.join("gauche"), b.0.join("droite"));
            for dir in [left.join("à droite"), right.join("à gauche")] {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("a.txt"), "a").unwrap();
                std::fs::write(dir.join("b.txt"), "b").unwrap();
            }
            std::fs::write(left.join("seul.txt"), "s").unwrap();
            let work = Work::Sync {
                left: left.clone(),
                right: right.clone(),
                copies: vec![
                    copy_to(&left.join("à droite"), &right),
                    copy_to(&left.join("seul.txt"), &right),
                    copy_to(&right.join("à gauche"), &left),
                ],
                bin: Vec::new(),
                on_conflict: OnConflict::ReplaceSame,
                answers: Vec::new(),
                asked: Vec::new(),
                allowed: None,
            };
            let ctl = OpCtl::answering(|list| panic!("asked: {list:?}"));
            let out = engine().run(&work, &ctl);
            assert_eq!(out.done.len(), 3, "{out:?}");
            std::fs::write(right.join(r"à droite\a.txt"), "de la personne").unwrap();
            std::fs::write(left.join(r"à gauche\ajouté.txt"), "de la personne").unwrap();
            let undo = Work::Steps(inverse(&out.done, &out.seen));
            let back = engine().run(&undo, &OpCtl::answering(|_| Vec::new()));
            out_of_bin(&back);
            let names = |dir: PathBuf| {
                let mut all: Vec<String> = (std::fs::read_dir(dir).unwrap())
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect();
                all.sort();
                all
            };
            assert_eq!(names(right.join("à droite")), ["a.txt"], "{back:?}");
            assert_eq!(names(left.join("à gauche")), ["ajouté.txt"], "{back:?}");
            assert!(!right.join("seul.txt").exists());
            let kept = std::fs::read_to_string(right.join(r"à droite\a.txt")).unwrap();
            assert_eq!(kept, "de la personne");
            // (what it copied from is whole)
            assert_eq!(names(left.join("à droite")), ["a.txt", "b.txt"]);
            assert_eq!(names(right.join("à gauche")), ["a.txt", "b.txt"]);
        }

        /// The card of a synchronisation goes over all of it, whatever folder each copy goes to:
        /// one total, and what is done never goes back. Nothing goes to the bin.
        #[test]
        fn a_sync_s_card_goes_over_all_its_folders() {
            let b = Scratch::new("sync-card");
            let (left, right) = (b.0.join("gauche"), b.0.join("droite"));
            for dir in [
                left.join("un"),
                left.join("deux"),
                right.join("un"),
                right.join("deux"),
            ] {
                std::fs::create_dir_all(dir).unwrap();
            }
            let big = vec![b'x'; 300_000];
            std::fs::write(left.join(r"un\a.bin"), &big).unwrap();
            std::fs::write(left.join(r"deux\b.bin"), &big).unwrap();
            std::fs::write(left.join(r"deux\c.bin"), &big[..100_000]).unwrap();
            let work = Work::Sync {
                left: left.clone(),
                right: right.clone(),
                copies: vec![
                    copy_to(&left.join(r"un\a.bin"), &right.join("un")),
                    copy_to(&left.join(r"deux\b.bin"), &right.join("deux")),
                    copy_to(&left.join(r"deux\c.bin"), &right.join("deux")),
                ],
                bin: Vec::new(),
                on_conflict: OnConflict::ReplaceSame,
                answers: Vec::new(),
                asked: Vec::new(),
                allowed: None,
            };
            let ctl = OpCtl::answering(|_| panic!("nothing is asked"));
            let told = Arc::new(Mutex::new(Vec::new()));
            let keep = told.clone();
            ctl.watch(move |p| lock(&keep).push(*p));
            let out = engine().run(&work, &ctl);
            assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
            assert_eq!(
                std::fs::read(right.join(r"deux\c.bin")).unwrap().len(),
                100_000
            );
            let told: Vec<Progress> = (lock(&told).iter())
                .filter(|p| !p.planning && p.verifying.is_none() && p.total_bytes > 0)
                .copied()
                .collect();
            assert!(!told.is_empty(), "the card is told");
            assert!(told.iter().all(|p| p.total_bytes == 700_000), "{told:?}");
            assert!(
                told.windows(2).all(|w| w[0].bytes <= w[1].bytes),
                "{told:?}"
            );
            assert!(
                told.iter().any(|p| p.bytes > 300_000),
                "the second folder adds: {told:?}"
            );
        }
    }
}
