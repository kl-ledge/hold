// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/fastrecycle.rs at 00303a5, adapted for Hold.
// (with the bin's settings from rf-win/src/organize.rs, the user's SID from
// rf-win/src/dock/startuser.rs and a folder's owner from rf-win/src/security.rs)

//! Sending items to the Recycle Bin in one rename each, the way the bin stores them, instead
//! of through the shell's engine.
//!
//! WHY: Windows' engine handles a folder file by file (it measures, checks and notes every
//! one), so 20,000 files took 47 s in File Explorer. On an NTFS drive the bin is a folder,
//! `X:\$Recycle.Bin\<user's SID>`: a recycled item is the item itself renamed to
//! `$R<6 characters><extension>` there, next to a small `$I<same>` file that says where it
//! came from, when, and how big it is. A rename within the drive is one step for a whole
//! folder. The items are then the bin's like any other: Explorer lists them, restores them,
//! and empties them, and Hold's undo finds them by that `$R` path (`recycle::restore_moved`).
//!
//! Taken only where nothing can go differently than with the shell's engine; everything else
//! is left to it (the caller passes what is returned): a fixed NTFS drive, a bin folder that
//! Windows has already made for this user, the bin switched on, and room for the items in
//! the bin's maximum size. An item that cannot be renamed (a file in use) is left to the
//! engine too, which says why. An item whose content lives only in the cloud is left to it
//! too: renaming it out of its sync folder would fetch the whole content first (rustyfiles
//! issue 2833).
//!
//! The `$I` format (version 2, Windows 10 and later): 8 bytes version (2), 8 bytes size in
//! bytes, 8 bytes deletion time (FILETIME, UTC), 4 bytes the path's length in UTF-16 units
//! with its ending NUL, then the path in UTF-16 with that NUL.
//!
//! Blocking: call from a worker thread.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{ERROR_FILE_EXISTS, HLOCAL, LocalFree};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW,
    MOVE_FILE_FLAGS, MoveFileExW,
};
use windows::core::{HRESULT, PCWSTR, PWSTR};

use super::bin_reads::{READS, What};
use super::fileops::{Tracker, hresult, lock, plain_key};
use crate::exact;
use crate::read::is_online_only;
use crate::trace::trace;
use crate::wide::{from_wide, long_path, may_name_another, wide};

/// The `$I` file's content for an item of `size` bytes that came from `original`, recycled
/// at `deleted` (FILETIME).
pub fn info_bytes(size: u64, deleted: u64, original: &str) -> Vec<u8> {
    let path: Vec<u16> = original.encode_utf16().chain(std::iter::once(0)).collect();
    let mut b = Vec::with_capacity(28 + path.len() * 2);
    b.extend_from_slice(&2u64.to_le_bytes());
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&deleted.to_le_bytes());
    b.extend_from_slice(&u32::try_from(path.len()).unwrap_or(u32::MAX).to_le_bytes());
    for u in path {
        b.extend_from_slice(&u.to_le_bytes());
    }
    b
}

/// The name an item gets in the bin, from six characters: `$R` + them + the item's
/// extension (as Windows names them; a folder with a dot in its name keeps that "extension"
/// too). Never one that ends in a dot or a space, which Windows would read as another.
pub fn bin_names(item: &Path, six: &str) -> (String, String) {
    let ext = (item.extension())
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let ext = ext.trim_end_matches(['.', ' ']);
    (format!("$R{six}{ext}"), format!("$I{six}{ext}"))
}

/// Six characters of the bin's alphabet (A-Z, 0-9) from a number.
fn six_of(mut n: u64) -> String {
    const A: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..6)
        .map(|_| {
            let c = A[(n % 36) as usize] as char;
            n /= 36;
            c
        })
        .collect()
}

fn attrs_of(m: &std::fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes()
}

/// Bytes in a file or a folder and everything under it (links and junctions are not
/// followed: their targets are not moved). The second answer says whether the item or
/// anything under it lives only in the cloud. Such a folder is not entered.
fn size_of(p: &Path) -> (u64, bool) {
    let Ok(m) = exact::symlink_metadata(p) else {
        return (0, false);
    };
    let cloud = is_online_only(attrs_of(&m));
    if !m.is_dir() || cloud {
        return (m.len(), cloud);
    }
    let mut total = 0;
    let mut cloud = false;
    let mut stack = vec![p.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = exact::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            // (on Windows the entry's metadata comes from the listing itself)
            let Ok(m) = e.metadata() else { continue };
            let entry_cloud = is_online_only(attrs_of(&m));
            cloud |= entry_cloud;
            if m.is_dir() && !m.file_type().is_symlink() && !entry_cloud {
                stack.push(e.path());
            } else {
                total += m.len();
            }
        }
    }
    (total, cloud)
}

/// [`size_of`] with a folder's subfolders shared among a few threads.
pub(crate) fn size_of_parallel(p: &Path) -> (u64, bool) {
    let Ok(m) = exact::symlink_metadata(p) else {
        return (0, false);
    };
    let cloud = is_online_only(attrs_of(&m));
    if !m.is_dir() || cloud {
        return (m.len(), cloud);
    }
    let Ok(rd) = exact::read_dir(p) else {
        return (0, false);
    };
    let mut total = 0;
    let mut cloud = false;
    let mut dirs = Vec::new();
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let entry_cloud = is_online_only(attrs_of(&m));
        cloud |= entry_cloud;
        if m.is_dir() && !m.file_type().is_symlink() && !entry_cloud {
            dirs.push(e.path());
        } else {
            total += m.len();
        }
    }
    let add = |(b, c): (u64, bool), (db, dc): (u64, bool)| (b + db, c || dc);
    let threads = std::thread::available_parallelism()
        .map_or(2, std::num::NonZero::get)
        .min(8)
        .min(dirs.len());
    if threads <= 1 {
        let (bytes, inner) = dirs.iter().map(|d| size_of(d)).fold((0, false), add);
        return (total + bytes, cloud || inner);
    }
    let groups: Vec<&[PathBuf]> = dirs.chunks(dirs.len().div_ceil(threads)).collect();
    let (bytes, inner) = std::thread::scope(|s| {
        let handles: Vec<_> = groups
            .into_iter()
            .map(|g| s.spawn(move || g.iter().map(|d| size_of(d)).fold((0, false), add)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or((0, false)))
            .fold((0, false), add)
    });
    (total + bytes, cloud || inner)
}

/// `X:\` of a plain drive-letter path, `None` for anything else (a share, a device path).
fn drive_root(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
        .then(|| format!("{}:\\", (b[0] as char).to_ascii_uppercase()))
}

fn is_ntfs(root: &str) -> bool {
    let w = wide(root);
    let mut fs = [0u16; 32];
    // SAFETY: `w` is a NUL-terminated root path; `fs` is a writable buffer whose length the
    // slice gives; the other answers are not asked for.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
    unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), None, None, None, None, Some(&mut fs)) }
        .is_ok()
        && from_wide(&fs).eq_ignore_ascii_case("NTFS")
}

/// Whether `path` is on a fixed drive (by its drive letter; a share is not).
pub(crate) fn on_fixed_drive(path: &Path) -> bool {
    let Some(root) = drive_root(path) else {
        return false;
    };
    let root = wide(root);
    // SAFETY: `root` is a NUL-terminated root path read during the call.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdrivetypew
    // (DRIVE_FIXED)
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == 3 }
}

/// What a drive's Recycle Bin is set to take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BinSettings {
    /// "Don't move files to the Recycle Bin. Remove files immediately when deleted."
    pub disabled: bool,
    /// The bin's maximum size in bytes, when the drive has a custom one.
    pub max_bytes: Option<u64>,
    /// The size of the drive (0 = unknown).
    pub drive_bytes: u64,
}

/// Would the bin take a file of this size? When the drive has no custom maximum the shell's
/// default is about a tenth of the drive; a bigger file is not recycled either, to be safe.
pub fn bin_accepts(s: BinSettings, size: u64) -> bool {
    if s.disabled {
        return false;
    }
    match (s.max_bytes, s.drive_bytes) {
        (Some(max), _) => size <= max,
        (None, 0) => true,
        (None, drive) => size <= drive / 10,
    }
}

