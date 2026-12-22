// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/osver.rs at 00303a5, adapted for Hold.

//! Which Windows this is, for the few things that are not there on every one: the context
//! menu's flags (`ctxmenu`) and the menus' theme (`menu_theme`). Reduced for Hold to the
//! build number.

use std::sync::OnceLock;

/// The first build of Windows 11 (21H2).
pub const WIN11_BUILD: u32 = 22000;

/// Windows' build number (19044 for Windows 10 21H2, 22621 for Windows 11 22H2), 0 when it
/// cannot be read. Read once.
///
/// From the registry and not `GetVersionEx`, which answers 9200 to a program without a
/// matching manifest entry.
pub fn build() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| read_build().unwrap_or(0))
}

/// Whether this is Windows 11 (build 22000 or later).
pub fn is_win11() -> bool {
    build() >= WIN11_BUILD
}

fn read_build() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = crate::wide::wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let value = crate::wide::wide("CurrentBuild");
    let mut buf = [0u16; 32];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: both names are NUL-terminated UTF-16 that outlive the call; `buf` holds `len`
    // bytes, and Windows writes at most that many.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-reggetvaluew
    let ok = unsafe {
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
    if ok.is_err() {
        return None;
    }
    crate::wide::from_wide(&buf).trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_tells_its_build() {
        assert!(
            build() >= 10240,
            "a Windows 10 or later build number: {}",
            build()
        );
    }
}
