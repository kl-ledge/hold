// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/removal.rs at 00303a5, adapted for Hold.

//! "Safely remove" support, the way Explorer does it.
//!
//! Windows refuses to eject a USB stick (or dismount any volume) while a process holds a handle
//! on it: the name index's watcher, a listing's watch, a size walk. Explorer keeps a handle on
//! every volume root registered with `RegisterDeviceNotification`, so the system asks it first
//! (`DBT_DEVICEQUERYREMOVE`); it then closes its windows on that drive and lets go.
//!
//! This module does the same on its own thread (never the window's: the app is given a moment
//! to release its handles while the system waits for the answer). What the app lets go of is
//! up to its callback: in Hold today, only the name index's watcher of that drive; a pane's
//! watch, a size walk or a preview on the drive still holds it. The module itself does:
//! - one notification handle per non-system volume, synced again when drives come and go;
//! - on a removal query: close our handle, call the app, wait (bounded) for its ack, allow;
//! - removal failed (someone else still uses it): register again.
//!
//! And the same when a volume is about to be locked or dismounted (rustyfiles' issue 622). An
//! eject of a disk with removable media (a USB stick, a card) does not ask through the device
//! at all: it locks the volume, and a lock is given only when no handle is open on it. Before
//! it looks, the file system tells everybody who registered a handle (`DBT_CUSTOMEVENT` with
//! `GUID_IO_VOLUME_LOCK`). Not listening for that word, the handle that exists to let a drive
//! go would be the one that keeps it. The answer is the one a removal query gets: close our
//! handle, let the app let go, wait a moment. When the lock fails or is taken off again the
//! drive is watched again (also by the timer, once the grace time is over).
//!
//! Adapted for Hold: `std`'s mutex instead of `parking_lot`, Hold's trace instead of `log`,
//! rustyfiles' `ownfolder::leave_drive` brought in as [`leave_drive`], and a `// SAFETY:`
//! comment on each `unsafe` block.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDriveTypeW, GetLogicalDrives, OPEN_EXISTING,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DBT_CUSTOMEVENT, DBT_DEVICEARRIVAL, DBT_DEVICEQUERYREMOVE,
    DBT_DEVICEQUERYREMOVEFAILED, DBT_DEVICEREMOVECOMPLETE, DBT_DEVICEREMOVEPENDING,
    DBT_DEVTYP_HANDLE, DEV_BROADCAST_HANDLE, DEV_BROADCAST_HDR, DEVICE_NOTIFY_WINDOW_HANDLE,
    DefWindowProcW, DispatchMessageW, GUID_IO_VOLUME_DISMOUNT, GUID_IO_VOLUME_DISMOUNT_FAILED,
    GUID_IO_VOLUME_LOCK, GUID_IO_VOLUME_LOCK_FAILED, GUID_IO_VOLUME_MOUNT, GUID_IO_VOLUME_UNLOCK,
    GetMessageW, HDEVNOTIFY, MSG, RegisterClassW, RegisterDeviceNotificationW, SetTimer,
    TranslateMessage, UnregisterDeviceNotification, WM_DEVICECHANGE, WM_TIMER, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::trace::trace;
use crate::wide::wide;

/// Called on the removal thread with the drive letter and an ack sender; send (or drop) the
/// ack once the app has let go of everything on that drive.
type OnQuery = Box<dyn Fn(char, Sender<()>) + Send>;

struct Reg {
    handle: isize,
    notify: isize,
}

#[derive(Default)]
struct State {
    hwnd: isize,
    regs: HashMap<char, Reg>,
    /// Letters released for a pending removal: not registered again until it completes,
    /// fails, or the grace time passes (opening a handle now would block the eject again).
    released: HashMap<char, Instant>,
    /// Volumes that can't be watched (a virtual drive refuses the notification): not tried
    /// again while the letter stays, instead of every few seconds.
    refused: HashSet<char>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static CALLBACK: OnceLock<Mutex<Option<OnQuery>>> = OnceLock::new();

/// How long the system's removal request waits for the app; the eject proceeds regardless.
const APP_WAIT: Duration = Duration::from_secs(3);
/// Handle closes that happen just after the ack (watcher threads) get this much extra time.
const SETTLE: Duration = Duration::from_millis(300);
const RELEASE_GRACE: Duration = Duration::from_secs(20);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn state() -> MutexGuard<'static, State> {
    lock(STATE.get_or_init(|| Mutex::new(State::default())))
}

