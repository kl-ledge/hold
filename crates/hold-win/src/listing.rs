// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/listing.rs at 00303a5, adapted for Hold.

//! Listing a folder with `FindFirstFileExW`, in batches, off the window's thread.
//!
//! Reduced for Hold: no localized folder names (`desktop.ini`) and no sync roots (an
//! entry keeps `link`, loses `cloud` and `label`); errors are [`ListError`] values, whose
//! French text the state writes.

use std::path::{Path, PathBuf};

use hold_core::entry::{Entry, EntryKind, attrs};
pub use hold_core::listing::ListError;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, ERROR_PATH_NOT_FOUND, FILETIME,
    GetLastError,
};
use windows::Win32::Storage::FileSystem::{
    FIND_FIRST_EX_FLAGS, FIND_FIRST_EX_LARGE_FETCH, FINDEX_INFO_LEVELS, FindClose, FindExInfoBasic,
    FindExInfoStandard, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

use crate::wide::{from_wide, long_path, verbatim};

/// Lists `dir` with the fastest Win32 path (basic info, large fetch) and streams entries to
/// `on_batch` in batches of `batch_size`, so that the first ones show at once. Returns how
/// many entries were listed.
///
/// `cancelled` is asked after each full batch; when it says yes the listing stops with
/// [`ListError::Cancelled`] (the batch just handed over is the last).
///
/// A share's server is asked first whether it answers at all ([`crate::netprobe`]): a
/// silent one gives [`ListError::ServerSilent`] in two seconds instead of Windows' own
/// timeout. A legacy junction (`C:\ProgramData\Application Data`) whose own listing is
/// denied is listed through its target. A server alone (`\\nas`) lists its shares, and
/// `\\wsl.localhost` the Linux distributions ([`crate::shares`]).
pub fn list_dir(
    dir: &Path,
    batch_size: usize,
    cancelled: &dyn Fn() -> bool,
    on_batch: &mut dyn FnMut(Vec<Entry>),
) -> Result<usize, ListError> {
    list_dir_opened(
        dir,
        batch_size,
        cancelled,
        &mut |_| {},
        &mut || {},
        on_batch,
    )
}

/// [`list_dir`], telling `on_step` each step on an SMB server ([`hold_core::listing::STEP_PROBE`],
/// [`hold_core::listing::STEP_SHARES`]) and calling `on_open` once Windows has opened the
/// folder, before its entries.
pub fn list_dir_opened(
    dir: &Path,
    batch_size: usize,
    cancelled: &dyn Fn() -> bool,
    on_step: &mut dyn FnMut(&'static str),
    on_open: &mut dyn FnMut(),
    on_batch: &mut dyn FnMut(Vec<Entry>),
) -> Result<usize, ListError> {
    if let Some(server) = hold_core::path::server(dir) {
        let found = crate::shares::list(dir, &server, on_step)?;
        on_open();
        let total = found.len();
        if total > 0 {
            on_batch(found);
        }
        return Ok(total);
    }
    match list_dir_here(dir, batch_size, cancelled, on_step, on_open, on_batch) {
        Err(ListError::AccessDenied) => match link_target(dir) {
            Some(target) if target != dir && target.is_dir() => {
                list_dir_here(&target, batch_size, cancelled, on_step, on_open, on_batch)
            }
            _ => Err(ListError::AccessDenied),
        },
        result => result,
    }
}

/// The folder a link or junction at `dir` points at. A relative target stands beside the link.
fn link_target(dir: &Path) -> Option<PathBuf> {
    let target = std::fs::read_link(verbatim(dir)).ok()?;
    Some(joined_target(dir, target))
}

fn joined_target(dir: &Path, target: PathBuf) -> PathBuf {
    if target.is_absolute() {
        target
    } else {
        dir.parent()
            .map_or(target.clone(), |parent| parent.join(target))
    }
}

/// One `FindFirstFileExW` on `pattern` (NUL-terminated UTF-16) into `data`; the error code
/// when it fails.
pub(crate) fn find_first(
    pattern: &[u16],
    data: &mut WIN32_FIND_DATAW,
    level: FINDEX_INFO_LEVELS,
    flags: FIND_FIRST_EX_FLAGS,
) -> Result<windows::Win32::Foundation::HANDLE, u32> {
    // SAFETY: `pattern` is NUL-terminated UTF-16 that outlives the call; `data` is a live
    // WIN32_FIND_DATAW, the type both info levels write; no search filter is passed.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findfirstfileexw
    let found = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            level,
            std::ptr::from_mut(data).cast(),
            FindExSearchNameMatch,
            None,
            flags,
        )
    };
    // SAFETY: reads the calling thread's last error, set by the call just above.
    // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getlasterror
    found.map_err(|_| unsafe { GetLastError() }.0)
}

