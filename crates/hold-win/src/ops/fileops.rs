// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/fileops.rs at 00303a5, adapted for Hold.

//! What every operation shares, and the shell's engine (`IFileOperation`) for what Hold's
//! own ways (`fastcopy`, `fastrecycle`, `fastdelete`, plain file calls) leave to it:
//! [`Tracker`] (progress, pause, cancel, the question of the conflicts and of the room, the
//! results source → destination), the refusal of a folder into itself, the shell's copy and
//! move, the delete to the Recycle Bin or for good ([`delete_tracked`]), the rename
//! ([`rename`]) and the new items ([`new_folder`], [`new_text_file`]), all with Explorer's
//! behaviour where Hold's own way is refused (its elevation window for a folder only
//! administrators may write to).
//!
//! The engine is the shell's: with no shell window running it never finishes. So every call
//! first asks `engine_guard::plan`, and an operation that only the shell can do is a true
//! refusal ([`NoShellEngine`]). See `engine_guard.rs`.
//!
//! An agent's operation is quiet ([`Tracker::quiet`]): the shell's engine is then asked only for
//! what it can do without a window ([`NO_WINDOW`]), and never for what Windows refused to Hold's own
//! way, which it could only do again with the rights it would ask for.
//!
//! Left out of rustyfiles for Hold: the "in use" window (the shell's own stays), the speed
//! limit, the items named like devices, the shell folders with no file system path.
//!
//! Blocking: call from a worker thread.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{E_ABORT, E_FAIL, ERROR_CANCELLED, ERROR_INVALID_NAME};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Diagnostics::Debug::{
    GetThreadErrorMode, SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
    THREAD_ERROR_MODE,
};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI,
    FOF_RENAMEONCOLLISION, FOF_SILENT, FOFX_ADDUNDORECORD, FOFX_NOCOPYHOOKS, FOFX_RECYCLEONDELETE,
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
};
use windows::core::PCWSTR;
use windows_core::{HRESULT, Ref, implement};

use super::engine_guard::{self as guard, Life, NoShellEngine, Op, PartlyDone, Plan};
use super::fastcopy::{Conflict, Resolve};
use super::fastrecycle::{NotForBin, Refused, not_for_bin};
use crate::exact;
use crate::shell::Apartment;
use crate::trace::trace;
use crate::wide::wide;

/// Copy or move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    /// The sources stay.
    Copy,
    /// The sources go.
    Move,
}

/// The shell's item at `p`. A path with a name that ends in a dot or a space is refused: the shell
/// drops them, and would give the item beside it (`photos` for `photos.`).
fn item(p: &Path) -> anyhow::Result<IShellItem> {
    if crate::wide::may_name_another(p) {
        return Err(windows::core::Error::from_hresult(ERROR_INVALID_NAME.to_hresult()).into());
    }
    let w = wide(p);
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; no bind context. Called
    // on a thread in a COM apartment (`engine`).
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-shcreateitemfromparsingname
    Ok(unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)? })
}

/// Tells what the shell's engine is not given, and Windows' code for it: in [`Tracker::gone`], a quiet
/// operation's in [`Tracker::failures`].
fn not_given(p: &Path, code: HRESULT, tracker: &Tracker) {
    match tracker.quiet {
        true => lock(&tracker.failures).push((code, Some(p.to_path_buf()))),
        false => lock(&tracker.gone).push((p.to_path_buf(), code)),
    }
}

/// Whether the folder `p` has, at any depth, an item whose name ends in a dot or a space: the shell
/// going through it would take that one for the one beside it. What a link leads to is not looked at,
/// and a folder that does not let itself be read hides nothing: the shell has it as before.
/// `None`: cancelled.
fn has_misread(p: &Path, tracker: &Tracker) -> Option<bool> {
    use super::fastcopy::is_reparse;
    if !exact::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_reparse(&m)) {
        return Some(false);
    }
    let mut todo = vec![p.to_path_buf()];
    while let Some(dir) = todo.pop() {
        // (up to its first error: a share that is gone may give the same one for ever)
        let items = exact::read_dir(&dir).into_iter().flatten();
        for e in items.map_while(Result::ok) {
            tracker.wait_if_paused();
            if tracker.cancelled() {
                return None;
            }
            if crate::wide::ends_in_dot_or_space(&e.file_name()) {
                return Some(true);
            }
            if e.metadata().is_ok_and(|m| m.is_dir() && !is_reparse(&m)) {
                todo.push(e.path());
            }
        }
    }
    Some(false)
}

/// Whether the shell's engine may have `p`: not a name it would take for the one beside it; nor, when
/// it goes `through` it, a folder that holds one ([`has_misread`]). `None`: cancelled.
fn shell_reads(p: &Path, through: bool, tracker: &Tracker) -> Option<bool> {
    Some(!crate::wide::may_name_another(p) && !(through && has_misread(p, tracker)?))
}

/// Those of `paths` the shell's engine may have ([`shell_reads`]); the others are told
/// ([`not_given`]). `None`: cancelled.
fn for_the_shell(paths: &[PathBuf], through: bool, tracker: &Tracker) -> Option<Vec<PathBuf>> {
    let mut given = Vec::new();
    for p in paths {
        match shell_reads(p, through, tracker)? {
            true => given.push(p.clone()),
            false => not_given(p, ERROR_INVALID_NAME.to_hresult(), tracker),
        }
    }
    Some(given)
}

/// Whether the bin may take `old`, but only by the shell's engine, which would take the item beside
/// it ([`recycle_replaced`] has left it): a "Replace" then leaves it.
pub fn bin_out_of_reach(old: &Path) -> bool {
    crate::wide::may_name_another(old) && !super::fastrecycle::bin_refuses_any(&[old.to_path_buf()])
}

/// Whether `p` is no longer there, its drive or share answering.
fn is_gone(p: &Path) -> bool {
    let root = p.ancestors().last();
    std::fs::symlink_metadata(crate::wide::verbatim(p))
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && root.is_some_and(|r| std::fs::metadata(r).is_ok())
}

/// [`item`] for one of several: `None` for one that is gone, or that the shell would take for the one
/// beside it, which is told ([`not_given`]) and does not stop the others.
///
/// # Errors
///
/// One that is there and that the shell does not take, or whose drive or share does not answer.
fn item_or_gone(p: &Path, tracker: &Tracker) -> anyhow::Result<Option<IShellItem>> {
    if crate::wide::may_name_another(p) {
        not_given(p, ERROR_INVALID_NAME.to_hresult(), tracker);
        return Ok(None);
    }
    let e = match item(p) {
        Ok(it) => return Ok(Some(it)),
        Err(e) => e,
    };
    if !is_gone(p) {
        return Err(e);
    }
    trace!("shell: {} is gone ({e})", p.display());
    let code = (e.downcast_ref::<windows_core::Error>()).map_or(E_FAIL, |e| e.code());
    not_given(p, code, tracker);
    Ok(None)
}

/// What an operation of the shell's engine is given to open no window: no progress, no question
/// (each is answered « yes »: what must not be is stopped before the engine), no error, and so none
/// for the rights either, which only `FOFX_SHOWELEVATIONPROMPT` would bring back. Nor are the copy
/// hooks of other programs called, which may show a window about a folder.
const NO_WINDOW: u32 = FOF_SILENT.0
    | FOF_NOCONFIRMATION.0
    | FOF_NOCONFIRMMKDIR.0
    | FOF_NOERRORUI.0
    | FOFX_NOCOPYHOOKS.0;

/// The flags of an operation of the shell's engine, asked for as `flags`: a `quiet` one opens no
/// window ([`NO_WINDOW`]), and does not go on Explorer's own Ctrl Z: that is the person's.
fn flags_of(flags: u32, quiet: bool) -> u32 {
    match quiet {
        true => (flags | NO_WINDOW) & !FOFX_ADDUNDORECORD.0,
        false => flags,
    }
}

/// The shell's engine, with `flags`; a `quiet` one opens no window ([`flags_of`]) and has none.
fn new_op(flags: u32, quiet: bool) -> anyhow::Result<IFileOperation> {
    let flags = flags_of(flags, quiet);
    // SAFETY: creates the shell's file operation object on this thread, which is in a COM
    // apartment (`engine`).
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-cocreateinstance
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL)? };
    // SAFETY: `op` is a live IFileOperation.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setoperationflags
    unsafe { op.SetOperationFlags(FILEOPERATION_FLAGS(flags))? };
    let owner = DIALOG_OWNER.load(Ordering::Relaxed);
    if owner != 0 && !quiet {
        let hwnd = windows::Win32::Foundation::HWND(owner as *mut _);
        // SAFETY: `IsWindow` takes any value and says whether it is a window; the engine is
        // given only one that is.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-iswindow
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setownerwindow
        if unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)) }.as_bool() {
            let _ = unsafe { op.SetOwnerWindow(hwnd) };
        }
    }
    Ok(op)
}

/// While it lives, a call of this thread to a drive without its disk, or to a file that does not
/// open, is an error and never one of Windows' own boxes. For the threads of a quiet operation.
pub struct NoErrorBox {
    before: THREAD_ERROR_MODE,
    /// The mode is the thread's own.
    _here: std::marker::PhantomData<*const ()>,
}

impl NoErrorBox {
    /// From now on, on this thread.
    pub fn enter() -> Self {
        // SAFETY: no arguments; returns the calling thread's mode.
        // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getthreaderrormode
        let before = THREAD_ERROR_MODE(unsafe { GetThreadErrorMode() });
        let mode = before | SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX;
        // SAFETY: changes the calling thread's own mode, to documented values; the old one is not
        // asked for.
        // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-setthreaderrormode
        let _ = unsafe { SetThreadErrorMode(mode, None) };
        Self {
            before,
            _here: std::marker::PhantomData,
        }
    }

    /// [`enter`](Self::enter) when `quiet`.
    pub(crate) fn when(quiet: bool) -> Option<Self> {
        quiet.then(Self::enter)
    }
}

impl Drop for NoErrorBox {
    fn drop(&mut self) {
        // SAFETY: as above, with the mode this thread had.
        let _ = unsafe { SetThreadErrorMode(self.before, None) };
    }
}

/// The window the shell engine's own windows ("Destination Folder Access Denied", its
/// conflicts) belong to: Hold's window ([`set_dialog_owner`]). With no owner that window
/// opened behind the app, and the operation waited for an answer nobody could see
/// (rustyfiles issue 187).
static DIALOG_OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Remembers Hold's window, for the shell engine's windows ([`DIALOG_OWNER`]).
pub fn set_dialog_owner(hwnd: isize) {
    DIALOG_OWNER.store(hwnd, Ordering::Relaxed);
}

/// Hold's window, as [`set_dialog_owner`] remembered it; 0 before.
pub fn dialog_owner() -> isize {
    DIALOG_OWNER.load(Ordering::Relaxed)
}

/// A tracker nobody listens to and nobody cancels (the untracked operations still attach
/// the progress sink: it is how the supervisor learns that the engine started).
fn quiet_tracker() -> Arc<Tracker> {
    Arc::new(Tracker::new(
        Box::new(|_, _, _| {}),
        Arc::new(AtomicBool::new(false)),
    ))
}

/// Runs an engine job under supervision (a thread of its own in a COM apartment, a limit for
/// its start); the job is given the flag the sink raises.
fn engine<T: Send + 'static>(
    op: Op,
    job: impl FnOnce(Arc<Life>) -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    #[cfg(test)]
    anyhow::ensure!(!NO_ENGINE.get(), "the shell's engine was called");
    let life = Life::new();
    let seen = life.clone();
    guard::supervise(op, life, move || {
        // (dropped last: the job's shell objects are released before COM is undone)
        let _com = Apartment::enter();
        job(seen)
    })
}

