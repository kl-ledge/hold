// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/wide.rs at 00303a5, adapted for Hold.

//! UTF-16 strings for Win32, and long paths.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

/// NUL-terminated UTF-16.
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// UTF-16 buffer (possibly NUL-terminated) → String.
pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_ends_with_one_nul_and_reads_back() {
        let w = wide(r"D:\Projets\été");
        assert_eq!(w.last(), Some(&0));
        assert_eq!(from_wide(&w), r"D:\Projets\été");
        assert_eq!(from_wide(&[0x41, 0x42]), "AB");
    }
}
