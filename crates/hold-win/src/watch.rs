// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/watch.rs at 00303a5, adapted for Hold.

//! A folder's change notifications (`ReadDirectoryChangesW`, through the `notify` crate),
//! without its subfolders, as the names that changed; and, for the name index, a whole tree's
//! (Hold's own `ReadDirectoryChangesW` loop, [`watch_tree`]), as the folders that changed.
//!
//! Adapted for Hold: the grouping of a burst into one packet (150 ms of quiet, at least every
//! 750 ms, a rescan past 256 names) moved to `hold-engine`'s watch service, where it is tested
//! on Linux; here each notification is turned into the names of the folder it touched, or a
//! rescan. A rename by another program is told as such too, so that the new entry keeps the
//! old one's mark.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use notify::event::{ModifyKind, RenameMode};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_BAD_NETPATH, ERROR_DELETE_PENDING, ERROR_DEV_NOT_EXIST,
    ERROR_FILE_NOT_FOUND, ERROR_INVALID_FUNCTION, ERROR_INVALID_HANDLE, ERROR_NETNAME_DELETED,
    ERROR_NOT_READY, ERROR_NOTIFY_ENUM_DIR, ERROR_PATH_NOT_FOUND, HANDLE, WAIT_EVENT,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::core::PCWSTR;

/// Keeps the watch alive; drop to stop it.
pub struct DirWatch {
    /// [`watch_dir`]'s.
    _notify: Option<RecommendedWatcher>,
    /// [`watch_tree`]'s.
    _tree: Option<TreeWatch>,
}

/// One change notification of a watched folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Names directly in the folder that were added, removed, renamed from or to, or changed.
    Names(Vec<String>),
    /// An item of the folder was renamed from `from` to `to` (both names also come in
    /// [`Event::Names`]).
    Renamed {
        /// The old name.
        from: String,
        /// The new name.
        to: String,
    },
    /// The names cannot be told (the system dropped events, the folder itself changed, an
    /// error): the folder is to be listed again.
    Rescan,
}

/// The watched folder's path as compared: without `\\?\`, a trailing `\`, or case.
fn folded(p: &Path) -> String {
    p.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// What a notification's path is to the watched folder.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// An item directly in it, by its name.
    Name(String),
    /// The folder itself: deleted, renamed, moved away; or its date changed.
    Itself,
    /// Another item of its parent: nothing to do with it.
    Beside,
    /// Anything else.
    Other,
}

/// What `p` is to the folder `watched` ([`folded`]), whose parent is `parent`.
fn seen(watched: &str, parent: Option<&str>, p: &Path) -> Seen {
    let path = folded(p);
    if path == watched {
        return Seen::Itself;
    }
    let up = p.parent().map(folded);
    if up.as_deref() == Some(watched) {
        return match p.file_name().and_then(|n| n.to_str()) {
            Some(name) => Seen::Name(name.to_string()),
            None => Seen::Other,
        };
    }
    if parent.is_some() && up.as_deref() == parent {
        return Seen::Beside;
    }
    Seen::Other
}

/// `dir` as `notify` can open it: past MAX_PATH, with the `\\?\` prefix (notify opens the
/// folder without it, which fails there, and the list would silently stop following the
/// disk).
fn openable(dir: &Path) -> PathBuf {
    if dir.as_os_str().len() >= 240 {
        use std::os::windows::ffi::OsStringExt;
        let mut long = crate::wide::long_path(dir);
        long.pop(); // NUL
        PathBuf::from(std::ffi::OsString::from_wide(&long))
    } else {
        dir.to_path_buf()
    }
}