/// The answer for an operation that only the shell can do: the engine, or a refusal that
/// says why.
fn needs_shell(op: Op) -> anyhow::Result<()> {
    match guard::plan(op, guard::shell_present()) {
        Plan::Refuse => Err(NoShellEngine { op }.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
std::thread_local! {
    /// Flags for the transfers a test starts on its thread: `FOF_NOCONFIRMATION` stands for the
    /// person who says yes to the shell's window.
    pub(crate) static SAYS_YES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Set by a test in which nothing may reach the shell's engine from its thread: a call is an
    /// error, and no window opens.
    pub(crate) static NO_ENGINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The engine part of every transfer: `flags` as the caller wants them, `tracker` the one the
/// sink reports to.
pub(super) fn transfer_through_engine(
    kind: Transfer,
    (sources, names): (&[PathBuf], &[Option<OsString>]),
    dest_dir: &Path,
    flags: u32,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    let op_kind = if kind == Transfer::Copy {
        Op::Copy
    } else {
        Op::Move
    };
    needs_shell(op_kind)?;
    if crate::wide::may_name_another(dest_dir) {
        // (nor would it be the folder meant)
        let code = ERROR_INVALID_NAME.to_hresult();
        sources.iter().for_each(|s| not_given(s, code, &tracker));
        return Ok(!tracker.cancelled());
    }
    #[cfg(test)]
    let flags = flags | SAYS_YES.get();
    let (mut kept, mut wide_names) = (Vec::new(), Vec::new());
    for (i, s) in sources.iter().enumerate() {
        let name = names.get(i).and_then(Option::as_ref);
        match shell_reads(s, true, &tracker) {
            None => return Ok(false),
            Some(true) => {
                kept.push(s.clone());
                wide_names.push(name.map(wide));
                continue;
            }
            Some(false) => {}
        }
        // (on one volume and to a free name it needs no shell: nothing goes through it)
        let at = (name.map(OsString::as_os_str).or(s.file_name()))
            .map(|n| dest_dir.join(n))
            .filter(|at| kind == Transfer::Move && path_key(at) != path_key(s));
        match at {
            Some(at) if rename_no_replace(s, &at).is_ok() => {
                tracker.lands(&at);
                lock(&tracker.results).push((s.clone(), at));
            }
            _ => not_given(s, ERROR_INVALID_NAME.to_hresult(), &tracker),
        }
    }
    let (sources, names, dest_dir) = (kept, wide_names, dest_dir.to_path_buf());
    if sources.is_empty() {
        return Ok(!tracker.cancelled());
    }
    engine(op_kind, move |life| {
        let _no_box = NoErrorBox::when(tracker.quiet);
        let op = new_op(flags, tracker.quiet)?;
        let dest = item(&dest_dir)?;
        let mut asked = Vec::new();
        let mut given = 0;
        for (i, s) in sources.iter().enumerate() {
            if tracker.cancelled() {
                return Ok(false);
            }
            let it = item_or_gone(s, &tracker)?;
            life.beat();
            let Some(it) = it else { continue };
            given += 1;
            if tracker.quiet {
                asked.extend(item_path(&it).map(|shell| (shell, s.clone())));
            }
            let name = names.get(i).and_then(Option::as_ref);
            let name = name.map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
            // SAFETY: `op`, `it` and `dest` are live shell objects of this apartment; `name` is
            // null or NUL-terminated UTF-16 of `names`, which outlives the operation; no sink
            // of the item's own.
            // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-copyitem
            // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-moveitem
            unsafe {
                match kind {
                    Transfer::Copy => op.CopyItem(&it, &dest, name, None)?,
                    Transfer::Move => op.MoveItem(&it, &dest, name, None)?,
                }
            }
        }
        if given == 0 {
            // (an operation with nothing in it is an error of the engine)
            return Ok(!tracker.cancelled());
        }
        perform_tracked(&op, tracker, life, AsAsked::of(asked))
    })
}

// ---------------------------------------------------------------------------------------------
// Tracked operations: progress callback and cancellation, no shell progress window (the
// conflict and elevation windows still come from Windows).
// ---------------------------------------------------------------------------------------------

/// Bytes done and bytes in all, for an operation whose engine knows them (Hold's copy
/// engine). `on_progress` only carries abstract units, which is enough for a percentage but
/// not for a speed; the service reads this when a progress report arrives. Both stay 0 for
/// the shell's engine and for operations counted in items.
#[derive(Default)]
pub struct ByteProgress {
    done: AtomicU64,
    total: AtomicU64,
}

impl ByteProgress {
    /// Sets both counts.
    pub fn set(&self, done: u64, total: u64) {
        // total first: a reader that sees the new `done` never pairs it with an older, smaller total
        self.total.store(total, Ordering::Relaxed);
        self.done.store(done.min(total), Ordering::Relaxed);
    }

    /// `(done, total)`; `total == 0` means the engine does not count bytes.
    pub fn get(&self) -> (u64, u64) {
        let done = self.done.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        (done.min(total), total)
    }
}

/// `on_progress(total, done, current_item)`: abstract work units (use done / total as a
/// fraction), and the name of the item at work when there is one.
pub type OnProgress = dyn Fn(u32, u32, Option<String>) + Send + Sync;
/// Asked what to do with the names that already exist at the destination, all of an
/// operation's at once; `None` cancels the operation.
pub type Ask = dyn Fn(&[Conflict]) -> Option<Vec<Resolve>> + Send + Sync;
/// Asked before a copy that does not fit: the destination, the bytes needed, the bytes free.
pub type AskRoom = dyn Fn(&Path, u64, u64) -> NoRoom + Send + Sync;
/// Told of a file about to be replaced, once its new content is ready beside it.
pub type OnReplaced = dyn Fn(&Path) -> Kept + Send + Sync;

/// Whether an item is still the one meant, by what is there now: `None` when something is there and
/// cannot be looked at (see [`Tracker::still`]).
pub type Still = dyn Fn(&Path, Option<&std::fs::Metadata>) -> bool + Send + Sync;

/// Progress reporting and questions for one operation.
pub struct Tracker {
    /// Bytes, when the engine counts them (see [`ByteProgress`]). Shared so the service can
    /// keep a handle while the worker owns the tracker.
    pub bytes: Arc<ByteProgress>,
    /// See [`OnProgress`].
    pub on_progress: Box<OnProgress>,
    /// The operation stops when this is set.
    pub cancel: Arc<AtomicBool>,
    /// Set with [`Tracker::cancel`] when Hold closes (spec, decision 129): a copy stopped so keeps
    /// its journal, and is offered again at the next start. Shared by the operations of one Hold.
    pub exiting: Arc<AtomicBool>,
    /// (source, result) for every item done: the new copy or the moved item. Used to build
    /// the undo.
    pub results: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// Each file and folder of `results`, those in a folder that was copied too, as it was once in
    /// place: its path there, what Windows says of it, and its number ([`super::fastcopy::file_number`]). The others can take long after it, and the
    /// person work on it meanwhile: the undo is not to take that for the copy.
    pub landed: Mutex<Vec<Landed>>,
    /// The work waits while this is set: Hold's engine in its own loops, the shell's engine
    /// in its progress sink (`Sink::check`).
    pub paused: Arc<AtomicBool>,
    /// Asked (on the worker thread, blocking) about the conflicts. Without it, both are kept.
    pub ask: Option<Box<Ask>>,
    /// What the shell's engine said for each item it could not do, and the item.
    pub failures: Mutex<Vec<(HRESULT, Option<PathBuf>)>>,
    /// Items the shell's engine was not given, with Windows' code (gone when it was to have them, or
    /// that it would take for the one beside them): the others went on. Told apart from `failures`, which says that the engine named what it left.
    pub gone: Mutex<Vec<(PathBuf, HRESULT)>>,
    /// Asked (on the worker thread, blocking) before a copy that does not fit. Without it
    /// the copy starts anyway.
    pub no_room: Option<Box<AskRoom>>,
    /// Told (on a copy thread) of each file a "Replace" is about to write over, so that it
    /// can be kept (to the Recycle Bin: spec, decision 11). Without it, the replace removes
    /// it, as rustyfiles does.
    pub on_replaced: Option<Box<OnReplaced>>,
    /// (old path, its place in the Recycle Bin) of every replaced file
    /// [`Tracker::keeping_replaced_in_bin`] kept, for the undo of the copy.
    pub binned: Arc<Mutex<Vec<(PathBuf, PathBuf)>>>,
    /// How long, in ms, the replacements waited in vain for files other programs keep open.
    pub(crate) waits: AtomicU64,
    /// Set for a pass to the Recycle Bin that must stop at an item the bin will not take
    /// (`recycle_sparing`), and the items it stopped at.
    spare_unrecyclable: AtomicBool,
    unrecyclable: Mutex<Vec<PathBuf>>,
    /// Asked of each item to delete just before it goes, to the Recycle Bin or for good, with what
    /// is there: `false` leaves it where it is, in [`Tracker::changed`]. What is in a folder is not
    /// asked about.
    pub still: Option<Box<Still>>,
    /// The items left because they are no longer what the asker saw ([`Tracker::still`]), or are
    /// gone; and those a "Replace" left ([`super::fastcopy::Resolve::ReplaceOnly`]).
    pub changed: Mutex<Vec<PathBuf>>,
    /// The sources Hold's engine left because what has their name in the destination has their
    /// number too: they are taken for one item, reached by two paths.
    pub itself: Mutex<Vec<PathBuf>>,
    /// The files a resume found at the place of a new file, come there since the cut: they stay,
    /// and the file meant for their place is not copied ([`super::fastcopy::resume`]).
    pub came: Mutex<Vec<PathBuf>>,
    /// The files (source, copy) a resumed run copied by Hold's engine, before its cut and since:
    /// `results` does not have them ([`super::fastcopy::resume`]).
    pub resumed: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// The fastest Hold's engine may copy, in bytes per second; 0 without limit. Shared, so
    /// that a change holds for the copies under way (`copies.speedLimit`).
    pub limit: Arc<AtomicU64>,
    /// Each copy is read back from the disk and compared with its source (`copies.verify`).
    pub verify: bool,
    /// Told how far the check of the copies is, 0 to 1000, while it runs.
    pub on_verify: Option<Box<dyn Fn(u32) + Send + Sync>>,
    /// Windows opens no window for this operation, an agent's: neither a question, nor the one for
    /// the rights, nor an error, nor its progress. What Windows refuses is in
    /// [`Tracker::failures`], what is left for another reason in [`Tracker::left`], each by its
    /// path, and the answer is then `Ok(true)`: all was done, or is told there.
    pub quiet: bool,
    /// The items a [`quiet`](Tracker::quiet) operation left where they are, and why.
    pub left: Mutex<Vec<(PathBuf, Left)>>,
    /// The links a [`quiet`](Tracker::quiet) copy left out, for the shell's engine makes an empty
    /// folder of one: each from the folder its source is in.
    pub links: Mutex<Vec<PathBuf>>,
    /// The copies a move made of what did not then go from its old place ([`Left::Changed`], and
    /// [`Left::SourceStays`]): each source, still there, and its copy.
    pub copies: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// A test's: a quiet move goes as onto another volume.
    #[cfg(test)]
    pub(crate) far: bool,
    /// A test's: what happens between the check of a move's copies and the removal of its sources.
    #[cfg(test)]
    pub(crate) before_removal: Option<Box<dyn Fn() + Send + Sync>>,
}

/// Why a quiet operation left an item ([`Tracker::left`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// Only the shell's engine can copy or move it, and something has its name there: Windows
    /// would have to ask.
    Taken,
    /// The Recycle Bin does not take it, or not with what it holds ([`not_for_bin`]).
    ///
    /// [`not_for_bin`]: super::fastrecycle::not_for_bin
    Bin(NotForBin),
    /// The shell's engine stopped before it.
    NotDone,
    /// It is in a folder that was copied, and is not in the copy.
    NotCopied,
    /// It is in a copy, shorter than its source, and could not be taken out of it.
    CutShort,
    /// It changed while it was moved to another volume, or a program has it open to write: it stays,
    /// and so does its copy ([`Tracker::copies`]). The person's moves have it too.
    Changed,
    /// It is or holds a link, which does not go to another volume: nothing of it was moved.
    HasLink,
    /// Something in it could not be copied to the other volume: nothing of it was moved.
    NotWhole,
    /// It is at its new place, whole, and could not be taken away from the old one, by Windows' code:
    /// it is at both ([`Tracker::copies`]). The person's moves have it too.
    SourceStays(HRESULT),
    /// Only the shell's engine can do it, and no shell runs.
    NoShell,
}

/// The answer to [`Tracker::no_room`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRoom {
    /// Look at the free space again.
    Retry,
    /// Copy all the same.
    Anyway,
    /// Cancel the copy.
    Cancel,
}

/// The answer to [`Tracker::on_replaced`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The old file was moved away (to the Recycle Bin): its name is free.
    Elsewhere,
    /// It was not kept: the replace removes it.
    No,
    /// It was not kept, though the bin may take it ([`bin_out_of_reach`]): it is not replaced.
    Refused,
}

impl Tracker {
    /// A tracker with no questions: conflicts keep both, the copy starts whatever the room.
    pub fn new(on_progress: Box<OnProgress>, cancel: Arc<AtomicBool>) -> Self {
        Self {
            bytes: Arc::default(),
            on_progress,
            cancel,
            exiting: Arc::default(),
            results: Mutex::default(),
            landed: Mutex::default(),
            paused: Arc::default(),
            ask: None,
            failures: Mutex::default(),
            gone: Mutex::default(),
            no_room: None,
            on_replaced: None,
            binned: Arc::default(),
            waits: AtomicU64::default(),
            spare_unrecyclable: AtomicBool::new(false),
            unrecyclable: Mutex::default(),
            still: None,
            changed: Mutex::default(),
            itself: Mutex::default(),
            came: Mutex::default(),
            resumed: Mutex::default(),
            limit: Arc::default(),
            verify: false,
            on_verify: None,
            quiet: false,
            left: Mutex::default(),
            links: Mutex::default(),
            copies: Mutex::default(),
            #[cfg(test)]
            far: false,
            #[cfg(test)]
            before_removal: None,
        }
    }

    /// Notes the file or the folder that just came at `at`, in [`Tracker::landed`].
    pub(super) fn lands(&self, at: &Path) {
        if let Some((m, number)) = super::fastcopy::look(at) {
            lock(&self.landed).push((at.to_path_buf(), m, number));
        }
    }

    /// What the shell's engine says of a try at `item`. It may try one again after an error
    /// (measured: a folder with a file refused in it is gone through twice): for a quiet operation,
    /// whose items are named to an agent, the last refusal is what became of the item, unless what it
    /// `made` of it is there: a code that is no error does not say so (« ignored » is one). The
    /// person's failures are told as they come.
    fn tried(&self, hr: HRESULT, item: Option<PathBuf>, made: Option<&Path>) {
        let there = || made.is_some_and(|p| exact::symlink_metadata(p).is_ok());
        let mut failures = lock(&self.failures);
        if self.quiet && item.is_some() && !is_stop(hr) {
            let before = failures.iter().position(|(_, p)| *p == item);
            match (before, hr.is_err()) {
                (Some(at), true) => failures[at].0 = hr,
                (Some(at), false) if there() => drop(failures.remove(at)),
                (None, true) => failures.push((hr, item)),
                (_, false) => {}
            }
        } else if hr.is_err() {
            failures.push((hr, item));
        }
    }

    /// See `before_removal`.
    pub(super) fn sources_go(&self) {
        #[cfg(test)]
        if let Some(f) = &self.before_removal {
            f();
        }
    }

    /// Every path this tracker tells something of, and the folders above it.
    pub(super) fn told(&self) -> HashSet<PathBuf> {
        let mut told = HashSet::new();
        let mut tell = |p: &Path| told.extend(p.ancestors().map(Path::to_path_buf));
        lock(&self.results).iter().for_each(|(p, _)| tell(p));
        lock(&self.left).iter().for_each(|(p, _)| tell(p));
        let failures = lock(&self.failures);
        (failures.iter().filter_map(|(_, p)| p.as_deref())).for_each(tell);
        told
    }

    /// Whether the item at `p` is no longer the one meant ([`Tracker::still`]): it is then noted
    /// in [`Tracker::changed`]. Without the question, never.
    pub(crate) fn no_longer(&self, p: &Path) -> bool {
        let Some(still) = &self.still else {
            return false;
        };
        let now = exact::symlink_metadata(p);
        let changed = match now {
            Ok(m) => !still(p, Some(&m)),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound || !still(p, None),
        };
        if changed {
            lock(&self.changed).push(p.to_path_buf());
        }
        changed
    }

    /// The tracker, with every file a "Replace" writes over sent to the Recycle Bin when the
    /// bin takes it (spec, decision 11), and its place there noted in [`Tracker::binned`].
    /// What the bin does not take is removed by the replace, as before.
    #[must_use]
    pub fn keeping_replaced_in_bin(mut self) -> Self {
        let (binned, quiet) = (self.binned.clone(), self.quiet);
        self.on_replaced = Some(Box::new(move |old| {
            let at = recycle_replaced(old, quiet);
            if exact::symlink_metadata(old).is_ok() {
                return match bin_out_of_reach(old) {
                    true => Kept::Refused,
                    false => Kept::No,
                };
            }
            if let Some(at) = at {
                lock(&binned).push((old.to_path_buf(), at));
            }
            Kept::Elsewhere
        }));
        self
    }

    /// Notes that the bin does not take `p`: its pass ends.
    #[cfg(test)]
    pub(crate) fn spares(&self, p: &Path) {
        lock(&self.unrecyclable).push(p.to_path_buf());
    }

    /// Holds this thread while the operation is paused and not cancelled.
    fn wait_if_paused(&self) {
        while self.paused.load(Ordering::Relaxed) && !self.cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    /// Whether the operation was cancelled.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// What became of `old`, about to be replaced ([`Tracker::on_replaced`]).
    pub(crate) fn replaced(&self, old: &Path) -> Kept {
        self.on_replaced.as_ref().map_or(Kept::No, |f| f(old))
    }

    /// Whether [`Tracker::replaced`] never keeps `old`, held by another program or not: no bin
    /// takes it.
    pub(crate) fn never_keeps(&self, old: &Path) -> bool {
        self.on_replaced.is_none() || super::fastrecycle::bin_refuses_any(&[old.to_path_buf()])
    }
}

fn fs_path(item: Ref<IShellItem>) -> Option<PathBuf> {
    item_path(item.as_ref()?)
}

fn item_path(it: &IShellItem) -> Option<PathBuf> {
    // SAFETY: `it` is a live shell item; the name the shell allocates is read, then freed
    // with CoTaskMemFree as the documentation asks.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellitem-getdisplayname
    unsafe {
        let p = it.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

#[implement(IFileOperationProgressSink)]
struct Sink {
    tracker: Arc<Tracker>,
    last: Mutex<(u32, u32)>,
    /// Raised at the engine's first sign of life (see `engine_guard::supervise`).
    life: Arc<Life>,
    /// Destinations that existed when the engine was about to copy or move onto them (a
    /// folder it merges into, a file it replaces): not results of this operation. The engine
    /// names them as what it made, and the undo would then send the folder, with all it held
    /// before, to the bin.
    there_before: Mutex<HashSet<String>>,
    /// For a quiet operation, what the engine made, by its place ([`path_key`]), and of what.
    made: Mutex<HashMap<String, PathBuf>>,
    /// Empty for the person's.
    asked: AsAsked,
}

/// The items of a quiet operation the shell names otherwise than they were asked for: its own name
/// ([`path_key`]) to theirs. It gives the long name of an item asked for by a short one (`RUNNER~1`),
/// and the case the disk has: what it then tells of the item is not known as the item's, and an agent
/// is told of it twice, or by a name it never gave.
#[derive(Default)]
struct AsAsked(HashMap<String, PathBuf>);

impl AsAsked {
    /// From each item's name for the shell, and as it was asked for.
    fn of(items: impl IntoIterator<Item = (PathBuf, PathBuf)>) -> Self {
        let other = items.into_iter().filter(|(shell, asked)| shell != asked);
        Self(other.map(|(s, asked)| (path_key(&s), asked)).collect())
    }

    /// `p`, an item or something in it, by the name asked for.
    fn name(&self, p: PathBuf) -> PathBuf {
        if self.0.is_empty() {
            return p;
        }
        let found = p.ancestors().find_map(|above| {
            let asked = self.0.get(&path_key(above))?;
            let inside = p.strip_prefix(above).ok()?;
            // (joining nothing would add a separator)
            Some(match inside.as_os_str().is_empty() {
                true => asked.clone(),
                false => asked.join(inside),
            })
        });
        found.unwrap_or(p)
    }
}

/// An item as it was once in place: its path, what Windows says of it, and its number.
pub type Landed = (PathBuf, std::fs::Metadata, Option<u128>);

/// A path as Windows compares it, for [`Sink::there_before`].
pub(super) fn path_key(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

impl Sink {
    /// Before a copy or move of `item` into `dest` (as `name`, or its own): notes the
    /// destination when it exists already. A quiet operation ends there ([`Sink::over`]).
    fn before(
        &self,
        item: Option<&IShellItem>,
        dest: Option<&IShellItem>,
        name: &PCWSTR,
    ) -> windows_core::Result<()> {
        let Some(dir) = dest.and_then(item_path) else {
            return Ok(());
        };
        // SAFETY: a non-null name the engine passes is NUL-terminated UTF-16 that lives for
        // the call.
        let given = (!name.is_null())
            .then(|| unsafe { name.to_string() }.ok())
            .flatten()
            .filter(|n| !n.is_empty());
        // (the engine passes an empty name for "its own")
        let name = match given {
            Some(n) => Some(n.into()),
            None => item
                .and_then(item_path)
                .and_then(|p| p.file_name().map(std::ffi::OsStr::to_os_string)),
        };
        let Some(name) = name else { return Ok(()) };
        let at = dir.join(name);
        if exact::symlink_metadata(&at).is_ok() {
            if self.tracker.quiet {
                let from = item.and_then(item_path);
                return self.over(from.map(|p| self.asked.name(p)), &at);
            }
            lock(&self.there_before).insert(path_key(&at));
        }
        Ok(())
    }

    /// For a quiet operation about to put `from` at `at`, where something is: the engine would
    /// replace it, or merge a folder in it, for each question is answered « yes ». It may do so with
    /// what it made itself of the same item (it tries one again after an error in it); else it is
    /// ended, and the item told. (In a staging folder nothing else is, but a second name that differs
    /// by its case only.)
    fn over(&self, from: Option<PathBuf>, at: &Path) -> windows_core::Result<()> {
        let made = lock(&self.made).get(&path_key(at)).cloned();
        if made.is_some() && made == from {
            return Ok(());
        }
        lock(&self.tracker.left).extend(from.map(|p| (p, Left::NotCopied)));
        Err(ERROR_CANCELLED.to_hresult().into())
    }

    fn check(&self) -> windows_core::Result<()> {
        self.life.signal();
        // "Pause": the shell's engine has no pause of its own, but it calls its sink on the
        // thread that does the work, before and after every item and for its progress, so
        // waiting here holds it.
        self.tracker.wait_if_paused();
        if self.tracker.cancelled() {
            Err(E_ABORT.into())
        } else {
            Ok(())
        }
    }

    /// A copy, or an item moved, is `there`.
    fn arrives(&self, hr: HRESULT, there: &Ref<IShellItem>) {
        if hr.is_ok()
            && let Some(at) = there.as_ref().and_then(item_path)
        {
            self.tracker.lands(&at);
        }
    }

    fn record(&self, hr: HRESULT, src: Ref<IShellItem>, created: Ref<IShellItem>) {
        let src = fs_path(src).map(|p| self.asked.name(p));
        let created = fs_path(created);
        self.tracker.tried(hr, src.clone(), created.as_deref());
        if hr.is_err() {
            return;
        }
        if let (Some(a), Some(b)) = (src, created) {
            if lock(&self.there_before).contains(&path_key(&b)) {
                return;
            }
            if self.tracker.quiet && lock(&self.made).insert(path_key(&b), a.clone()).is_some() {
                // (told the first time)
                return;
            }
            lock(&self.tracker.results).push((a, b));
        }
    }

    fn item(&self, item: Ref<IShellItem>) {
        let Some(it) = item.as_ref() else { return };
        // SAFETY: `it` is a live shell item; the name is read, then freed with CoTaskMemFree.
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellitem-getdisplayname
        let name = unsafe {
            it.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|name| {
                let s = name.to_string().unwrap_or_default();
                CoTaskMemFree(Some(name.0 as *const _));
                s
            })
        };
        if let Some(s) = name {
            let (t, d) = *lock(&self.last);
            (self.tracker.on_progress)(t, d, Some(s));
        }
    }
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> windows_core::Result<()> {
        self.life.signal();
        Ok(())
    }
    fn FinishOperations(&self, _hr: HRESULT) -> windows_core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(
        &self,
        _f: u32,
        item: Ref<IShellItem>,
        _n: &PCWSTR,
    ) -> windows_core::Result<()> {
        self.item(item);
        self.check()
    }
    fn PostRenameItem(
        &self,
        _f: u32,
        i: Ref<IShellItem>,
        _n: &PCWSTR,
        hr: HRESULT,
        _c: Ref<IShellItem>,
    ) -> windows_core::Result<()> {
        if hr.is_err() {
            lock(&self.tracker.failures).push((hr, fs_path(i)));
        }
        self.check()
    }
    fn PreMoveItem(
        &self,
        _f: u32,
        item: Ref<IShellItem>,
        d: Ref<IShellItem>,
        n: &PCWSTR,
    ) -> windows_core::Result<()> {
        self.before(item.as_ref(), d.as_ref(), n)?;
        self.item(item);
        self.check()
    }
    fn PostMoveItem(
        &self,
        _f: u32,
        i: Ref<IShellItem>,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
        hr: HRESULT,
        c: Ref<IShellItem>,
    ) -> windows_core::Result<()> {
        self.arrives(hr, &c);
        self.record(hr, i, c);
        self.check()
    }
    fn PreCopyItem(
        &self,
        _f: u32,
        item: Ref<IShellItem>,
        d: Ref<IShellItem>,
        n: &PCWSTR,
    ) -> windows_core::Result<()> {
        self.before(item.as_ref(), d.as_ref(), n)?;
        self.item(item);
        self.check()
    }
    fn PostCopyItem(
        &self,
        _f: u32,
        i: Ref<IShellItem>,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
        hr: HRESULT,
        c: Ref<IShellItem>,
    ) -> windows_core::Result<()> {
        self.arrives(hr, &c);
        self.record(hr, i, c);
        self.check()
    }
    fn PreDeleteItem(&self, f: u32, item: Ref<IShellItem>) -> windows_core::Result<()> {
        // An item the bin will not take is not deleted for good here: it is noted and the
        // pass ends (`recycle_sparing`). Ends: the whole operation is CANCELLED, and so is
        // every item after it. A plain failure (E_FAIL) let the engine go on and try the same
        // item again, announced as recycled the second time, and delete it for good
        // (measured, rustyfiles issue 3806).
        let sparing = self.tracker.spare_unrecyclable.load(Ordering::Relaxed);
        if sparing && (f & WILL_BE_RECYCLED == 0 || !lock(&self.tracker.unrecyclable).is_empty()) {
            if f & WILL_BE_RECYCLED == 0
                && let Some(p) = item.as_ref().and_then(item_path)
            {
                lock(&self.tracker.unrecyclable).push(p);
            }
            return Err(ERROR_CANCELLED.to_hresult().into());
        }
        self.item(item);
        self.check()
    }
    fn PostDeleteItem(
        &self,
        _f: u32,
        i: Ref<IShellItem>,
        hr: HRESULT,
        c: Ref<IShellItem>,
    ) -> windows_core::Result<()> {
        // (a pass ended on purpose reports its items as failed: that is not a failure)
        if hr.is_err()
            && self.tracker.spare_unrecyclable.load(Ordering::Relaxed)
            && !lock(&self.tracker.unrecyclable).is_empty()
        {
            return self.check();
        }
        self.record(hr, i, c);
        self.check()
    }
    fn PreNewItem(&self, _f: u32, _d: Ref<IShellItem>, _n: &PCWSTR) -> windows_core::Result<()> {
        self.check()
    }
    fn PostNewItem(
        &self,
        _f: u32,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
        _t: &PCWSTR,
        _a: u32,
        _hr: HRESULT,
        _c: Ref<IShellItem>,
    ) -> windows_core::Result<()> {
        self.check()
    }
    fn UpdateProgress(&self, total: u32, done: u32) -> windows_core::Result<()> {
        *lock(&self.last) = (total, done);
        (self.tracker.on_progress)(total, done, None);
        self.check()
    }
    fn ResetTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
}

/// A poisoned lock still holds its data: a panicking callback must not stop the rest.
pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Performs the operation with the progress sink attached. `Ok(true)` when everything
/// completed, `Ok(false)` when the user cancelled part of it.
fn perform_tracked(
    op: &IFileOperation,
    tracker: Arc<Tracker>,
    life: Arc<Life>,
    asked: AsAsked,
) -> anyhow::Result<bool> {
    let sink: IFileOperationProgressSink = Sink {
        tracker: tracker.clone(),
        last: Mutex::new((0, 0)),
        life,
        there_before: Mutex::default(),
        made: Mutex::default(),
        asked,
    }
    .into();
    // SAFETY: `op` and `sink` are live objects of this apartment; the sink is unadvised
    // with its cookie before both are released.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-advise
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-performoperations
    let cookie = unsafe { op.Advise(&sink)? };
    let r = (|| -> anyhow::Result<bool> {
        unsafe {
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        }
    })();
    // SAFETY: as above, with the cookie `Advise` gave.
    unsafe {
        let _ = op.Unadvise(cookie);
    }
    if tracker.cancelled() {
        return Ok(false);
    }
    r
}

/// A folder was asked to go into itself or into one of its own subfolders. Refused before
/// anything is touched (rustyfiles issue 3283: an endless copy loop).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntoOwnFolder {
    /// The source folder.
    pub folder: PathBuf,
}

impl std::fmt::Display for IntoOwnFolder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "The destination folder is a subfolder of the source folder ({}). Nothing was changed.",
            self.folder.display()
        )
    }
}

