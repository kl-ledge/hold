// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/window.rs at 00303a5, adapted for Hold.

//! The main window's frame: a dark or light frame, Windows 11's corners; and whether it is in
//! front, or its taskbar button flashes instead; and the window that comes minimized, for a Hold
//! that runs without it.
//!
//! From rustyfiles: `set_dark_mode` and `set_round_corners`, here returning their errors.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DWMWINDOWATTRIBUTE, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetClassNameW,
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PostMessageW, SW_RESTORE, SW_SHOWMINNOACTIVE, ShowWindow, WM_CLOSE,
};
use windows::core::BOOL;

use crate::wide::from_wide;

/// Draws the window's frame dark or light, to follow the theme.
pub fn set_dark_frame(hwnd: isize, dark: bool) -> windows::core::Result<()> {
    let value = i32::from(dark);
    set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &value)
}

/// Whether the window's frame is dark, as set by [`set_dark_frame`]; for tests.
pub fn dark_frame_of(hwnd: isize) -> windows::core::Result<bool> {
    let mut value = 0i32;
    get_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &mut value)?;
    Ok(value != 0)
}

/// Asks for Windows 11's ordinary round corners (8 px at 100 %) on a window without the
/// system's frame. Ignored before Windows 11.
pub fn set_round_corners(hwnd: isize) -> windows::core::Result<()> {
    set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND)
}

/// The edge, in pixels, Windows keeps at the left, the right and the bottom of a window that can be
/// resized, on a screen at `scale` (1.5 at 150 %). It is not seen. It does not grow as the scale
/// does: 8 px at 100 %, 11 at 150 %.
pub fn resize_edge(scale: f64) -> i32 {
    use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
    use windows::Win32::UI::WindowsAndMessaging::{SM_CXPADDEDBORDER, SM_CXSIZEFRAME};
    let dpi = (scale * 96.0).round() as u32;
    // SAFETY: two numbers in, one out; no pointer. An unknown metric or scale gives 0.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getsystemmetricsfordpi
    unsafe {
        GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// Whether the window is the one in front, which has the keyboard.
pub fn is_front(hwnd: isize) -> bool {
    // SAFETY: no argument; the handle given, null at times, is only compared.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getforegroundwindow
    hwnd != 0 && unsafe { GetForegroundWindow() }.0 as isize == hwnd
}

/// Shows a hidden window minimized: its button comes in the taskbar, and what is in front stays
/// there with the keyboard.
pub fn show_minimized(hwnd: isize) {
    // SAFETY: a window's handle; an invalid one does nothing.
    // (what it returns is whether the window was visible, not an error)
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-showwindow
    let _ = unsafe { ShowWindow(HWND(hwnd as *mut _), SW_SHOWMINNOACTIVE) };
}

/// Opens a minimized window where it was, and makes it the active one if Windows lets it.
pub fn restore(hwnd: isize) {
    // SAFETY: as `show_minimized`.
    let _ = unsafe { ShowWindow(HWND(hwnd as *mut _), SW_RESTORE) };
}

/// A top-level window, as it is on the screen; for tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// Its handle.
    pub hwnd: isize,
    /// Its process.
    pub pid: u32,
    /// Its title.
    pub title: String,
    /// Its class, as its program named it.
    pub class: String,
    /// It is shown, minimized or not.
    pub visible: bool,
    /// It is minimized.
    pub minimized: bool,
}

/// The top-level windows of the desktop, those of other programs too, hidden or not; for tests.
pub fn top_windows() -> Vec<Seen> {
    unsafe extern "system" fn found(hwnd: HWND, all: LPARAM) -> BOOL {
        // SAFETY: the vector `top_windows` lends for the length of the enumeration, on this thread.
        let all = unsafe { &mut *(all.0 as *mut Vec<HWND>) };
        all.push(hwnd);
        true.into()
    }
    let mut all = Vec::<HWND>::new();
    let to = LPARAM(std::ptr::from_mut(&mut all) as isize);
    // SAFETY: `found` only pushes into `all`, which outlives the call.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enumwindows
    let _ = unsafe { EnumWindows(Some(found), to) };
    all.into_iter().map(seen).collect()
}

fn seen(hwnd: HWND) -> Seen {
    let (mut pid, mut title, mut class) = (0, [0u16; 256], [0u16; 256]);
    // SAFETY: a window gone meanwhile gives 0 or false; `pid`, `title` and `class` are live, and
    // the slices say how long they are.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getwindowtextw
    let (long, named, visible, minimized) = unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (
            GetWindowTextW(hwnd, &mut title),
            GetClassNameW(hwnd, &mut class),
            IsWindowVisible(hwnd).as_bool(),
            IsIconic(hwnd).as_bool(),
        )
    };
    Seen {
        hwnd: hwnd.0 as isize,
        pid,
        class: from_wide(&class[..named.max(0) as usize]),
        title: from_wide(&title[..long.max(0) as usize]),
        visible,
        minimized,
    }
}

