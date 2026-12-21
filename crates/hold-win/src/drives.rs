// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/drives.rs at 00303a5, adapted for Hold.

//! The drive letters, their names and their space, for the sidebar.
//!
//! Reduced for Hold: no outside-bus detection, no seek penalty or disk kind (the copy engine's,
//! a later lot), no drives hidden by a setting (only Explorer's own `NoDrives` policy).

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::core::PCWSTR;

use crate::wide::{from_wide, wide};

/// What kind of drive a letter is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    /// A fixed disk.
    Fixed,
    /// A USB stick, a memory card.
    Removable,
    /// A mapped network share.
    Network,
    /// A CD, DVD or Blu-ray drive.
    Optical,
    /// A RAM disk.
    RamDisk,
    /// Windows did not say.
    Unknown,
}

/// One drive letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// `C:\`.
    pub root: PathBuf,
    /// `C`.
    pub letter: char,
    /// The volume's name (`Système`), or for a mapped share Explorer's name for it
    /// (`partage (\\nas)`); empty when it has none or did not answer in time.
    pub label: String,
    /// What kind of drive.
    pub kind: DriveKind,
    /// Total bytes, 0 when unknown.
    pub total: u64,
    /// Free bytes, 0 when unknown.
    pub free: u64,
    /// A removable drive with nothing in it (an empty slot of a card reader).
    pub no_media: bool,
}

impl Drive {
    /// The share of the drive in use, 0.0 to 1.0 (0.0 when the size is unknown).
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            1.0 - self.free as f32 / self.total as f32
        }
    }
}

/// The bit of a drive letter in a drive mask (`A` is bit 0), in either case; `None` for what is no drive letter.
pub fn letter_bit(letter: char) -> Option<u32> {
    let l = letter.to_ascii_uppercase();
    l.is_ascii_uppercase().then(|| 1u32 << (l as u8 - b'A'))
}

/// Reads a DWORD value of the registry, `None` when it is not there.
fn registry_dword(
    root: windows::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
) -> Option<u32> {
    use windows::Win32::System::Registry::{RRF_RT_REG_DWORD, RegGetValueW};
    let (key, value) = (wide(key), wide(value));
    let mut data = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: `key` and `value` are NUL-terminated UTF-16 that outlive the call; `data` is a
    // writable DWORD and `len` its size.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-reggetvaluew
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut data).cast()),
            Some(&mut len),
        )
    };
    status.is_ok().then_some(data)
}

/// The drives Explorer itself is told not to show: the `NoDrives` value of Explorer's policies, the user's and the machine's.
pub fn policy_hidden() -> u32 {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let read = |root| registry_dword(root, KEY, "NoDrives").unwrap_or(0);
    (read(HKEY_CURRENT_USER) | read(HKEY_LOCAL_MACHINE)) & 0x03FF_FFFF
}

/// The drives the sidebar shows: all of them less the ones Explorer hides and the empty slots of card readers (as File
/// Explorer's "Hide empty drives", on by default). Asks every drive for its name and size: call it off the window's thread.
pub fn visible_drives() -> Vec<Drive> {
    list_drives_except(policy_hidden())
        .into_iter()
        .filter(|d| !d.no_media)
        .collect()
}

/// How long the list waits for a network drive's name and size.
const NETWORK_WAIT: Duration = Duration::from_millis(400);

