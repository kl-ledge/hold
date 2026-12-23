// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! Listing a folder for the name index: each entry with its attributes, its reparse tag (a
//! cloud folder is told from a junction by it) and its file id (what the change journal knows
//! a folder by). Read with `GetFileInformationByHandleEx(FileIdExtdDirectoryInfo)` in 64 KiB
//! batches; where that class is not supported (some network or FAT volumes),
//! `FindFirstFileExW`, which has the tag but no id. No handle outlives the call.

use std::path::Path;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, GetLastError, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_EXTD_DIR_INFO, FILE_LIST_DIRECTORY,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FIND_FIRST_EX_LARGE_FETCH,
    FileIdExtdDirectoryInfo, FileIdExtdDirectoryRestartInfo, FindClose, FindExInfoBasic,
    FindNextFileW, GetFileInformationByHandleEx, OPEN_EXISTING, SYNCHRONIZE, WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

use crate::wide::long_path;

/// One entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The name, as spelled on the disk.
    pub name: String,
    /// `FILE_ATTRIBUTE_*`.
    pub attrs: u32,
    /// The reparse tag of a reparse point, 0 otherwise.
    pub reparse_tag: u32,
    /// The file id (on NTFS and ReFS the low 64 bits, what the change journal names); 0 when
    /// the fallback listed it.
    pub file_id: u64,
}

fn is_dot(name: &[u16]) -> bool {
    name == [u16::from(b'.')] || name == [u16::from(b'.'), u16::from(b'.')]
}

/// The entries of `dir` (without `.` and `..`); `None` when it cannot be read either way.
pub fn list_with_ids(dir: &Path) -> Option<Vec<Listed>> {
    match with_ids(dir) {
        Some(v) => Some(v),
        None => without_ids(dir),
    }
}

/// Closes a handle once, when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `CreateFileW` below and is closed once.
        // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The listing with file ids; `None` when the volume does not give them.