/// Watches `dir`, without its subfolders, and calls `on_event` (from `notify`'s thread) with
/// each notification. Fails for a folder Windows cannot watch (some network shares, virtual
/// folders), or that is not there.
///
/// Windows tells nothing in a folder deleted while it is watched: its parent is watched too,
/// for the folder itself only: its going away gives a rescan (whose listing finds the folder
/// gone).
///
/// # Errors
///
/// `notify`'s, when the watch cannot be set.
pub fn watch_dir(
    dir: &Path,
    on_event: impl Fn(Event) + Send + 'static,
) -> anyhow::Result<DirWatch> {
    let watched = folded(dir);
    let parent = dir.parent().filter(|p| !p.as_os_str().is_empty());
    let parent_folded = parent.map(folded);
    // the last "renamed from" name, waiting for its "renamed to"
    let mut renamed_from: Option<String> = None;
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let ev = match res {
            Ok(ev) => ev,
            Err(_) => {
                on_event(Event::Rescan);
                return;
            }
        };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        if ev.need_rescan() || ev.paths.is_empty() {
            on_event(Event::Rescan);
            return;
        }
        let mut names = Vec::with_capacity(ev.paths.len());
        for p in &ev.paths {
            match seen(&watched, parent_folded.as_deref(), p) {
                Seen::Name(name) => names.push(name),
                Seen::Beside => {}
                // (its parent sees its date change with each change in it: only its going
                // away counts)
                Seen::Itself
                    if !matches!(
                        ev.kind,
                        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
                    ) => {}
                Seen::Itself | Seen::Other => {
                    on_event(Event::Rescan);
                    return;
                }
            }
        }
        if names.is_empty() {
            return;
        }
        match ev.kind {
            EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                renamed_from = names.first().cloned();
                on_event(Event::Names(names));
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                let from = renamed_from.take();
                on_event(Event::Names(names.clone()));
                if let (Some(from), Some(to)) = (from, names.into_iter().next()) {
                    on_event(Event::Renamed { from, to });
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if names.len() == 2 => {
                renamed_from = None;
                on_event(Event::Names(names.clone()));
                on_event(Event::Renamed {
                    from: names[0].clone(),
                    to: names[1].clone(),
                });
            }
            _ => {
                renamed_from = None;
                on_event(Event::Names(names));
            }
        }
    })?;
    w.watch(&openable(dir), RecursiveMode::NonRecursive)?;
    if let Some(parent) = parent {
        // (a parent that cannot be watched only loses the folder's own deletion)
        let _ = w.watch(&openable(parent), RecursiveMode::NonRecursive);
    }
    Ok(DirWatch {
        _notify: Some(w),
        _tree: None,
    })
}

/// Watches `root` and all its subfolders for the name index of a volume without a usable
/// change journal: calls `on_changed` (from the watch's own thread) with the folder something
/// was added to, removed from, renamed in (both the old and the new name's folder) or whose
/// attributes changed, or `None` when changes may have been lost (the system's buffer
/// overflowed, an error): walk again. After an error that ends the watch (the root gone, the
/// drive pulled, the share lost) a last `None` is told and the watch stops.
///
/// The watch holds the root open until it is dropped: drop it to let an external drive be
/// ejected. Dropping it cancels the pending read and closes the folder before returning.
///
/// Hold's own `ReadDirectoryChangesW` loop rather than `notify`'s: notify 8 ignores a read
/// that returns no bytes (the buffer overflowed: everything since the last read is lost) and
/// stops silently on most errors, and the index would then go stale without knowing it.
///
/// # Errors
///
/// When the watch cannot be set: a root gone, a share that does not report changes.
pub fn watch_tree(
    root: &Path,
    on_changed: impl Fn(Option<PathBuf>) + Send + 'static,
) -> anyhow::Result<DirWatch> {
    let stop = Arc::new(Owned(new_event()?));
    let (ready_tx, ready_rx) = mpsc::channel();
    let root = root.to_path_buf();
    let thread_stop = stop.clone();
    let thread = std::thread::Builder::new()
        .name("hold-watch-tree".into())
        .spawn(move || follow_tree(&root, &on_changed, &thread_stop, &ready_tx))?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(DirWatch {
            _notify: None,
            _tree: Some(TreeWatch {
                stop,
                thread: Some(thread),
            }),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e.into())
        }
        Err(_) => {
            let _ = thread.join();
            Err(anyhow::anyhow!(
                "the watch's thread ended before it started"
            ))
        }
    }
}

