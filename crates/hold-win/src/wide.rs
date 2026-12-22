// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/wide.rs at 00303a5, adapted for Hold.

//! UTF-16 strings for Win32, and long paths.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

/// NUL-terminated UTF-16.
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// UTF-16 buffer (possibly NUL-terminated) → String.
pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Adds the `\\?\` prefix so paths longer than MAX_PATH work. With that prefix Windows
/// takes the path literally, so `/` separators are turned into backslashes first.
/// NUL-terminated.
pub fn long_path(p: &Path) -> Vec<u16> {
    let mut raw: Vec<u16> = p.as_os_str().encode_wide().collect();
    for c in raw.iter_mut() {
        if *c == u16::from(b'/') {
            *c = u16::from(b'\\');
        }
    }
    let bs = u16::from(b'\\');
    let has_prefix = raw.starts_with(&[bs, bs, u16::from(b'?'), bs]);
    let is_unc = raw.starts_with(&[bs, bs]);
    let mut out: Vec<u16> = Vec::with_capacity(raw.len() + 9);
    if has_prefix {
        out.extend_from_slice(&raw);
    } else if is_unc {
        out.extend(r"\\?\UNC".encode_utf16());
        out.extend_from_slice(&raw[1..]); // keep one leading backslash
    } else {
        out.extend(r"\\?\".encode_utf16());
        out.extend_from_slice(&raw);
    }
    out.push(0);
    out
}

/// [`long_path`] as a path, for `std::fs`. A plain path does not always open the file it
/// names: Windows drops the dots and spaces it ends with, and `a.txt.` opens `a.txt`.
pub fn verbatim(p: &Path) -> PathBuf {
    let mut long = long_path(p);
    long.pop(); // NUL
    OsString::from_wide(&long).into()
}

/// Whether `name` ends in a dot or a space, which Windows may drop from a plain path.
pub(crate) fn ends_in_dot_or_space(name: &OsStr) -> bool {
    matches!(name.as_encoded_bytes().last(), Some(b'.' | b' '))
}

/// Whether the shell, or a program, given the plain path `p` may open something else: a name
/// in it ends in a dot or a space.
pub(crate) fn may_name_another(p: &Path) -> bool {
    p.components()
        .any(|c| matches!(c, Component::Normal(name) if ends_in_dot_or_space(name)))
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

    #[test]
    fn long_paths_get_the_verbatim_prefix_once() {
        let text = |p: &str| from_wide(&long_path(Path::new(p)));
        assert_eq!(text(r"D:\Projets\berth"), r"\\?\D:\Projets\berth");
        assert_eq!(text("D:/Projets/berth"), r"\\?\D:\Projets\berth");
        assert_eq!(text(r"\\nas\partage\x"), r"\\?\UNC\nas\partage\x");
        assert_eq!(text(r"\\?\D:\x"), r"\\?\D:\x");
        assert_eq!(long_path(Path::new(r"D:\")).last(), Some(&0));
    }

    #[test]
    fn names_a_plain_path_loses_are_told() {
        for (path, lost) in [
            (r"C:\a.txt", false),
            (r"C:\a b\.git\..\a.txt", false),
            (r"C:\a.txt.", true),
            (r"C:\a.txt ", true),
            (r"C:\d.\a.txt", true),
            (r"\\nas\partage\d \a.txt", true),
            (r"C:\...\a.txt", true),
        ] {
            assert_eq!(may_name_another(Path::new(path)), lost, "{path}");
        }
        assert_eq!(verbatim(Path::new(r"D:\a.")).as_os_str(), r"\\?\D:\a.");
    }
}