/// Starts watching (idempotent; the first callback wins). `on_query_remove` is called on the
/// removal thread with the letter of a drive about to be removed, locked or dismounted, and an
/// ack sender: let go of everything on that drive, then send (or drop) the ack. The removal is
/// held for at most 3 s waiting for it.
pub fn start(on_query_remove: impl Fn(char, Sender<()>) + Send + 'static) {
    // (not waited for: opening each drive's root can take a while with a sleeping disk, and the
    // app's start must not wait on it)
    let _ = start_inner(on_query_remove);
}

/// [`start`], with a receiver that gets a message once the drives are registered.
fn start_inner(
    on_query_remove: impl Fn(char, Sender<()>) + Send + 'static,
) -> Option<std::sync::mpsc::Receiver<()>> {
    {
        let mut c = lock(CALLBACK.get_or_init(|| Mutex::new(None)));
        if c.is_some() {
            return None;
        }
        *c = Some(Box::new(on_query_remove));
    }
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let _ = std::thread::Builder::new()
        .name("hold-removal".into())
        .spawn(move || {
            // SAFETY: no module name: the handle of this process's executable.
            // https://learn.microsoft.com/windows/win32/api/libloaderapi/nf-libloaderapi-getmodulehandlew
            let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
            let class = w!("hold.DeviceRemoval");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.into(),
                lpszClassName: class,
                ..Default::default()
            };
            // SAFETY: `wc` is a live WNDCLASSW whose class name is a static string and whose
            // window procedure lives for the whole program.
            // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerclassw
            unsafe { RegisterClassW(&wc) };
            // A hidden top-level window (not message-only): volume arrival broadcasts only
            // reach those.
            // SAFETY: the class was registered just above; static strings; no parent, no menu,
            // no creation data.
            // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowexw
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    class,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                )
            }
            .unwrap_or_default();
            state().hwnd = hwnd.0 as isize;
            sync(hwnd);
            let _ = tx.send(());
            // fallback for drives that appear without a broadcast (and expired grace times)
            // SAFETY: `hwnd` is this thread's window; no timer procedure (WM_TIMER is sent).
            // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-settimer
            unsafe { SetTimer(Some(hwnd), 1, 3000, None) };
            let mut msg = MSG::default();
            // SAFETY: `msg` is a live MSG; this thread's messages, any window.
            // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmessagew
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
                // SAFETY: `msg` was filled by GetMessageW just above.
                // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-translatemessage
                // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-dispatchmessagew
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
    Some(rx)
}

fn system_drive() -> char {
    std::env::var("SystemDrive")
        .ok()
        .and_then(|s| s.chars().next())
        .unwrap_or('C')
        .to_ascii_uppercase()
}

/// The bit of `letter` in `GetLogicalDrives`' mask.
fn bit(letter: char) -> u32 {
    1 << (letter as u8 - b'A')
}

/// Registers new volumes, forgets vanished ones.
fn sync(hwnd: HWND) {
    // SAFETY: no arguments.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getlogicaldrives
    let mask = unsafe { GetLogicalDrives() };
    let sys = system_drive();
    let mut st = state();
    st.released
        .retain(|l, t| t.elapsed() < RELEASE_GRACE && mask & bit(*l) != 0);
    st.refused.retain(|l| mask & bit(*l) != 0);
    let gone: Vec<char> = st
        .regs
        .keys()
        .copied()
        .filter(|l| mask & bit(*l) == 0)
        .collect();
    for l in gone {
        if let Some(r) = st.regs.remove(&l) {
            unregister(r);
        }
    }
    for i in 0..26u8 {
        let l = (b'A' + i) as char;
        if mask & (1 << i) == 0
            || l == sys
            || st.regs.contains_key(&l)
            || st.released.contains_key(&l)
            || st.refused.contains(&l)
        {
            continue;
        }
        match register(hwnd, l) {
            Ok(Some(r)) => {
                st.regs.insert(l, r);
            }
            Ok(None) => {}
            Err(()) => {
                st.refused.insert(l);
            }
        }
    }
}