fn with_ids(dir: &Path) -> Option<Vec<Listed>> {
    let w = long_path(dir);
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; no security attributes, no
    // template; every sharing mode, so that nobody is kept from renaming or deleting. Only the
    // right to list (what the directory classes need) and to wait on the handle: a folder
    // whose ACL lets one list it but not read its permissions still gives its ids.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
    let h = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            (FILE_LIST_DIRECTORY | SYNCHRONIZE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .ok()
    .map(Owned)?;
    // u64 elements: the records hold 8-byte fields and must be 8-byte aligned
    let mut buf = vec![0u64; 8 * 1024];
    let bytes = std::mem::size_of_val(buf.as_slice());
    let mut out = Vec::new();
    let mut first = true;
    loop {
        let class = if first {
            FileIdExtdDirectoryRestartInfo
        } else {
            FileIdExtdDirectoryInfo
        };
        // SAFETY: `h` is an open folder handle; `buf` is a writable, 8-byte aligned buffer of
        // `bytes` bytes.
        // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex
        let r = unsafe {
            GetFileInformationByHandleEx(h.0, class, buf.as_mut_ptr().cast(), bytes as u32)
        };
        if r.is_err() {
            // SAFETY: the last error of the failed call just above.
            // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getlasterror
            let code = unsafe { GetLastError() };
            // only "no more entries" ends a listing (an empty root has not even `.`); any
            // other error, on the first batch or a later one, means "unreadable": a partial
            // listing would read as entries deleted
            return (code == ERROR_NO_MORE_FILES).then_some(out);
        }
        first = false;
        let base = buf.as_ptr().cast::<u8>();
        let mut off = 0usize;
        loop {
            if off + std::mem::size_of::<FILE_ID_EXTD_DIR_INFO>() > bytes {
                break;
            }
            // SAFETY: `off` is 0 or the sum of the records' `NextEntryOffset`, which Windows
            // keeps 8-byte aligned and inside the bytes it wrote; the header fits (checked).
            let info = unsafe { &*base.add(off).cast::<FILE_ID_EXTD_DIR_INFO>() };
            let len = info.FileNameLength as usize / 2;
            let name_at = off + std::mem::offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
            if name_at + len * 2 > bytes {
                break;
            }
            // SAFETY: the name's `FileNameLength` bytes follow the header inside the buffer
            // (checked above); UTF-16 is 2-byte aligned there. The pointer is taken from the
            // buffer's base, not from the one-element `FileName` array, so that reading past
            // that array stays inside the allocation it was derived from.
            let name = unsafe { std::slice::from_raw_parts(base.add(name_at).cast::<u16>(), len) };
            if !is_dot(name) {
                let id = &info.FileId.Identifier;
                out.push(Listed {
                    name: String::from_utf16_lossy(name),
                    attrs: info.FileAttributes,
                    reparse_tag: info.ReparsePointTag,
                    file_id: u64::from_le_bytes([
                        id[0], id[1], id[2], id[3], id[4], id[5], id[6], id[7],
                    ]),
                });
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            off += info.NextEntryOffset as usize;
        }
    }
}

/// The listing by `FindFirstFileExW`, without file ids.
fn without_ids(dir: &Path) -> Option<Vec<Listed>> {
    let mut pattern = long_path(&dir.join("*"));
    if pattern.last() != Some(&0) {
        pattern.push(0);
    }
    let mut data = WIN32_FIND_DATAW::default();
    let h = match crate::listing::find_first(
        &pattern,
        &mut data,
        FindExInfoBasic,
        FIND_FIRST_EX_LARGE_FETCH,
    ) {
        Ok(h) => h,
        Err(code) if code == ERROR_FILE_NOT_FOUND.0 => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut out = Vec::new();
    loop {
        let end = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = &data.cFileName[..end];
        if !is_dot(name) {
            out.push(Listed {
                name: String::from_utf16_lossy(name),
                attrs: data.dwFileAttributes,
                // (the tag of a reparse point, as FindFirstFileExW documents dwReserved0)
                reparse_tag: data.dwReserved0,
                file_id: 0,
            });
        }
        // SAFETY: `h` is the open search of this loop; `data` is a live WIN32_FIND_DATAW.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findnextfilew
        if unsafe { FindNextFileW(h, &mut data) }.is_err() {
            break;
        }
    }
    // SAFETY: the last error of the failed `FindNextFileW` that ended the loop.
    // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getlasterror
    let code = unsafe { GetLastError() };
    // SAFETY: closes the search opened above, once.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findclose
    let _ = unsafe { FindClose(h) };
    // (as above: only "no more entries" makes the listing complete)
    (code == ERROR_NO_MORE_FILES).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn temp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hold-index-dir-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lists_with_file_ids() {
        let d = temp("ids");
        std::fs::create_dir(d.join("Sous-dossier")).unwrap();
        std::fs::write(d.join("été.txt"), b"x").unwrap();
        let mut v = list_with_ids(&d).unwrap();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Sous-dossier", "été.txt"]);
        assert!(v[0].attrs & 0x10 != 0);
        // the temp folder is on NTFS on the CI: the ids are there, and the journal's
        assert!(v.iter().all(|e| e.file_id != 0), "{v:?}");
        assert_eq!(
            Some(v[0].file_id),
            crate::usn::file_id(&d.join("Sous-dossier"))
        );
        // an empty folder is an empty listing, not an unreadable one
        assert_eq!(list_with_ids(&d.join("Sous-dossier")), Some(Vec::new()));
        assert_eq!(list_with_ids(&d.join("absent")), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn falls_back_without_ids() {
        // (no FAT volume nor `subst` drive is sure to be there: the fallback is run straight)
        let d = temp("fallback");
        std::fs::write(d.join("a.txt"), b"x").unwrap();
        let v = without_ids(&d).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "a.txt");
        assert_eq!(v[0].file_id, 0);
        std::fs::remove_file(d.join("a.txt")).unwrap();
        assert_eq!(without_ids(&d), Some(Vec::new()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