impl std::error::Error for IntoOwnFolder {}

/// `p` as Windows reads it, for comparing: no `\\?\` or `\\?\UNC\` prefix, one kind of
/// separator, no trailing separator, lower case.
pub(crate) fn plain_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    let s = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
    };
    s.trim_end_matches('\\').to_lowercase()
}

/// `inner` is `outer` or lies inside it, by name alone (no disk): the prefix has to end at a
/// separator, so `C:\ab` is not in `C:\a`.
pub fn name_inside(inner: &Path, outer: &Path) -> bool {
    let (i, o) = (plain_key(inner), plain_key(outer));
    i == o
        || i.strip_prefix(&o)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// `p` with every link, junction, `subst` drive, 8.3 name, `..` and case settled by the
/// disk: the real path of the longest part that exists, with the rest (a folder not made
/// yet) put behind it.
fn resolved(p: &Path) -> PathBuf {
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = p.to_path_buf();
    loop {
        if let Ok(real) = exact::canonicalize(&cur) {
            return tail.iter().rev().fold(real, |acc, n| acc.join(n));
        }
        match (
            cur.file_name().map(|n| n.to_os_string()),
            cur.parent().map(Path::to_path_buf),
        ) {
            (Some(n), Some(d)) if !d.as_os_str().is_empty() => {
                tail.push(n);
                cur = d;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Where the item `p` is, by the file system: the folders above it with every link, `subst` drive
/// and short name settled, and its own long name. A link given is itself: it is not followed.
/// `None` when it cannot be opened, or its file system does not say.
pub fn real_path(p: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW,
    };
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let f = std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(7)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(exact::exact(p))
        .ok()?;
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: the handle is open and outlives the call; the slice tells it how much it may
        // write. Flags 0: the normalized name, with the drive's letter.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew
        let n = unsafe {
            GetFinalPathNameByHandleW(
                HANDLE(f.as_raw_handle()),
                &mut buf,
                GETFINALPATHNAMEBYHANDLE_FLAGS(0),
            )
        } as usize;
        if n == 0 {
            return None;
        }
        if n < buf.len() {
            return Some(OsString::from_wide(&buf[..n]).into());
        }
        buf.resize(n + 1, 0);
    }
}

/// Whether `dest_dir` is `src` or inside it, by its name as given and by the real folders
/// both name.
pub fn lands_inside(dest_dir: &Path, src: &Path) -> bool {
    if name_inside(dest_dir, src) {
        return true;
    }
    // a link or junction at the destination (or `subst`, a mapped drive against its share, an 8.3 name) leading back into the source
    match exact::symlink_metadata(src) {
        Ok(m) if m.is_dir() && !super::fastcopy::is_reparse(&m) => {
            name_inside(&resolved(dest_dir), &resolved(src))
        }
        _ => false,
    }
}

/// The refusal for a copy or move of folders into themselves, before the first byte of
/// either engine.
///
/// # Errors
///
/// [`IntoOwnFolder`] for the first source folder that `dest_dir` is in.
pub fn refuse_into_own_folder(sources: &[PathBuf], dest_dir: &Path) -> anyhow::Result<()> {
    for s in sources {
        let is_dir = exact::symlink_metadata(s)
            .map(|m| m.is_dir())
            .unwrap_or(false);
        if is_dir && lands_inside(dest_dir, s) {
            return Err(IntoOwnFolder { folder: s.clone() }.into());
        }
    }
    Ok(())
}

/// A copy or a move by the shell's engine, with progress in Hold (no shell progress window).
/// Its conflict and elevation windows are Windows' own, owned by Hold's window.
///
/// # Errors
///
/// [`IntoOwnFolder`], [`NoShellEngine`] with no shell window running, or what the engine
/// said.
pub fn transfer_tracked(
    kind: Transfer,
    sources: &[PathBuf],
    dest_dir: &Path,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    transfer_named(kind, sources, &[], dest_dir, tracker)
}

/// [`transfer_tracked`] of single files, each (source, place): the places are in `dest_dir`, and
/// one whose name is not its source's gets that name.
pub(crate) fn transfer_to_places(
    kind: Transfer,
    files: &[(PathBuf, PathBuf)],
    dest_dir: &Path,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    let sources: Vec<PathBuf> = files.iter().map(|(src, _)| src.clone()).collect();
    let names: Vec<Option<OsString>> = (files.iter())
        .map(|(src, to)| {
            let new = to.file_name().filter(|n| Some(*n) != src.file_name());
            new.map(OsStr::to_os_string)
        })
        .collect();
    transfer_named(kind, &sources, &names, dest_dir, tracker)
}

/// `names`: the new name of each source, if it gets one (none given: they all keep theirs).
fn transfer_named(
    kind: Transfer,
    sources: &[PathBuf],
    names: &[Option<OsString>],
    dest_dir: &Path,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    refuse_into_own_folder(sources, dest_dir)?;
    let same_dir = sources.iter().all(|s| s.parent() == Some(dest_dir));
    if kind == Transfer::Move && same_dir {
        return Ok(true);
    }
    let mut flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0 | FOFX_ADDUNDORECORD.0 | FOF_SILENT.0;
    if tracker.quiet {
        return super::staging::transfer_quietly(kind, (sources, names), dest_dir, flags, &tracker);
    }
    if same_dir {
        flags |= FOF_RENAMEONCOLLISION.0;
    }
    transfer_through_engine(kind, (sources, names), dest_dir, flags, tracker)
}

/// The answer of the shell's engine for a quiet operation: when it stopped before the end, those of
/// `items` nothing was told of were not done.
pub(super) fn told_apart(
    done: anyhow::Result<bool>,
    items: &[PathBuf],
    tracker: &Tracker,
) -> anyhow::Result<bool> {
    lock(&tracker.failures).retain(|(hr, _)| !is_stop(*hr));
    // (a pass its sink ended is an error of the engine, « cancelled by the user »)
    let done = done.or_else(|e| match e.downcast_ref::<windows_core::Error>() {
        Some(stopped) if is_stop(stopped.code()) => Ok(false),
        _ => Err(e),
    });
    if done? || tracker.cancelled() {
        return Ok(!tracker.cancelled());
    }
    let told = tracker.told();
    let silent = items.iter().filter(|p| !told.contains(*p));
    lock(&tracker.left).extend(silent.map(|p| (p.clone(), Left::NotDone)));
    Ok(true)
}

/// Makes a staging folder, whose path `named` gives from a number: one of this process's own, never
/// one that is there (a killed Hold leaves its own, and Windows gives its number again).
///
/// # Errors
///
/// What the disk says, but for a name that is taken.
pub fn new_staging(named: &dyn Fn(u32) -> PathBuf) -> std::io::Result<PathBuf> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    // (more than anyone's kills leave; and a disk that says so of any name does not hold it here)
    const TRIES: u32 = 10_000;
    let mut tries = 0;
    loop {
        let at = named(NEXT.fetch_add(1, Ordering::Relaxed));
        tries += 1;
        match exact::create_dir(&at) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < TRIES => {}
            made => return made.map(|()| at),
        }
    }
}

/// Gives the items that `landed` as `copy`, or in it, in a staging folder their place now that it is
/// `at`. The shell's engine may spell what is above the staging folder otherwise (`RUNNER~1`, or
/// another case); that folder's own name is Hold's. What was seen of each stands, but for the number
/// of the item renamed: some file systems give it by its place.
pub fn unstage(landed: &mut [Landed], copy: &Path, at: &Path) {
    let above = copy.components().count();
    let key = |p: &Path| {
        let own: PathBuf = p
            .components()
            .skip(above.saturating_sub(2))
            .take(2)
            .collect();
        path_key(&own)
    };
    let own = key(copy);
    let number = super::fastcopy::file_number(at);
    for (p, _, id) in landed {
        if key(p) != own {
            continue;
        }
        let inside: PathBuf = p.components().skip(above).collect();
        *p = match inside.as_os_str().is_empty() {
            true => {
                *id = number;
                at.to_path_buf()
            }
            false => at.join(inside),
        };
    }
}

/// Whether `hr` is the end of a pass, and no refusal of the item it is given for.
fn is_stop(hr: HRESULT) -> bool {
    const USER_CANCELLED: HRESULT = HRESULT(0x8027_0000_u32 as i32);
    [ERROR_CANCELLED.to_hresult(), E_ABORT, USER_CANCELLED].contains(&hr)
}

/// Windows' code for `e`.
pub(crate) fn hresult(e: &std::io::Error) -> HRESULT {
    e.raw_os_error()
        .map_or(E_FAIL, |code| HRESULT::from_win32(code.cast_unsigned()))
}

// ---------------------------------------------------------------------------------------------
// Delete: to the Recycle Bin (Hold's rename first, the engine for the rest) or for good
// (Hold's parallel delete first, the engine for the rest).
// ---------------------------------------------------------------------------------------------

/// The flags of a delete to the Recycle Bin. The confirmation is answered here: Hold asks its
/// own question before a delete, so the one Explorer asks when its recycle confirmation is on
/// must not come as well (rustyfiles issue 2875).
///
/// That answer is "yes" to EVERY question, also to the one Windows asks when an item cannot
/// go to the bin and would be deleted for good: such an item is therefore stopped before the
/// engine touches it ([`recycle_sparing`], rustyfiles issue 3806).
fn recycle_flags() -> u32 {
    FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0 | FOFX_ADDUNDORECORD.0 | FOF_NOCONFIRMATION.0
}

/// Flags of the recycle a "Replace" makes on the way: it shows no window at all. A file in use is
/// for the copy to say, with the others that failed, not for a "File In Use" window whose answer
/// would change nothing.
fn replaced_flags() -> u32 {
    recycle_flags() | FOF_SILENT.0 | FOF_NOERRORUI.0
}

/// The engine's word, in what it tells its sink before a delete, that the item goes to the
/// Recycle Bin (`TSF_DELETE_RECYCLE_IF_POSSIBLE`). Without it the item is about to be
/// deleted for good.
const WILL_BE_RECYCLED: u32 = 0x80;

/// What one pass of the engine over some items came to.
enum Pass {
    /// It ran: whether everything was done.
    Done(bool),
    /// It was ended before its first item, because the engine was about to delete for good.
    Refused,
}

/// One try of the engine over some items.
type PassFn<'a> = dyn FnMut(&[PathBuf]) -> anyhow::Result<Pass> + 'a;

/// Sends to the Recycle Bin everything of `paths` that the bin takes, and collects what it
/// does not take in `spared`, deleting nothing for good. `pass` is one try of the engine
/// over some items.
///
/// WHY the halving (measured in rustyfiles): the engine decides "for good" for a whole pass,
/// not per item. With one file on a network path among three, the FIRST item was announced
/// as "not recycled" although it is recycled when asked for alone. So a refused pass says
/// only that something in it does not fit. The items on a drive without a bin (`no_bin`)
/// are known and set aside first; what is left is tried in halves, and a single item that is
/// refused is one the bin does not take (too large). Pure but for `pass` and `there`.
fn recycle_what_fits(
    paths: &[PathBuf],
    pass: &mut PassFn<'_>,
    no_bin: &dyn Fn(&Path) -> bool,
    there: &dyn Fn(&Path) -> bool,
    spared: &mut Vec<PathBuf>,
) -> anyhow::Result<bool> {
    fn halves(
        items: Vec<PathBuf>,
        refused: bool,
        pass: &mut PassFn<'_>,
        there: &dyn Fn(&Path) -> bool,
        spared: &mut Vec<PathBuf>,
    ) -> anyhow::Result<bool> {
        if items.is_empty() {
            return Ok(true);
        }
        if !refused {
            match pass(&items)? {
                Pass::Done(ok) => return Ok(ok),
                Pass::Refused => {}
            }
        }
        // (a refused pass has touched nothing as measured; should an engine have done part of
        // it, that part is not asked for again)
        let mut still: Vec<PathBuf> = items.into_iter().filter(|p| there(p)).collect();
        if still.len() <= 1 {
            spared.extend(still);
            return Ok(true);
        }
        let second = still.split_off(still.len() / 2);
        // (a half that was cancelled or stopped ends the work: the rest is not started)
        Ok(halves(still, false, pass, there, spared)?
            && halves(second, false, pass, there, spared)?)
    }
    match pass(paths)? {
        Pass::Done(ok) => return Ok(ok),
        Pass::Refused => {}
    }
    let (without, rest): (Vec<PathBuf>, Vec<PathBuf>) = paths
        .iter()
        .filter(|p| there(p))
        .cloned()
        .partition(|p| no_bin(p));
    // (nothing was set aside: the same items would only be refused again)
    let refused = without.is_empty();
    spared.extend(without);
    halves(rest, refused, pass, there, spared)
}

/// The engine's delete to the Recycle Bin that never deletes for good: what the bin takes is
/// recycled (`run(items, false)`), what it does not take is given back, untouched. An item
/// larger than its drive's bin takes is set aside BEFORE the engine sees anything: the
/// engine's word before each item is not to be trusted for that case (rustyfiles issue 3806,
/// a 93.8 GB file deleted for good with the small one before it).
fn recycle_sparing(
    paths: &[PathBuf],
    tracker: &Arc<Tracker>,
    run: &dyn Fn(&[PathBuf], bool) -> anyhow::Result<bool>,
) -> (anyhow::Result<bool>, Vec<PathBuf>) {
    let (mut spared, fits): (Vec<PathBuf>, Vec<PathBuf>) =
        paths.iter().cloned().partition(|p| too_large_for_bin(p));
    tracker.spare_unrecyclable.store(true, Ordering::Relaxed);
    let result = recycle_what_fits(
        &fits,
        &mut |items: &[PathBuf]| {
            lock(&tracker.unrecyclable).clear();
            let r = run(items, false);
            if std::mem::take(&mut *lock(&tracker.unrecyclable)).is_empty() {
                r.map(Pass::Done)
            } else {
                Ok(Pass::Refused)
            }
        },
        &|p: &Path| {
            !super::fastrecycle::on_fixed_drive(p) || super::fastrecycle::bin_settings(p).disabled
        },
        &|p: &Path| exact::symlink_metadata(p).is_ok(),
        &mut spared,
    );
    tracker.spare_unrecyclable.store(false, Ordering::Relaxed);
    (result, spared)
}

/// Whether `p` is on a fixed drive whose Recycle Bin is on but would not take an item of its
/// size. A drive without a bin is not this: [`recycle_what_fits`] sets those aside.
fn too_large_for_bin(p: &Path) -> bool {
    use super::fastrecycle::{bin_accepts, bin_settings, on_fixed_drive, size_of_parallel};
    if !on_fixed_drive(p) {
        return false;
    }
    let settings = bin_settings(p);
    !settings.disabled && !bin_accepts(settings, size_of_parallel(p).0)
}

/// One pass of the shell engine's delete over `paths`. One that is gone is told and does not stop the
/// others ([`item_or_gone`]); from a deletion for good, it is what was asked.
fn engine_delete(
    op_kind: Op,
    paths: &[PathBuf],
    flags: u32,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    let paths = paths.to_vec();
    engine(op_kind, move |life| {
        let _no_box = NoErrorBox::when(tracker.quiet);
        let op = new_op(flags, tracker.quiet)?;
        let mut asked = Vec::new();
        let mut given = false;
        for p in &paths {
            if op_kind == Op::PermanentDelete && is_gone(p) {
                continue;
            }
            let it = item_or_gone(p, &tracker)?;
            life.beat();
            let Some(it) = it else { continue };
            given = true;
            if tracker.quiet {
                asked.extend(item_path(&it).map(|shell| (shell, p.clone())));
            }
            // SAFETY: `op` and the item are live shell objects of this apartment; no sink of
            // the item's own.
            // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-deleteitem
            unsafe { op.DeleteItem(&it, None)? };
            life.beat();
        }
        // (the engine asked for nothing says it is an error. It stays one when nothing was asked: every
        // item was too large for the bin, and stays where it is)
        if !given && !paths.is_empty() {
            return Ok(!tracker.cancelled());
        }
        perform_tracked(&op, tracker, life, AsAsked::of(asked))
    })
}

/// The shell engine's part of a delete: what Hold's own way left. To the Recycle Bin, what
/// the bin does not take is asked about by Windows' own "delete permanently?" (as File
/// Explorer does; "No" leaves it), never deleted for good on Hold's "yes". With no shell
/// window: a [`PartlyDone`] when Hold's way did something already, else [`NoShellEngine`]. A quiet
/// operation has no such question: [`recycle_left_quietly`].
pub(crate) fn delete_through_engine(
    paths: &[PathBuf],
    permanent: bool,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    let op_kind = if permanent {
        Op::PermanentDelete
    } else {
        Op::RecycleDelete
    };
    // (the engine would delete the item beside it; a folder that goes to the bin is only renamed)
    let Some(paths) = for_the_shell(paths, permanent, &tracker) else {
        return Ok(false);
    };
    if paths.is_empty() {
        return Ok(!tracker.cancelled());
    }
    let paths = paths.as_slice();
    if tracker.quiet {
        // (Hold's own way has said why: `delete_permanent`)
        anyhow::ensure!(!permanent, "a quiet delete never calls the shell");
        let run =
            |items: &[PathBuf]| engine_delete(op_kind, items, recycle_flags(), tracker.clone());
        let known = |all: &[PathBuf]| not_for_bin(all, &|| tracker.cancelled());
        return recycle_left_quietly(paths, &tracker, &known, &run);
    }
    if guard::plan(op_kind, guard::shell_present()) != Plan::Shell {
        // (for good, Hold's own delete has run before; to the bin, its renames may have)
        let did_some = permanent || !lock(&tracker.results).is_empty();
        return Err(if did_some {
            PartlyDone {
                op: op_kind,
                left: Some(paths.len()),
            }
            .into()
        } else {
            NoShellEngine { op: op_kind }.into()
        });
    }
    if permanent {
        let flags = FOF_NOCONFIRMATION.0 | FOF_SILENT.0;
        return engine_delete(op_kind, paths, flags, tracker);
    }
    let flags = recycle_flags() | FOF_SILENT.0;
    let t = tracker.clone();
    let run = move |items: &[PathBuf], ask: bool| {
        let flags = if ask {
            flags & !FOF_NOCONFIRMATION.0
        } else {
            flags
        };
        engine_delete(op_kind, items, flags, t.clone())
    };
    let (result, spared) = recycle_sparing(paths, &tracker, &run);
    if spared.is_empty() || tracker.cancelled() || !matches!(result, Ok(true)) {
        return result;
    }
    // (what Windows asks about would go for good: it goes through a folder)
    match for_the_shell(&spared, true, &tracker) {
        Some(spared) if !spared.is_empty() => run(&spared, true),
        _ => Ok(!tracker.cancelled()),
    }
}

/// The engine's part of a quiet recycle: what the bin does not take stays where it is
/// ([`Left::Bin`]), as does all of it without a shell. What is `known` not to go in the bin is
/// never given to the engine, whose « yes » to every question would delete it for good; `run` is a
/// pass of the engine, which stops at any other the bin does not take ([`recycle_sparing`]).
pub(crate) fn recycle_left_quietly(
    paths: &[PathBuf],
    tracker: &Arc<Tracker>,
    known: &dyn Fn(&[PathBuf]) -> Refused,
    run: &dyn Fn(&[PathBuf]) -> anyhow::Result<bool>,
) -> anyhow::Result<bool> {
    let leave = |items: Vec<PathBuf>, why: Left| {
        lock(&tracker.left).extend(items.into_iter().map(|p| (p, why)));
    };
    let without = |all: &[PathBuf], some: &[PathBuf]| -> Vec<PathBuf> {
        let some: HashSet<&PathBuf> = some.iter().collect();
        (all.iter().filter(|p| !some.contains(p)).cloned()).collect()
    };
    let refused = known(paths);
    let known: Vec<PathBuf> = refused.iter().map(|(p, _)| p.clone()).collect();
    let goes = without(paths, &known);
    lock(&tracker.left).extend(refused.iter().map(|(p, why)| (p.clone(), Left::Bin(*why))));
    if tracker.cancelled() {
        return Ok(false);
    }
    if !guard::shell_present() {
        leave(goes, Left::NoShell);
        return Ok(true);
    }
    if goes.is_empty() {
        return Ok(true);
    }
    let (done, spared) = recycle_sparing(&goes, tracker, &|items, _| run(items));
    let goes = without(&goes, &spared);
    leave(spared, Left::Bin(NotForBin::Never));
    told_apart(done, &goes, tracker)
}

/// Deletes `paths` to the Recycle Bin (`permanent = false`) or for good, with progress in
/// Hold (no shell progress window). Hold asks its own question first, so Windows' "Are you
/// sure?" is answered here. To the bin: one rename per item on a fixed NTFS drive
/// (`fastrecycle`), the shell's engine for the rest; for good: Hold's parallel delete
/// (`fastdelete`), the engine for what it cannot remove. Every item done is in
/// `tracker.results` as (item, its place in the bin) for a delete to the bin; those left
/// because they changed are in `tracker.changed`, and are no failure.
///
/// # Errors
///
/// What the engine said; [`NoShellEngine`] or [`PartlyDone`] with no shell window.
pub fn delete_tracked(
    paths: &[PathBuf],
    permanent: bool,
    tracker: Arc<Tracker>,
) -> anyhow::Result<bool> {
    if permanent {
        let threads = super::fastdelete::threads_for(paths);
        return super::fastdelete::delete_permanent(paths, tracker, threads);
    }
    let mut paths = paths.to_vec();
    if tracker.quiet {
        // (what the bin holds may have grown since the request; and looked at once more before the
        // shell's engine has anything: `delete_through_engine`)
        let refused = not_for_bin(&paths, &|| tracker.cancelled());
        if tracker.cancelled() {
            return Ok(false);
        }
        let stays: HashSet<&PathBuf> = refused.iter().map(|(p, _)| p).collect();
        paths.retain(|p| !stays.contains(p));
        lock(&tracker.left).extend(refused.iter().map(|(p, why)| (p.clone(), Left::Bin(*why))));
    }
    let mut rest = Vec::new();
    // (that way is for one drive at a time: a quiet operation asks it for each, and the shell for less)
    for some in super::fastrecycle::by_drive(&paths, tracker.quiet) {
        rest.extend(super::fastrecycle::recycle(&some, &tracker));
    }
    if tracker.cancelled() {
        return Ok(false);
    }
    // (looked at again: the engine takes what is there)
    rest.retain(|p| !tracker.no_longer(p));
    if rest.is_empty() {
        return Ok(true);
    }
    delete_through_engine(&rest, false, tracker)
}

/// [`delete_tracked`] with nobody listening.
///
/// # Errors
///
/// As [`delete_tracked`].
pub fn delete(paths: &[PathBuf], permanent: bool) -> anyhow::Result<bool> {
    delete_tracked(paths, permanent, quiet_tracker())
}

/// Sends `old`, a file a "Replace" is about to write over, to the Recycle Bin, never for
/// good: its place in the bin, or `None` when the bin does not take it (no bin on that
/// drive, switched off, too small, no shell for the engine's part) or the place is not known.
/// `quiet`: for an agent's operation, by the person's answer.
pub fn recycle_replaced(old: &Path, quiet: bool) -> Option<PathBuf> {
    let paths = [old.to_path_buf()];
    if super::fastrecycle::bin_refuses_any(&paths) {
        return None;
    }
    let t = quiet_tracker();
    let rest = super::fastrecycle::recycle(&paths, &t);
    if !rest.is_empty() {
        if guard::plan(Op::RecycleDelete, guard::shell_present()) != Plan::Shell {
            return None;
        }
        let flags = flags_of(replaced_flags(), quiet);
        let t2 = t.clone();
        let run = move |items: &[PathBuf], _ask: bool| {
            engine_delete(Op::RecycleDelete, items, flags, t2.clone())
        };
        // (what the bin does not take is spared: the replace then removes it)
        let (result, _spared) = recycle_sparing(&rest, &t, &run);
        if let Err(e) = result {
            // (never the name: a copy's, or a file's of an archive)
            trace!("replace: not recycled ({e})");
            return None;
        }
    }
    lock(&t.results)
        .iter()
        .find(|(o, _)| o == old)
        .map(|(_, at)| at.clone())
}

/// Puts on `new`, the file about to take the place of one whose attributes are `old`, that one's
/// Hidden and System attributes: Explorer shows it as it showed the old one.
///
/// # Errors
///
/// Windows' refusal to read or to change `new`'s attributes.
pub fn keep_hidden_system(old: u32, new: &Path) -> std::io::Result<()> {
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_SYSTEM,
        FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, SetFileAttributesW,
    };
    let kept = old & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0);
    if kept == 0 {
        return Ok(());
    }
    let w = wide(new);
    // SAFETY: `w` is NUL-terminated and outlives both calls.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfileattributesw
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileattributesw
    unsafe {
        let now = GetFileAttributesW(PCWSTR(w.as_ptr()));
        if now == u32::MAX {
            return Err(std::io::Error::last_os_error());
        }
        // (« normal » is only ever alone)
        let attributes = (now & !FILE_ATTRIBUTE_NORMAL.0) | kept;
        SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attributes))
            .map_err(std::io::Error::from)
    }
}

