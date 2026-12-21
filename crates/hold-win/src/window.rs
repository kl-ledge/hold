// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/window.rs at 00303a5, adapted for Hold.

//! The main window's frame: Mica behind it, a dark or light frame, Windows 11's corners.
//!
//! From rustyfiles: `set_dark_mode` and `set_round_corners`, here returning their errors.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DWMWINDOWATTRIBUTE, DwmGetWindowAttribute, DwmSetWindowAttribute,
};

/// The material behind the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// Mica (`DWMSBT_MAINWINDOW`), the material of a main window.
    Mica,
    /// No material: the window draws its own opaque background.
    None,
}

/// Puts `backdrop` behind the window `hwnd`.
///
/// Returns `Ok(false)` without touching the window on a Windows that has no materials
/// (before Windows 11 22H2, see [`crate::osver::system_backdrops`]): the window stays
/// opaque there.
pub fn set_backdrop(hwnd: isize, backdrop: Backdrop) -> windows::core::Result<bool> {
    if !crate::osver::system_backdrops() {
        return Ok(false);
    }
    let value = match backdrop {
        Backdrop::Mica => DWMSBT_MAINWINDOW,
        Backdrop::None => DWMSBT_NONE,
    };
    set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &value)?;
    Ok(true)
}

/// The material DWM has for the window, as set by [`set_backdrop`]; for tests.
pub fn backdrop_of(hwnd: isize) -> windows::core::Result<DWM_SYSTEMBACKDROP_TYPE> {
    let mut value = DWMSBT_NONE;
    get_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &mut value)?;
    Ok(value)
}

/// Draws the window's frame (and the Mica tint) dark or light, to follow the theme.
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
    fn mica_reads_back_where_windows_has_it() {
        let window = TestWindow::new();
        let applied = set_backdrop(window.0, Backdrop::Mica).expect("set Mica");
        assert_eq!(applied, crate::osver::system_backdrops());
        if applied {
            assert_eq!(backdrop_of(window.0).expect("read"), DWMSBT_MAINWINDOW);
            set_backdrop(window.0, Backdrop::None).expect("remove Mica");
            assert_eq!(backdrop_of(window.0).expect("read"), DWMSBT_NONE);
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
}