/// Reads the Recycle Bin settings of the drive `path` is on (read only: nothing is written).
pub fn bin_settings(path: &Path) -> BinSettings {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut out = BinSettings::default();
    let Some(root) = drive_root(path) else {
        return out;
    };
    let root = wide(root);
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `root` is a NUL-terminated root path; the two answers are writable u64s.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdiskfreespaceexw
    let _ = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(root.as_ptr()),
            Some(&mut free),
            Some(&mut total),
            None,
        )
    };
    out.drive_bytes = total;
    // the group policy "Do not move deleted files to the Recycle Bin"
    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let policy_on = |root| {
        crate::drives::registry_dword(root, POLICY, "NoRecycleFiles").is_some_and(|v| v != 0)
    };
    if policy_on(HKEY_CURRENT_USER) || policy_on(HKEY_LOCAL_MACHINE) {
        out.disabled = true;
        return out;
    }
    // the per-drive settings live under the volume's GUID
    let mut name = [0u16; 64];
    // SAFETY: `root` is a NUL-terminated root path ending in a backslash, as the call wants;
    // `name` is a writable buffer whose length the slice gives.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumenameforvolumemountpointw
    if unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut name) }.is_ok() {
        let n = from_wide(&name);
        if let Some(guid) = n
            .split_once('{')
            .and_then(|(_, r)| r.split_once('}'))
            .map(|(g, _)| g)
        {
            let key = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{{{guid}}}"
            );
            let read = |value| crate::drives::registry_dword(HKEY_CURRENT_USER, &key, value);
            out.disabled = read("NukeOnDelete").is_some_and(|v| v != 0);
            out.max_bytes = read("MaxCapacity").map(|mb| u64::from(mb) * 1024 * 1024);
        }
    }
    out
}

/// Bytes in the bin folder `bin` (this user's on one drive), from its records: each `$I`
/// file gives the size of its item at byte 8. `None` when the folder can't be read.
fn held_in(bin: &Path) -> Option<u64> {
    use std::io::Read;
    let mut total = 0u64;
    for e in std::fs::read_dir(bin).ok()?.flatten() {
        if !e.file_name().to_string_lossy().starts_with("$I") {
            continue;
        }
        let mut head = [0u8; 16];
        if std::fs::File::open(e.path())
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok()
        {
            let mut size = [0u8; 8];
            size.copy_from_slice(&head[8..16]);
            total += u64::from_le_bytes(size);
        }
    }
    Some(total)
}

/// Bytes already in the bin of the drive `root`.
fn bin_size(root: &str) -> Option<u64> {
    use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    let w = wide(root);
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `w` is a NUL-terminated root path; `info` is writable with its size set.
    // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shqueryrecyclebinw
    unsafe { SHQueryRecycleBinW(PCWSTR(w.as_ptr()), &mut info) }.ok()?;
    Some(info.i64Size.max(0).cast_unsigned())
}

fn now_filetime() -> u64 {
    // SAFETY: no arguments; returns the time by value.
    // https://learn.microsoft.com/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemtimeasfiletime
    let f = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)
}

/// Whether `p` is a link or junction (a reparse point), not a plain folder.
fn is_reparse(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    exact::symlink_metadata(p).map_or(true, |m| {
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    })
}

/// Whether a bin folder's owner (`owner`, a SID string) is the user it belongs to (`user`),
/// the system or the Administrators group: what Windows sets. An unknown owner is refused.
fn owned_by_user_or_system(owner: Option<&str>, user: &str) -> bool {
    matches!(owner, Some(o) if o.eq_ignore_ascii_case(user) || o == "S-1-5-18" || o == "S-1-5-32-544")
}

/// The text of a SID ("S-1-5-21-...").
///
/// # Safety
///
/// `sid` points to a valid SID for the length of the call.
pub(crate) unsafe fn sid_string(sid: windows::Win32::Security::PSID) -> Option<String> {
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    let mut text = PWSTR::null();
    // SAFETY: `sid` is valid (the caller's promise); the text Windows allocates is read, then
    // freed with LocalFree as the documentation asks.
    // https://learn.microsoft.com/windows/win32/api/sddl/nf-sddl-convertsidtostringsidw
    unsafe {
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let s = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        s
    }
}

/// The signed-in user's SID, from the process's token.
pub(crate) fn current_sid() -> Option<String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = HANDLE::default();
    // SAFETY: the process's own pseudo handle; `token` receives a handle closed below.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocesstoken
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let mut need = 0u32;
    // SAFETY: the first call only says how big the answer is (no buffer).
    // https://learn.microsoft.com/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut need) };
    let sid = (need > 0 && need <= 4096)
        .then(|| {
            // (8-byte aligned: TOKEN_USER holds a pointer)
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            // SAFETY: `buf` is writable, aligned for TOKEN_USER and `need` bytes long; once the
            // call succeeded it holds a TOKEN_USER whose SID points inside `buf`, which lives
            // until the text is made.
            unsafe {
                GetTokenInformation(
                    token,
                    TokenUser,
                    Some(buf.as_mut_ptr().cast()),
                    need,
                    &mut need,
                )
                .ok()?;
                let user = &*buf.as_ptr().cast::<TOKEN_USER>();
                sid_string(user.User.Sid)
            }
        })
        .flatten();
    // SAFETY: the handle OpenProcessToken gave, closed once.
    // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
    let _ = unsafe { CloseHandle(token) };
    sid
}

/// The owner of a file or folder, as a SID string (`S-1-5-...`).
fn owner_sid(path: &Path) -> Option<String> {
    use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
    let name = wide(path);
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `name` is a NUL-terminated path; `owner` points into the descriptor `sd`, which
    // Windows allocates and which is freed with LocalFree once the owner's text is made.
    // https://learn.microsoft.com/windows/win32/api/aclapi/nf-aclapi-getnamedsecurityinfow
    unsafe {
        let r = GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            &mut sd,
        );
        if r.0 != 0 {
            return None;
        }
        let out = if owner.0.is_null() {
            None
        } else {
            sid_string(owner)
        };
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        out
    }
}

/// This user's bin folder on the drive `root` (`X:\`), when it is one this way is sure for:
/// it exists (Windows makes it the first time something is recycled there), neither it nor
/// `$Recycle.Bin` is a link to elsewhere, and it is owned by this user or the system (a
/// private report to rustyfiles: another local user who made that folder first would have
/// had the recycled items renamed into a folder they control).
pub(crate) fn user_bin(root: &str) -> Option<PathBuf> {
    let sid = current_sid()?;
    let bin = PathBuf::from(format!(r"{root}$Recycle.Bin\{sid}"));
    if !bin.is_dir() {
        return None;
    }
    let top = PathBuf::from(format!(r"{root}$Recycle.Bin"));
    if is_reparse(&top)
        || is_reparse(&bin)
        || !owned_by_user_or_system(owner_sid(&bin).as_deref(), &sid)
    {
        trace!(
            "recycle: the Recycle Bin folder of {root} is not the one Windows makes; the shell's engine recycles"
        );
        return None;
    }
    Some(bin)
}

/// Before each new look at the items that refused their rename, the batch waits this long: at
/// most 200 ms in all, and only when something was refused.
const AGAIN_AFTER: [std::time::Duration; 3] = [
    std::time::Duration::ZERO,
    std::time::Duration::from_millis(50),
    std::time::Duration::from_millis(150),
];

/// Waits `wait`, looking at the cancel flag every few milliseconds; whether it was not cancelled.
fn wait_unless_cancelled(tracker: &Tracker, wait: std::time::Duration) -> bool {
    const TICK: std::time::Duration = std::time::Duration::from_millis(10);
    let end = std::time::Instant::now() + wait;
    loop {
        if tracker.cancelled() {
            return false;
        }
        let left = end.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(TICK));
    }
}

/// How many items are renamed into the bin at once, at most, and how many make a thread worth it.
const THREADS: usize = 4;
const PER_THREAD: usize = 8;