// ---------------------------------------------------------------------------------------------
// Rename and new items.
// ---------------------------------------------------------------------------------------------

/// Renames `path` to `new_name` in the same folder, never over another item; a change of case
/// alone renames. A plain file call first (no shell, under the 100 ms the spec gives the
/// rename); when Windows refuses it for want of rights and a shell window exists, the
/// shell's engine, whose window asks for administrator rights as Explorer's does.
/// `Ok(false)` when that window was declined.
///
/// # Errors
///
/// Windows' refusal (a taken name, a name it does not take, an item in use…), as an
/// [`std::io::Error`] whose text is Windows' own.
pub fn rename(path: &Path, new_name: &str) -> anyhow::Result<bool> {
    match rename_quietly(path, new_name) {
        Ok(()) => Ok(true),
        Err(e)
            if e.kind() == std::io::ErrorKind::PermissionDenied
                && guard::plan(Op::Rename, guard::shell_present()) == Plan::Shell =>
        {
            trace!(
                "rename: {} refused ({e}), through the shell",
                path.display()
            );
            let (path, new_name) = (path.to_path_buf(), new_name.to_string());
            engine(Op::Rename, move |life| {
                let op = new_op(FOF_SILENT.0, false)?;
                let w = wide(&new_name);
                // SAFETY: `op` and the item are live shell objects of this apartment; `w` is
                // NUL-terminated and outlives the call.
                // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-renameitem
                unsafe { op.RenameItem(&item(&path)?, PCWSTR(w.as_ptr()), None)? };
                perform_tracked(&op, quiet_tracker(), life, AsAsked::default())
            })
        }
        Err(e) => Err(e.into()),
    }
}

