// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/sta.rs at 00303a5, adapted for Hold.

//! Long-lived single-threaded-apartment "shell threads", each with a message pump and a
//! hidden owner window. Context menus and the clipboard live on such threads, never on the
//! window's: a slow shell extension or a program that holds the clipboard must not freeze
//! Hold.
//!
//! Three threads, each for its own work so that one stuck call holds only its own kind
//! (rustyfiles issues 2115, 2712, 2713): the shell thread ([`run`], [`call`]), the clipboard
//! thread ([`run_clipboard`]) and the menu thread ([`run_menu`]), replaced by a fresh one when
//! a job holds it longer than [`MENU_STUCK_AFTER`]. Reduced for Hold: no drag and no preview
//! thread, no urgent jobs.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The window handle the jobs receive (a re-export, for the crates that hand jobs here).
pub use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW,
    RegisterClassW, TranslateMessage, WM_APP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use crate::ops::fileops::lock;
use crate::trace::trace;

type Job = Box<dyn FnOnce(HWND) + Send>;

struct ShellThread {
    hwnd: isize,
    queue: Mutex<VecDeque<Job>>,
    /// When the job running there began; `None` between jobs. Read by [`run_menu`] to tell
    /// a menu thread that is stuck.
    busy_since: Mutex<Option<Instant>>,
}