#[cfg(test)]
std::thread_local! {
    /// Set by a test: on this thread [`recycle`] does nothing, as with a bin that is nearly full.
    pub(crate) static GIVES_BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Sends what it can of `paths` to the Recycle Bin by renaming (see the module notes) and
/// returns the rest, for the shell's engine. Each item done is added to `tracker.results` as
/// (original, its `$R` path), as the engine does; one that is no longer what the asker saw goes in
/// `tracker.changed` and stays where it is. One that refuses its rename is tried again after the
/// others, up to three times ([`AGAIN_AFTER`]). Nothing at all is done (all of `paths`
/// come back) when the drive or the bin is not one this way is sure for.
pub fn recycle(paths: &[PathBuf], tracker: &Arc<Tracker>) -> Vec<PathBuf> {
    let all = || paths.to_vec();
    #[cfg(test)]
    if GIVES_BACK.get() {
        return all();
    }
    let Some(root) = paths.first().and_then(|p| drive_root(p)) else {
        return all();
    };
    if paths
        .iter()
        .any(|p| drive_root(p).as_deref() != Some(root.as_str()))
        || !on_fixed_drive(Path::new(&root))
        || !is_ntfs(&root)
    {
        return all();
    }
    let Some(bin) = user_bin(&root) else {
        return all();
    };
    let bin_lower = format!(r"{root}$recycle.bin").to_lowercase();
    if paths
        .iter()
        .any(|p| p.to_string_lossy().to_lowercase().starts_with(&bin_lower) || p.parent().is_none())
    {
        return all();
    }
    let sizes: Vec<(u64, bool)> = paths.iter().map(|p| size_of_parallel(p)).collect();
    let settings = bin_settings(Path::new(&root));
    let records = || READS.read(&bin, What::Records, true, || held_in(&bin));
    let windows = || READS.read(&bin, What::Windows, true, || bin_size(&root));
    let Some(already) = records().or_else(windows) else {
        return all();
    };
    let adding: u64 = sizes
        .iter()
        .filter(|(_, cloud)| !cloud)
        .map(|(size, _)| size)
        .sum();
    if !bin_accepts(settings, already + adding) {
        return all();
    }

    let deleted = now_filetime();
    let seed = deleted ^ u64::from(std::process::id()).rotate_left(32);
    let count = u32::try_from(paths.len()).unwrap_or(u32::MAX);
    let (next, over) = (AtomicUsize::new(0), AtomicU32::new(0));
    let ends: Mutex<Vec<End>> = Mutex::new(paths.iter().map(|_| End::Untried).collect());
    // (the `try`th look at item `i`: its own names in the bin each time)
    let attempt = |i: usize, p: &Path, size: u64, try_: u64| {
        let original = p.to_string_lossy();
        let original = original.strip_prefix(r"\\?\").unwrap_or(&original);
        let at = (i as u64).wrapping_add(try_.wrapping_mul(paths.len() as u64));
        let mut seed = seed.wrapping_add(at.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let end = recycle_one(p, original, size, deleted, &bin, &mut seed, tracker);
        if let End::Binned { is_dir, .. } = end {
            notify_gone(p, is_dir);
        }
        lock(&ends)[i] = end;
    };
    let work = || {
        while !tracker.cancelled() {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let (Some(p), Some(&(size, cloud))) = (paths.get(i), sizes.get(i)) else {
                break;
            };
            (tracker.on_progress)(
                count,
                over.load(Ordering::Relaxed),
                p.file_name().map(|n| n.to_string_lossy().into_owned()),
            );
            // (what is only in the cloud is the shell's engine's: renaming it into the bin would
            // fetch it first)
            if !cloud {
                attempt(i, p, size, 0);
            }
            over.fetch_add(1, Ordering::Relaxed);
        }
    };
    // Windows' rename into the bin waits, over ten milliseconds a file where an antivirus looks at
    // it: several at once
    let threads = threads_for(paths);
    std::thread::scope(|s| {
        for _ in 1..threads {
            // (one that does not start leaves its share to the others)
            let _ = std::thread::Builder::new().spawn_scoped(s, work);
        }
        work();
    });
    // A file held a moment refuses its rename (an antivirus reads a file just written): those
    // refused are looked at again, after the others, before the engine has them. The first time at
    // once (the others were the wait), then after short waits, for all of them together: the wait
    // is the batch's, never a file's.
    for (round, wait) in (1..).zip(AGAIN_AFTER) {
        let again: Vec<usize> = (lock(&ends).iter().enumerate())
            .filter(|(i, end)| matches!(end, End::Left(_)) && sizes.get(*i).is_some_and(|s| !s.1))
            .map(|(i, _)| i)
            // (one gone is not held: no wait for it)
            .filter(|i| exact::symlink_metadata(&paths[*i]).is_ok())
            .collect();
        if again.is_empty() || !wait_unless_cancelled(tracker, wait) {
            break;
        }
        for i in again {
            if tracker.cancelled() {
                break;
            }
            attempt(i, &paths[i], sizes[i].0, round);
        }
    }
    // (told in the order they were given)
    let mut rest = Vec::new();
    let mut any = false;
    for (p, end) in paths.iter().zip(lock(&ends).drain(..)) {
        match end {
            End::Binned { path, .. } => {
                any = true;
                lock(&tracker.results).push((p.clone(), path));
            }
            End::Changed => {}
            // (the engine could only do it with the rights it would ask for)
            End::Left(why) if tracker.quiet => {
                lock(&tracker.failures).push((why, Some(p.clone())));
            }
            End::Left(_) | End::Untried => rest.push(p.clone()),
        }
    }
    (tracker.on_progress)(
        count,
        u32::try_from(paths.len() - rest.len()).unwrap_or(u32::MAX),
        None,
    );
    if any {
        notify_bin();
    }
    rest
}

/// How many threads rename `paths`: one, in their order, when a path is given twice or is under
/// another one, for what becomes of one then depends on the other.
fn threads_for(paths: &[PathBuf]) -> usize {
    let threads = (paths.len() / PER_THREAD).clamp(1, THREADS);
    if threads == 1 {
        return 1;
    }
    let keys: Vec<String> = paths.iter().map(|p| plain_key(p)).collect();
    let mut known = HashSet::new();
    let apart = keys.iter().all(|k| known.insert(k.as_str()))
        && keys.iter().all(|k| {
            k.match_indices('\\')
                .all(|(at, _)| !known.contains(&k[..at]))
        });
    if apart { threads } else { 1 }
}

/// Whether Windows is sure not to put an item of `size` bytes in the Recycle Bin, with the
/// drive's bin `settings` and whether the drive is a fixed one: the bin is switched off, the
/// item is bigger than the bin's set maximum, or the drive has no bin (a network or
/// removable drive). Only what is sure: a drive without a set maximum says nothing.
pub fn bin_refuses(settings: BinSettings, fixed: bool, size: u64) -> bool {
    !fixed || settings.disabled || settings.max_bytes.is_some_and(|max| size > max)
}

/// Whether Windows will not recycle at least one of `paths` (see [`bin_refuses`]). Reads
/// the bin's settings and the items' sizes: not for the window's thread.
pub fn bin_refuses_any(paths: &[PathBuf]) -> bool {
    let mut refuses = refusals();
    paths.iter().any(|p| refuses(p))
}

/// Those of `paths` that Windows will not recycle ([`bin_refuses_any`]), in their order.
pub fn bin_refused(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut refuses = refusals();
    paths.iter().filter(|p| refuses(p)).cloned().collect()
}

/// Why an agent's item does not go to the bin ([`not_for_bin`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotForBin {
    /// The bin never takes it: no bin there, or the item is larger than all of it.
    Never,
    /// With what the bin holds and what goes with it, it does not fit: Windows would make room by
    /// deleting the oldest items for good.
    NoRoom,
    /// Its size, the bin's, or what the bin holds could not be read.
    Unmeasured,
}

/// Items that do not go to the bin, and why.
pub type Refused = Vec<(PathBuf, NotForBin)>;

/// An item for a drive's bin, as [`verdicts`] judges it.
#[derive(Debug, Clone)]
struct ForBin {
    root: String,
    /// The most the bin holds.
    room: Option<u64>,
    /// What it holds now.
    held: Option<u64>,
    size: Option<u64>,
}

/// Those of `paths` the bin is not sure to take and to keep with all it holds, and why, in their
/// order: for an agent, who is to have nothing deleted for good, neither one of them nor what the
/// person put there before. More than [`bin_refused`] says: what each drive's bin holds and all the
/// items of that drive count together, against the size the bin really has ([`agent_room`]), and what
/// is not known refuses. An item that is gone is not told: nothing of it goes there.
///
/// Reads the size of everything in `paths`: not for the window's thread. Once `stop` says so, it
/// ends, and what it gives is nothing to go by.
pub fn not_for_bin(paths: &[PathBuf], stop: &dyn Fn() -> bool) -> Refused {
    // (its room, and what it holds)
    type Bin = Result<(Option<u64>, Option<u64>), NotForBin>;
    let mut drives: HashMap<String, Bin> = HashMap::new();
    let mut look = |p: &PathBuf| {
        let root = drive_root(p).ok_or(NotForBin::Never)?;
        let bin = drives.entry(root.clone()).or_insert_with(|| {
            let settings = match on_fixed_drive(p) {
                true => bin_settings(p),
                false => return Err(NotForBin::Never),
            };
            if settings.disabled {
                return Err(NotForBin::Never);
            }
            Ok((agent_room(settings, policy_room()), held(&root)))
        });
        let (room, held) = (*bin)?;
        let size = measure(p, stop);
        Ok(ForBin {
            root,
            room,
            held,
            size,
        })
    };
    let looked: Vec<_> = paths.iter().map(&mut look).collect();
    (paths.iter().zip(verdicts(&looked)))
        .filter_map(|(p, why)| Some((p.clone(), why?)))
        .collect()
}

/// Which of the items `looked` at do not go to the bin, and why.
fn verdicts(looked: &[Result<ForBin, NotForBin>]) -> Vec<Option<NotForBin>> {
    let mut asked: HashMap<&str, u64> = HashMap::new();
    for item in looked.iter().flatten() {
        let all = asked.entry(&item.root).or_default();
        *all = all.saturating_add(item.size.unwrap_or(0));
    }
    let why = |item: &Result<ForBin, NotForBin>| {
        let item = match item {
            Ok(item) => item,
            Err(why) => return Some(*why),
        };
        let (Some(room), Some(held), Some(size)) = (item.room, item.held, item.size) else {
            return Some(NotForBin::Unmeasured);
        };
        if size > room {
            return Some(NotForBin::Never);
        }
        let all = held.saturating_add(asked[item.root.as_str()]);
        (all > room).then_some(NotForBin::NoRoom)
    };
    looked.iter().map(why).collect()
}

/// The most the bin with these settings holds, for an agent; `None` when nothing tells. Without a
/// set size it is Windows' own: a tenth of the first 40 GB of the drive, a twentieth of the rest,
/// in whole MB. (Not documented; it is to the MB the `MaxCapacity` Windows wrote by itself for two
/// drives, of 487,109 MB and about 2.9 million.) `policy`: the percentage of the drive a group
/// policy gives, when it is less.
fn agent_room(settings: BinSettings, policy: Option<u32>) -> Option<u64> {
    const MB: u64 = 1024 * 1024;
    const FIRST: u64 = 40 * 1024;
    let drive = (settings.drive_bytes > 0).then_some(settings.drive_bytes / MB);
    let room = match settings.max_bytes {
        Some(max) => max,
        None => {
            let drive = drive?;
            (drive.min(FIRST) / 10 + drive.saturating_sub(FIRST) / 20) * MB
        }
    };
    match policy {
        Some(percent) => Some(room.min(drive? * u64::from(percent) / 100 * MB)),
        None => Some(room),
    }
}

/// The percentage of a drive the group policy « Maximum allowed Recycle Bin size » gives its bin.
fn policy_room() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let read = |root| crate::drives::registry_dword(root, POLICY, "RecycleBinSize");
    let both = [read(HKEY_CURRENT_USER), read(HKEY_LOCAL_MACHINE)];
    both.into_iter().flatten().min()
}

/// Bytes this user's bin on the drive `root` holds, by Windows' count or by the records, whichever
/// is more; 0 when it was never made. `None` when Windows does not say. Each count is read once
/// for as long as the bin folder keeps its time ([`bin_reads`](super::bin_reads)).
fn held(root: &str) -> Option<u64> {
    let bin = PathBuf::from(format!(r"{root}$Recycle.Bin\{}", current_sid()?));
    match std::fs::symlink_metadata(&bin) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
        _ => {
            let sure = is_ntfs(root);
            let windows = READS.read(&bin, What::Windows, sure, || bin_size(root))?;
            let records = READS.read(&bin, What::Records, sure, || held_in(&bin))?;
            Some(windows.max(records))
        }
    }
}