/// [`rename`] without the shell: what Windows refuses is the error.
///
/// # Errors
///
/// As [`rename`], and Windows' refusal for want of rights.
pub fn rename_quietly(path: &Path, new_name: &str) -> std::io::Result<()> {
    let to = path.with_file_name(new_name);
    refuse_misread_name(&to, new_name)?;
    rename_no_replace(path, &to)
}

/// Whether Windows reads the full path `p` as a device instead of the file of that name:
/// `C:\x\nul` means `\\.\nul` (on Windows 10 also `con`, `aux`, `com1`…, with or without
/// an extension). Asked of Windows itself, as the names differ between its versions. Reads
/// no disk.
pub fn device_named(p: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::GetFullPathNameW;
    let w = wide(p);
    let (dev, verbatim): (Vec<u16>, Vec<u16>) = (
        r"\\.\".encode_utf16().collect(),
        r"\\?\".encode_utf16().collect(),
    );
    if !p.is_absolute() || w.starts_with(&dev) || w.starts_with(&verbatim) {
        return false;
    }
    // a device's name is short (`\\.\CONIN$`): a longer answer is not one
    let mut full = [0u16; 16];
    // SAFETY: `w` is a NUL-terminated path; `full` is a writable buffer whose length the
    // slice gives; the file part is not asked for.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfullpathnamew
    let n = unsafe { GetFullPathNameW(PCWSTR(w.as_ptr()), Some(&mut full), None) } as usize;
    n > 0 && n < full.len() && full.starts_with(&dev)
}

