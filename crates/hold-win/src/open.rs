//! Opening a file with its default program, as a double click in Explorer does.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_FILENAME_EXCED_RANGE, ERROR_NO_ASSOCIATION, GetLastError};
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Diagnostics::Debug::{
    FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS, FormatMessageW,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    AssocIsDangerous, ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC,
    SHELLEXECUTEINFOW, SHParseDisplayName, ShellExecuteExW,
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
/// has one, otherwise as the shell's own item (an ID list).
pub fn open_with_default(path: &Path) -> Result<(), OpenError> {
    with_com(|| {
        let target = target_of(path).ok_or_else(|| error_of(ERROR_FILENAME_EXCED_RANGE.0))?;
        let file = match &target {
            Target::Path(p) => Some(wide(p)),
            Target::IdList(_) => None,
        };
        // (the program starts in the file's folder; with an ID list in none, since a working
        // folder past MAX_PATH is refused)
        let folder = match &target {
            Target::Path(p) => p.parent().map(wide),
            Target::IdList(_) => None,
        };
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: file.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
            lpDirectory: folder
                .as_ref()
                .map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Target::IdList(list) = &target {
            info.fMask |= SEE_MASK_IDLIST;
            info.lpIDList = list.0.cast();
        }
        // SAFETY: `info` is a live SHELLEXECUTEINFOW of the size it says; its strings are
        // NUL-terminated UTF-16 and its ID list a valid PIDL, all outliving the call; a null
        // verb is the default verb.
        // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw
        let opened = unsafe { ShellExecuteExW(&mut info) };
        // SAFETY: the last error of the call just above, read before anything else can set it.
        // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getlasterror
        let code = unsafe { GetLastError() }.0;
        match opened {
            Ok(()) => Ok(()),
            Err(e) => Err(error_of(if code == 0 {
                e.code().0 as u32 & 0xFFFF
            } else {
                code
            })),
        }
    })
}

/// Whether Windows holds a file of this name for one that can run something, by its extension: its
/// own list, and what a policy adds to it.
pub fn is_dangerous(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let ext = wide(format!(".{ext}"));
    // SAFETY: `ext` is NUL-terminated UTF-16 that outlives the call, which only reads it.
    // https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-associsdangerous
    unsafe { AssocIsDangerous(PCWSTR(ext.as_ptr())) }.as_bool()
}

/// Runs `f` with COM initialised on this thread for the shell's handlers, as ShellExecuteEx
/// and SHParseDisplayName ask.
pub(crate) fn with_com<T>(f: impl FnOnce() -> T) -> T {
    // SAFETY: initialises COM on this thread; balanced below by CoUninitialize when it
    // succeeded (S_FALSE, already initialised, counts too).
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex
    let com =
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
    let result = f();
    if com {
        // SAFETY: balances the successful CoInitializeEx above, on the same thread.
        // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-couninitialize
        unsafe { CoUninitialize() };
    }
    result
}

/// What the shell is handed: a path it takes, or its own item for one it does not.
enum Target {
    Path(PathBuf),
    IdList(IdList),
}

/// A shell item ID list (PIDL), freed when dropped.
struct IdList(*mut ITEMIDLIST);

impl Drop for IdList {
    fn drop(&mut self) {
        // SAFETY: the list came from SHParseDisplayName, which allocates it for the caller,
        // and is freed once, here.
        // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-ilfree
        unsafe { ILFree(Some(self.0)) };
    }
}

/// How to hand `path` to the shell: itself when it is short enough, else its 8.3 form, else
/// the shell's item for it; `None` when none of them works.
fn target_of(path: &Path) -> Option<Target> {
    if path.as_os_str().len() <= MAX_SHELL_PATH {
        return Some(Target::Path(path.to_path_buf()));
    }
    if let Some(short) = short_path(path).filter(|s| s.as_os_str().len() <= MAX_SHELL_PATH) {
        return Some(Target::Path(short));
    }
    id_list(path).map(Target::IdList)
}

/// The shell's item for `path`, parsed from its `\\?\` form (the plain form past MAX_PATH
/// is not read whole), then from the plain one. COM must be initialised on the thread.
fn id_list(path: &Path) -> Option<IdList> {
    [long_path(path), wide(path)].into_iter().find_map(|name| {
        let mut list: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call; `list` receives a
        // PIDL the caller frees (IdList's Drop); no bind context and no attributes are asked.
        // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shparsedisplayname
        let parsed = unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut list, 0, None) };
        (parsed.is_ok() && !list.is_null()).then_some(IdList(list))
    })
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

    /// Windows' word on a type, held against what people open every day.
    #[test]
    fn windows_knows_the_dangerous_types_and_leaves_documents_alone() {
        for name in [
            "a.exe",
            "a.bat",
            "a.vbs",
            "a.LNK",
            "a.hta",
            "a.msi",
            "a.pdf.scr",
        ] {
            assert!(is_dangerous(name), "{name}");
        }
        let documents = "pdf doc docx docm xls xlsx xlsm ppt pptx odt ods rtf txt md csv log json \
            xml html htm svg jpg jpeg png gif webp bmp tif tiff heic psd ico mp3 wav flac m4a mp4 \
            mkv avi mov webm zip 7z rar tar gz epub cbz eml msg ics vcf ttf css c rs ts yml toml ini";
        let refused: Vec<&str> = documents
            .split_whitespace()
            .filter(|ext| is_dangerous(&format!("a.{ext}")))
            .collect();
        assert!(refused.is_empty(), "{refused:?}");
        assert!(!is_dangerous("LICENSE"));
    }

    #[test]
    fn system_messages_are_read() {
        assert!(!system_message(5).is_empty());
        assert_eq!(system_message(0xDEAD_BEEF), "");
    }

    #[test]
    fn long_paths_are_handed_over_in_a_form_the_shell_takes() {
        assert!(
            matches!(target_of(Path::new(r"C:\x.txt")), Some(Target::Path(p)) if p == Path::new(r"C:\x.txt"))
        );
        let dir = std::env::temp_dir().join(format!("hold-short-{}", std::process::id()));
        let mut deep = dir.clone();
        while deep.as_os_str().len() < 300 {
            deep.push("un-dossier-au-nom-assez-long");
        }
        std::fs::create_dir_all(&deep).unwrap();
        let file = deep.join("fichier.txt");
        std::fs::write(&file, b"x").unwrap();
        let (target, list) = with_com(|| (target_of(&file), id_list(&file)));
        let _ = std::fs::remove_dir_all(&dir);
        match target {
            Some(Target::Path(short)) => {
                assert!(short.as_os_str().len() <= MAX_SHELL_PATH, "{short:?}");
                assert!(!short.to_string_lossy().starts_with(r"\\?\"));
            }
            Some(Target::IdList(list)) => assert!(!list.0.is_null()),
            None => panic!("a path of 300 characters has neither a short form nor a shell item"),
        }
        // the shell item stands in whether the volume has 8.3 names or not
        assert!(list.is_some(), "no shell item for a path of 300 characters");
    }
}