/// Asks a window to close, as its button in the taskbar does; for tests.
pub fn ask_to_close(hwnd: isize) -> windows::core::Result<()> {
    // SAFETY: the message carries nothing; a window that is gone is an error.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-postmessagew
    unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) }
}

/// Flashes the window's taskbar button until the window comes to the front.
pub fn flash(hwnd: isize) {
    let how = FLASHWINFO {
        cbSize: size_of::<FLASHWINFO>() as u32,
        hwnd: HWND(hwnd as *mut _),
        dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
        uCount: 0,
        dwTimeout: 0,
    };
    // SAFETY: `how` is a live FLASHWINFO of the size it says; an invalid `hwnd` flashes nothing.
    // (what it returns is how the window was before, not an error)
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-flashwindowex
    let _ = unsafe { FlashWindowEx(&how) };
}

fn set_attribute<T>(
    hwnd: isize,
    attribute: DWMWINDOWATTRIBUTE,
    value: &T,
) -> windows::core::Result<()> {
    // SAFETY: `value` points to a live `T` of exactly the size passed, which is the type
    // DWM documents for `attribute` (an enum or BOOL, both 4 bytes). An invalid `hwnd`
    // makes DWM return an error, not undefined behaviour.
    // https://learn.microsoft.com/windows/win32/api/dwmapi/nf-dwmapi-dwmsetwindowattribute
    unsafe {
        DwmSetWindowAttribute(
            HWND(hwnd as *mut _),
            attribute,
            std::ptr::from_ref(value).cast(),
            std::mem::size_of::<T>() as u32,
        )
    }
}

fn get_attribute<T>(
    hwnd: isize,
    attribute: DWMWINDOWATTRIBUTE,
    value: &mut T,
) -> windows::core::Result<()> {
    // SAFETY: `value` is a writable `T` of exactly the size passed, the type DWM documents
    // for `attribute`.
    // https://learn.microsoft.com/windows/win32/api/dwmapi/nf-dwmapi-dwmgetwindowattribute
    unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd as *mut _),
            attribute,
            std::ptr::from_mut(value).cast(),
            std::mem::size_of::<T>() as u32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    /// A hidden top-level window of the system's STATIC class, destroyed on drop.
    struct TestWindow(isize);

    impl TestWindow {
        fn new() -> Self {
            // SAFETY: a top-level window of a system class with static NUL-terminated
            // names, no parent, menu, instance data or creation parameter.
            // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createwindowexw
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("hold-win test"),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    200,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("a test window");
            TestWindow(hwnd.0 as isize)
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: the window was created by this thread and is destroyed once.
            // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-destroywindow
            let _ = unsafe { DestroyWindow(HWND(self.0 as *mut _)) };
        }
    }

    #[test]
    fn dark_frame_reads_back() {
        let window = TestWindow::new();
        set_dark_frame(window.0, true).expect("dark");
        assert!(dark_frame_of(window.0).expect("read"));
        set_dark_frame(window.0, false).expect("light");
        assert!(!dark_frame_of(window.0).expect("read"));
    }

    #[test]
    fn round_corners_are_accepted() {
        let window = TestWindow::new();
        set_round_corners(window.0).expect("round corners");
    }

    #[test]
    fn a_hidden_window_is_not_in_front() {
        let window = TestWindow::new();
        flash(window.0);
        assert!(!is_front(window.0));
        assert!(!is_front(0), "whatever is in front, or nothing");
    }

    #[test]
    fn a_window_that_comes_minimized_leaves_the_front_alone() {
        let window = TestWindow::new();
        let now = || {
            top_windows()
                .into_iter()
                .find(|w| w.hwnd == window.0)
                .unwrap()
        };
        assert!(!now().visible);
        assert_eq!(now().title, "hold-win test");
        show_minimized(window.0);
        assert!(now().visible && now().minimized, "{:?}", now());
        assert!(!is_front(window.0));
    }

    #[test]
    fn the_unseen_edge_follows_the_scaling() {
        let (one, more) = (resize_edge(1.0), resize_edge(1.5));
        assert!((1..=20).contains(&one), "{one}");
        assert!(more > one && more < 2 * one, "{one}, {more}");
    }
}