/// Windows' own refusal of a name it would read as another (`ERROR_INVALID_NAME`, with its
/// text): one that ends with a dot or a space (Windows drops them, so `a.` would make `a`,
/// or through a `\\?\` path an item Explorer cannot open), or a device's (`CON` on
/// Windows 10); or one with a character Windows forbids (`a:b` would write a stream of `a`).
/// Hold's own rules (hold-core) say it to the person before.
///
/// `name` is the name as given, `p` the path it makes: the name is read on its own, as a
/// path reads `a:b` as a drive's.
fn refuse_misread_name(p: &Path, name: &str) -> std::io::Result<()> {
    const ERROR_INVALID_NAME: i32 = 123;
    let misread = name.is_empty()
        || name.ends_with('.')
        || name.ends_with(' ')
        || name
            .chars()
            .any(|c| c < ' ' || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/'))
        || device_named(p);
    if misread {
        return Err(std::io::Error::from_raw_os_error(ERROR_INVALID_NAME));
    }
    Ok(())
}

/// A plain rename that fails instead of replacing an existing target (`std::fs::rename`
/// replaces on Windows). Long paths work.
///
/// # Errors
///
/// Windows' refusal, `AlreadyExists` for a taken name.
pub fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    let (a, b) = (crate::wide::long_path(from), crate::wide::long_path(to));
    // SAFETY: both are NUL-terminated paths read during the call; no flags: never over an
    // existing item, and on one volume only.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) }
        .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

/// What [`new_folder`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFolder {
    /// The folder asked for (`c` of `a\b\c`).
    pub path: PathBuf,
    /// The highest folder that did not exist before (`a`, or `b` when `a` was there): the
    /// one the undo sends to the Recycle Bin.
    pub made: PathBuf,
}

/// Makes the folder `name` in `dir`; a name with `\` makes its subfolders at once
/// (`a\b\c`, as Total Commander), those that exist already are used. A folder only
/// administrators may write to goes through the shell's engine, whose window asks for the
/// rights.
///
/// # Errors
///
/// `AlreadyExists` when the last folder is there already (never another name: Hold's window
/// says so before), or Windows' refusal (a name it does not take).
pub fn new_folder(dir: &Path, name: &str) -> anyhow::Result<NewFolder> {
    make_folder(dir, name, false)
}

fn make_folder(dir: &Path, name: &str, quiet: bool) -> anyhow::Result<NewFolder> {
    let parts: Vec<&str> = name.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    anyhow::ensure!(!parts.is_empty(), "no folder name");
    let mut cur = dir.to_path_buf();
    let mut made = None;
    for (i, part) in parts.iter().enumerate() {
        cur.push(part);
        refuse_misread_name(&cur, part)?;
        let last = i + 1 == parts.len();
        if !last && exact::is_dir(&cur) {
            continue;
        }
        match exact::create_dir(&cur) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && !quiet => {
                new_item_by_shell(&cur, true)?;
            }
            r => r?,
        }
        made.get_or_insert_with(|| cur.clone());
    }
    Ok(NewFolder {
        made: made.unwrap_or_else(|| cur.clone()),
        path: cur,
    })
}

/// [`new_folder`] without the shell: what Windows refuses is the error.
///
/// # Errors
///
/// As [`new_folder`], and Windows' refusal for want of rights.
pub fn new_folder_quietly(dir: &Path, name: &str) -> anyhow::Result<NewFolder> {
    make_folder(dir, name, true)
}

/// Makes the empty file `name` (its extension given) in `dir`, never over another one. A
/// folder only administrators may write to goes through the shell's engine.
///
/// # Errors
///
/// `AlreadyExists` when the name is taken, or Windows' refusal.
pub fn new_text_file(dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
    match new_text_file_quietly(dir, name) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            let p = dir.join(name);
            new_item_by_shell(&p, false)?;
            Ok(p)
        }
        r => Ok(r?),
    }
}

/// [`new_text_file`] without the shell: what Windows refuses is the error.
///
/// # Errors
///
/// As [`new_text_file`], and Windows' refusal for want of rights.
pub fn new_text_file_quietly(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let p = dir.join(name);
    refuse_misread_name(&p, name)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(exact::exact(&p))?;
    Ok(p)
}

/// A new file `name` in `dir` holding `bytes` (a text or a picture pasted, lot 8), never over
/// anything there: a name taken is `AlreadyExists`, for the caller to try another. Without the
/// shell and without asking for rights: what Windows refuses is the error. A file that could
/// not be written whole is taken away again (it is the one just made).
///
/// # Errors
///
/// Windows' refusal; `AlreadyExists` for a taken name; `ERROR_INVALID_NAME` for a name Windows
/// would read otherwise.
pub fn new_file_with(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let p = dir.join(name);
    refuse_misread_name(&p, name)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(exact::exact(&p))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.flush()) {
        drop(file);
        let _ = exact::remove_file(&p);
        return Err(e);
    }
    Ok(p)
}