thread_local! {
    /// Set on the shell thread itself, so a [`call`] made from a job running there runs in
    /// place instead of waiting for itself.
    static ON_SHELL_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

static THREAD: OnceLock<ShellThread> = OnceLock::new();
/// The thread of [`run_clipboard`]: copy, cut and paste only.
static CLIPBOARD_THREAD: OnceLock<ShellThread> = OnceLock::new();
/// The threads of [`run_menu`]: context menus' own STA, where their sessions live. The last
/// one is the one in use; the ones before it got stuck in a job and were left behind (they
/// still finish their own queue if their job ever returns).
static MENU_THREADS: Mutex<Vec<&'static ShellThread>> = Mutex::new(Vec::new());
/// A menu thread busy with one job for longer than this is taken as stuck: the next menu
/// job gets a new thread.
pub const MENU_STUCK_AFTER: Duration = Duration::from_secs(3);
const WM_RUN: u32 = WM_APP + 1;

/// A window-message hook, installed while a context menu is open.
type MenuHook = Box<dyn Fn(u32, WPARAM, LPARAM) -> Option<LRESULT>>;

thread_local! {
    /// Window-message hook installed while a context menu is open (IContextMenu2/3
    /// forwarding: the shell's submenus fill and draw themselves through it).
    pub(crate) static MENU_HOOK: std::cell::RefCell<Option<MenuHook>> =
        const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_RUN {
        drain(hwnd);
        return LRESULT(0);
    }
    let hooked = MENU_HOOK.with(|h| h.borrow().as_ref().and_then(|f| f(msg, wp, lp)));
    if let Some(r) = hooked {
        return r;
    }
    // SAFETY: the window procedure's own arguments, handed on unchanged.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-defwindowprocw
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn drain(hwnd: HWND) {
    // (all the threads share this window procedure: the window says whose queue it is)
    let fixed = [THREAD.get(), CLIPBOARD_THREAD.get()]
        .into_iter()
        .flatten()
        .find(|t| t.hwnd == hwnd.0 as isize);
    let Some(t) = fixed.or_else(|| {
        lock(&MENU_THREADS)
            .iter()
            .copied()
            .find(|t| t.hwnd == hwnd.0 as isize)
    }) else {
        return;
    };
    loop {
        let job = lock(&t.queue).pop_front();
        match job {
            Some(j) => {
                *lock(&t.busy_since) = Some(Instant::now());
                j(hwnd);
                *lock(&t.busy_since) = None;
            }
            None => break,
        }
    }
}

fn start(name: &str, shell_thread: bool) -> ShellThread {
    let (tx, rx) = std::sync::mpsc::channel::<isize>();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            ON_SHELL_THREAD.with(|c| c.set(shell_thread));
            // SAFETY: OLE for this thread, which lives as long as Hold (never undone);
            // the class and the window are this thread's, `wndproc` lives for the whole
            // process, and the loop pumps this thread's messages until WM_QUIT.
            // https://learn.microsoft.com/windows/win32/api/ole2/nf-ole2-oleinitialize
            // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowexw
            unsafe {
                let _ = OleInitialize(None);
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let class = w!("Hold.ShellOwner");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: hinst.into(),
                    lpszClassName: class,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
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
                .unwrap_or_default();
                let _ = tx.send(hwnd.0 as isize);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .expect("spawn shell thread");
    // the caller waits here for the thread's OLE set-up and window: a start that takes long
    // is said, so a reported freeze can be matched to it (rustyfiles issue 3523)
    let asked = Instant::now();
    let hwnd = rx.recv().unwrap_or(0);
    let took = asked.elapsed();
    if took >= Duration::from_millis(200) {
        trace!(
            "sta: starting a shell thread took {} ms (the caller waited for it)",
            took.as_millis()
        );
    }
    ShellThread {
        hwnd,
        queue: Mutex::new(VecDeque::new()),
        busy_since: Mutex::new(None),
    }
}

/// Runs `f` on the shell STA thread. `f` receives the hidden owner window.
pub fn run(f: impl FnOnce(HWND) + Send + 'static) {
    post(
        THREAD.get_or_init(|| start("hold-shell-sta", true)),
        Box::new(f),
    );
}

/// Runs `f` on the clipboard thread: a thread like the shell thread (OLE, a message pump, a
/// hidden owner window that `f` receives, which owns what is put on the clipboard) for copy,
/// cut and paste only.
///
/// WHY (rustyfiles issue 2712): the clipboard's jobs queued on the shared shell thread, so
/// one call into another program that never returned there left Ctrl C, Ctrl X and Ctrl V
/// doing nothing for the rest of the session.
pub fn run_clipboard(f: impl FnOnce(HWND) + Send + 'static) {
    post(
        CLIPBOARD_THREAD.get_or_init(|| start("hold-clipboard-sta", false)),
        Box::new(f),
    );
}

/// Runs `f` on the menu thread: a thread like the shell thread that builds and runs the
/// context menus (their sessions, "Open with", the packaged apps' commands) and nothing
/// else. Everything that uses a menu session (build, fill, invoke) goes here together.
///
/// A handler that never returns would hold the menus for the rest of the session
/// (rustyfiles issue 2713), so a thread busy with one job for longer than
/// [`MENU_STUCK_AFTER`] is left behind and the next job starts a new menu thread.
pub fn run_menu(f: impl FnOnce(HWND) + Send + 'static) {
    let t = {
        let mut threads = lock(&MENU_THREADS);
        match threads.last().copied() {
            Some(t) if !is_stuck(*lock(&t.busy_since), Instant::now(), MENU_STUCK_AFTER) => t,
            last => {
                if last.is_some() {
                    trace!(
                        "menus: the menu thread has been busy with one job for over {} s; a new one takes the menus",
                        MENU_STUCK_AFTER.as_secs()
                    );
                }
                let fresh: &'static ShellThread = Box::leak(Box::new(start("hold-menu-sta", true)));
                threads.push(fresh);
                fresh
            }
        }
    };
    post(t, Box::new(f));
}

/// Runs `f`, a wait in which the thread `owner` belongs to keeps pumping its messages (an
/// open menu's own loop), without that wait counting toward [`MENU_STUCK_AFTER`]: a menu
/// left open a while is not a stuck thread, and the next menu job must not leave this
/// thread behind for a new one. `owner` is the window the job was given.
pub(crate) fn idle_while<R>(owner: HWND, f: impl FnOnce() -> R) -> R {
    let thread = lock(&MENU_THREADS)
        .iter()
        .copied()
        .find(|t| t.hwnd == owner.0 as isize);
    if let Some(t) = thread {
        *lock(&t.busy_since) = None;
    }
    let r = f();
    if let Some(t) = thread {
        *lock(&t.busy_since) = Some(Instant::now());
    }
    r
}

/// Whether a thread that began its current job at `since` (`None`: idle) is stuck by `now`.
fn is_stuck(since: Option<Instant>, now: Instant, limit: Duration) -> bool {
    since.is_some_and(|s| now.saturating_duration_since(s) > limit)
}

fn post(t: &ShellThread, job: Job) {
    lock(&t.queue).push_back(job);
    // SAFETY: posts to the thread's own hidden window, which lives as long as Hold; a
    // posted message carries no pointer.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-postmessagew
    unsafe {
        let _ = PostMessageW(Some(HWND(t.hwnd as *mut _)), WM_RUN, WPARAM(0), LPARAM(0));
    }
}

/// Runs `f` on the shell thread and waits for its answer, at most `limit`. `None` when the
/// thread did not get to it or did not finish in that time (the job still runs to its end
/// there; its answer is dropped).
pub fn call<R: Send + 'static>(
    limit: Duration,
    f: impl FnOnce() -> R + Send + 'static,
) -> Option<R> {
    if ON_SHELL_THREAD.with(|c| c.get()) {
        return Some(f());
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    run(move |_| {
        let _ = tx.send(f());
    });
    rx.recv_timeout(limit).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    /// The menu thread is one for the whole process: the tests that use it take turns.
    pub(crate) static MENU_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_clipboard_job_does_not_wait_for_the_work_of_the_shell_thread() {
        let (release, held) = std::sync::mpsc::channel::<()>();
        super::run(move |_| {
            let _ = held.recv_timeout(Duration::from_secs(30));
        });
        let (tx, rx) = std::sync::mpsc::channel();
        super::run_clipboard(move |owner| {
            let _ = tx.send(!owner.0.is_null());
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(20)),
            Ok(true),
            "the clipboard's job ran, with an owner window, while the shell thread was held"
        );
        let _ = release.send(());
    }

    #[test]
    fn a_menu_job_that_never_returns_does_not_hold_the_next_menus() {
        let _menus = super::lock(&MENU_TESTS);
        let now = std::time::Instant::now();
        assert!(!super::is_stuck(None, now, super::MENU_STUCK_AFTER), "idle");
        assert!(
            !super::is_stuck(
                Some(now),
                now + Duration::from_secs(1),
                super::MENU_STUCK_AFTER
            ),
            "a slow job is not stuck yet"
        );
        assert!(super::is_stuck(
            Some(now),
            now + Duration::from_secs(4),
            super::MENU_STUCK_AFTER
        ));
        let (release, held) = std::sync::mpsc::channel::<()>();
        let (begun, began) = std::sync::mpsc::channel();
        super::run_menu(move |_| {
            let _ = begun.send(());
            let _ = held.recv_timeout(Duration::from_secs(30));
        });
        began.recv_timeout(Duration::from_secs(20)).unwrap();
        std::thread::sleep(super::MENU_STUCK_AFTER + Duration::from_millis(400));
        let (tx, rx) = std::sync::mpsc::channel();
        super::run_menu(move |_| {
            let _ = tx.send(std::thread::current().name().map(str::to_string));
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(20))
                .ok()
                .flatten()
                .as_deref(),
            Some("hold-menu-sta"),
            "the next menu job ran on a new menu thread"
        );
        let _ = release.send(());
    }

    #[test]
    fn a_menu_left_open_a_while_is_not_a_stuck_thread() {
        let _menus = super::lock(&MENU_TESTS);
        // (a sleep stands for the open menu's own loop)
        let (tx, rx) = std::sync::mpsc::channel();
        let first = tx.clone();
        super::run_menu(move |owner| {
            super::idle_while(owner, || {
                std::thread::sleep(super::MENU_STUCK_AFTER + Duration::from_millis(400))
            });
            let _ = first.send(std::thread::current().id());
        });
        std::thread::sleep(super::MENU_STUCK_AFTER + Duration::from_millis(100));
        super::run_menu(move |_| {
            let _ = tx.send(std::thread::current().id());
        });
        let a = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let b = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(a, b, "the next menu job waited for the same thread");
    }

    #[test]
    fn a_call_gives_its_answer_and_a_call_from_inside_a_call_does_not_wait_for_itself() {
        assert_eq!(super::call(Duration::from_secs(10), || 6 * 7), Some(42));
        let nested = super::call(Duration::from_secs(10), || {
            super::call(Duration::from_secs(10), || "inner")
        });
        assert_eq!(nested, Some(Some("inner")));
        let slow = super::call(Duration::from_millis(30), || {
            std::thread::sleep(Duration::from_secs(2))
        });
        assert_eq!(slow, None, "too slow: no answer, and the thread lives on");
        assert_eq!(super::call(Duration::from_secs(10), || 1), Some(1));
    }
}