/// `Ok(None)`: nothing to watch now (not a local disk, an empty card reader: try again later);
/// `Err`: the volume refuses to be watched.
fn register(hwnd: HWND, letter: char) -> Result<Option<Reg>, ()> {
    let root = format!("{letter}:\\");
    let rw = wide(&root);
    // removable, fixed (USB disks report as fixed), optical; not network/RAM/unknown
    // SAFETY: `rw` is NUL-terminated UTF-16 that outlives the call.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdrivetypew
    let t = unsafe { GetDriveTypeW(PCWSTR(rw.as_ptr())) };
    if !matches!(t, 2 | 3 | 5) {
        return Ok(None);
    }
    // SAFETY: `rw` is NUL-terminated UTF-16 that outlives the call; no access (the handle only
    // names the volume for the notification), every sharing mode; no security attributes, no
    // template.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
    let h = unsafe {
        CreateFileW(
            PCWSTR(rw.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    // empty card reader / no disc: try again on the next sync
    let Ok(h) = h else { return Ok(None) };
    let mut filter = DEV_BROADCAST_HANDLE {
        dbch_size: std::mem::size_of::<DEV_BROADCAST_HANDLE>() as u32,
        dbch_devicetype: DBT_DEVTYP_HANDLE.0,
        dbch_handle: h,
        ..Default::default()
    };
    // SAFETY: `hwnd` is the removal thread's window; `filter` is a live DEV_BROADCAST_HANDLE
    // with its size set, naming the handle opened just above.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerdevicenotificationw
    let n = unsafe {
        RegisterDeviceNotificationW(
            HANDLE(hwnd.0),
            std::ptr::from_mut(&mut filter).cast(),
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    };
    match n {
        Ok(n) => Ok(Some(Reg {
            handle: h.0 as isize,
            notify: n.0 as isize,
        })),
        Err(e) => {
            trace!("{letter}: can't watch for removal ({e}), not trying again");
            // SAFETY: the handle opened above, closed once.
            // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
            let _ = unsafe { CloseHandle(h) };
            Err(())
        }
    }
}

fn unregister(r: Reg) {
    // SAFETY: both were made by `register` and are let go of once (the registration is removed
    // from the state as it is unregistered).
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-unregisterdevicenotification
    // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
    unsafe {
        let _ = UnregisterDeviceNotification(HDEVNOTIFY(r.notify as *mut _));
        let _ = CloseHandle(HANDLE(r.handle as *mut _));
    }
}

fn letter_for(handle: isize, notify: isize) -> Option<char> {
    state()
        .regs
        .iter()
        .find(|(_, r)| r.handle == handle || r.notify == notify)
        .map(|(l, _)| *l)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            sync(hwnd);
            LRESULT(0)
        }
        WM_DEVICECHANGE => on_device_change(hwnd, wp.0 as u32, lp),
        // SAFETY: the arguments Windows gave this window procedure, passed on as they are.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-defwindowprocw
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn on_device_change(hwnd: HWND, event: u32, lp: LPARAM) -> LRESULT {
    let handle_info = || -> Option<(isize, isize)> {
        if lp.0 == 0 {
            return None;
        }
        // SAFETY: with these events a non-null `lp` points at a DEV_BROADCAST_HDR, valid for
        // the message.
        // https://learn.microsoft.com/windows/win32/devio/wm-devicechange
        let hdr = unsafe { &*(lp.0 as *const DEV_BROADCAST_HDR) };
        if hdr.dbch_devicetype != DBT_DEVTYP_HANDLE {
            return None;
        }
        // SAFETY: the header says DBT_DEVTYP_HANDLE: the whole DEV_BROADCAST_HANDLE is there.
        let h = unsafe { &*(lp.0 as *const DEV_BROADCAST_HANDLE) };
        Some((h.dbch_handle.0 as isize, h.dbch_hdevnotify.0 as isize))
    };
    match event {
        DBT_DEVICEQUERYREMOVE => {
            if let Some(letter) = handle_info().and_then(|(h, n)| letter_for(h, n)) {
                let_go(letter);
            }
            LRESULT(1) // allow
        }
        // the file system's word about a volume we hold a handle on (see the module's notes)
        DBT_CUSTOMEVENT => {
            let told = handle_info().and_then(|(h, n)| {
                // SAFETY: `handle_info` returned `Some`, so `lp` points at a
                // DEV_BROADCAST_HANDLE.
                let guid = unsafe { (*(lp.0 as *const DEV_BROADCAST_HANDLE)).dbch_eventguid };
                Some((letter_for(h, n)?, volume_word(guid.to_u128())?))
            });
            match told {
                Some((letter, VolumeWord::GetOutOfTheWay)) => let_go(letter),
                Some((letter, VolumeWord::ItStays)) => {
                    state().released.remove(&letter);
                    sync(hwnd);
                }
                None => {}
            }
            LRESULT(1)
        }
        DBT_DEVICEQUERYREMOVEFAILED => {
            // someone else still holds the drive: it stays, watch it again
            state().released.clear();
            sync(hwnd);
            LRESULT(1)
        }
        DBT_DEVICEREMOVECOMPLETE | DBT_DEVICEREMOVEPENDING | DBT_DEVICEARRIVAL => {
            sync(hwnd);
            LRESULT(1)
        }
        _ => LRESULT(1),
    }
}

/// What a volume's own notice asks of somebody who holds a handle on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VolumeWord {
    /// It is about to be locked or dismounted: every handle has to go, or the request fails.
    GetOutOfTheWay,
    /// The lock or dismount failed, or the lock was taken off, or it is mounted again: it can
    /// be watched again.
    ItStays,
}

/// The notice a `DBT_CUSTOMEVENT`'s identifier is; `None` for the many that say nothing about
/// handles (a label change, a size change, BitLocker's state). Pure.
fn volume_word(guid: u128) -> Option<VolumeWord> {
    let is = |g: windows::core::GUID| g.to_u128() == guid;
    if is(GUID_IO_VOLUME_LOCK) || is(GUID_IO_VOLUME_DISMOUNT) {
        Some(VolumeWord::GetOutOfTheWay)
    } else if is(GUID_IO_VOLUME_LOCK_FAILED)
        || is(GUID_IO_VOLUME_DISMOUNT_FAILED)
        || is(GUID_IO_VOLUME_UNLOCK)
        || is(GUID_IO_VOLUME_MOUNT)
    {
        Some(VolumeWord::ItStays)
    } else {
        None
    }
}

/// A drive is about to be ejected: when this process's working directory is on it, the
/// process leaves it for the user's profile (or the temporary folder). A process standing in a
/// folder of a disk is a handle on it that no window shows. Returns whether it moved.
///
/// From rustyfiles crates/rf-win/src/ownfolder.rs at 00303a5 (`leave_drive`).
fn leave_drive(letter: char) -> bool {
    let Ok(cwd) = std::env::current_dir() else {
        return false;
    };
    let s = cwd.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let mut c = s.chars();
    if !matches!((c.next(), c.next()), (Some(l), Some(':')) if l.eq_ignore_ascii_case(&letter)) {
        return false;
    }
    let to = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    std::env::set_current_dir(&to).is_ok()
}

/// Lets go of drive `letter` while the system waits for our answer: our own handle first, then
/// the app's callback (in Hold today only the name index lets go: it drops its watcher of the
/// drive; the panes' watches, size walks and previews do not yet), for a bounded time. The
/// drive is not watched again until the removal completes or fails, or the grace time passes.
fn let_go(letter: char) {
    if leave_drive(letter) {
        trace!("{letter}: is being removed; this process left its working directory on it");
    }
    {
        let mut st = state();
        if let Some(r) = st.regs.remove(&letter) {
            unregister(r);
        }
        st.released.insert(letter, Instant::now());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let called = {
        // (held only while the callback runs, on this thread: `start` only reads it)
        let cb = lock(CALLBACK.get_or_init(|| Mutex::new(None)));
        match cb.as_ref() {
            Some(f) => {
                f(letter, tx);
                true
            }
            None => false,
        }
    };
    if called && rx.recv_timeout(APP_WAIT).is_ok() {
        std::thread::sleep(SETTLE);
    }
}

/// Drive letters currently registered (for tests and diagnostics).
pub fn registered() -> Vec<char> {
    let mut v: Vec<char> = state().regs.keys().copied().collect();
    v.sort_unstable();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    /// A volume about to be locked or dismounted is let go of; a lock that failed or was taken
    /// off, and a mount, make it watched again; the other notices of a volume change nothing.
    #[test]
    fn a_lock_or_dismount_means_out_of_the_way_and_their_failure_means_it_stays() {
        use windows::Win32::UI::WindowsAndMessaging::{
            GUID_IO_VOLUME_CHANGE, GUID_IO_VOLUME_NAME_CHANGE,
        };
        assert_eq!(
            volume_word(GUID_IO_VOLUME_LOCK.to_u128()),
            Some(VolumeWord::GetOutOfTheWay)
        );
        assert_eq!(
            volume_word(GUID_IO_VOLUME_DISMOUNT.to_u128()),
            Some(VolumeWord::GetOutOfTheWay)
        );
        for g in [
            GUID_IO_VOLUME_LOCK_FAILED,
            GUID_IO_VOLUME_DISMOUNT_FAILED,
            GUID_IO_VOLUME_UNLOCK,
            GUID_IO_VOLUME_MOUNT,
        ] {
            assert_eq!(volume_word(g.to_u128()), Some(VolumeWord::ItStays));
        }
        assert_eq!(volume_word(GUID_IO_VOLUME_CHANGE.to_u128()), None);
        assert_eq!(volume_word(GUID_IO_VOLUME_NAME_CHANGE.to_u128()), None);
        assert_eq!(volume_word(0), None);
    }

    /// Simulates the system's removal query for one registered volume: the app callback runs,
    /// our handle is closed, and a failed removal registers the volume again.
    #[test]
    fn query_remove_releases_and_failed_removal_reregisters() {
        let (seen_tx, seen_rx) = std::sync::mpsc::channel::<char>();
        let seen_tx = Mutex::new(seen_tx);
        if let Some(ready) = start_inner(move |l, ack| {
            let _ = lock(&seen_tx).send(l);
            let _ = ack.send(());
        }) {
            let _ = ready.recv_timeout(Duration::from_secs(5));
        }
        let regs = registered();
        let Some(&letter) = regs.first() else {
            eprintln!("no non-system volume on this machine; skipped");
            return;
        };
        let (hwnd, handle, notify) = {
            let st = state();
            let r = &st.regs[&letter];
            (st.hwnd, r.handle, r.notify)
        };
        let mut msg = DEV_BROADCAST_HANDLE {
            dbch_size: std::mem::size_of::<DEV_BROADCAST_HANDLE>() as u32,
            dbch_devicetype: DBT_DEVTYP_HANDLE.0,
            dbch_handle: HANDLE(handle as *mut _),
            dbch_hdevnotify: HDEVNOTIFY(notify as *mut _),
            ..Default::default()
        };
        let hwnd = HWND(hwnd as *mut _);
        let lp = LPARAM(std::ptr::from_mut(&mut msg) as isize);
        // SAFETY: `hwnd` is the removal thread's window; `lp` points at a live
        // DEV_BROADCAST_HANDLE for the duration of the (synchronous) call.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendmessagew
        let r = unsafe {
            SendMessageW(
                hwnd,
                WM_DEVICECHANGE,
                Some(WPARAM(DBT_DEVICEQUERYREMOVE as usize)),
                Some(lp),
            )
        };
        assert_eq!(r.0, 1, "removal allowed");
        assert_eq!(
            seen_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            letter
        );
        assert!(!registered().contains(&letter), "handle released");
        // the periodic sync must not grab it again while the removal is pending
        // SAFETY: as above; WM_TIMER carries no pointer.
        unsafe { SendMessageW(hwnd, WM_TIMER, Some(WPARAM(1)), Some(LPARAM(0))) };
        assert!(!registered().contains(&letter));
        // SAFETY: as above.
        unsafe {
            SendMessageW(
                hwnd,
                WM_DEVICECHANGE,
                Some(WPARAM(DBT_DEVICEQUERYREMOVEFAILED as usize)),
                Some(lp),
            )
        };
        assert!(
            registered().contains(&letter),
            "watched again after a failed removal"
        );
    }
}