/// Bytes in a file or a folder, links not followed; 0 for nothing there. `None` when a part of it
/// cannot be read or is only in the cloud (listing it would fetch it), or once `stop` says so.
fn measure(p: &Path, stop: &dyn Fn() -> bool) -> Option<u64> {
    let top = match exact::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(0),
        top => top.ok()?,
    };
    let folder = |m: &std::fs::Metadata| m.is_dir() && !m.file_type().is_symlink();
    if !folder(&top) {
        return Some(top.len());
    }
    if is_online_only(attrs_of(&top)) {
        return None;
    }
    let mut total = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for (n, e) in exact::read_dir(&dir).ok()?.enumerate() {
            if n % 256 == 0 && stop() {
                return None;
            }
            let e = e.ok()?;
            let m = e.metadata().ok()?;
            if !folder(&m) {
                total = total.saturating_add(m.len());
            } else if is_online_only(attrs_of(&m)) {
                return None;
            } else {
                stack.push(e.path());
            }
        }
    }
    (!stop()).then_some(total)
}

/// `paths` as [`recycle`] is asked for them: at once, or, when `apart`, those of each drive.
pub(crate) fn by_drive(paths: &[PathBuf], apart: bool) -> Vec<Vec<PathBuf>> {
    if !apart {
        return vec![paths.to_vec()];
    }
    let mut groups: Vec<(Option<String>, Vec<PathBuf>)> = Vec::new();
    for p in paths {
        let root = drive_root(p);
        match groups.iter_mut().find(|(r, _)| *r == root) {
            Some((_, some)) => some.push(p.clone()),
            None => groups.push((root, vec![p.clone()])),
        }
    }
    groups.into_iter().map(|(_, some)| some).collect()
}

/// Whether Windows will not recycle a path, asked for several: the settings of a drive's bin are
/// read once, for they take milliseconds.
fn refusals() -> impl FnMut(&Path) -> bool {
    let mut drives: Vec<(String, bool, BinSettings)> = Vec::new();
    move |p| {
        // (a share: no bin)
        let Some(root) = drive_root(p) else {
            return true;
        };
        let at = drives.iter().position(|(r, ..)| *r == root);
        let at = at.unwrap_or_else(|| {
            let fixed = on_fixed_drive(p);
            let settings = if fixed {
                bin_settings(p)
            } else {
                BinSettings::default()
            };
            drives.push((root, fixed, settings));
            drives.len() - 1
        });
        let (_, fixed, settings) = drives[at];
        // (the size, only where it counts)
        let size = match settings.max_bytes {
            Some(_) if fixed && !settings.disabled => size_of(p).0,
            _ => 0,
        };
        bin_refuses(settings, fixed, size)
    }
}

/// What became of an item.
enum End {
    /// In the bin, at `path`.
    Binned { path: PathBuf, is_dir: bool },
    /// No longer what the asker saw: left where it is, not for the engine either.
    Changed,
    /// Not renamed, with Windows' code: the engine is to try, but for a quiet operation.
    Left(HRESULT),
    /// Not for this way: the engine's.
    Untried,
}

/// One item: its `$I` written first, then the item, if it is still the one meant
/// ([`Tracker::still`]), renamed to its `$R` name; when it is not renamed the `$I` goes again.
fn recycle_one(
    p: &Path,
    original: &str,
    size: u64,
    deleted: u64,
    bin: &Path,
    seed: &mut u64,
    tracker: &Tracker,
) -> End {
    let is_dir = match exact::symlink_metadata(p) {
        Ok(m) => m.is_dir(),
        Err(_) if tracker.no_longer(p) => return End::Changed,
        Err(e) => return End::Left(hresult(&e)),
    };
    for _ in 0..20 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let (r, i) = bin_names(p, &six_of(*seed >> 16));
        let (r, i) = (bin.join(r), bin.join(i));
        if r.exists() || i.exists() {
            continue;
        }
        // (create_new: never over another item's record)
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&i);
        let mut f = match made {
            Ok(f) => f,
            Err(e) => return End::Left(hresult(&e)),
        };
        let written = std::io::Write::write_all(&mut f, &info_bytes(size, deleted, original));
        drop(f);
        // (the last look: writing the record can wait on an antivirus)
        let end = if let Err(e) = written {
            End::Left(hresult(&e))
        } else if tracker.no_longer(p) {
            End::Changed
        } else {
            match rename_into_bin(p, &r) {
                Ok(()) => return End::Binned { path: r, is_dir },
                Err(e) => End::Left(e.code()),
            }
        };
        let _ = std::fs::remove_file(&i);
        return end;
    }
    End::Left(ERROR_FILE_EXISTS.to_hresult())
}

/// Renames `p` to `r`.
fn rename_into_bin(p: &Path, r: &Path) -> windows::core::Result<()> {
    let (from, to) = (long_path(p), long_path(r));
    // SAFETY: both are NUL-terminated paths read during the call. No flags: a rename on
    // the same drive, never over something, never a copy.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    }
}