/// The read's buffer: 64 KiB, the most a read on a network share may ask for.
const TREE_BUF_BYTES: usize = 64 * 1024;

/// What the index needs to hear of: names (files and folders) and attributes; a write in a
/// file changes no entry the index keeps, and would only fill the buffer.
const TREE_FILTER: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(
    FILE_NOTIFY_CHANGE_FILE_NAME.0
        | FILE_NOTIFY_CHANGE_DIR_NAME.0
        | FILE_NOTIFY_CHANGE_ATTRIBUTES.0,
);

/// Errors in a row after which a watch that keeps failing gives up.
const TREE_RETRIES: u32 = 3;

/// How long a cancelled read is waited for when the watch is dropped.
const CANCEL_WAIT_MS: u32 = 2000;

/// A kernel handle, closed once when dropped.
struct Owned(HANDLE);

// SAFETY: a kernel handle is a process-wide value: any thread may wait on, signal or close it.
// Only `Drop` closes it, once.
unsafe impl Send for Owned {}
// SAFETY: as above; the calls made through a shared `Owned` (waiting, setting an event) are
// thread-safe in Windows.
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed once.
        // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A manual-reset event, not set.
fn new_event() -> windows::core::Result<HANDLE> {
    // SAFETY: no security attributes, no name.
    // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-createeventw
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
}

