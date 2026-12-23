//! How long the user has left the PC alone, the priority of the index's threads, and what the
//! index needs to know of a volume (its file system, whether it is external, fixed, journaled,
//! on a spinning disk).

use std::path::Path;
use std::time::Duration;

use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::core::PCWSTR;

use crate::disk::{Bus, disk_info};
use crate::wide::wide;

/// The time since the last key press or mouse move in this session (zero when Windows does
/// not say).
pub fn idle_for() -> Duration {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a live LASTINPUTINFO with its size set, as the call requires.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getlastinputinfo
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return Duration::ZERO;
    }
    // SAFETY: no arguments.
    // https://learn.microsoft.com/windows/win32/api/sysinfoapi/nf-sysinfoapi-gettickcount
    let now = unsafe { GetTickCount() };
    // (both wrap after 49.7 days: the difference stays right)
    Duration::from_millis(u64::from(now.wrapping_sub(info.dwTime)))
}

/// Lowers the calling thread: below normal, or Windows' background mode (low disk and memory
/// priority too) for a walk of a spinning disk.
///
/// Nothing brings the thread back up (no `THREAD_MODE_BACKGROUND_END`): it is meant for threads
/// that end with the walk. Its one caller, `hold-engine`'s index build, calls it only on the
/// threads of a rayon pool made for that one walk and dropped after it, never on rayon's
/// global pool nor on a thread that goes on to other work. A caller that reuses its thread
/// would need a guard that ends the background mode.
pub fn lower_this_thread(spinning: bool) {
    let p = if spinning {
        THREAD_MODE_BACKGROUND_BEGIN
    } else {
        THREAD_PRIORITY_BELOW_NORMAL
    };
    // SAFETY: the pseudo handle of the calling thread, which needs no closing.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-setthreadpriority
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), p) };
}

/// What the index needs to know of a volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeFacts {
    /// The file system's name (`NTFS`, `ReFS`, `exFAT`…).
    pub fs: String,
    /// On a USB stick or a disk in a USB enclosure.
    pub external: bool,
    /// Windows calls it a fixed drive.
    pub fixed: bool,
    /// It has a change journal now that the index can read (never on ReFS: see
    /// [`crate::usn::journal`]).
    pub journaled: bool,
    /// On a spinning disk (`None`: Windows did not say).
    pub spinning: Option<bool>,
}

/// The facts of the volume whose root is `root` (`D:\`); `None` when it does not answer. May
/// take a while on a sleeping disk or a network drive: never on the window's thread.
pub fn volume_facts(root: &Path) -> Option<VolumeFacts> {
    let mut w = wide(root);
    // the calls want the root with its trailing backslash
    if w.len() >= 2 && w[w.len() - 2] != u16::from(b'\\') {
        w.insert(w.len() - 1, u16::from(b'\\'));
    }
    let mut fs = [0u16; 64];
    // SAFETY: `w` is NUL-terminated UTF-16; `fs` is a writable buffer whose length the slice
    // gives; nothing else is asked.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
    unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), None, None, None, None, Some(&mut fs)) }
        .ok()?;
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdrivetypew
    let fixed = unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) } == 3;
    let disk = disk_info(root);
    Some(VolumeFacts {
        fs: crate::wide::from_wide(&fs),
        external: disk.removable || disk.bus == Some(Bus::Usb),
        fixed,
        journaled: crate::usn::journal(root).is_some(),
        spinning: disk.seek_penalty,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_time_is_read() {
        // (a CI runner has no user: whatever Windows says, it is not in the future)
        assert!(idle_for() < Duration::from_secs(60 * 60 * 24 * 365));
    }

    #[test]
    fn the_system_drive_is_fixed_and_journaled() {
        let root = std::env::var("SystemDrive").map_or("C:\\".to_string(), |d| format!("{d}\\"));
        let f = volume_facts(Path::new(&root)).unwrap();
        assert!(f.fixed, "{f:?}");
        assert!(!f.external, "{f:?}");
        if f.fs.eq_ignore_ascii_case("NTFS") {
            assert!(f.journaled, "{f:?}");
        }
        assert!(volume_facts(Path::new("Q:\\absent")).is_none() || Path::new("Q:\\").exists());
    }

    #[test]
    fn a_lowered_thread_still_runs() {
        let t = std::thread::spawn(|| {
            lower_this_thread(false);
            lower_this_thread(true);
            1 + 1
        });
        assert_eq!(t.join().unwrap(), 2);
    }
}