/// `SHUpdateRecycleBinIcon`: Windows looks at the bins again and sets the bin's full / empty
/// state, which the desktop's icon and "Empty Recycle Bin" read. shell32.dll exports it by
/// name, but neither the `windows` crate nor the SDK's shell32.lib has it, so it is looked up
/// at run time.
fn update_bin_icon() {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::core::{s, w};
    // SAFETY: shell32.dll is looked up (or loaded, and then kept for the process's life) by
    // its name; the export, when there is one, is `void SHUpdateRecycleBinIcon(void)`, the
    // type it is called with.
    // https://learn.microsoft.com/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress
    unsafe {
        let module =
            GetModuleHandleW(w!("shell32.dll")).or_else(|_| LoadLibraryW(w!("shell32.dll")));
        let Ok(module) = module else { return };
        if let Some(f) = GetProcAddress(module, s!("SHUpdateRecycleBinIcon")) {
            let f: unsafe extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

/// Tells the Recycle Bin's views and its icon (desktop, sidebar) that items came in or went
/// out. Without the icon update File Explorer kept showing an empty bin after items had come
/// in this way while it was empty.
pub(crate) fn notify_bin() {
    // (what the bins hold is read again: Hold just changed one)
    READS.forget();
    use windows::Win32::UI::Shell::{
        FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM,
        SHCNF_IDLIST, SHChangeNotify, SHGetKnownFolderIDList,
    };
    update_bin_icon();
    // SAFETY: asks the bin's item ID list, given to SHChangeNotify, then freed with
    // CoTaskMemFree as the documentation asks.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderidlist
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shchangenotify
    unsafe {
        if let Ok(pidl) =
            SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT.0 as u32, None)
        {
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_IDLIST, Some(pidl as *const _), None);
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_IDLIST, Some(pidl as *const _), None);
            windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
        }
    }
}

/// Tells open folder windows (Explorer's, the desktop) that the item is gone, as the engine
/// does.
fn notify_gone(p: &Path, is_dir: bool) {
    // (Windows would take it for the one beside it, which is still there)
    if may_name_another(p) {
        return;
    }
    use windows::Win32::UI::Shell::{SHCNE_DELETE, SHCNE_RMDIR, SHCNF_PATHW, SHChangeNotify};
    let w = wide(p);
    // SAFETY: a NUL-terminated path, read during the call.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shchangenotify
    unsafe {
        SHChangeNotify(
            if is_dir { SHCNE_RMDIR } else { SHCNE_DELETE },
            SHCNF_PATHW,
            Some(w.as_ptr().cast()),
            None,
        );
    }
}