fn list_dir_here(
    dir: &Path,
    batch_size: usize,
    cancelled: &dyn Fn() -> bool,
    on_step: &mut dyn FnMut(&'static str),
    on_open: &mut dyn FnMut(),
    on_batch: &mut dyn FnMut(Vec<Entry>),
) -> Result<usize, ListError> {
    // a sleeping or switched-off server: said in two seconds, not after Windows' own SMB timeout (21 s and more)
    if let Some(server) = crate::netprobe::server_of(dir) {
        on_step(hold_core::listing::STEP_PROBE);
        if !crate::netprobe::answers(&server) {
            return Err(ListError::ServerSilent);
        }
    }
    let mut pattern = long_path(dir);
    pattern.pop(); // NUL
    if pattern.last() != Some(&(b'\\' as u16)) {
        pattern.push(b'\\' as u16);
    }
    pattern.push(b'*' as u16);
    pattern.push(0);

    let mut data = WIN32_FIND_DATAW::default();
    let handle = match find_first(
        &pattern,
        &mut data,
        FindExInfoBasic,
        FIND_FIRST_EX_LARGE_FETCH,
    ) {
        Ok(h) => h,
        // Some volumes do not answer the quick form of this call (basic records, large fetch) and say "no more files" or "bad
        // parameter" for a root that does hold files (rustyfiles issue 3729). Asked once more the plain way before anything is
        // concluded.
        Err(code) if asks_again_plainly(code) => {
            match find_first(
                &pattern,
                &mut data,
                FindExInfoStandard,
                FIND_FIRST_EX_FLAGS(0),
            ) {
                Ok(h) => h,
                Err(code) => return classify_find_failure(dir, code),
            }
        }
        Err(code) => return classify_find_failure(dir, code),
    };

    on_open();
    let mut total = 0usize;
    let mut batch = Vec::with_capacity(batch_size.min(4096));
    let result = loop {
        if let Some(e) = to_entry(&data) {
            batch.push(e);
            if batch.len() >= batch_size {
                total += batch.len();
                on_batch(std::mem::replace(
                    &mut batch,
                    Vec::with_capacity(batch_size.min(4096)),
                ));
                if cancelled() {
                    break Err(ListError::Cancelled);
                }
            }
        }
        // SAFETY: `handle` is the open search of this loop; `data` is a live WIN32_FIND_DATAW.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findnextfilew
        if unsafe { FindNextFileW(handle, &mut data) }.is_err() {
            // SAFETY: the last error of the failed call just above.
            // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getlasterror
            let err = unsafe { GetLastError() };
            if err == ERROR_NO_MORE_FILES {
                break Ok(());
            }
            break Err(ListError::Os(err.0));
        }
    };
    // SAFETY: closes the search opened above, once.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findclose
    let _ = unsafe { FindClose(handle) };
    if !batch.is_empty() {
        total += batch.len();
        on_batch(batch);
    }
    result.map(|_| total)
}

/// The entry `name` in `dir` as [`list_dir`] would list it (the same source, the same fields):
/// `Ok(None)` when there is no such entry (deleted, renamed away), `Err` when it can't be told
/// (no access, the folder itself gone…). The name comes back as the disk spells it.
pub fn stat_entry(dir: &Path, name: &str) -> Result<Option<Entry>, ListError> {
    if name.is_empty() || name.contains(['*', '?', '\\', '/']) {
        return Err(ListError::InvalidName);
    }
    let pattern = long_path(&dir.join(name));
    let mut data = WIN32_FIND_DATAW::default();
    let handle = match find_first(&pattern, &mut data, FindExInfoBasic, FIND_FIRST_EX_FLAGS(0)) {
        Ok(h) => h,
        Err(code) if code == ERROR_FILE_NOT_FOUND.0 => return Ok(None),
        Err(code) if code == ERROR_PATH_NOT_FOUND.0 => return Err(ListError::NotFound),
        Err(code) if code == ERROR_ACCESS_DENIED.0 => return Err(ListError::AccessDenied),
        Err(code) => return Err(ListError::Os(code)),
    };
    // SAFETY: closes the search opened above, once.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findclose
    let _ = unsafe { FindClose(handle) };
    Ok(to_entry(&data))
}

/// A FILETIME (100 ns since 1601) as milliseconds since 1970; 0 stays 0 (unknown).
pub fn filetime_to_unix_ms(ft: u64) -> i64 {
    if ft == 0 {
        return 0;
    }
    (ft / 10_000) as i64 - 11_644_473_600_000
}

fn to_entry(d: &WIN32_FIND_DATAW) -> Option<Entry> {
    let name = from_wide(&d.cFileName);
    if name == "." || name == ".." {
        return None;
    }
    let a = d.dwFileAttributes;
    let kind = if a & attrs::DIRECTORY != 0 {
        EntryKind::Dir
    } else {
        EntryKind::File
    };
    let size = (u64::from(d.nFileSizeHigh) << 32) | u64::from(d.nFileSizeLow);
    let ft = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let mut e = Entry::new(
        &name,
        kind,
        if kind == EntryKind::Dir { 0 } else { size },
        filetime_to_unix_ms(ft(d.ftLastWriteTime)),
        a,
    );
    // (the find data carries a reparse point's tag in `dwReserved0`)
    e.link = a & attrs::REPARSE_POINT != 0 && is_link_tag(d.dwReserved0);
    Some(e)
}

/// Whether a failed first look is asked again the plain way (standard records, no large fetch): ERROR_NO_MORE_FILES, which a
/// first look should never give for a folder that holds something, and ERROR_INVALID_PARAMETER / ERROR_NOT_SUPPORTED /
/// ERROR_INVALID_FUNCTION, a file system that does not know the quick form.
pub(crate) fn asks_again_plainly(code: u32) -> bool {
    matches!(code, 18 | 87 | 50 | 1)
}

/// Whether the SMB share of `dir` refuses the session's account, before an operation goes
/// there: another account is then asked for. The deepest folder of `dir` that exists is looked
/// at, not the share's root, which a personal share (`\\nas\homes`) may not let list while the
/// folder written to is open (review-qa, PR 3). `false` off a share, on a silent server (the
/// operation says so itself), when that folder opens, and when it is denied below a root that
/// opens (that folder's own rights, which the operation reports). Blocks on the network: off the
/// window's thread.
pub fn share_refuses_account(dir: &Path) -> bool {
    let Some(share) = hold_core::path::root(dir) else {
        return false;
    };
    if !share.to_string_lossy().starts_with(r"\\") || hold_core::path::is_wsl(&share) {
        return false;
    }
    if crate::netprobe::server_of(&share).is_some_and(|s| !crate::netprobe::answers(&s)) {
        return false;
    }
    let mut at = dir.to_path_buf();
    loop {
        let mut data = WIN32_FIND_DATAW::default();
        let pattern = long_path(&at.join("*"));
        let code = match find_first(&pattern, &mut data, FindExInfoBasic, FIND_FIRST_EX_FLAGS(0)) {
            Ok(handle) => {
                // SAFETY: closes the search opened above, once.
                // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findclose
                let _ = unsafe { FindClose(handle) };
                return false;
            }
            Err(code) => code,
        };
        let root = hold_core::path::same(&at, &share);
        // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND: not there yet, its parent is looked at
        if matches!(code, 2 | 3) && !root {
            match at.parent() {
                Some(parent) => at = parent.to_path_buf(),
                None => return false,
            }
            continue;
        }
        // (denied to a folder of a share whose root opens: that folder's own rights)
        return refuses_the_account(&at, code);
    }
}

/// Whether `code`, the failure of `dir`, is its server refusing the account: said so, or access
/// denied to the share itself. Denied to a folder of a share that opens, it is that folder's own
/// rights, which another account is not asked for.
fn refuses_the_account(dir: &Path, code: u32) -> bool {
    let Some(share) = hold_core::path::root(dir) else {
        return false;
    };
    if !share.to_string_lossy().starts_with(r"\\") || hold_core::path::is_wsl(&share) {
        return false;
    }
    if code != ERROR_ACCESS_DENIED.0 {
        return crate::shares::wants_account(code);
    }
    if hold_core::path::same(&share, dir) {
        return true;
    }
    let mut data = WIN32_FIND_DATAW::default();
    let pattern = long_path(&share.join("*"));
    match find_first(&pattern, &mut data, FindExInfoBasic, FIND_FIRST_EX_FLAGS(0)) {
        Ok(handle) => {
            // SAFETY: closes the search opened above, once.
            // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findclose
            let _ = unsafe { FindClose(handle) };
            false
        }
        Err(code) => code == ERROR_ACCESS_DENIED.0 || crate::shares::wants_account(code),
    }
}

/// Classifies a failed `FindFirstFileExW` on `dir`, checking whether an optical or removable drive
/// has no media loaded only for the error codes that can mean empty media.
fn classify_find_failure(dir: &Path, code: u32) -> Result<usize, ListError> {
    use crate::drives::{DriveKind, has_no_media, kind_of};
    if refuses_the_account(dir, code) {
        return Err(ListError::Account);
    }
    let drive_root = is_drive_root(dir);
    let removable = |l| matches!(kind_of(l), DriveKind::Optical | DriveKind::Removable);
    let no_media = match code {
        21 => drive_letter(dir).is_some_and(removable),
        87 if drive_root => drive_letter(dir).is_some_and(|l| removable(l) && has_no_media(l)),
        _ => false,
    };
    // A file's path (typed in the path line, passed in): the state opens its folder with the
    // cursor on the file. Windows says ERROR_DIRECTORY, or a path error, depending on the
    // file system: the file itself is asked.
    if matches!(code, 3 | 123 | 161 | 267)
        && std::fs::metadata(verbatim(dir)).is_ok_and(|m| m.is_file())
    {
        return Err(ListError::NotADirectory);
    }
    // "Nothing matches" also comes for a folder that is not there at all (one missing level
    // under an existing one): told apart from an empty root by asking for the folder itself.
    if matches!(code, 2 | 18)
        && std::fs::metadata(verbatim(dir)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Err(ListError::NotFound);
    }
    find_failure(code, drive_root, no_media)
}

/// What a failed `FindFirstFileExW` on `dir` means for the listing: an empty folder (`Ok(0)`) or an error.
fn find_failure(code: u32, drive_root: bool, no_media: bool) -> Result<usize, ListError> {
    Err(match code {
        // ERROR_FILE_NOT_FOUND: an empty root. ERROR_NO_MORE_FILES: the same said another way (some volumes); it is the end of
        // a listing, never a failure.
        2 | 18 => return Ok(0),
        // ERROR_INVALID_FUNCTION / ERROR_UNRECOGNIZED_VOLUME on a drive's root: a blank CD or DVD, an empty disc to burn
        1 | 1005 if drive_root => return Ok(0),
        3 => ListError::NotFound,     // ERROR_PATH_NOT_FOUND
        5 => ListError::AccessDenied, // ERROR_ACCESS_DENIED
        // ERROR_INVALID_NAME / ERROR_DIRECTORY / ERROR_BAD_PATHNAME
        123 | 267 | 161 => ListError::InvalidName,
        // Empty CD/DVD drive, USB floppy, or empty card-reader slot: ERROR_NO_MEDIA_IN_DRIVE (1112),
        // ERROR_NOT_READY (21), or ERROR_INVALID_PARAMETER (87) on the root of an optical/removable drive with no media
        1112 => ListError::NoMedia,
        21 if no_media => ListError::NoMedia,
        87 if drive_root && no_media => ListError::NoMedia,
        // ERROR_NOT_READY (non-removable device not ready) / ERROR_DEV_NOT_EXIST
        21 | 55 => ListError::NotReady,
        // ERROR_BAD_NETPATH / ERROR_BAD_NET_NAME / ERROR_NETWORK_UNREACHABLE / ERROR_LOGON_FAILURE…
        53 | 67 | 1231 | 1222 | 64 => ListError::NetworkPath,
        e => ListError::Os(e),
    })
}

/// The drive letter of a local path (`D:\`, `D:\sub`, `\\?\D:\`), if it has one.
fn drive_letter(dir: &Path) -> Option<char> {
    let s = dir.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let b = s.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        .then(|| (b[0] as char).to_ascii_uppercase())
}

/// `C:\` (also `\\?\C:\`): the top of a drive.
fn is_drive_root(dir: &Path) -> bool {
    let s = dir.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let b = s.trim_end_matches('\\').as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// The reparse tags of a symbolic link and of a junction (or a volume mount point): the ones Explorer marks with its arrow.
fn is_link_tag(tag: u32) -> bool {
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
    matches!(tag, IO_REPARSE_TAG_MOUNT_POINT | IO_REPARSE_TAG_SYMLINK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A folder of its own under the temporary folder, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("hold-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a test folder");
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A blank disc's root lists as empty; only a drive's root, since the same code elsewhere is a real error.
    #[test]
    fn a_blank_disc_is_an_empty_drive() {
        assert_eq!(find_failure(1, true, false).ok(), Some(0));
        assert_eq!(find_failure(1005, true, false).ok(), Some(0));
        assert!(matches!(
            find_failure(1, false, false),
            Err(ListError::Os(1))
        ));
        assert!(matches!(
            find_failure(21, true, false),
            Err(ListError::NotReady)
        ));
        assert_eq!(find_failure(2, false, false).ok(), Some(0));
        assert_eq!(find_failure(18, true, false).ok(), Some(0));
        assert_eq!(find_failure(18, false, false).ok(), Some(0));
        assert!(
            asks_again_plainly(18)
                && asks_again_plainly(87)
                && asks_again_plainly(50)
                && asks_again_plainly(1)
        );
        assert!(!asks_again_plainly(5) && !asks_again_plainly(3) && !asks_again_plainly(2));
        assert!(
            is_drive_root(Path::new("E:"))
                && is_drive_root(Path::new(r"E:\"))
                && is_drive_root(Path::new(r"\\?\E:\"))
        );
        assert!(!is_drive_root(Path::new(r"E:\a")) && !is_drive_root(Path::new(r"\\server\share")));
    }

    /// Optical drives, USB floppies and empty card-reader slots with no media report `NoMedia`.
    #[test]
    fn an_empty_removable_or_optical_drive_reports_no_media() {
        assert!(matches!(
            find_failure(1112, true, false),
            Err(ListError::NoMedia)
        ));
        assert!(matches!(
            find_failure(1112, false, false),
            Err(ListError::NoMedia)
        ));
        assert!(matches!(
            find_failure(21, true, true),
            Err(ListError::NoMedia)
        ));
        assert!(matches!(
            find_failure(21, false, true),
            Err(ListError::NoMedia)
        ));
        assert!(matches!(
            find_failure(87, true, true),
            Err(ListError::NoMedia)
        ));
        assert!(matches!(
            find_failure(87, false, true),
            Err(ListError::Os(87))
        ));
        assert!(matches!(
            find_failure(87, true, false),
            Err(ListError::Os(87))
        ));
        assert!(matches!(
            find_failure(53, false, false),
            Err(ListError::NetworkPath)
        ));
        assert_eq!(drive_letter(Path::new("d:")), Some('D'));
        assert_eq!(drive_letter(Path::new(r"\\?\d:\sub")), Some('D'));
        assert_eq!(drive_letter(Path::new(r"\\server\share")), None);
    }

    #[test]
    fn filetimes_become_unix_milliseconds() {
        assert_eq!(
            filetime_to_unix_ms(125_911_584_000_000_000),
            946_684_800_000
        );
        assert_eq!(filetime_to_unix_ms(0), 0);
    }

    #[test]
    fn a_link_target_is_joined_to_the_links_parent() {
        let dir = Path::new(r"C:\ProgramData\Application Data");
        assert_eq!(
            joined_target(dir, r"C:\ProgramData".into()),
            Path::new(r"C:\ProgramData")
        );
        assert_eq!(
            joined_target(dir, r"..\Shared".into()),
            Path::new(r"C:\ProgramData\..\Shared")
        );
    }

    /// A junction is listed as a link; the plain folder beside it is not. A junction needs no rights to make.
    #[test]
    fn a_junction_is_listed_as_a_link() {
        let dir = TempDir::new("link");
        std::fs::create_dir_all(dir.0.join("real")).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(dir.0.join("joined"))
            .arg(dir.0.join("real"))
            .output()
            .is_ok_and(|o| o.status.success());
        if !made {
            eprintln!("mklink /J did not run here: skipped");
            return;
        }
        let mut seen = Vec::new();
        list_dir(&dir.0, 100, &|| false, &mut |b| seen.extend(b)).unwrap();
        let link_of = |n: &str| seen.iter().find(|e| &*e.name == n).map(|e| e.link);
        assert_eq!(
            (link_of("joined"), link_of("real")),
            (Some(true), Some(false))
        );
        let _ = std::fs::remove_dir(dir.0.join("joined"));
    }

    /// The plain path `a.` is `a` to Windows: the target read, and what a failure is told by,
    /// would be the other's.
    #[test]
    fn a_folder_ending_in_a_dot_is_asked_itself() {
        let dir = TempDir::new("dot");
        let long = verbatim(&dir.0);
        for (target, name) in [("ici", "a"), ("ailleurs", "a.")] {
            let made = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .args([dir.0.join("lien"), dir.0.join(target)])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
            std::fs::rename(long.join("lien"), long.join(name)).unwrap();
        }
        std::fs::write(dir.0.join("b"), b"un fichier").unwrap();
        std::fs::create_dir(dir.0.join("c")).unwrap();
        let targets = ["a", "a."].map(|name| link_target(&dir.0.join(name)));
        let failed = |name: &str, code| classify_find_failure(&dir.0.join(name), code);
        let failures = [failed("b.", 267), failed("c.", 2)];
        for name in ["a", "a."] {
            std::fs::remove_dir(long.join(name)).unwrap();
        }
        assert_eq!(
            targets,
            [Some(dir.0.join("ici")), Some(dir.0.join("ailleurs"))]
        );
        assert_eq!(
            failures,
            [Err(ListError::InvalidName), Err(ListError::NotFound)]
        );
    }

    #[test]
    fn a_thousand_files_come_in_batches_of_256() {
        let dir = TempDir::new("thousand");
        for i in 0..1000 {
            std::fs::write(dir.0.join(format!("f{i}.txt")), b"hello").unwrap();
        }
        let mut sizes = Vec::new();
        let mut all = Vec::new();
        let n = list_dir(&dir.0, 256, &|| false, &mut |b| {
            sizes.push(b.len());
            all.extend(b);
        })
        .unwrap();
        assert_eq!(n, 1000);
        assert_eq!(sizes, [256, 256, 256, 232]);
        assert!(
            all.iter().any(|e| &*e.name == "f7.txt"
                && e.size == 5
                && &*e.ext == "txt"
                && e.modified_ms > 0)
        );
    }

    #[test]
    fn a_listing_cancelled_after_its_first_batch_stops() {
        let dir = TempDir::new("cancel");
        for i in 0..1000 {
            std::fs::write(dir.0.join(format!("f{i}")), b"").unwrap();
        }
        let mut batches = 0;
        let got = list_dir(&dir.0, 256, &|| true, &mut |_| batches += 1);
        assert_eq!(got, Err(ListError::Cancelled));
        assert_eq!(batches, 1);
    }

    #[test]
    fn a_path_of_300_characters_is_listed() {
        let dir = TempDir::new("long");
        let mut deep = dir.0.clone();
        while deep.as_os_str().len() < 300 {
            deep.push("un-dossier-au-nom-assez-long");
        }
        std::fs::create_dir_all(&deep).expect("std makes long paths itself");
        std::fs::write(deep.join("au-fond.txt"), b"x").unwrap();
        assert!(deep.as_os_str().len() >= 300);
        let mut seen = Vec::new();
        assert_eq!(
            list_dir(&deep, 256, &|| false, &mut |b| seen.extend(b)),
            Ok(1)
        );
        assert_eq!(&*seen[0].name, "au-fond.txt");
        let found = stat_entry(&deep, "au-fond.txt").unwrap().expect("found");
        assert_eq!(found.size, 1);
    }

    #[test]
    fn system_volume_information_is_denied() {
        let r = list_dir(
            Path::new(r"C:\System Volume Information"),
            256,
            &|| false,
            &mut |_| {},
        );
        assert_eq!(r, Err(ListError::AccessDenied));
    }

    #[test]
    fn a_file_s_path_is_not_a_folder() {
        let dir = TempDir::new("file");
        let file = dir.0.join("rapport.pdf");
        std::fs::write(&file, b"x").unwrap();
        let r = list_dir(&file, 256, &|| false, &mut |_| {});
        assert_eq!(r, Err(ListError::NotADirectory));
    }

    #[test]
    fn a_missing_folder_is_not_found() {
        let r = list_dir(
            Path::new(r"C:\definitely\not\here\hold"),
            256,
            &|| false,
            &mut |_| {},
        );
        assert_eq!(r, Err(ListError::NotFound));
        assert_eq!(
            stat_entry(Path::new(r"C:\definitely\not\here\hold"), "x"),
            Err(ListError::NotFound)
        );
        // one missing level under a folder that exists
        let absent = std::env::temp_dir().join(format!("hold-absent-{}", std::process::id()));
        let r = list_dir(&absent, 256, &|| false, &mut |_| {});
        assert_eq!(r, Err(ListError::NotFound));
    }

    /// Before an operation into a folder: a local folder, WSL or a silent server never ask for
    /// an account (the operation says itself what fails).
    #[test]
    fn only_a_share_that_answers_can_refuse_the_account() {
        assert!(!share_refuses_account(&std::env::temp_dir()));
        assert!(!share_refuses_account(Path::new(
            r"\\wsl.localhost\Ubuntu\home"
        )));
        assert!(!share_refuses_account(Path::new(r"C:\")));
    }

    #[test]
    #[ignore = "real TCP to a documentation address: a VPN or a proxy on a TUN adapter answers it; run in ci-windows.yml"]
    fn a_silent_server_is_told_in_less_than_two_and_a_half_seconds() {
        // TEST-NET-1, a documentation address nobody answers
        let t = Instant::now();
        let r = list_dir(Path::new(r"\\192.0.2.1\x"), 256, &|| false, &mut |_| {});
        assert_eq!(r, Err(ListError::ServerSilent));
        assert!(
            t.elapsed() < Duration::from_millis(2500),
            "took {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn stat_entry_finds_one_entry_or_none() {
        let dir = TempDir::new("stat");
        std::fs::write(dir.0.join("Rapport.PDF"), b"12345").unwrap();
        let e = stat_entry(&dir.0, "rapport.pdf").unwrap().expect("found");
        assert_eq!(
            (&*e.name, e.size, &*e.ext),
            ("Rapport.PDF", 5, "pdf"),
            "the disk's spelling"
        );
        assert_eq!(stat_entry(&dir.0, "absent"), Ok(None));
        assert_eq!(stat_entry(&dir.0, "a*"), Err(ListError::InvalidName));
    }
}