/// The recursive watch's thread; stopped and joined on drop.
struct TreeWatch {
    stop: Arc<Owned>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for TreeWatch {
    fn drop(&mut self) {
        // SAFETY: `stop` is a live event, shared with the thread.
        // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-setevent
        let _ = unsafe { SetEvent(self.stop.0) };
        if let Some(t) = self.thread.take() {
            // (dropped from its own callback, the thread cannot wait for itself: it stops
            // after the callback returns)
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

/// Opens `root` for `ReadDirectoryChangesW`, overlapped: every sharing mode, so that nobody is
/// kept from renaming or deleting in it.
fn open_tree(root: &Path) -> windows::core::Result<Owned> {
    let w = crate::wide::long_path(root);
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; no security attributes, no
    // template.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            None,
        )
    }
    .map(Owned)
}

/// Whether an error of a read means the handle is done for: the folder or the drive gone, the
/// share lost. Others (out of kernel memory, a passing network error) are tried again.
fn ends_the_watch(e: &windows::core::Error) -> bool {
    [
        ERROR_ACCESS_DENIED,
        ERROR_FILE_NOT_FOUND,
        ERROR_PATH_NOT_FOUND,
        ERROR_INVALID_HANDLE,
        ERROR_NETNAME_DELETED,
        ERROR_BAD_NETPATH,
        ERROR_DEV_NOT_EXIST,
        ERROR_NOT_READY,
        ERROR_DELETE_PENDING,
        ERROR_INVALID_FUNCTION,
    ]
    .iter()
    .any(|c| e.code() == c.to_hresult())
}

/// The loop of [`watch_tree`]'s thread: one read pending at a time, until `stop` is set or an
/// error ends the watch. Says on `ready` whether the first read could be set.
fn follow_tree(
    root: &Path,
    on_changed: &dyn Fn(Option<PathBuf>),
    stop: &Owned,
    ready: &mpsc::Sender<windows::core::Result<()>>,
) {
    let dir = match open_tree(root) {
        Ok(h) => h,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let io = match new_event() {
        Ok(h) => Owned(h),
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    // the read writes through these while pending: they are held as raw pointers only, no
    // `Box` lives while the kernel may write to them ([`ReadMemory`])
    let mem = ReadMemory::new(io.0);
    let buf_ptr = mem.buf.cast::<u64>();
    let ov_ptr = mem.ov;
    let mut ready = Some(ready);
    let mut failures = 0u32;
    // an error was met: once a read is pending again, tell that changes may have been lost
    let mut lost = false;
    loop {
        // SAFETY: `io` is a live event.
        // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-resetevent
        let _ = unsafe { ResetEvent(io.0) };
        // SAFETY: `dir` is a folder handle opened for listing and overlapped I/O; `buf_ptr` is
        // writable for `TREE_BUF_BYTES` bytes, DWORD-aligned; `ov_ptr` is a live OVERLAPPED
        // with its event; both stay in place, untouched, until the read completes (waited for
        // below, on every path out of the loop).
        // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-readdirectorychangesw
        let armed = unsafe {
            ReadDirectoryChangesW(
                dir.0,
                buf_ptr.cast(),
                TREE_BUF_BYTES as u32,
                true,
                TREE_FILTER,
                None,
                Some(ov_ptr),
                None,
            )
        };
        if let Err(e) = armed {
            if let Some(r) = ready.take() {
                let _ = r.send(Err(e));
                return;
            }
            if !retry(&e, &mut failures, stop, on_changed) {
                return;
            }
            lost = true;
            continue;
        }
        if let Some(r) = ready.take() {
            let _ = r.send(Ok(()));
        }
        if lost {
            lost = false;
            on_changed(None);
        }
        // SAFETY: both are live events.
        // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitformultipleobjects
        let woke = unsafe { WaitForMultipleObjects(&[io.0, stop.0], false, INFINITE) };
        if woke != WAIT_OBJECT_0 {
            // stopped, or the wait failed: cancel the read and wait for it to end
            // SAFETY: `dir` is the handle the read was set on; `ov_ptr` names that read.
            // https://learn.microsoft.com/windows/win32/fileio/cancelioex-func
            let _ = unsafe { CancelIoEx(dir.0, Some(ov_ptr)) };
            // SAFETY: `io` is a live event, set when the cancelled read completes.
            // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject
            if unsafe { WaitForSingleObject(io.0, CANCEL_WAIT_MS) } != WAIT_OBJECT_0 {
                // a driver that does not let go: the read may still write into the buffer,
                // the OVERLAPPED and set the event, so they are left alive (a few KiB lost)
                // rather than freed under it; closing the folder ends the read
                mem.leak();
                std::mem::forget(io);
            }
            if woke != WAIT_STOPPED {
                // (not asked to stop: the watch ends on its own, changes from now on are lost)
                on_changed(None);
            }
            return;
        }
        let mut got = 0u32;
        // SAFETY: the read on `dir` named by `ov_ptr` has completed (its event is set).
        // https://learn.microsoft.com/windows/win32/api/ioapiset/nf-ioapiset-getoverlappedresult
        let done = unsafe { GetOverlappedResult(dir.0, ov_ptr, &mut got, false) };
        match done {
            Ok(()) if got == 0 => {
                // the buffer overflowed: what changed since the last read is lost
                failures = 0;
                on_changed(None);
            }
            Ok(()) => {
                failures = 0;
                let got = (got as usize).min(TREE_BUF_BYTES);
                // SAFETY: the read completed and wrote `got` bytes at the start of `buf`,
                // which nothing writes to now.
                let bytes = unsafe { std::slice::from_raw_parts(buf_ptr.cast::<u8>(), got) };
                for folder in changed_folders(root, bytes) {
                    on_changed(Some(folder));
                }
            }
            Err(e) if e.code() == ERROR_NOTIFY_ENUM_DIR.to_hresult() => on_changed(None),
            Err(e) => {
                if !retry(&e, &mut failures, stop, on_changed) {
                    return;
                }
                lost = true;
            }
        }
    }
}

/// [`WaitForMultipleObjects`]' answer when `stop`, the second handle, was set.
const WAIT_STOPPED: WAIT_EVENT = WAIT_EVENT(WAIT_OBJECT_0.0 + 1);

/// The read's buffer and OVERLAPPED, allocated by `Box` and then held only as raw pointers,
/// so that no `Box` is live (and asserted unique) while the kernel writes through them. Freed
/// on drop, or leaked when a cancelled read never completed.
struct ReadMemory {
    /// `TREE_BUF_BYTES` bytes as u64 (the records are DWORD-aligned, the buffer must be too).
    buf: *mut [u64],
    ov: *mut OVERLAPPED,
}

impl ReadMemory {
    fn new(event: HANDLE) -> Self {
        ReadMemory {
            buf: Box::into_raw(vec![0u64; TREE_BUF_BYTES / 8].into_boxed_slice()),
            ov: Box::into_raw(Box::new(OVERLAPPED {
                hEvent: event,
                ..Default::default()
            })),
        }
    }

    /// Never frees them: the kernel may still own them.
    fn leak(self) {
        std::mem::forget(self);
    }
}

impl Drop for ReadMemory {
    fn drop(&mut self) {
        // SAFETY: both came from `Box::into_raw` in `new` and are freed once, here; drop only
        // runs once no read is pending on them (completed, or its cancel waited for; else
        // `leak` is called instead).
        unsafe {
            drop(Box::from_raw(self.buf));
            drop(Box::from_raw(self.ov));
        }
    }
}

/// After a read's error `e`: `false` when the watch is to stop (`e` ends it, it failed too
/// often in a row: a last `None` is told; or `stop` was set while waiting to try again).
fn retry(
    e: &windows::core::Error,
    failures: &mut u32,
    stop: &Owned,
    on_changed: &dyn Fn(Option<PathBuf>),
) -> bool {
    *failures += 1;
    if ends_the_watch(e) || *failures >= TREE_RETRIES {
        on_changed(None);
        return false;
    }
    // SAFETY: `stop` is a live event.
    // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject
    unsafe { WaitForSingleObject(stop.0, 250 << *failures) == WAIT_TIMEOUT }
}

/// The folders the records of a read (`FILE_NOTIFY_INFORMATION`, as written in `bytes`) name
/// a change in, under `root`, each once, in order. A rename's old and new names each come as
/// a record: both folders are told.
fn changed_folders(root: &Path, bytes: &[u8]) -> Vec<PathBuf> {
    let u32_at = |at: usize| -> Option<u32> {
        let b = bytes.get(at..at + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut off = 0usize;
    // NextEntryOffset, Action, FileNameLength, then the name
    while let (Some(next), Some(len)) = (u32_at(off), u32_at(off + 8)) {
        let Some(name) = bytes.get(off + 12..off + 12 + len as usize) else {
            break;
        };
        let name: Vec<u16> = name
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        // (known limit: Windows may give a name in its 8.3 short form, which the index won't match)
        let path = root.join(String::from_utf16_lossy(&name));
        if let Some(folder) = path.parent()
            && seen.insert(folder.to_path_buf())
        {
            out.push(folder.to_path_buf());
        }
        if next == 0 {
            break;
        }
        off += next as usize;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// A folder of its own under the temporary folder, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("hold-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a test folder");
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Waits up to 20 s for `done` to say yes about the events so far.
    fn wait_for(got: &Mutex<Vec<Event>>, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
        let start = Instant::now();
        loop {
            let events = got.lock().unwrap().clone();
            if done(&events) || start.elapsed() > Duration::from_secs(20) {
                return events;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn names(events: &[Event]) -> BTreeSet<String> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Names(n) => Some(n.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// A file created, one renamed and one deleted by the test come with their names, the
    /// rename as such; each reads back as listed: there or gone.
    #[test]
    fn created_renamed_and_deleted_files_come_with_their_names() {
        let dir = TempDir::new("watch-names");
        std::fs::write(dir.0.join("ancien.txt"), b"x").unwrap();
        std::fs::write(dir.0.join("à effacer.txt"), b"x").unwrap();
        let got = Arc::new(Mutex::new(Vec::<Event>::new()));
        let g2 = got.clone();
        let w = watch_dir(&dir.0, move |e| g2.lock().unwrap().push(e)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(dir.0.join("nouvel été.txt"), b"x").unwrap();
        std::fs::rename(dir.0.join("ancien.txt"), dir.0.join("Nouveau Nom.txt")).unwrap();
        std::fs::remove_file(dir.0.join("à effacer.txt")).unwrap();
        let want: BTreeSet<String> = [
            "nouvel été.txt",
            "ancien.txt",
            "Nouveau Nom.txt",
            "à effacer.txt",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let events = wait_for(&got, |e| {
            names(e) == want && e.iter().any(|e| matches!(e, Event::Renamed { .. }))
        });
        assert!(!events.contains(&Event::Rescan), "{events:?}");
        assert_eq!(names(&events), want);
        assert!(
            events.contains(&Event::Renamed {
                from: "ancien.txt".into(),
                to: "Nouveau Nom.txt".into()
            }),
            "{events:?}"
        );
        let read = crate::stat::stat_names(
            &dir.0,
            &[
                "Nouveau Nom.txt".into(),
                "à effacer.txt".into(),
                "nouveau nom.TXT".into(),
            ],
        )
        .unwrap();
        assert_eq!(read.len(), 3);
        assert_eq!(
            read[0].entry.as_ref().map(|e| &*e.name),
            Some("Nouveau Nom.txt")
        );
        assert_eq!(read[1].entry, None, "a name deleted reads as gone");
        assert_eq!(
            read[2].entry.as_ref().map(|e| &*e.name),
            Some("Nouveau Nom.txt"),
            "the disk's spelling"
        );
        drop(w);
    }

    /// The folder itself deleted: a rescan (its listing then finds it gone).
    #[test]
    fn the_folder_itself_deleted_asks_for_a_rescan() {
        let parent = TempDir::new("watch-gone");
        let dir = parent.0.join("parti");
        std::fs::create_dir_all(&dir).unwrap();
        let got = Arc::new(Mutex::new(Vec::<Event>::new()));
        let g2 = got.clone();
        let w = watch_dir(&dir, move |e| g2.lock().unwrap().push(e)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::remove_dir(&dir).unwrap();
        let events = wait_for(&got, |e| e.contains(&Event::Rescan));
        assert!(events.contains(&Event::Rescan), "{events:?}");
        assert!(
            crate::stat::stat_names(&dir, &["x".into()]).is_err(),
            "nothing can be read in a folder gone"
        );
        drop(w);
    }

    #[test]
    fn a_folder_that_is_not_there_cannot_be_watched() {
        let parent = TempDir::new("watch-absent");
        assert!(watch_dir(&parent.0.join("absent"), |_| {}).is_err());
    }

    /// Waits up to 20 s for `done` to say yes about the folders told so far.
    fn wait_tree(
        got: &Mutex<Vec<Option<PathBuf>>>,
        done: impl Fn(&[Option<PathBuf>]) -> bool,
    ) -> Vec<Option<PathBuf>> {
        let start = Instant::now();
        loop {
            let told = got.lock().unwrap().clone();
            if done(&told) || start.elapsed() > Duration::from_secs(20) {
                return told;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    /// Changes anywhere in the tree come as their folders (a rename as both of its folders);
    /// while the watch lives it holds the root, and once dropped (promptly) nothing does.
    #[test]
    fn the_tree_watch_tells_the_folders_and_lets_go_when_dropped() {
        let dir = TempDir::new("watch-tree");
        let root = dir.0.join("racine");
        let sub = root.join("sous");
        let other = root.join("autre");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(sub.join("ancien.txt"), b"x").unwrap();
        let got = Arc::new(Mutex::new(Vec::<Option<PathBuf>>::new()));
        let g2 = got.clone();
        let w = watch_tree(&root, move |f| g2.lock().unwrap().push(f)).unwrap();
        assert!(
            !crate::usn::opens_exclusively(&root),
            "the watch holds the root while it lives"
        );
        std::fs::write(root.join("été.txt"), b"x").unwrap();
        std::fs::rename(sub.join("ancien.txt"), other.join("déplacé.txt")).unwrap();
        std::fs::create_dir(sub.join("neuf")).unwrap();
        let want = [Some(root.clone()), Some(sub.clone()), Some(other.clone())];
        let told = wait_tree(&got, |t| want.iter().all(|w| t.contains(w)));
        for w in &want {
            assert!(told.contains(w), "{w:?} in {told:?}");
        }
        assert!(!told.contains(&None), "{told:?}");
        let start = Instant::now();
        drop(w);
        assert!(start.elapsed() < Duration::from_secs(3), "the drop waited");
        assert!(
            crate::usn::opens_exclusively(&root),
            "no handle is left on the root once the watch is dropped"
        );
        // nor anywhere else: the folder, the events, the thread
        assert_eq!(
            crate::usn::leaves_no_handle(|| drop(watch_tree(&root, |_| {}).unwrap())),
            Ok(()),
            "handles left behind by a dropped watch"
        );
    }

    #[test]
    fn a_tree_that_is_not_there_cannot_be_watched() {
        let parent = TempDir::new("watch-tree-absent");
        assert!(watch_tree(&parent.0.join("absent"), |_| {}).is_err());
    }

    /// The root deleted under the watch: changes may be lost, `None` is told, and the watch
    /// lets go of the root.
    #[test]
    fn the_root_deleted_tells_none() {
        let dir = TempDir::new("watch-tree-gone");
        let root = dir.0.join("racine");
        std::fs::create_dir_all(root.join("sous")).unwrap();
        let got = Arc::new(Mutex::new(Vec::<Option<PathBuf>>::new()));
        let g2 = got.clone();
        let w = watch_tree(&root, move |f| g2.lock().unwrap().push(f)).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let told = wait_tree(&got, |t| t.contains(&None));
        assert!(told.contains(&None), "{told:?}");
        drop(w);
    }

    /// The records of a read, as Windows lays them out: each folder once, in order, a name
    /// with folders in it under its own folder.
    #[test]
    fn records_give_their_folders() {
        fn record(name: &str, last: bool) -> Vec<u8> {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let len = (12 + name.len()).div_ceil(4) * 4;
            let mut r = Vec::new();
            r.extend_from_slice(&(if last { 0 } else { len as u32 }).to_le_bytes());
            r.extend_from_slice(&1u32.to_le_bytes());
            r.extend_from_slice(&(name.len() as u32).to_le_bytes());
            r.extend_from_slice(&name);
            r.resize(len, 0);
            r
        }
        let root = Path::new(r"D:\Données");
        let mut bytes = record("a.txt", false);
        bytes.extend(record(r"sous\b.txt", false));
        bytes.extend(record("c.txt", false));
        bytes.extend(record(r"sous\dé\é.txt", true));
        assert_eq!(
            changed_folders(root, &bytes),
            [root.to_path_buf(), root.join("sous"), root.join(r"sous\dé")]
        );
        // a record cut short ends the list without reading past it
        assert_eq!(changed_folders(root, &bytes[..30]), [root.to_path_buf()]);
        assert!(changed_folders(root, &[]).is_empty());
    }

    #[test]
    fn only_names_directly_in_the_folder_count() {
        let w = folded(Path::new(r"\\?\C:\Données\"));
        assert_eq!(w, r"c:\données");
        let up = Some(r"c:");
        assert_eq!(
            seen(&w, up, Path::new(r"C:\DONNÉES\a.txt")),
            Seen::Name("a.txt".into())
        );
        assert_eq!(
            seen(&w, up, Path::new(r"C:\Données\sous\a.txt")),
            Seen::Other
        );
        assert_eq!(seen(&w, up, Path::new(r"C:\Données")), Seen::Itself);
        assert_eq!(seen(&w, up, Path::new(r"C:\Autre")), Seen::Beside);
    }
}
