// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/usn.rs at 00303a5, adapted for Hold.

//! A volume's change journal (USN journal), read without administrator rights: which folders
//! changed since a point in time. The name index lists only those again, at start (what
//! changed while Hold was closed) and every second while it runs.
//!
//! `FSCTL_QUERY_USN_JOURNAL` works on any handle on the volume; the records are read with
//! `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` (Windows 10 1709+), which leaves the names out but
//! keeps the parent folder's file id: that is all the index needs, the folders are listed
//! again. A read starts at a record boundary: the journal's first USN or a `next` kept. Each
//! call opens its own handle and closes it before returning: nothing holds the drive.

use std::collections::HashSet;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
    GetVolumeInformationByHandleW, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, READ_USN_JOURNAL_DATA_V1,
    USN_JOURNAL_DATA_V0, USN_RECORD_V2,
};
use windows::core::PCWSTR;

use crate::wide::long_path;

/// Where a volume's journal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Journal {
    /// Changes when the journal is deleted and created again: older positions mean nothing.
    pub id: u64,
    /// The oldest record still kept (older ones were dropped as the journal wrapped).
    pub first: i64,
    /// Where the next record will go.
    pub next: i64,
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open` and is closed once.
        // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A handle on `path` (a folder or a file), for its attributes only.
fn open(path: &Path) -> Option<Handle> {
    let w = long_path(path);
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; no security attributes, no
    // template; every sharing mode, so that the folder can still be renamed or deleted.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .ok()
    .map(Handle)
}

/// Whether the volume holding `h` is ReFS. Its journal writes V3 records with 128-bit file
/// ids, which the index (64-bit ids, V2 records) cannot follow: such a volume is treated as
/// having no usable journal, and gets the watcher instead.
fn is_refs(h: &Handle) -> bool {
    let mut fs = [0u16; 32];
    // SAFETY: `h` is an open handle; `fs` is a writable buffer whose length the slice gives;
    // nothing else is asked.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationbyhandlew
    let ok = unsafe { GetVolumeInformationByHandleW(h.0, None, None, None, None, Some(&mut fs)) };
    ok.is_ok() && crate::wide::from_wide(&fs).eq_ignore_ascii_case("ReFS")
}

/// The journal of the volume `h` is on, when the index can read it (not ReFS: [`is_refs`]).
fn query_usable(h: &Handle) -> Option<Journal> {
    if is_refs(h) {
        return None;
    }
    query_open(h)
}

fn query_open(h: &Handle) -> Option<Journal> {
    let mut jd = USN_JOURNAL_DATA_V0::default();
    let mut got = 0u32;
    // SAFETY: `h` is an open handle on the volume; the out buffer is a live USN_JOURNAL_DATA_V0
    // whose size is given; no input buffer, no overlapped I/O.
    // https://learn.microsoft.com/windows/win32/api/winioctl/ni-winioctl-fsctl_query_usn_journal
    unsafe {
        DeviceIoControl(
            h.0,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some(std::ptr::from_mut(&mut jd).cast()),
            std::mem::size_of_val(&jd) as u32,
            Some(&mut got),
            None,
        )
    }
    .ok()?;
    Some(Journal {
        id: jd.UsnJournalID,
        first: jd.FirstUsn,
        next: jd.NextUsn,
    })
}

/// The journal of the volume holding `path`; `None` when it has none (FAT, exFAT, network,
/// journal turned off) or none the index can read (ReFS, whose records carry 128-bit ids).
pub fn journal(path: &Path) -> Option<Journal> {
    query_usable(&open(path)?)
}

/// Why changes since a kept position can't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    /// Another journal now, ours dropped records we hadn't seen, or too much changed: walk
    /// again.
    Lost,
    /// No journal, or the read failed.
    Unreadable,
}

/// File ids of the folders that had entries created, deleted, renamed or changed since `from`
/// (a `next` kept with journal `id`), and the journal's `next` after reading. More than `max`
/// folders is "too much changed", [`Gap::Lost`]: a walk is then cheaper.
pub fn changed_folders(
    path: &Path,
    id: u64,
    from: i64,
    max: usize,
) -> Result<(HashSet<u64>, i64), Gap> {
    let h = open(path).ok_or(Gap::Unreadable)?;
    let j = query_usable(&h).ok_or(Gap::Unreadable)?;
    if j.id != id || from < j.first || from > j.next {
        return Err(Gap::Lost);
    }
    let mut req = READ_USN_JOURNAL_DATA_V1 {
        StartUsn: from,
        ReasonMask: u32::MAX,
        ReturnOnlyOnClose: 0,
        Timeout: 0,
        BytesToWaitFor: 0,
        UsnJournalID: id,
        MinMajorVersion: 2,
        MaxMajorVersion: 2,
    };
    // u64 elements: the records are 8-byte aligned
    let mut buf = vec![0u64; 8 * 1024];
    let size = std::mem::size_of_val(buf.as_slice());
    let mut folders = HashSet::new();
    let mut at = from;
    while at < j.next {
        let mut got = 0u32;
        // SAFETY: `h` is an open handle on the volume; the input is a live
        // READ_USN_JOURNAL_DATA_V1 whose size is given; the out buffer is writable for `size`
        // bytes; no overlapped I/O.
        // https://learn.microsoft.com/windows/win32/api/winioctl/ni-winioctl-fsctl_read_unprivileged_usn_journal
        let r = unsafe {
            DeviceIoControl(
                h.0,
                FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
                Some(std::ptr::from_ref(&req).cast()),
                std::mem::size_of_val(&req) as u32,
                Some(buf.as_mut_ptr().cast()),
                size as u32,
                Some(&mut got),
                None,
            )
        };
        if r.is_err() {
            // records dropped while we read, or the journal was reset
            return Err(match query_open(&h) {
                Some(now) if now.id == id && at >= now.first => Gap::Unreadable,
                _ => Gap::Lost,
            });
        }
        let got = (got as usize).min(size);
        if got < 8 {
            break;
        }
        let bytes = buf.as_ptr().cast::<u8>();
        let next = buf[0] as i64;
        let mut off = 8usize;
        while off + std::mem::size_of::<USN_RECORD_V2>() <= got {
            // SAFETY: the header lies inside the `got` bytes Windows wrote (checked above);
            // read unaligned, without assuming more of the buffer.
            let rec: USN_RECORD_V2 =
                unsafe { std::ptr::read_unaligned(bytes.add(off).cast::<USN_RECORD_V2>()) };
            if rec.RecordLength == 0 {
                break;
            }
            if rec.MajorVersion == 2 {
                folders.insert(rec.ParentFileReferenceNumber);
                if folders.len() > max {
                    return Err(Gap::Lost);
                }
            }
            off += rec.RecordLength as usize;
        }
        if next <= at {
            break;
        }
        at = next;
        req.StartUsn = next;
    }
    Ok((folders, at))
}

/// The file id (as the journal names parents) of a file or folder.
pub fn file_id(path: &Path) -> Option<u64> {
    let h = open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `h` is an open handle; `info` is a live BY_HANDLE_FILE_INFORMATION.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle
    unsafe { GetFileInformationByHandle(h.0, &mut info) }.ok()?;
    Some((u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
}

/// Whether `path` (a folder) can be opened with no sharing at all: only when no other handle
/// with read, write or delete access is open on it. (A handle with only attribute access, as
/// [`open`]'s, takes no part in sharing and cannot be seen this way.)
#[cfg(test)]
pub(crate) fn opens_exclusively(path: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::{FILE_LIST_DIRECTORY, FILE_SHARE_MODE};
    let w = long_path(path);
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; no security attributes, no
    // template; the handle, when there is one, is closed by `Handle`'s drop.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map(Handle)
    .is_ok()
}

/// The number of handles this process has open.
#[cfg(test)]
fn handle_count() -> u32 {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let mut n = 0u32;
    // SAFETY: the pseudo handle of this process, which needs no closing; `n` is a live u32.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesshandlecount
    let _ = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
    n
}

/// Whether running `f` leaves no handle behind, by this process's handle count: unlike
/// [`opens_exclusively`] it also sees handles opened with attribute access only.
///
/// The tests share their process and run in parallel: other tests open and close handles
/// meanwhile (measured: a round's count moves by 8 or more either way during the full suite),
/// so one before/after pair can't be compared strictly. `f` runs once to warm up (Windows may
/// keep a few handles of a first use), then in 9 rounds of 64 calls. A leak of one handle per
/// call makes a round grow by about 64, no leak by about 0, each give or take the others'
/// noise: the median round, measured against half of that, tells them apart. `Err` gives each
/// round's growth.
#[cfg(test)]
pub(crate) fn leaves_no_handle(mut f: impl FnMut()) -> Result<(), Vec<i64>> {
    const CALLS: i64 = 64;
    f();
    let mut grown: Vec<i64> = (0..9)
        .map(|_| {
            let before = handle_count();
            for _ in 0..CALLS {
                f();
            }
            i64::from(handle_count()) - i64::from(before)
        })
        .collect();
    let report = grown.clone();
    grown.sort_unstable();
    if grown[grown.len() / 2] < CALLS / 2 {
        Ok(())
    } else {
        Err(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hold-usn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_new_file_shows_up_as_a_changed_folder() {
        let dir = temp("new");
        let Some(j) = journal(&dir) else {
            eprintln!("no change journal on this volume, skipped");
            return;
        };
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let (folders, next) = changed_folders(&dir, j.id, j.next, 100_000).unwrap();
        assert!(next > j.next);
        assert!(
            folders.contains(&file_id(&dir).unwrap()),
            "the temp folder is among the changed ones"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn foreign_journal_id_is_lost() {
        let dir = temp("foreign");
        let Some(j) = journal(&dir) else {
            eprintln!("no change journal on this volume, skipped");
            return;
        };
        assert_eq!(
            changed_folders(&dir, j.id ^ 1, j.next, 10).unwrap_err(),
            Gap::Lost
        );
        // a position past the journal's end, or before its first record
        assert_eq!(
            changed_folders(&dir, j.id, j.next + (1 << 40), 10).unwrap_err(),
            Gap::Lost
        );
        if j.first > 0 {
            assert_eq!(
                changed_folders(&dir, j.id, j.first - 1, 10).unwrap_err(),
                Gap::Lost
            );
        }
        // too much changed
        let sub: Vec<_> = (0..3).map(|i| dir.join(format!("d{i}"))).collect();
        let j = journal(&dir).unwrap();
        for s in &sub {
            std::fs::create_dir(s).unwrap();
            std::fs::write(s.join("x"), b"x").unwrap();
        }
        assert_eq!(
            changed_folders(&dir, j.id, j.next, 1).unwrap_err(),
            Gap::Lost
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rename_and_delete_show_up() {
        let dir = temp("rename");
        let sub = dir.join("sous");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join("a.txt"), b"x").unwrap();
        let Some(j) = journal(&dir) else {
            eprintln!("no change journal on this volume, skipped");
            return;
        };
        std::fs::rename(sub.join("a.txt"), sub.join("b.txt")).unwrap();
        let (folders, next) = changed_folders(&dir, j.id, j.next, 100_000).unwrap();
        assert!(folders.contains(&file_id(&sub).unwrap()));
        std::fs::remove_file(sub.join("b.txt")).unwrap();
        let (folders, _) = changed_folders(&dir, j.id, next, 100_000).unwrap();
        assert!(folders.contains(&file_id(&sub).unwrap()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn works_without_administrator_rights() {
        // SAFETY: no arguments; reads the calling process's token.
        // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-isuseranadmin
        let admin = unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool();
        if admin {
            eprintln!("this test runs elevated: what it proves needs a run without the rights");
        }
        let dir = temp("rights");
        let Some(j) = journal(&dir) else {
            eprintln!("no change journal on this volume, skipped");
            return;
        };
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        assert!(changed_folders(&dir, j.id, j.next, 100_000).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The count sees a handle with attribute access only left open (what an exclusive open
    /// cannot see).
    #[test]
    fn a_left_handle_is_counted() {
        let dir = temp("counted");
        let grown = leaves_no_handle(|| std::mem::forget(open(&dir).unwrap())).unwrap_err();
        assert!(grown.iter().filter(|&&g| g >= 32).count() >= 5, "{grown:?}");
        // (the leaked handles share delete: the folder goes once the process ends)
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_handle_left_on_the_root() {
        let dir = temp("handle");
        std::fs::create_dir(dir.join("sous")).unwrap();
        std::fs::write(dir.join("sous").join("a.txt"), b"x").unwrap();
        let root = dir.join("racine");
        std::fs::rename(dir.join("sous"), &root).unwrap();
        let index_ops = || {
            assert!(crate::index_dir::list_with_ids(&root).is_some());
            let _ = file_id(&root);
            if let Some(j) = journal(&root) {
                let _ = changed_folders(&root, j.id, j.first.max(j.next - 4096), 100_000);
            }
        };
        index_ops();
        // the handles of `open` (attribute access only) take no part in sharing: counted
        assert_eq!(leaves_no_handle(index_ops), Ok(()), "handles left behind");
        // an open with no sharing fails while any handle that lists, reads, writes or deletes
        // is still open on the folder (every handle here shares delete: a rename alone would
        // not tell)
        assert!(opens_exclusively(&root), "a handle is left on the root");
        let moved = dir.join("renommée");
        std::fs::rename(&root, &moved).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
