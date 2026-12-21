//! Opening a file with its default program, as a double click in Explorer does.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_NO_ASSOCIATION, GetLastError};
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Diagnostics::Debug::{
    FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS, FormatMessageW,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, PWSTR};

use crate::wide::{from_wide, long_path, wide};

/// Why a file did not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// No program is associated with the file's type.
    NoAssociation,
    /// Another failure: Windows' error code and its own message (in the system's language).
    Os {
        /// The `GetLastError` code.
        code: u32,
        /// Windows' message for it, trimmed; empty when it has none.
        message: String,
    },
}

/// The longest path the shell takes without the `\\?\` prefix (MAX_PATH less its NUL).
const MAX_SHELL_PATH: usize = 259;

/// Opens `path` with its default program (the default verb, without administrator rights),
/// and waits until the shell has handed it over (`SEE_MASK_NOASYNC`): call it on a worker
/// thread, never on the window's. Windows' own error dialogs are not shown
/// (`SEE_MASK_FLAG_NO_UI`): a failure comes back as an [`OpenError`] for the alert line.
///
/// A file of a type no program is registered for opens Windows' own "how do you want to open
/// this file?" dialog, as a double click in Explorer does (Windows 10 and 11 register a
/// handler for unknown types); [`OpenError::NoAssociation`] is left for a Windows that says
/// so (`ERROR_NO_ASSOCIATION`).
///
/// A path longer than the shell takes is handed over in its short (8.3) form when the volume
/// has one.
pub fn open_with_default(path: &Path) -> Result<(), OpenError> {
    let target = shell_path(path);
    let file = wide(&target);
    let folder = target.parent().map(wide);
    // SAFETY: initialises COM on this thread for the shell's handlers, as ShellExecuteEx asks;
    // balanced below by CoUninitialize when it succeeded.
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex
    let com =
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: folder
            .as_ref()
            .map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is a live SHELLEXECUTEINFOW of the size it says, its strings NUL-terminated
    // UTF-16 that outlive the call; a null verb is the default verb.
    // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw
    let opened = unsafe { ShellExecuteExW(&mut info) };
    // SAFETY: the last error of the call just above, read before anything else can set it.
    let code = unsafe { GetLastError() }.0;
    if com {
        // SAFETY: balances the successful CoInitializeEx above, on the same thread.
        // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-couninitialize
        unsafe { CoUninitialize() };
    }
    match opened {
        Ok(()) => Ok(()),
        Err(e) => Err(error_of(if code == 0 {
            e.code().0 as u32 & 0xFFFF
        } else {
            code
        })),
    }
}

/// The [`OpenError`] of a Windows error code.
fn error_of(code: u32) -> OpenError {
    if code == ERROR_NO_ASSOCIATION.0 {
        OpenError::NoAssociation
    } else {
        OpenError::Os {
            code,
            message: system_message(code),
        }
    }
}

/// The path to hand the shell: `path` itself, or its short form when it is too long and the
/// volume has one.
fn shell_path(path: &Path) -> PathBuf {
    if path.as_os_str().len() <= MAX_SHELL_PATH {
        return path.to_path_buf();
    }
    short_path(path)
        .filter(|s| s.as_os_str().len() <= MAX_SHELL_PATH)
        .unwrap_or_else(|| path.to_path_buf())
}

/// The 8.3 form of `path`, without the `\\?\` prefix; `None` when Windows has none to give.
fn short_path(path: &Path) -> Option<PathBuf> {
    let long = long_path(path);
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: `long` is NUL-terminated UTF-16; the slice tells the call how much it may write.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getshortpathnamew
        let n = unsafe { GetShortPathNameW(PCWSTR(long.as_ptr()), Some(&mut buf)) } as usize;
        if n == 0 {
            return None;
        }
        if n < buf.len() {
            let s = from_wide(&buf[..n]);
            let plain = match s.strip_prefix(r"\\?\UNC\") {
                Some(rest) => format!(r"\\{rest}"),
                None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
            };
            return Some(PathBuf::from(plain));
        }
        buf.resize(n, 0);
    }
}

/// Windows' message for an error code, in the system's language, trimmed.
pub fn system_message(code: u32) -> String {
    let mut buf = vec![0u16; 1024];
    // SAFETY: the system message table is read for `code`; `buf` is writable for the length
    // passed, and no insert arguments are given (FORMAT_MESSAGE_IGNORE_INSERTS).
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-formatmessagew
    let n = unsafe {
        FormatMessageW(
            FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
            None,
            code,
            0,
            PWSTR(buf.as_mut_ptr()),
            buf.len() as u32,
            None,
        )
    } as usize;
    from_wide(&buf[..n.min(buf.len())]).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_gives_windows_own_message() {
        let got = open_with_default(Path::new(r"C:\definitely\not\here\hold.txt"));
        match got {
            Err(OpenError::Os { code, message }) => {
                assert!(code == 2 || code == 3, "file or path not found: {code}");
                assert!(!message.is_empty());
            }
            other => panic!("{other:?}"),
        }
    }

    /// (not tried for real: Windows answers an unknown type with its "open with" dialog, which a test must not show)
    #[test]
    fn no_association_is_told_apart_from_other_failures() {
        assert_eq!(error_of(1155), OpenError::NoAssociation);
        assert!(matches!(error_of(5), OpenError::Os { code: 5, message } if !message.is_empty()));
    }

    #[test]
    fn system_messages_are_read() {
        assert!(!system_message(5).is_empty());
        assert_eq!(system_message(0xDEAD_BEEF), "");
    }

    #[test]
    fn short_paths_stand_in_for_long_ones() {
        assert_eq!(
            shell_path(Path::new(r"C:\x.txt")),
            PathBuf::from(r"C:\x.txt")
        );
        let dir = std::env::temp_dir().join(format!("hold-short-{}", std::process::id()));
        let mut deep = dir.clone();
        while deep.as_os_str().len() < 300 {
            deep.push("un-dossier-au-nom-assez-long");
        }
        std::fs::create_dir_all(&deep).unwrap();
        let file = deep.join("fichier.txt");
        std::fs::write(&file, b"x").unwrap();
        let shown = shell_path(&file);
        let _ = std::fs::remove_dir_all(&dir);
        // (a volume without 8.3 names keeps the long path)
        if shown != file {
            assert!(shown.as_os_str().len() <= MAX_SHELL_PATH, "{shown:?}");
            assert!(!shown.to_string_lossy().starts_with(r"\\?\"));
        }
    }
}