fn list_drives_except(skip: u32) -> Vec<Drive> {
    // SAFETY: no arguments; returns a bit mask.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getlogicaldrives
    let mask = unsafe { GetLogicalDrives() } & !skip;
    let letters: Vec<(char, DriveKind)> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .map(|l| (l, kind_of(l)))
        .collect();
    // Each drive is asked for its name and size on a thread of its own, all at once: a network drive whose server cannot be
    // reached answers after seconds. One that has not answered by NETWORK_WAIT is listed without its name and size; the other
    // kinds are waited for.
    let asks: Vec<mpsc::Receiver<Drive>> = letters
        .iter()
        .map(|&(letter, kind)| {
            let (tx, rx) = mpsc::channel();
            let _ = std::thread::Builder::new()
                .name("drive info".into())
                .spawn(move || {
                    let _ = tx.send(volume_of(letter, kind));
                });
            rx
        })
        .collect();
    let deadline = Instant::now() + NETWORK_WAIT;
    let mut drives: Vec<Drive> = letters
        .into_iter()
        .zip(asks)
        .map(|((letter, kind), rx)| {
            let got = if kind == DriveKind::Network {
                rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .ok()
            } else {
                rx.recv().ok()
            };
            got.unwrap_or_else(|| Drive {
                root: PathBuf::from(format!("{letter}:\\")),
                letter,
                label: String::new(),
                kind,
                total: 0,
                free: 0,
                no_media: false,
            })
        })
        .collect();
    // A mapped drive is named by its share, as Explorer names it (`partage (\\nas)`), not by the label of the disk behind it.
    if drives.iter().any(|d| d.kind == DriveKind::Network) {
        let mapped = mapped_drives();
        for d in drives.iter_mut().filter(|d| d.kind == DriveKind::Network) {
            if let Some(name) = mapped
                .iter()
                .find(|(l, _)| *l == d.letter)
                .and_then(|(_, share)| share_label(share))
            {
                d.label = name;
            }
        }
    }
    drives
}

/// Explorer's name for a mapped share: `\\nas\media` → `media (\\nas)`; `None` for what is not `\\server\share`.
pub fn share_label(share: &str) -> Option<String> {
    let rest = share.strip_prefix(r"\\")?;
    let (server, path) = rest.split_once('\\')?;
    let name = path
        .trim_end_matches('\\')
        .rsplit('\\')
        .next()
        .filter(|n| !n.is_empty())?;
    (!server.is_empty()).then(|| format!(r"{name} (\\{server})"))
}

/// The kind of drive `letter` is. One system call; nothing is read from the drive.
pub fn kind_of(letter: char) -> DriveKind {
    let w = wide(format!("{letter}:\\"));
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdrivetypew
    match unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) } {
        2 => DriveKind::Removable,
        3 => DriveKind::Fixed,
        4 => DriveKind::Network,
        5 => DriveKind::Optical,
        6 => DriveKind::RamDisk,
        _ => DriveKind::Unknown,
    }
}

/// The letters connected to a share now, each with the share's path (`Z`, `\\nas\media`). The system keeps these itself, nothing
/// is read from the shares; still for a worker thread, as a provider of another program may answer.
pub fn mapped_drives() -> Vec<(char, String)> {
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::core::PWSTR;
    // SAFETY: no arguments; returns a bit mask.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .filter(|&l| kind_of(l) == DriveKind::Network)
        .filter_map(|l| {
            let local = wide(format!("{l}:"));
            let mut buf = vec![0u16; 1024];
            let mut len = buf.len() as u32;
            // SAFETY: `local` is NUL-terminated UTF-16; `buf` is writable for `len` characters, and `len` says so.
            // https://learn.microsoft.com/windows/win32/api/winnetwk/nf-winnetwk-wnetgetconnectionw
            let r = unsafe {
                WNetGetConnectionW(
                    PCWSTR(local.as_ptr()),
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                )
            };
            (r.0 == 0).then(|| (l, from_wide(&buf)))
        })
        .collect()
}

/// The free and the total bytes of the drive at `root`, read alone (no name, no file system). `None` when the drive cannot say
/// (no media, a volume that cannot be read). May block on a slow drive: off the window's thread.
pub fn space_of(root: &Path) -> Option<(u64, u64)> {
    let w = wide(root);
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `w` is NUL-terminated UTF-16; the two out values are live u64s.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdiskfreespaceexw
    unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) }
        .ok()?;
    Some((free, total))
}

/// A drive with its name and sizes (none for an empty DVD tray or a volume that cannot be read).
fn volume_of(letter: char, kind: DriveKind) -> Drive {
    let root = format!("{letter}:\\");
    let w = wide(&root);
    let mut label = [0u16; 261];
    // SAFETY: `w` is NUL-terminated UTF-16; `label` is a writable buffer whose length the slice gives.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
    let asked = unsafe {
        GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut label), None, None, None, None)
    };
    // (only "not ready" / "no media" is an empty slot: a card that can't be read, unformatted say, is listed)
    let no_media = kind == DriveKind::Removable
        && asked.as_ref().is_err_and(|e| is_no_media_hresult(e.code()));
    let (free, total) = if asked.is_ok() {
        space_of(Path::new(&root)).unwrap_or((0, 0))
    } else {
        (0, 0)
    };
    Drive {
        root: PathBuf::from(root),
        letter,
        label: from_wide(&label),
        kind,
        total,
        free,
        no_media,
    }
}

