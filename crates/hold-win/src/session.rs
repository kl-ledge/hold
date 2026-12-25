//! The end of the Windows session (shutting down, restarting, logging off) while Hold works on files.
//!
//! Windows asks each window first (`WM_QUERYENDSESSION`). A window that says no is named on Windows' own
//! screen, with the reason it gave; the person goes on, or gives up. Only a window that shows may say
//! no: Windows ends a program without one, told or not. So a hidden Hold says yes, and stops its work
//! on the message that follows (`WM_ENDSESSION`, the app's).
//! <https://learn.microsoft.com/windows/win32/shutdown/shutdown-changes-for-windows-vista>

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    ENDSESSION_CLOSEAPP, ENDSESSION_CRITICAL, IsWindowVisible, KillTimer, SetTimer, WM_ENDSESSION,
    WM_NCDESTROY, WM_QUERYENDSESSION, WM_TIMER,
};
use windows::core::PCWSTR;

use crate::trace::trace;
use crate::wide::wide;

/// Of the subclass, and of its timer.
const ID: usize = 0x484F_4C44;
/// How often it looks, once it has said no, whether the work is over.
const LOOK_MS: u32 = 500;

struct Guard {
    busy: Box<dyn Fn() -> bool>,
    reason: Vec<u16>,
}

/// While `busy`, the window `hwnd` says no to the end of the session, with `reason` for the person;
/// the reason goes once the work is over. Not to an installer that closes the program, nor to an end
/// that Windows says is forced. `false`: Windows refused, nothing is asked.
///
/// On the thread of the window, where `busy` is called too: it must not wait.
pub fn ask_while(hwnd: isize, busy: impl Fn() -> bool + 'static, reason: &str) -> bool {
    let guard = Box::into_raw(Box::new(Guard {
        busy: Box::new(busy),
        reason: wide(reason),
    }));
    // SAFETY: `guarded` is a subclass procedure that lives for the whole program; `guard` is a live
    // allocation, which `guarded` frees as the window goes.
    // https://learn.microsoft.com/windows/win32/api/commctrl/nf-commctrl-setwindowsubclass
    let set = unsafe { SetWindowSubclass(HWND(hwnd as *mut _), Some(guarded), ID, guard as usize) };
    if !set.as_bool() {
        // SAFETY: made by `Box::into_raw` just above, and given to nobody.
        drop(unsafe { Box::from_raw(guard) });
    }
    set.as_bool()
}

unsafe extern "system" fn guarded(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let guard = data as *const Guard;
    // SAFETY: `guard` is what `ask_while` gave with this procedure, freed only on WM_NCDESTROY, the
    // window's last message, once the procedure is removed; the rest are calls on this thread's own
    // window, with a NUL-terminated reason that Windows copies.
    // https://learn.microsoft.com/windows/win32/shutdown/wm-queryendsession
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-shutdownblockreasoncreate
    unsafe {
        match msg {
            WM_QUERYENDSESSION => {
                let why = lp.0 as u32;
                if why & (ENDSESSION_CLOSEAPP | ENDSESSION_CRITICAL) == 0
                    && IsWindowVisible(hwnd).as_bool()
                    && ((*guard).busy)()
                {
                    let reason = PCWSTR((*guard).reason.as_ptr());
                    if let Err(e) = ShutdownBlockReasonCreate(hwnd, reason) {
                        trace!("session: no reason given: {e}");
                    }
                    SetTimer(Some(hwnd), ID, LOOK_MS, None);
                    trace!("session: its end is refused, operations are under way");
                    return LRESULT(0);
                }
            }
            WM_TIMER if wp.0 == ID => {
                if !((*guard).busy)() {
                    said_no_more(hwnd);
                }
                return LRESULT(0);
            }
            // (given up)
            WM_ENDSESSION if wp.0 == 0 => said_no_more(hwnd),
            WM_NCDESTROY => {
                said_no_more(hwnd);
                let _ = RemoveWindowSubclass(hwnd, Some(guarded), ID);
                drop(Box::from_raw(guard.cast_mut()));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

/// Nothing holds the session any more.
fn said_no_more(hwnd: HWND) {
    // SAFETY: this thread's window; without a timer or a reason, both only say so.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-shutdownblockreasondestroy
    unsafe {
        let _ = KillTimer(Some(hwnd), ID);
        let _ = ShutdownBlockReasonDestroy(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use windows::Win32::System::Shutdown::ShutdownBlockReasonQuery;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SW_HIDE, SW_SHOWNOACTIVATE, SendMessageW, ShowWindow,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{PWSTR, w};

    fn reason(hwnd: HWND) -> Option<String> {
        let (mut text, mut long) = ([0u16; 300], 300);
        // SAFETY: a live buffer, and its length.
        unsafe { ShutdownBlockReasonQuery(hwnd, Some(PWSTR(text.as_mut_ptr())), &mut long) }
            .ok()
            .map(|()| crate::wide::from_wide(&text))
    }

    #[test]
    fn the_session_waits_for_a_window_that_works_and_for_no_other() {
        const WHY: &str = "Des opérations sont en cours.";
        // SAFETY: a system class, static strings; an empty window that is shown out of the way,
        // used and destroyed on this thread.
        let hwnd = unsafe {
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let (class, none) = (w!("STATIC"), w!(""));
            CreateWindowExW(
                ex, class, none, WS_POPUP, 0, 0, 0, 0, None, None, None, None,
            )
        }
        .unwrap();
        // SAFETY: as above.
        let show = |how| unsafe { ShowWindow(hwnd, how) };
        let send = |msg, wp, lp: u32| {
            // SAFETY: as above.
            unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wp)), Some(LPARAM(lp as isize))) }.0
        };
        let ask = |lp| send(WM_QUERYENDSESSION, 0, lp) != 0;
        let busy = Rc::new(Cell::new(false));
        let works = busy.clone();
        assert!(ask_while(hwnd.0 as isize, move || works.get(), WHY));

        let _ = show(SW_SHOWNOACTIVATE);
        assert!(ask(0), "nothing to wait for");
        busy.set(true);
        assert!(!ask(0) && reason(hwnd).as_deref() == Some(WHY));
        // given up
        send(WM_ENDSESSION, 0, 0);
        assert_eq!(reason(hwnd), None);
        // the work ends while Windows waits
        assert!(!ask(0));
        send(WM_TIMER, ID, 0);
        assert!(reason(hwnd).is_some(), "still at work");
        busy.set(false);
        send(WM_TIMER, ID, 0);
        assert_eq!(reason(hwnd), None);

        busy.set(true);
        assert!(ask(ENDSESSION_CLOSEAPP) && ask(ENDSESSION_CRITICAL));
        let _ = show(SW_HIDE);
        assert!(ask(0), "Windows does not let a hidden window refuse");
        // (its closure goes with the window)
        assert_eq!(Rc::strong_count(&busy), 2);
        // SAFETY: as above.
        unsafe { DestroyWindow(hwnd) }.unwrap();
        assert_eq!(Rc::strong_count(&busy), 1);
    }
}
