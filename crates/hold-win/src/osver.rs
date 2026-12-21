// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/osver.rs at 00303a5, adapted for Hold.

//! Which Windows this is, for the few things that are not there on every one.
//!
//! Mica is one DWM attribute (`DWMWA_SYSTEMBACKDROP_TYPE`) that exists from Windows 11
//! 22H2 (build 22621) on. Below that Hold's window stays opaque.

use std::sync::OnceLock;

/// The first build that has `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2).
pub const SYSTEM_BACKDROP_BUILD: u32 = 22621;

/// Windows' build number (19044 for Windows 10 21H2, 22621 for Windows 11 22H2), 0 when
/// it cannot be read. Read once.
///
/// From the registry and not `GetVersionEx`, which answers 9200 to a program without a
/// matching manifest entry.
pub fn build() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| read_build().unwrap_or(0))
}

/// Whether this Windows gives a window a material (Mica). An unreadable build counts as
/// "yes": Hold is made for Windows 11, and the plain look is the exception to be sure of.
pub fn system_backdrops() -> bool {
    has_system_backdrops(build())
}

/// [`system_backdrops`] for a build number. Pure.
pub fn has_system_backdrops(build: u32) -> bool {
    build == 0 || build >= SYSTEM_BACKDROP_BUILD
}

fn read_build() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = crate::wide::wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let value = crate::wide::wide("CurrentBuild");
    let mut buf = [0u16; 32];
    let mut len = std::mem::size_of_val(&buf) as u32;
    // SAFETY: `key` and `value` are NUL-terminated UTF-16 that outlive the call; `buf` is
    // writable for `len` bytes, and `len` says so.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-reggetvaluew
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            windows::core::PCWSTR(key.as_ptr()),
            windows::core::PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if status.is_err() {
        return None;
    }
    crate::wide::from_wide(&buf).trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materials_start_with_windows_11_22h2() {
        for old in [17763, 19041, 19044, 19045, 22000] {
            assert!(!has_system_backdrops(old), "{old}");
        }
        for new in [22621, 22631, 26100, 26300] {
            assert!(has_system_backdrops(new), "{new}");
        }
        assert!(
            has_system_backdrops(0),
            "an unreadable build is taken for a Windows that has them"
        );
    }

    #[test]
    fn this_pc_tells_its_build() {
        assert!(
            build() >= 10240,
            "a Windows 10 or later build number: {}",
            build()
        );
    }
}