fn is_no_media_hresult(code: windows::core::HRESULT) -> bool {
    code == windows::Win32::Foundation::ERROR_NOT_READY.to_hresult()
        || code == windows::Win32::Foundation::ERROR_NO_MEDIA_IN_DRIVE.to_hresult()
}

/// Whether the optical or removable drive `letter` currently has no media loaded, checked with one
/// `GetVolumeInformationW` call. Used when `FindFirstFileExW` on a drive root fails with an ambiguous
/// error such as `ERROR_INVALID_PARAMETER` (87) from a virtual or legacy optical/removable driver.
pub(crate) fn has_no_media(letter: char) -> bool {
    let w = wide(format!("{letter}:\\"));
    // SAFETY: `w` is NUL-terminated UTF-16; nothing is written back.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
    unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), None, None, None, None, None) }.is_err_and(
        |e| {
            let c = e.code();
            is_no_media_hresult(c)
                || c == windows::Win32::Foundation::ERROR_INVALID_PARAMETER.to_hresult()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_bits_of_a_mask() {
        assert_eq!(letter_bit('A'), Some(1));
        assert_eq!(letter_bit('c'), Some(4));
        assert_eq!(letter_bit('Z'), Some(1 << 25));
        assert_eq!(letter_bit('1'), None);
        assert_eq!(letter_bit('ç'), None);
    }

    /// On the PC the tests run on: a drive that is hidden is not listed, and the others are as they were.
    #[test]
    fn a_hidden_drive_is_left_out_of_the_list() {
        let all: Vec<char> = list_drives_except(0)
            .into_iter()
            .map(|d| d.letter)
            .collect();
        let Some(&first) = all.first() else { return };
        let without: Vec<char> = list_drives_except(letter_bit(first).unwrap())
            .into_iter()
            .map(|d| d.letter)
            .collect();
        assert_eq!(without, all[1..]);
        assert!(
            list_drives_except(0x03FF_FFFF).is_empty(),
            "every letter hidden: nothing is listed"
        );
        // (reading Explorer's policy never fails: no value is no drive)
        assert_eq!(policy_hidden() & !0x03FF_FFFF, 0);
    }

    #[test]
    fn has_c_drive() {
        let d = visible_drives();
        let c = d.iter().find(|d| d.letter == 'C').expect("C: exists");
        assert_eq!(c.root, PathBuf::from(r"C:\"));
        assert_eq!(c.kind, DriveKind::Fixed);
        assert!(c.total > 0 && c.free <= c.total);
        assert!((0.0..=1.0).contains(&c.used_fraction()));
        let (free, total) = space_of(Path::new(r"C:\")).expect("C: answers");
        assert!(total > 0 && free <= total);
    }

    #[test]
    fn a_mapped_share_is_named_as_explorer_names_it() {
        assert_eq!(
            share_label(r"\\nas\media").as_deref(),
            Some(r"media (\\nas)")
        );
        assert_eq!(
            share_label(r"\\RADNIK\d\").as_deref(),
            Some(r"d (\\RADNIK)")
        );
        assert_eq!(
            share_label(r"\\srv\data\projects").as_deref(),
            Some(r"projects (\\srv)")
        );
        assert_eq!(share_label(r"C:\x"), None);
        assert_eq!(share_label(r"\\srv"), None);
    }

    #[test]
    fn a_drive_s_use_is_a_fraction() {
        let d = Drive {
            root: r"D:\".into(),
            letter: 'D',
            label: String::new(),
            kind: DriveKind::Fixed,
            total: 400,
            free: 100,
            no_media: false,
        };
        assert!((d.used_fraction() - 0.75).abs() < 1e-6);
        assert_eq!(Drive { total: 0, ..d }.used_fraction(), 0.0);
    }
}