/// Makes the folder or empty file `p` with the shell's engine: for a folder only
/// administrators may write to (`Program Files`, `Windows`), where the plain call is
/// refused. The engine asks for the rights in its own window, which belongs to Hold's
/// ([`set_dialog_owner`]), as Explorer does (rustyfiles issue 195). An error when the person
/// says no.
fn new_item_by_shell(p: &Path, folder: bool) -> anyhow::Result<()> {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    needs_shell(Op::Copy)?;
    let dir = p
        .parent()
        .ok_or_else(|| anyhow::anyhow!("no parent folder"))?
        .to_path_buf();
    let name = wide(p.file_name().unwrap_or_default());
    let target = p.to_path_buf();
    engine(Op::Copy, move |life| {
        let op = new_op(FOF_NOCONFIRMMKDIR.0, false)?;
        let attrs = if folder {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        // SAFETY: `op` and the folder's item are live shell objects of this apartment; `name`
        // is NUL-terminated and outlives the call; no template, no sink of the item's own.
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-newitem
        unsafe {
            op.NewItem(
                &item(&dir)?,
                attrs.0,
                PCWSTR(name.as_ptr()),
                PCWSTR::null(),
                None,
            )?;
        }
        anyhow::ensure!(
            perform_tracked(&op, quiet_tracker(), life, AsAsked::default())?,
            "making the new item was cancelled"
        );
        anyhow::ensure!(target.exists(), "the new item was not made");
        Ok(())
    })
}

/// `stem` + `ext` in `dir` if that is free, else `stem (2)` + `ext`, `stem (3)`…
pub fn unique_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}{ext}"));
    if exact::symlink_metadata(&first).is_err() {
        return first;
    }
    (2u32..)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|p| exact::symlink_metadata(p).is_err())
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the shell's engine says of a staging folder is known as Hold's, whatever it calls the
    /// folders above; another item of that folder is left alone.
    #[test]
    fn what_landed_in_a_staging_folder_follows_its_item() {
        let m = std::fs::metadata(std::env::temp_dir()).unwrap();
        let mut landed: Vec<Landed> = [
            r"C:\Users\runneradmin\.1-0.holdstage\d",
            r"C:\Users\runneradmin\.1-0.holdstage\d\Sous\a.txt",
            r"C:\Users\runneradmin\.1-0.holdstage\d2\a.txt",
        ]
        .map(|p| (p.into(), m.clone(), Some(7)))
        .into();
        let copy = Path::new(r"C:\USERS\RUNNER~1\.1-0.holdstage\d");
        unstage(&mut landed, copy, Path::new(r"C:\nulle part\e"));
        let now: Vec<_> = landed
            .iter()
            .map(|(p, _, id)| (p.to_str().unwrap(), *id))
            .collect();
        assert_eq!(
            now,
            [
                (r"C:\nulle part\e", None),
                (r"C:\nulle part\e\Sous\a.txt", Some(7)),
                (r"C:\Users\runneradmin\.1-0.holdstage\d2\a.txt", Some(7)),
            ]
        );
    }

    /// No flag may be missing, and the elevation prompt none may bring; nor does an agent's work go
    /// on Explorer's own Ctrl Z. The person's flags are as asked.
    #[test]
    fn a_quiet_operation_has_the_flags_of_no_window() {
        let transfer = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0 | FOFX_ADDUNDORECORD.0;
        for asked in [transfer, recycle_flags(), replaced_flags()] {
            let quiet = flags_of(asked, true);
            for (name, flag) in [
                ("silent", 0x4),
                ("no confirmation", 0x10),
                ("no confirmation of a folder", 0x200),
                ("no error", 0x400),
                ("no copy hooks", 0x0080_0000),
            ] {
                assert_eq!(quiet & flag, flag, "{name}");
            }
            for (name, flag) in [("elevation", 0x0004_0000), ("undo record", 0x2000_0000)] {
                assert_eq!(quiet & flag, 0, "{name}");
            }
            // (to the bin all the same)
            assert_eq!(quiet & 0x0008_0040, asked & 0x0008_0040);
            assert_eq!(flags_of(asked, false), asked);
        }
    }

    /// The shell gives the long name of an item asked for by a short one: it is told, and what is in
    /// it, as asked.
    #[test]
    fn a_name_of_the_shell_is_given_back_as_asked() {
        let p = |s: &str| PathBuf::from(s);
        let asked = AsAsked::of([
            (p(r"C:\Users\runneradmin\d"), p(r"C:\Users\RUNNER~1\D")),
            (p(r"C:\x"), p(r"C:\x")),
        ]);
        let of = |s: &str| asked.name(p(s));
        assert_eq!(of(r"C:\Users\RunnerAdmin\d"), p(r"C:\Users\RUNNER~1\D"));
        assert_eq!(
            of(r"C:\Users\runneradmin\d\e\f"),
            p(r"C:\Users\RUNNER~1\D\e\f")
        );
        for other in [r"C:\x\a", r"C:\Users\runneradmin\dd"] {
            assert_eq!(of(other), p(other));
        }
    }

    /// The shell's engine tries an item again after an error, and may give another code for the
    /// same refusal: the item has one end, that of the last try. The person's is told as it comes.
    #[test]
    fn an_item_tried_again_is_told_once() {
        let (dest, plain) = (
            HRESULT(0x8027_0022_u32 as i32),
            HRESULT(0x8007_0005_u32 as i32),
        );
        let (a, b) = (PathBuf::from(r"C:\d\a"), PathBuf::from(r"C:\d\b"));
        for quiet in [true, false] {
            let mut t = Tracker::new(Box::new(|_, _, _| {}), Arc::default());
            t.quiet = quiet;
            t.tried(dest, Some(a.clone()), None);
            t.tried(dest, Some(b.clone()), None);
            t.tried(plain, Some(a.clone()), None);
            let told = lock(&t.failures).clone();
            if quiet {
                assert_eq!(told, [(plain, Some(a.clone())), (dest, Some(b.clone()))]);
                // (« ignored » is no error for the shell: only what is there was done)
                let ignored = HRESULT(0x0027_0002);
                for (code, made) in [(ignored, None), (HRESULT(0), Some(b.as_path()))] {
                    t.tried(code, Some(b.clone()), made);
                    assert_eq!(lock(&t.failures).len(), 2);
                }
                let there = std::env::temp_dir();
                t.tried(HRESULT(0), Some(b.clone()), Some(&there));
                assert_eq!(*lock(&t.failures), [(plain, Some(a.clone()))]);
            } else {
                assert_eq!(told.len(), 3);
            }
        }
    }

    /// The bin's part of a "Replace" shows nothing, not even the "File In Use" window; a delete the
    /// person asked for still says why it stops.
    #[test]
    fn the_silent_recycle_shows_no_window() {
        let nothing = FOF_SILENT.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0;
        assert_eq!(replaced_flags() & nothing, nothing);
        assert_eq!(
            replaced_flags() & !FOF_NOERRORUI.0 & !FOF_SILENT.0,
            recycle_flags()
        );
        assert_eq!(recycle_flags() & FOF_NOERRORUI.0, 0);
    }

    /// A folder into itself or below itself is told by its name in every spelling Windows
    /// reads the same.
    #[test]
    fn a_folder_inside_itself_is_known_by_name() {
        let p = Path::new;
        assert!(name_inside(p(r"C:\a"), p(r"C:\a")), "the same folder");
        assert!(name_inside(p(r"C:\a\b\c"), p(r"C:\a")), "a child");
        assert!(!name_inside(p(r"C:\ab"), p(r"C:\a")), "a sibling");
        assert!(
            !name_inside(p(r"C:\a"), p(r"C:\a\b")),
            "the parent is not inside"
        );
        assert!(name_inside(p(r"c:\A\b"), p(r"C:\a")), "another case");
        assert!(
            name_inside(p(r"C:\a\b"), p(r"C:\a\")),
            "a trailing separator"
        );
        assert!(name_inside(p("C:/a/b"), p(r"C:\a")), "forward slashes");
        assert!(
            name_inside(p(r"\\?\C:\a\b"), p(r"C:\a")),
            "a long-path prefix"
        );
        assert!(
            name_inside(p(r"\\?\UNC\nas\share\a\b"), p(r"\\NAS\share\a")),
            "a share in its long-path spelling"
        );
        assert!(!name_inside(p(r"D:\a\b"), p(r"C:\a")), "another drive");
    }

    #[test]
    fn without_a_shell_the_shells_copy_is_refused_and_nothing_is_touched() {
        let d = std::env::temp_dir().join(format!("hold-noshell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("dst")).unwrap();
        let f = d.join("keep.txt");
        std::fs::write(&f, b"x").unwrap();
        guard::with_no_shell(|| {
            let t = Arc::new(Tracker::new(
                Box::new(|_, _, _| {}),
                Arc::new(AtomicBool::new(false)),
            ));
            let e = transfer_tracked(
                Transfer::Copy,
                std::slice::from_ref(&f),
                &d.join("dst"),
                t.clone(),
            )
            .expect_err("the engine copy needs the shell");
            assert_eq!(
                e.downcast_ref::<NoShellEngine>().map(|n| n.op),
                Some(Op::Copy)
            );
            let e = transfer_tracked(Transfer::Move, std::slice::from_ref(&f), &d.join("dst"), t)
                .expect_err("and so does a move");
            assert_eq!(
                e.downcast_ref::<NoShellEngine>().map(|n| n.op),
                Some(Op::Move)
            );
        });
        assert!(f.exists());
        assert!(std::fs::read_dir(d.join("dst")).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_shells_copy_reports_its_results() {
        if guard::not_run_without_shell("fileops::tests::the_shells_copy_reports_its_results") {
            return;
        }
        let d = std::env::temp_dir().join(format!("hold-shellcopy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("dst")).unwrap();
        std::fs::write(d.join("x.txt"), b"x").unwrap();
        let t = Arc::new(Tracker::new(
            Box::new(|_, _, _| {}),
            Arc::new(AtomicBool::new(false)),
        ));
        assert!(
            transfer_tracked(
                Transfer::Copy,
                &[d.join("x.txt")],
                &d.join("dst"),
                t.clone()
            )
            .unwrap()
        );
        assert!(d.join("dst").join("x.txt").exists());
        let res = lock(&t.results).clone();
        assert_eq!(res.len(), 1, "{res:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A folder of the test's own in the temp folder.
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hold-fileops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names_in(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// A rename never goes over another item, and a change of case alone renames.
    #[test]
    fn rename_no_replace() {
        let d = scratch("rename");
        std::fs::write(d.join("a.txt"), b"a").unwrap();
        std::fs::write(d.join("b.txt"), b"b").unwrap();
        let e = super::rename_no_replace(&d.join("a.txt"), &d.join("b.txt")).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        let e = rename(&d.join("a.txt"), "b.txt").expect_err("a taken name");
        assert_eq!(
            e.downcast_ref::<std::io::Error>().map(std::io::Error::kind),
            Some(std::io::ErrorKind::AlreadyExists)
        );
        assert_eq!(
            std::fs::read(d.join("b.txt")).unwrap(),
            b"b",
            "not replaced"
        );
        assert!(rename(&d.join("a.txt"), "A.TXT").unwrap());
        assert_eq!(names_in(&d), ["A.TXT", "b.txt"]);
        assert!(rename(&d.join("A.TXT"), "c.txt").unwrap());
        assert_eq!(names_in(&d), ["b.txt", "c.txt"]);
        // a folder, and with no shell the same plain call
        std::fs::create_dir(d.join("dossier")).unwrap();
        guard::with_no_shell(|| assert!(rename(&d.join("dossier"), "Dossier").unwrap()));
        assert!(names_in(&d).contains(&"Dossier".to_string()));
        // a name gone meanwhile: an error, not a panic
        assert!(rename(&d.join("absent.txt"), "x.txt").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F7 with `a\b\c` makes the three at once; the undo removes the highest one made.
    #[test]
    fn new_folder_nested_a_b_c() {
        let d = scratch("newfolder");
        let made = new_folder(&d, r"a\b\c").unwrap();
        assert_eq!(made.path, d.join(r"a\b\c"));
        assert_eq!(made.made, d.join("a"));
        assert!(d.join(r"a\b\c").is_dir());
        // a and b there already: only d is made
        let made = new_folder(&d, "a/b/d").unwrap();
        assert_eq!(
            (made.path.clone(), made.made),
            (d.join(r"a\b\d"), d.join(r"a\b\d"))
        );
        // the last one there already: refused, never another name
        let e = new_folder(&d, r"a\b").expect_err("a taken name");
        assert_eq!(
            e.downcast_ref::<std::io::Error>().map(std::io::Error::kind),
            Some(std::io::ErrorKind::AlreadyExists)
        );
        assert_eq!(names_in(&d.join("a")), ["b"]);
        let plain = new_folder(&d, "Nouveau dossier").unwrap();
        assert_eq!(plain.made, d.join("Nouveau dossier"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Maj F4 makes an empty file under the name given, never over another.
    #[test]
    fn new_text_file_empty() {
        let d = scratch("newfile");
        let p = new_text_file(&d, "nouveau.txt").unwrap();
        assert_eq!(p, d.join("nouveau.txt"));
        assert_eq!(std::fs::metadata(&p).unwrap().len(), 0);
        std::fs::write(&p, b"contenu").unwrap();
        let e = new_text_file(&d, "nouveau.txt").expect_err("a taken name");
        assert_eq!(
            e.downcast_ref::<std::io::Error>().map(std::io::Error::kind),
            Some(std::io::ErrorKind::AlreadyExists)
        );
        assert_eq!(std::fs::read(&p).unwrap(), b"contenu", "not emptied");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Names Windows does not take, passed as they are (Hold's own rules, in hold-core, come
    /// before): an error or Windows' own reading of the name, never a panic, and never an
    /// item Explorer cannot handle.
    #[test]
    fn windows_refusal_of_bad_name_is_an_error_not_a_panic() {
        let d = scratch("badnames");
        std::fs::write(d.join("x.txt"), b"x").unwrap();
        for bad in ["CON", "a.", "a ", "a:b", "a?b", "a|b", "a<b", ""] {
            let r = std::panic::catch_unwind(|| {
                let f = new_folder(&d, bad).map(|_| ());
                let t = new_text_file(&d, bad).map(|_| ());
                let n = rename(&d.join("x.txt"), bad).map(|_| ());
                (f.is_ok(), t.is_ok(), n.is_ok())
            });
            let r = r.unwrap_or_else(|_| panic!("{bad:?} panicked"));
            eprintln!("{bad:?}: folder, file, rename ok = {r:?}");
            for name in names_in(&d) {
                assert!(
                    !name.ends_with('.') && !name.ends_with(' '),
                    "{bad:?} left {name:?}"
                );
            }
            // put things back for the next name
            for name in names_in(&d) {
                let p = d.join(&name);
                if p.is_dir() {
                    let _ = std::fs::remove_dir_all(&p);
                } else if name != "x.txt" {
                    if std::fs::metadata(d.join("x.txt")).is_err() {
                        let _ = std::fs::rename(&p, d.join("x.txt"));
                    } else {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
        // `a:b` never becomes a stream of a file `a`
        std::fs::write(d.join("a"), b"").unwrap();
        let e = new_text_file(&d, "a:b").expect_err("a forbidden character");
        assert_eq!(
            e.downcast_ref::<std::io::Error>()
                .and_then(std::io::Error::raw_os_error),
            Some(123)
        );
        assert!(rename(&d.join("x.txt"), "a:b").is_err() && d.join("x.txt").exists());
        // a device's name, where Windows reads it as one: refused, never made by its `\\?\` name
        if device_named(&d.join("CON")) {
            assert!(new_folder(&d, "CON").is_err());
            assert!(rename(&d.join("x.txt"), "CON").is_err());
            assert!(d.join("x.txt").exists());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unique_name_counts_from_2() {
        let d = scratch("unique");
        assert_eq!(unique_name(&d, "rapport", ".pdf"), d.join("rapport.pdf"));
        std::fs::write(d.join("rapport.pdf"), b"").unwrap();
        std::fs::write(d.join("rapport (2).pdf"), b"").unwrap();
        assert_eq!(
            unique_name(&d, "rapport", ".pdf"),
            d.join("rapport (3).pdf")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// With an engine made up for the test that behaves as the real one was measured to: a
    /// pass that holds ANY item the bin does not take is refused whole and touches nothing.
    /// Everything else must end up recycled, the two must be set aside, and nothing may be
    /// deleted for good (rustyfiles issue 3806).
    #[test]
    fn what_the_bin_does_not_take_is_set_aside_and_the_rest_is_recycled() {
        use std::cell::RefCell;
        use std::collections::HashSet;
        let p = |s: &str| PathBuf::from(s);
        let asked: Vec<PathBuf> = [
            r"C:\a\1.txt",
            r"C:\a\2.txt",
            r"C:\a\huge.img",
            r"\\nas\share\x.txt",
            r"C:\a\3.txt",
            r"C:\a\4.txt",
            r"C:\a\5.txt",
        ]
        .iter()
        .map(|s| p(s))
        .collect();
        let on_disk: RefCell<HashSet<PathBuf>> = RefCell::new(asked.iter().cloned().collect());
        let no_bin = |q: &Path| q.to_string_lossy().starts_with(r"\\");
        let too_big = |q: &Path| q.to_string_lossy().ends_with("huge.img");
        let passes = RefCell::new(0);
        let mut spared = Vec::new();
        let done = recycle_what_fits(
            &asked,
            &mut |items: &[PathBuf]| {
                *passes.borrow_mut() += 1;
                if items.iter().any(|q| no_bin(q) || too_big(q)) {
                    return Ok(Pass::Refused);
                }
                for q in items {
                    on_disk.borrow_mut().remove(q);
                }
                Ok(Pass::Done(true))
            },
            &no_bin,
            &|q: &Path| on_disk.borrow().contains(q),
            &mut spared,
        );
        assert!(matches!(done, Ok(true)));
        spared.sort();
        assert_eq!(spared, [p(r"\\nas\share\x.txt"), p(r"C:\a\huge.img")]);
        let mut left: Vec<PathBuf> = on_disk.borrow().iter().cloned().collect();
        left.sort();
        assert_eq!(left, spared);
        assert!(
            *passes.borrow() <= 8,
            "{} passes for seven items",
            passes.borrow()
        );

        // nothing refused: one pass, nothing set aside
        let mut none = Vec::new();
        let mut n = 0;
        let ok = recycle_what_fits(
            &asked[..2],
            &mut |_: &[PathBuf]| {
                n += 1;
                Ok(Pass::Done(true))
            },
            &no_bin,
            &|_: &Path| true,
            &mut none,
        );
        assert!(matches!(ok, Ok(true)) && none.is_empty() && n == 1);

        // a pass that was cancelled ends the work: the other half is not started
        let mut cancelled = Vec::new();
        let mut tries = Vec::new();
        let ok = recycle_what_fits(
            &asked[..3],
            &mut |items: &[PathBuf]| {
                tries.push(items.len());
                Ok(if items.len() == 3 {
                    Pass::Refused
                } else {
                    Pass::Done(false)
                })
            },
            &no_bin,
            &|_: &Path| true,
            &mut cancelled,
        );
        assert!(matches!(ok, Ok(false)));
        assert_eq!(
            tries,
            [3, 1],
            "the second half must not run after a cancelled first"
        );
    }

    /// F8: to the real bin by `delete_tracked`, each item's place noted, and back by the
    /// restore. Only the test's own items touch the bin.
    #[test]
    fn delete_to_bin_notes_each_place_for_the_undo() {
        use super::super::fastrecycle::testing::{
            Scratch, hold_bin, not_run_without_fast_bin, take_out_of_bin,
        };
        let _bin = hold_bin();
        let s = Scratch::new("delete");
        if not_run_without_fast_bin(
            "fileops::tests::delete_to_bin_notes_each_place_for_the_undo",
            &s.0,
        ) {
            return;
        }
        let (a, b) = (s.0.join("a.txt"), s.0.join("b"));
        std::fs::write(&a, b"a").unwrap();
        std::fs::create_dir(&b).unwrap();
        let t = Arc::new(Tracker::new(
            Box::new(|_, _, _| {}),
            Arc::new(AtomicBool::new(false)),
        ));
        let ok = delete_tracked(&[a.clone(), b.clone()], false, t.clone());
        let pairs = lock(&t.results).clone();
        let back = super::super::recycle::restore_moved(&pairs, &|| false);
        take_out_of_bin(&pairs);
        assert!(ok.unwrap());
        assert_eq!(
            pairs.iter().map(|(o, _)| o.clone()).collect::<Vec<_>>(),
            [a.clone(), b.clone()]
        );
        assert_eq!(back.done, 2);
        assert!(a.is_file() && b.is_dir());
    }

    /// A deletion for good passes over what is gone; a pass to the bin with nothing the bin takes
    /// stays an error, so that nothing goes on to a deletion for good.
    #[test]
    fn a_pass_with_nothing_left_to_delete() {
        let name = "a_pass_with_nothing_left_to_delete";
        if guard::not_run_without_shell(name) {
            return;
        }
        let gone = std::env::temp_dir().join(format!("hold-gone-{}", std::process::id()));
        let tracker = || Arc::new(Tracker::new(Box::new(|_, _, _| {}), Arc::default()));
        let t = tracker();
        let ok = delete_through_engine(std::slice::from_ref(&gone), true, t.clone());
        assert!(ok.unwrap());
        assert!(lock(&t.gone).is_empty());
        let flags = recycle_flags() | FOF_SILENT.0 | FOF_NOERRORUI.0;
        assert!(engine_delete(Op::RecycleDelete, &[], flags, tracker()).is_err());
    }

    /// An item gone before the shell's engine has it is named, once, and the others go to the bin;
    /// all of them gone, each is named. For a person and for an agent.
    #[test]
    fn a_delete_to_the_bin_names_an_item_that_is_gone() {
        use super::super::fastrecycle::testing::{
            Scratch, hold_bin, not_run_without_fast_bin, take_out_of_bin,
        };
        let _bin = hold_bin();
        let s = Scratch::new("delete-gone");
        let name = "fileops::tests::a_delete_to_the_bin_names_an_item_that_is_gone";
        if guard::not_run_without_shell(name) || not_run_without_fast_bin(name, &s.0) {
            return;
        }
        let [a, gone, b, gone_too] = ["a.txt", "parti.txt", "b.txt", "parti aussi.txt"];
        let at = |n: &str| s.0.join(n);
        for quiet in [false, true] {
            let new = || {
                let stop = Arc::new(AtomicBool::new(false));
                let mut t = Tracker::new(Box::new(|_, _, _| {}), stop);
                t.quiet = quiet;
                Arc::new(t)
            };
            let named = |t: &Tracker| {
                let mut all: Vec<_> = lock(&t.gone).iter().map(|(p, _)| p.clone()).collect();
                all.extend(lock(&t.failures).iter().filter_map(|(_, p)| p.clone()));
                all
            };
            for n in [a, b] {
                std::fs::write(at(n), n).unwrap();
            }
            let t = new();
            let ok = delete_through_engine(&[a, gone, b].map(at), false, t.clone());
            let pairs = lock(&t.results).clone();
            take_out_of_bin(&pairs);
            assert!(ok.unwrap(), "quiet: {quiet}");
            // (by their names: the shell may write what is above otherwise, `RUNNER~1`)
            let mut went: Vec<_> = pairs.iter().filter_map(|(o, _)| o.file_name()).collect();
            went.sort();
            assert_eq!(went, [a, b], "quiet: {quiet}");
            assert!(!at(a).exists() && !at(b).exists());
            assert_eq!(named(&t), [at(gone)], "quiet: {quiet}");
            assert!(lock(&t.left).is_empty());

            let t = new();
            let ok = delete_through_engine(&[gone, gone_too].map(at), false, t.clone());
            assert!(ok.unwrap(), "quiet: {quiet}");
            assert_eq!(named(&t), [gone, gone_too].map(at), "quiet: {quiet}");
            assert!(lock(&t.results).is_empty() && lock(&t.left).is_empty());
        }
    }

    /// With no shell the engine's part of a delete to the bin is refused, and says whether
    /// Hold's own renames did something before.
    #[test]
    fn without_a_shell_the_engines_delete_is_refused() {
        let d = scratch("noshell-del");
        let f = d.join("keep.txt");
        std::fs::write(&f, b"x").unwrap();
        guard::with_no_shell(|| {
            let e = delete_through_engine(std::slice::from_ref(&f), false, quiet_tracker())
                .expect_err("the bin's engine needs the shell");
            assert_eq!(
                e.downcast_ref::<NoShellEngine>().map(|n| n.op),
                Some(Op::RecycleDelete)
            );
            let t = quiet_tracker();
            lock(&t.results).push((d.join("done.txt"), d.join("$Rdone.txt")));
            let e = delete_through_engine(std::slice::from_ref(&f), false, t)
                .expect_err("still refused");
            assert_eq!(
                e.downcast_ref::<PartlyDone>().copied(),
                Some(PartlyDone {
                    op: Op::RecycleDelete,
                    left: Some(1)
                })
            );
        });
        assert!(f.exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
