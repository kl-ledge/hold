// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/menu_theme.rs at 00303a5, adapted for Hold.

//! The colours of Windows' own menus shown by Hold (the classic context menu): dark or light
//! as Hold is, instead of always light (rustyfiles issue 211).
//!
//! Windows has no documented call for it. Explorer, Notepad++ and many others use two
//! exports of `uxtheme.dll` that have no names, only numbers, and have stayed the same since
//! Windows 10 1903 (build 18362): 135, `SetPreferredAppMode(mode)`, the theme the process's
//! menus are drawn in, and 136, `FlushMenuThemes()`, which makes a change reach menus opened
//! from then on. Below build 18362 export 135 was another function, so nothing is called
//! there. A missing export is no error: the menus stay as Windows draws them.

use std::sync::atomic::{AtomicU8, Ordering};

/// What Hold wants: 0 follow the system's app theme, 1 light, 2 dark.
static WANTED: AtomicU8 = AtomicU8::new(0);
/// The mode last given to Windows (`u8::MAX`: none yet).
static GIVEN: AtomicU8 = AtomicU8::new(u8::MAX);

/// `SetPreferredAppMode`'s modes.
const FORCE_DARK: u8 = 2;
const FORCE_LIGHT: u8 = 3;

/// The first build where export 135 is `SetPreferredAppMode`.
const APP_MODE_BUILD: u32 = 18362;

/// Hold's theme: `Some(true)` dark, `Some(false)` light, `None` the system's app theme.
/// Cheap; nothing is called until a menu opens.
pub fn set_wanted(dark: Option<bool>) {
    WANTED.store(
        match dark {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        },
        Ordering::Relaxed,
    );
}

/// The mode for a wish (see [`set_wanted`]); the system's app theme is read only when the
/// wish is to follow it.
fn mode_for(wanted: u8, system_dark: impl FnOnce() -> bool) -> u8 {
    let dark = match wanted {
        1 => false,
        2 => true,
        _ => system_dark(),
    };
    if dark { FORCE_DARK } else { FORCE_LIGHT }
}

/// Whether apps are asked to use the dark theme (`AppsUseLightTheme` is 0); a missing value
/// is light, the system's default.
fn apps_use_dark() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key = crate::wide::wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = crate::wide::wide("AppsUseLightTheme");
    let mut light = 1u32;
    let mut len = 4u32;
    // SAFETY: both names are NUL-terminated UTF-16 that outlive the call; a DWORD is asked
    // for, into 4 bytes.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-reggetvaluew
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::PCWSTR(key.as_ptr()),
            windows::core::PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut len),
        )
    };
    read.is_ok() && light == 0
}

/// Call right before a menu of Windows' is opened: the process's menus are given Hold's
/// theme (nothing when it is the one given last time).
pub fn apply() {
    let mode = mode_for(WANTED.load(Ordering::Relaxed), apps_use_dark);
    if GIVEN.swap(mode, Ordering::Relaxed) == mode || crate::osver::build() < APP_MODE_BUILD {
        return;
    }
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    // SAFETY: uxtheme.dll is a system DLL that stays loaded; its exports 135 and 136 are,
    // from build 18362 on (checked above), `SetPreferredAppMode(i32) -> i32` and
    // `FlushMenuThemes()`, both `extern "system"`. An export without a name is asked for by
    // its number in the low word of the name pointer.
    // https://learn.microsoft.com/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress
    unsafe {
        let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        let set = GetProcAddress(ux, PCSTR(135usize as *const u8));
        let flush = GetProcAddress(ux, PCSTR(136usize as *const u8));
        if let (Some(set), Some(flush)) = (set, flush) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set(i32::from(mode));
            flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menus_follow_holds_theme_and_the_system_only_when_asked() {
        let never = || -> bool { panic!("the system's theme is not read") };
        assert_eq!(mode_for(2, never), FORCE_DARK);
        assert_eq!(mode_for(1, never), FORCE_LIGHT);
        assert_eq!(mode_for(0, || true), FORCE_DARK);
        assert_eq!(mode_for(0, || false), FORCE_LIGHT);
    }

    #[test]
    fn menu_dark_and_light() {
        // (this test process's own menus: none is open)
        set_wanted(Some(true));
        apply();
        assert_eq!(GIVEN.load(Ordering::Relaxed), FORCE_DARK);
        set_wanted(Some(false));
        apply();
        assert_eq!(GIVEN.load(Ordering::Relaxed), FORCE_LIGHT);
        set_wanted(None);
        apply();
        let system = if apps_use_dark() {
            FORCE_DARK
        } else {
            FORCE_LIGHT
        };
        assert_eq!(GIVEN.load(Ordering::Relaxed), system);
    }
}
