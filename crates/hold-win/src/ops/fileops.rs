// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/fileops.rs at 00303a5, adapted for Hold.

//! What every operation shares, and the shell's copy engine (`IFileOperation`) for what
//! Hold's own engine (`fastcopy`) leaves to it: [`Tracker`] (progress, pause, cancel, the
//! question of the conflicts and of the room, the results source → destination), the
//! refusal of a folder into itself, and the shell's copy and move with Explorer's
//! behaviour (its elevation window for a folder only administrators may write to).
//!
//! The engine is the shell's: with no shell window running it never finishes. So every call
//! first asks `engine_guard::plan`, and a copy or a move that only the shell can do is a true
//! refusal ([`NoShellEngine`]). See `engine_guard.rs`.
//!
//! Reduced for Hold (lot 3, task 1): the copy and the move. The Recycle Bin, the delete, the
//! rename and the new items come with task 2; the "in use" window and the speed limit are
//! left out.
//!
//! Blocking: call from a worker thread.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION, FOF_SILENT,
    FOFX_ADDUNDORECORD, FileOperation, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    SIGDN_NORMALDISPLAY,
};
use windows::core::PCWSTR;
use windows_core::{HRESULT, Ref, implement};

use super::engine_guard::{self as guard, Life, NoShellEngine, Op, Plan};
use super::fastcopy::{Conflict, Resolve};
use crate::shell::Apartment;
use crate::wide::wide;

/// Copy or move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    /// The sources stay.
    Copy,
    /// The sources go.
    Move,
}

fn item(p: &Path) -> anyhow::Result<IShellItem> {
    let w = wide(p);
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; no bind context. Called
    // on a thread in a COM apartment (`engine`).
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-shcreateitemfromparsingname
    Ok(unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)? })
}