/// For tests that put their own items in the real Recycle Bin.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// Held by every test that changes or reads the state of the real bin: they run in
    /// parallel, and one's item in the bin changes what another sees.
    pub(crate) fn hold_bin() -> std::sync::MutexGuard<'static, ()> {
        static BIN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        BIN.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What the `$I` records of the bin folder `bin` say it holds, read now.
    pub(crate) fn held_in_for(bin: &Path) -> Option<u64> {
        held_in(bin)
    }

    /// A folder of the test's own in the temp folder, removed when dropped.
    pub(crate) struct Scratch(pub PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let b = std::env::temp_dir().join(format!("hold-bin-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&b);
            std::fs::create_dir_all(&b).unwrap();
            Scratch(b)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// True (after saying why) when items in `dir` cannot take the fast way here: the test
    /// then returns, as `engine_guard::not_run_without_shell` does.
    pub(crate) fn not_run_without_fast_bin(test: &str, dir: &Path) -> bool {
        let fast = drive_root(dir)
            .is_some_and(|root| on_fixed_drive(dir) && is_ntfs(&root) && user_bin(&root).is_some());
        if !fast {
            eprintln!(
                "NOT RUN: {test} needs this user's Recycle Bin folder on the fixed NTFS drive of {} (Windows makes it the first time something is recycled there)",
                dir.display()
            );
        }
        !fast
    }

    /// Takes back from the bin what a test put there (and only that): each `$R` item and its
    /// `$I` record are removed for good.
    pub(crate) fn take_out_of_bin(pairs: &[(PathBuf, PathBuf)]) {
        for (_, r) in pairs {
            if std::fs::symlink_metadata(r).is_ok_and(|m| m.is_dir()) {
                let _ = std::fs::remove_dir_all(r);
            } else {
                let _ = std::fs::remove_file(r);
            }
            if let Some(i) = super::super::recycle::info_record_of(r) {
                let _ = std::fs::remove_file(i);
            }
        }
        notify_bin();
    }

    /// Whether Explorer's Recycle Bin (the shell's namespace) lists the item stored at `r`.
    pub(crate) fn listed_by_explorer(r: &Path) -> bool {
        use windows::Win32::UI::Shell::{
            BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName,
            SIGDN_DESKTOPABSOLUTEPARSING,
        };
        use windows::core::w;
        let _com = crate::shell::Apartment::enter();
        let wanted = r.to_string_lossy().to_lowercase();
        // SAFETY: the bin's shell item and its enumerator are live objects of this thread's
        // apartment; each name the shell allocates is read, then freed with CoTaskMemFree.
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellitem-bindtohandler
        unsafe {
            let Ok(bin) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:RecycleBinFolder"), None)
            else {
                return false;
            };
            let Ok(items) = bin.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else {
                return false;
            };
            let mut one = [None];
            while items.Next(&mut one, None).is_ok() {
                let Some(it) = one[0].take() else { break };
                if let Ok(name) = it.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
                    let s = name.to_string().unwrap_or_default().to_lowercase();
                    windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
                    if s == wanted {
                        return true;
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn tracker() -> Arc<Tracker> {
        Arc::new(Tracker::new(
            Box::new(|_, _, _| {}),
            Arc::new(AtomicBool::new(false)),
        ))
    }

    /// Hold's own change to a bin (`notify_bin`) forgets what was kept: the next check reads the
    /// bin again, even though its folder's time has not moved (a fake bin, untouched here).
    #[test]
    fn notify_bin_forgets_what_the_bins_hold() {
        // (the tests that recycle call notify_bin too: none runs while this one counts)
        let _bin = hold_bin();
        let s = Scratch::new("notify-forgets");
        let bin = s.0.join("$Recycle.Bin").join("S-1-5-21-1");
        std::fs::create_dir_all(&bin).unwrap();
        std::thread::sleep(super::super::bin_reads::RACY + std::time::Duration::from_millis(100));
        let n = std::cell::Cell::new(0);
        let read = || {
            n.set(n.get() + 1);
            Some(7)
        };
        assert_eq!(READS.read(&bin, What::Records, true, read), Some(7));
        assert_eq!(READS.read(&bin, What::Records, true, read), Some(7));
        assert_eq!(n.get(), 1, "the second check takes the kept read");
        notify_bin();
        assert_eq!(READS.read(&bin, What::Records, true, read), Some(7));
        assert_eq!(n.get(), 2, "after notify_bin the bin is read again");
    }

    /// What the bin holds is read from its records, and a folder's size is walked on several
    /// threads; both give what the slower ways gave.
    #[test]
    fn the_bin_and_the_items_are_measured_from_the_disk() {
        let s = Scratch::new("held");
        let dir = &s.0;
        std::fs::write(dir.join("$IABC123.txt"), info_bytes(1000, 0, r"C:\a.txt")).unwrap();
        std::fs::write(dir.join("$IDEF456"), info_bytes(2500, 0, r"C:\b")).unwrap();
        std::fs::write(dir.join("$RABC123.txt"), [0u8; 77]).unwrap();
        assert_eq!(held_in(dir), Some(3500), "the sizes the $I records give");
        let tree = dir.join("tree");
        for f in 0..5 {
            let d = tree.join(format!("part {f}"));
            std::fs::create_dir_all(d.join("deeper")).unwrap();
            std::fs::write(d.join("a.bin"), vec![1u8; 100 + f]).unwrap();
            std::fs::write(d.join("deeper").join("b.bin"), vec![1u8; 10]).unwrap();
        }
        std::fs::write(tree.join("top.bin"), [1u8; 7]).unwrap();
        assert_eq!(size_of_parallel(&tree), size_of(&tree));
        assert_eq!(
            size_of(&tree),
            (7 + (100 + 101 + 102 + 103 + 104) + 5 * 10, false)
        );
    }

    /// For an agent: what the bin holds counts, and the items of one request together, for each drive;
    /// what is not known refuses.
    #[test]
    fn a_full_bin_takes_nothing_of_an_agent() {
        use NotForBin::*;
        let of = |root: &str, held, size| {
            Ok(ForBin {
                root: root.into(),
                room: Some(100),
                held: Some(held),
                size: Some(size),
            })
        };
        // (the older items would go)
        assert_eq!(verdicts(&[of("C", 95, 10)]), [Some(NoRoom)]);
        assert_eq!(verdicts(&[of("C", 90, 10)]), [None]);
        assert_eq!(verdicts(&[of("C", 0, 101)]), [Some(Never)]);
        let looked = [of("C", 0, 60), of("D", 0, 60), of("C", 0, 60), Err(Never)];
        let want = [Some(NoRoom), None, Some(NoRoom), Some(Never)];
        assert_eq!(verdicts(&looked), want);
        let but = |change: fn(&mut ForBin)| {
            let mut item = of("C", 0, 1).unwrap();
            change(&mut item);
            verdicts(&[Ok(item)])
        };
        assert_eq!(but(|i| i.room = None), [Some(Unmeasured)]);
        assert_eq!(but(|i| i.held = None), [Some(Unmeasured)]);
        assert_eq!(but(|i| i.size = None), [Some(Unmeasured)]);
        assert_eq!(but(|i| i.held = Some(u64::MAX)), [Some(NoRoom)]);
        // what is on a share has no bin
        let share = PathBuf::from(r"\\nas\part\a.txt");
        let told = not_for_bin(std::slice::from_ref(&share), &|| false);
        assert_eq!(told, [(share, Never)]);
    }

    /// The size of a bin nobody set, as Windows wrote it for a drive of this size.
    #[test]
    fn a_bin_without_a_set_size_has_windows_own() {
        let mb = 1024 * 1024;
        let of = |drive_bytes| BinSettings {
            drive_bytes,
            ..BinSettings::default()
        };
        assert_eq!(agent_room(of(510_770_802_688), None), Some(26403 * mb));
        assert_eq!(agent_room(of(20_480 * mb), None), Some(2048 * mb));
        assert_eq!(agent_room(of(0), None), None);
        let set = BinSettings {
            max_bytes: Some(7 * mb),
            ..of(0)
        };
        assert_eq!(agent_room(set, None), Some(7 * mb));
        // a policy's percentage, when it is less
        assert_eq!(agent_room(of(1000 * mb), Some(5)), Some(50 * mb));
        assert_eq!(agent_room(of(1000 * mb), Some(90)), Some(100 * mb));
        assert_eq!(agent_room(set, Some(5)), None);
    }

    #[test]
    fn what_cannot_be_measured_has_no_size() {
        let s = testing::Scratch::new("measure");
        let shut = s.0.join(r"d\ferme");
        std::fs::create_dir_all(&shut).unwrap();
        std::fs::write(s.0.join(r"d\a.txt"), b"12345").unwrap();
        let d = s.0.join("d");
        assert_eq!(measure(&d, &|| false), Some(5));
        assert_eq!(measure(&s.0.join("absent"), &|| false), Some(0));
        let icacls = |args: &[&str]| {
            let mut icacls = std::process::Command::new("icacls");
            let ran = icacls.arg(&shut).args(args).output();
            ran.is_ok_and(|o| o.status.success())
        };
        if icacls(&["/deny", "*S-1-1-0:(RD)"]) {
            let size = measure(&d, &|| false);
            icacls(&["/remove:d", "*S-1-1-0"]);
            assert_eq!(size, None);
        } else {
            eprintln!("NOT RUN: icacls did not run here");
        }
        assert_eq!(measure(&d, &|| true), None, "stopped");
    }

    /// The bin's refusals Hold says before it asks (spec, F8): a drive with no bin, a bin
    /// switched off, an item bigger than its set maximum; only what is sure.
    #[test]
    fn bin_refuses_network_and_removable() {
        let gb = 1024 * 1024 * 1024;
        let set = BinSettings {
            disabled: false,
            max_bytes: Some(10 * gb),
            drive_bytes: 500 * gb,
        };
        assert!(!bin_refuses(set, true, 2 * gb));
        assert!(bin_refuses(set, true, 11 * gb));
        assert!(bin_refuses(
            BinSettings {
                disabled: true,
                ..set
            },
            true,
            1
        ));
        // no bin on a network or removable drive
        assert!(bin_refuses(set, false, 1));
        // no set maximum: not sure, so nothing is said
        assert!(!bin_refuses(
            BinSettings {
                max_bytes: None,
                ..set
            },
            true,
            400 * gb
        ));
        // a share has no bin: known by its name, nothing is read there
        assert!(bin_refuses_any(&[PathBuf::from(
            r"\\hold-test-nobody\share\a.txt"
        )]));
        assert!(bin_refuses_any(&[
            std::env::temp_dir().join("x"),
            PathBuf::from(r"\\hold-test-nobody\share\b")
        ]));
        // the temp folder is on a fixed drive: refused only if its bin is off or too small
        let t = std::env::temp_dir();
        let s = bin_settings(&t);
        assert_eq!(bin_refuses_any(&[t.join("absent")]), s.disabled);
        // each on its own, whatever is beside it
        let (share, here) = (
            PathBuf::from(r"\\hold-test-nobody\share\b"),
            t.join("absent"),
        );
        let refused = bin_refused(&[here.clone(), share.clone(), here.clone()]);
        if !s.disabled {
            assert_eq!(refused, [share]);
        }
    }

    /// The bin's icon state in the registry is what Windows' own count says after an update.
    #[test]
    fn the_bins_icon_state_follows_its_content_after_an_update() {
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
        use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
        let _bin = hold_bin();
        update_bin_icon();
        let mut q = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: a null root asks all the bins; `q` is writable with its size set.
        unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut q) }.unwrap();
        let key = wide(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\DefaultIcon",
        );
        let read = |value: &str| {
            let v = wide(value);
            let mut buf = [0u16; 512];
            let mut len = std::mem::size_of_val(&buf) as u32;
            // SAFETY: NUL-terminated key and value names; `buf` is writable, `len` its size.
            let r = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    PCWSTR(v.as_ptr()),
                    RRF_RT_REG_SZ,
                    None,
                    Some(buf.as_mut_ptr().cast()),
                    Some(&mut len),
                )
            };
            r.is_ok().then(|| from_wide(&buf).to_lowercase())
        };
        let (Some(now), Some(full), Some(empty)) = (read(""), read("full"), read("empty")) else {
            eprintln!("NOT RUN: the bin's icon keys are not there");
            return;
        };
        let expected = if q.i64NumItems > 0 { full } else { empty };
        assert_eq!(now, expected, "{} items", q.i64NumItems);
    }

    #[test]
    fn only_a_bin_of_the_user_or_the_system_is_used() {
        let me = "S-1-5-21-1-2-3-1001";
        assert!(owned_by_user_or_system(Some(me), me));
        assert!(owned_by_user_or_system(Some("S-1-5-18"), me));
        assert!(owned_by_user_or_system(Some("S-1-5-32-544"), me));
        assert!(!owned_by_user_or_system(Some("S-1-5-21-1-2-3-1002"), me));
        assert!(!owned_by_user_or_system(None, me));
    }

    #[test]
    fn the_users_sid_is_read() {
        let sid = current_sid().expect("the process's token has a user");
        assert!(sid.starts_with("S-1-5-"), "{sid}");
    }

    #[test]
    fn the_record_is_windows_own_format() {
        let b = info_bytes(1234, 0x01DB_0000_0000_0001, r"C:\a\ğ.txt");
        assert_eq!(&b[0..8], &2u64.to_le_bytes());
        assert_eq!(&b[8..16], &1234u64.to_le_bytes());
        assert_eq!(&b[16..24], &0x01DB_0000_0000_0001u64.to_le_bytes());
        let n = u32::from_le_bytes(b[24..28].try_into().unwrap()) as usize;
        assert_eq!(n, r"C:\a\ğ.txt".encode_utf16().count() + 1);
        assert_eq!(b.len(), 28 + n * 2);
        let units: Vec<u16> = b[28..]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units[..n - 1]).unwrap(), r"C:\a\ğ.txt");
        assert_eq!(units[n - 1], 0);
    }

    #[test]
    fn names_keep_the_extension() {
        assert_eq!(
            bin_names(Path::new(r"C:\x\a.tar.gz"), "ABC123"),
            ("$RABC123.gz".into(), "$IABC123.gz".into())
        );
        assert_eq!(
            bin_names(Path::new(r"C:\x\folder"), "ABC123"),
            ("$RABC123".into(), "$IABC123".into())
        );
        let s = six_of(u64::MAX);
        assert_eq!(s.len(), 6);
        assert!(
            s.bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        );
    }

    #[test]
    fn only_drive_letter_paths() {
        assert_eq!(drive_root(Path::new(r"c:\a")), Some(r"C:\".into()));
        assert_eq!(drive_root(Path::new(r"\\?\D:\a")), Some(r"D:\".into()));
        assert_eq!(drive_root(Path::new(r"\\server\share\a")), None);
    }

    /// A folder and a file go to the real bin, one rename each: each is in this user's
    /// `$Recycle.Bin` with its `$I` record, and Explorer lists it. Then taken back out (only
    /// the test's own items).
    /// Several at once, told in the order they were given; what cannot go is given back.
    #[test]
    fn many_items_keep_their_order() {
        use std::os::windows::fs::OpenOptionsExt;
        let _bin = hold_bin();
        let s = Scratch::new("many");
        if not_run_without_fast_bin("fastrecycle::tests::many_items_keep_their_order", &s.0) {
            return;
        }
        let files: Vec<PathBuf> = (0..200).map(|i| s.0.join(format!("f{i}.txt"))).collect();
        for (i, f) in files.iter().enumerate() {
            std::fs::write(f, format!("{i}")).unwrap();
        }
        let mut open = std::fs::File::options();
        let held = open.read(true).share_mode(1).open(&files[120]).unwrap();
        let t = tracker();
        let rest = recycle(&files, &t);
        drop(held);
        let pairs = lock(&t.results).clone();
        let of_each: Vec<Option<String>> = pairs
            .iter()
            .map(|(_, r)| std::fs::read_to_string(r).ok())
            .collect();
        take_out_of_bin(&pairs);
        assert_eq!(rest, [files[120].clone()]);
        let went: Vec<usize> = (0..200).filter(|&i| i != 120).collect();
        let from: Vec<&PathBuf> = pairs.iter().map(|(p, _)| p).collect();
        assert_eq!(from, went.iter().map(|&i| &files[i]).collect::<Vec<_>>());
        let want: Vec<_> = went.iter().map(|i| Some(i.to_string())).collect();
        assert_eq!(of_each, want);
        // cancelled: nothing goes
        let t = tracker();
        t.cancel.store(true, Ordering::Relaxed);
        std::fs::write(&files[0], "0").unwrap();
        assert_eq!(recycle(&files[..1], &t), files[..1]);
        assert!(files[0].exists());
    }

    /// Several threads, but for a path given twice or under another one.
    #[test]
    fn paths_that_depend_on_each_other_have_one_thread() {
        let many = |more: &[&str]| -> Vec<PathBuf> {
            (0..40)
                .map(|i| PathBuf::from(format!(r"C:\d\f{i}.txt")))
                .chain(more.iter().map(PathBuf::from))
                .collect()
        };
        assert_eq!(threads_for(&many(&[])[..15]), 1, "too few");
        assert_eq!(threads_for(&many(&[])[..16]), 2);
        // (beside: a name that only starts the same)
        assert_eq!(threads_for(&many(&[r"C:\d\f1", r"C:\d\f1.txt.bak"])), 4);
        for more in [
            &[r"C:\d\f1.txt"][..],
            &[r"c:\D\F1.TXT"],
            &[r"\\?\C:\d\f1.txt"],
            &[r"C:\d"],
            &[r"C:\e", r"C:\e\a\b.txt"],
        ] {
            assert_eq!(threads_for(&many(more)), 1, "{more:?}");
        }
    }

    /// The files of a folder, then the folder: they go one by one, in that order.
    #[test]
    fn a_folder_after_its_files_waits_for_them() {
        let _bin = hold_bin();
        let s = Scratch::new("nested");
        let test = "fastrecycle::tests::a_folder_after_its_files_waits_for_them";
        if not_run_without_fast_bin(test, &s.0) {
            return;
        }
        for round in 0..5 {
            let dir = s.0.join(format!("d{round}"));
            std::fs::create_dir(&dir).unwrap();
            let mut paths: Vec<PathBuf> = (0..32).map(|i| dir.join(format!("{i}.txt"))).collect();
            for f in &paths {
                std::fs::write(f, "x").unwrap();
            }
            paths.push(dir);
            let t = tracker();
            let rest = recycle(&paths, &t);
            let pairs = std::mem::take(&mut *lock(&t.results));
            take_out_of_bin(&pairs);
            assert_eq!(rest, <[PathBuf; 0]>::default(), "round {round}");
            assert_eq!(pairs.len(), paths.len());
        }
    }

    /// An item is looked at just before it goes: one that is not what the asker saw any more, or is
    /// gone, stays out of the bin and is not left to the engine either.
    #[test]
    fn an_item_changed_meanwhile_stays() {
        let _bin = hold_bin();
        let s = Scratch::new("changed");
        let test = "fastrecycle::tests::an_item_changed_meanwhile_stays";
        if not_run_without_fast_bin(test, &s.0) {
            return;
        }
        let files: Vec<PathBuf> = (0..5).map(|i| s.0.join(format!("{i}.txt"))).collect();
        for f in &files {
            std::fs::write(f, "x").unwrap();
        }
        let (edited, lost) = (files[2].clone(), files[3].clone());
        let edit = Box::new(move |_, done, _| {
            if done == 1 {
                std::fs::write(&edited, "edited").unwrap();
                std::fs::remove_file(&lost).unwrap();
            }
        });
        let mut t = Tracker::new(edit, Arc::new(AtomicBool::new(false)));
        t.still = Some(Box::new(|_, now| now.is_none_or(|m| m.len() == 1)));
        let t = Arc::new(t);
        let whole = crate::ops::fileops::delete_tracked(&files, false, t.clone());
        let pairs = lock(&t.results).clone();
        take_out_of_bin(&pairs);
        assert!(whole.unwrap(), "nothing for the engine, no failure");
        let went: Vec<&PathBuf> = pairs.iter().map(|(p, _)| p).collect();
        assert_eq!(went, [&files[0], &files[1], &files[4]]);
        assert_eq!(*lock(&t.changed), files[2..4]);
        assert_eq!(std::fs::read(&files[2]).unwrap(), b"edited");
    }

    /// A file held open without delete sharing at its turn (as an antivirus holds one it reads)
    /// refuses its rename: it is tried once more after the others, and goes then, not to the
    /// engine.
    #[test]
    fn a_file_held_at_its_turn_goes_after_the_others() {
        use std::os::windows::fs::OpenOptionsExt;
        let _bin = hold_bin();
        let s = Scratch::new("held-at-its-turn");
        let test = "fastrecycle::tests::a_file_held_at_its_turn_goes_after_the_others";
        if not_run_without_fast_bin(test, &s.0) {
            return;
        }
        let files: Vec<PathBuf> = (0..3).map(|i| s.0.join(format!("{i}.txt"))).collect();
        for f in &files {
            std::fs::write(f, "x").unwrap();
        }
        // (FILE_SHARE_READ | FILE_SHARE_WRITE, not FILE_SHARE_DELETE)
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(&files[0])
            .unwrap();
        let held = Mutex::new(Some(held));
        let refused = files[0].clone();
        let let_go = Box::new(move |_, done, _| {
            // (the first has had its turn, and was refused)
            if done == 1 {
                let was_there = refused.exists();
                drop(lock(&held).take());
                assert!(was_there, "held, it did not go at its turn");
            }
        });
        let t = Arc::new(Tracker::new(let_go, Arc::new(AtomicBool::new(false))));
        let rest = recycle(&files, &t);
        let pairs = lock(&t.results).clone();
        take_out_of_bin(&pairs);
        assert_eq!(rest, <[PathBuf; 0]>::default(), "nothing for the engine");
        let went: Vec<&PathBuf> = pairs.iter().map(|(p, _)| p).collect();
        assert_eq!(went, [&files[0], &files[1], &files[2]]);
    }

    /// A file held a little longer than the first look again, beside a file that is gone (F8's
    /// case: no other file to wait on), goes after a short wait, not to the engine; the one gone
    /// is not waited for.
    #[test]
    fn a_file_held_a_little_longer_goes_after_a_short_wait() {
        use std::os::windows::fs::OpenOptionsExt;
        let _bin = hold_bin();
        let s = Scratch::new("held-longer");
        let test = "fastrecycle::tests::a_file_held_a_little_longer_goes_after_a_short_wait";
        if not_run_without_fast_bin(test, &s.0) {
            return;
        }
        let (held, gone) = (s.0.join("held.txt"), s.0.join("gone.txt"));
        std::fs::write(&held, "x").unwrap();
        // (FILE_SHARE_READ | FILE_SHARE_WRITE, not FILE_SHARE_DELETE)
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(&held)
            .unwrap();
        // (let go 30 ms after the first item's turn: after the first look again, before the next)
        let file = Mutex::new(Some(file));
        let later: Arc<Mutex<Option<std::thread::JoinHandle<()>>>> = Arc::default();
        let joined = later.clone();
        let let_go = Box::new(move |_, _, _| {
            if let Some(f) = lock(&file).take() {
                *lock(&later) = Some(std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    drop(f);
                }));
            }
        });
        let t = Arc::new(Tracker::new(let_go, Arc::new(AtomicBool::new(false))));
        let rest = recycle(&[held.clone(), gone.clone()], &t);
        if let Some(h) = lock(&joined).take() {
            h.join().unwrap();
        }
        let pairs = lock(&t.results).clone();
        take_out_of_bin(&pairs);
        assert_eq!(
            rest,
            [gone],
            "the one gone for the engine, the held one not"
        );
        let went: Vec<&PathBuf> = pairs.iter().map(|(p, _)| p).collect();
        assert_eq!(went, [&held]);
    }

    #[test]
    fn recycle_ntfs_one_rename_per_item() {
        let _bin = hold_bin();
        let s = Scratch::new("fast");
        if not_run_without_fast_bin("fastrecycle::tests::recycle_ntfs_one_rename_per_item", &s.0) {
            return;
        }
        let dir = s.0.join("dossier.d");
        std::fs::create_dir_all(dir.join("dedans")).unwrap();
        for i in 0..300 {
            std::fs::write(dir.join("dedans").join(format!("f{i}.txt")), format!("{i}")).unwrap();
        }
        let file = s.0.join("rapport.pdf");
        std::fs::write(&file, b"pdf").unwrap();
        let t = tracker();
        let rest = recycle(&[dir.clone(), file.clone()], &t);
        let pairs = lock(&t.results).clone();
        let check = || {
            assert!(rest.is_empty(), "left to the engine: {rest:?}");
            assert!(!dir.exists() && !file.exists());
            assert_eq!(pairs.len(), 2, "{pairs:?}");
            let sid = current_sid().unwrap();
            for (orig, r) in &pairs {
                let parent = r.parent().unwrap().to_string_lossy().to_lowercase();
                assert!(parent.ends_with(&format!(r"$recycle.bin\{}", sid.to_lowercase())));
                let name = r.file_name().unwrap().to_string_lossy().into_owned();
                assert!(name.starts_with("$R"), "{name}");
                let record = std::fs::read(super::super::recycle::info_record_of(r).unwrap())
                    .expect("its $I record is beside it");
                let path = orig.to_string_lossy();
                assert_eq!(
                    super::super::recycle::parse_info_record(&record).map(|r| r.original),
                    Some(path.strip_prefix(r"\\?\").unwrap_or(&path).to_string())
                );
                assert!(listed_by_explorer(r), "Explorer lists {}", r.display());
            }
            // one rename for the whole folder: its files came along inside it
            let (_, rdir) = &pairs[0];
            assert!(rdir.extension().is_some_and(|e| e == "d"));
            assert_eq!(
                std::fs::read(rdir.join(r"dedans\f299.txt")).unwrap(),
                b"299"
            );
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        take_out_of_bin(&pairs);
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
    }
}

/// On the test volume « hold-test » only (a VHD the owner mounted as T:), never another drive:
/// `HOLD_BIN_PROOF_ROOT=T:\ cargo test -p hold-win on_t_ -- --ignored --nocapture`. Its bin is
/// filled with `HOLD_BIN_PROOF_ITEMS` items (10,400 by default) and emptied at the end, failed or not.
#[cfg(test)]
mod on_the_test_volume {
    use super::super::bin_reads::RACY;
    use super::testing::hold_bin;
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    const ROOT: &str = "T:\\";

    fn tracker() -> Arc<Tracker> {
        Arc::new(Tracker::new(
            Box::new(|_, _, _| {}),
            Arc::new(AtomicBool::new(false)),
        ))
    }

    fn label(root: &str) -> String {
        let w = wide(root);
        let mut name = [0u16; 64];
        // SAFETY: `w` is a NUL-terminated root path; `name` is a writable buffer whose length the
        // slice gives; the other answers are not asked for.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
        let _ = unsafe {
            GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut name), None, None, None, None)
        };
        from_wide(&name)
    }

    /// At the end, failed or not: the test's folder removed and the bin of T: (only) emptied.
    struct CleanAtEnd(PathBuf);

    impl Drop for CleanAtEnd {
        fn drop(&mut self) {
            use windows::Win32::UI::Shell::{
                SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW,
            };
            let _ = std::fs::remove_dir_all(&self.0);
            if ROOT != "T:\\" || label(ROOT) != "hold-test" {
                return;
            }
            let w = wide(ROOT);
            // SAFETY: `w` is the NUL-terminated root T:\, never null (a null root would empty
            // every drive's bin); no window is given and nothing is asked.
            // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shemptyrecyclebinw
            let _ = unsafe {
                SHEmptyRecycleBinW(
                    None,
                    PCWSTR(w.as_ptr()),
                    SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
                )
            };
        }
    }

    #[test]
    #[ignore = "on the test volume hold-test (T:) only"]
    fn on_t_an_agent_s_recycle_reads_the_bin_once() {
        let asked = std::env::var("HOLD_BIN_PROOF_ROOT").is_ok_and(|r| r == ROOT);
        if !asked || label(ROOT) != "hold-test" {
            eprintln!("NOT RUN: needs HOLD_BIN_PROOF_ROOT=T:\\ and T: labelled hold-test");
            return;
        }
        let _bin = hold_bin();
        let dir = PathBuf::from(format!(r"{ROOT}hold-bin-measure-{}", std::process::id()));
        let _clean = CleanAtEnd(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let n: usize = std::env::var("HOLD_BIN_PROOF_ITEMS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10_400);
        let files: Vec<PathBuf> = (0..n)
            .map(|i| {
                let p = dir.join(format!("f{i:05}.txt"));
                std::fs::write(&p, b"hold").unwrap();
                p
            })
            .collect();
        for some in files.chunks(400) {
            assert!(
                recycle(some, &tracker()).is_empty(),
                "the fast way takes them"
            );
        }
        let never = || false;
        let probe = |name: &str| {
            let p = dir.join(name);
            std::fs::write(&p, b"probe").unwrap();
            vec![p]
        };

        // before: each check reads, as it did (the two looks of `not_for_bin`, then the renames)
        std::thread::sleep(RACY + Duration::from_millis(100));
        let a = probe("a.txt");
        let t = Instant::now();
        READS.forget();
        let first = not_for_bin(&a, &never);
        READS.forget();
        let second = not_for_bin(&a, &never);
        READS.forget();
        assert!(recycle(&a, &tracker()).is_empty());
        let before = t.elapsed();

        // with the kept reads
        std::thread::sleep(RACY + Duration::from_millis(100));
        let b = probe("b.txt");
        let made = READS.made();
        let t = Instant::now();
        let first_kept = not_for_bin(&b, &never);
        let second_kept = not_for_bin(&b, &never);
        assert_eq!(
            READS.made() - made,
            2,
            "one read of each count for both looks"
        );
        assert!(recycle(&b, &tracker()).is_empty());
        let after = t.elapsed();
        assert_eq!(READS.made() - made, 2, "the renames take the kept read too");
        assert!(
            first.is_empty()
                && second.is_empty()
                && first_kept.is_empty()
                && second_kept.is_empty()
        );

        // what is kept is what a new read says
        std::thread::sleep(RACY + Duration::from_millis(100));
        let kept = (held(ROOT), held(ROOT));
        READS.forget();
        assert_eq!(kept.0, held(ROOT), "the kept count is the one read now");
        assert_eq!(kept.0, kept.1);
        eprintln!(
            "MEASURE {n} items in the bin of T:, one agent's Recycle (two looks, then the renames): {before:?} before, {after:?} with the kept reads; held {:?} bytes",
            kept.0
        );
    }
}