fn new_op(flags: u32) -> anyhow::Result<IFileOperation> {
    // SAFETY: creates the shell's file operation object on this thread, which is in a COM
    // apartment (`engine`).
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-cocreateinstance
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL)? };
    // SAFETY: `op` is a live IFileOperation.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setoperationflags
    unsafe { op.SetOperationFlags(FILEOPERATION_FLAGS(flags))? };
    let owner = DIALOG_OWNER.load(Ordering::Relaxed);
    if owner != 0 {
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

/// The window the shell engine's own windows ("Destination Folder Access Denied", its
/// conflicts) belong to: Hold's window ([`set_dialog_owner`]). With no owner that window
/// opened behind the app, and the operation waited for an answer nobody could see
/// (rustyfiles issue 187).
static DIALOG_OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Remembers Hold's window, for the shell engine's windows ([`DIALOG_OWNER`]).
pub fn set_dialog_owner(hwnd: isize) {
    DIALOG_OWNER.store(hwnd, Ordering::Relaxed);
}

/// Runs an engine job under supervision (a thread of its own in a COM apartment, a limit for
/// its start); the job is given the flag the sink raises.
fn engine<T: Send + 'static>(
    op: Op,
    job: impl FnOnce(Arc<Life>) -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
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

/// The engine part of every transfer: `flags` as the caller wants them, `tracker` the one the
/// sink reports to.
fn transfer_through_engine(
    kind: Transfer,
    sources: &[PathBuf],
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
    let (sources, dest_dir) = (sources.to_vec(), dest_dir.to_path_buf());
    engine(op_kind, move |life| {
        let op = new_op(flags)?;
        let dest = item(&dest_dir)?;
        for s in &sources {
            let it = item(s)?;
            life.beat();
            // SAFETY: `op`, `it` and `dest` are live shell objects of this apartment; no new
            // name, no sink of the item's own.
            // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-copyitem
            // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-moveitem
            unsafe {
                match kind {
                    Transfer::Copy => op.CopyItem(&it, &dest, PCWSTR::null(), None)?,
                    Transfer::Move => op.MoveItem(&it, &dest, PCWSTR::null(), None)?,
                }
            }
        }
        perform_tracked(&op, tracker, life)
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

/// Progress reporting and questions for one operation.
pub struct Tracker {
    /// Bytes, when the engine counts them (see [`ByteProgress`]). Shared so the service can
    /// keep a handle while the worker owns the tracker.
    pub bytes: Arc<ByteProgress>,
    /// See [`OnProgress`].
    pub on_progress: Box<OnProgress>,
    /// The operation stops when this is set.
    pub cancel: Arc<AtomicBool>,
    /// (source, result) for every item done: the new copy or the moved item. Used to build
    /// the undo.
    pub results: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// The work waits while this is set: Hold's engine in its own loops, the shell's engine
    /// in its progress sink (`Sink::check`).
    pub paused: Arc<AtomicBool>,
    /// Asked (on the worker thread, blocking) about the conflicts. Without it, both are kept.
    pub ask: Option<Box<Ask>>,
    /// What the shell's engine said for each item it could not do, and the item.
    pub failures: Mutex<Vec<(HRESULT, Option<PathBuf>)>>,
    /// Asked (on the worker thread, blocking) before a copy that does not fit. Without it
    /// the copy starts anyway.
    pub no_room: Option<Box<AskRoom>>,
    /// Told (on a copy thread) of each file a "Replace" is about to write over, so that it
    /// can be kept (to the Recycle Bin: spec, decision 11). Without it, the replace removes
    /// it, as rustyfiles does.
    pub on_replaced: Option<Box<OnReplaced>>,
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
}

impl Tracker {
    /// A tracker with no questions: conflicts keep both, the copy starts whatever the room.
    pub fn new(on_progress: Box<OnProgress>, cancel: Arc<AtomicBool>) -> Self {
        Self {
            bytes: Arc::default(),
            on_progress,
            cancel,
            results: Mutex::default(),
            paused: Arc::default(),
            ask: None,
            failures: Mutex::default(),
            no_room: None,
            on_replaced: None,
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
}

impl Sink {
    fn check(&self) -> windows_core::Result<()> {
        self.life.signal();
        // "Pause": the shell's engine has no pause of its own, but it calls its sink on the
        // thread that does the work, before and after every item and for its progress, so
        // waiting here holds it.
        while self.tracker.paused.load(Ordering::Relaxed) && !self.tracker.cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if self.tracker.cancelled() {
            Err(E_ABORT.into())
        } else {
            Ok(())
        }
    }

    fn record(&self, hr: HRESULT, src: Ref<IShellItem>, created: Ref<IShellItem>) {
        if hr.is_err() {
            lock(&self.tracker.failures).push((hr, fs_path(src)));
            return;
        }
        if let (Some(a), Some(b)) = (fs_path(src), fs_path(created)) {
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
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
    ) -> windows_core::Result<()> {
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
        self.record(hr, i, c);
        self.check()
    }
    fn PreCopyItem(
        &self,
        _f: u32,
        item: Ref<IShellItem>,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
    ) -> windows_core::Result<()> {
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
        self.record(hr, i, c);
        self.check()
    }
    fn PreDeleteItem(&self, _f: u32, item: Ref<IShellItem>) -> windows_core::Result<()> {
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
) -> anyhow::Result<bool> {
    let sink: IFileOperationProgressSink = Sink {
        tracker: tracker.clone(),
        last: Mutex::new((0, 0)),
        life,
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
fn plain_key(p: &Path) -> String {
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
        if let Ok(real) = std::fs::canonicalize(&cur) {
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

/// Whether `dest_dir` is `src` or inside it, by its name as given and by the real folders
/// both name.
pub fn lands_inside(dest_dir: &Path, src: &Path) -> bool {
    if name_inside(dest_dir, src) {
        return true;
    }
    // a link or junction at the destination (or `subst`, a mapped drive against its share, an 8.3 name) leading back into the source
    match std::fs::symlink_metadata(src) {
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
        let is_dir = std::fs::symlink_metadata(s)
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
    refuse_into_own_folder(sources, dest_dir)?;
    let same_dir = sources.iter().all(|s| s.parent() == Some(dest_dir));
    if kind == Transfer::Move && same_dir {
        return Ok(true);
    }
    let mut flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0 | FOFX_ADDUNDORECORD.0 | FOF_SILENT.0;
    if same_dir {
        flags |= FOF_RENAMEONCOLLISION.0;
    }
    transfer_through_engine(kind, sources, dest_dir, flags, tracker)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
