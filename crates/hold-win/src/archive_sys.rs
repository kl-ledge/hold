// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/{names,timeconv,own,volume}.rs at 00303a5, adapted for Hold.

//! What the archive crate (`hold-archive`) asks Windows: the code page of old zip names, the
//! local time zip dates are written in, the created time of an extracted file, a file's
//! identity, and a decoder thread's priority. That crate has no Win32 call of its own.

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{FILETIME, HANDLE, SYSTEMTIME};
use windows::Win32::Globalization::{
    GetLocaleInfoEx, LOCALE_IDEFAULTCODEPAGE, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, SetFileTime,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, GetThreadPriorityBoost, SetThreadPriority,
    SetThreadPriorityBoost, THREAD_PRIORITY, THREAD_PRIORITY_NORMAL,
};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    TzSpecificLocalTimeToSystemTime,
};
use windows::core::{BOOL, PCWSTR};

/// The user locale's traditional OEM code page (850 for fr-FR, 437 for en-US). Deliberately
/// not `GetOEMCP()`: with "Use Unicode UTF-8 for worldwide language support" enabled that is
/// 65001, but old archives were still written in the legacy page.
pub fn legacy_oem_codepage() -> u32 {
    static CP: OnceLock<u32> = OnceLock::new();
    *CP.get_or_init(|| {
        let mut buf = [0u16; 8];
        // SAFETY: a null name asks for the user's locale; `buf` is a live buffer whose length
        // the slice gives.
        // https://learn.microsoft.com/windows/win32/api/winnls/nf-winnls-getlocaleinfoex
        let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IDEFAULTCODEPAGE, Some(&mut buf)) };
        let cp = if n > 1 {
            crate::wide::from_wide(&buf).trim().parse().unwrap_or(437)
        } else {
            437
        };
        if cp == 0 || cp == 65001 { 437 } else { cp }
    })
}

/// `raw` read in the code page `cp`; `None` for a page Windows does not have.
pub fn decode_codepage(raw: &[u8], cp: u32) -> Option<String> {
    // SAFETY: `raw` is a live slice whose length is passed; no output buffer: the length only.
    // https://learn.microsoft.com/windows/win32/api/stringapiset/nf-stringapiset-multibytetowidechar
    let n = unsafe { MultiByteToWideChar(cp, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), raw, None) };
    let mut out = vec![0u16; usize::try_from(n).ok().filter(|&n| n > 0)?];
    // SAFETY: as above, into a live buffer of the length Windows asked for.
    let n =
        unsafe { MultiByteToWideChar(cp, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), raw, Some(&mut out)) };
    (n > 0).then(|| String::from_utf16_lossy(&out[..n as usize]))
}

/// 100 ns ticks between 1601-01-01 and 1970-01-01.
const EPOCH_DIFF_TICKS: u64 = 116_444_736_000_000_000;

fn systemtime_to_filetime(t: SystemTime) -> Option<FILETIME> {
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    let ticks = EPOCH_DIFF_TICKS.checked_add(u64::try_from(d.as_nanos() / 100).ok()?)?;
    Some(FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    })
}

fn filetime_to_systemtime(ft: FILETIME) -> Option<SystemTime> {
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    let since = ticks.checked_sub(EPOCH_DIFF_TICKS)?;
    Some(UNIX_EPOCH + Duration::from_nanos(since.checked_mul(100)?))
}

/// Stamps the created time of an extracted file with its entry time. A plain archive entry
/// carries no true created time so without this Windows stamps the new file with the
/// extraction moment and a photo then sorts by the day it was extracted on anything that
/// reads the created date. The entry time is the closest date the archive carries.
pub fn set_created(file: &File, t: SystemTime) {
    let Some(ft) = systemtime_to_filetime(t) else {
        return;
    };
    // SAFETY: `file` is open during the call and `ft` is a live value; `None` leaves the access
    // and write times alone. A refusal only leaves the date Windows gave.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfiletime
    let _ = unsafe { SetFileTime(HANDLE(file.as_raw_handle()), Some(&ft), None, None) };
}

/// DOS local time fields -> `SystemTime` (UTC based). `None` for fields that are no date.
pub fn dos_local_to_systemtime(y: u16, mo: u8, d: u8, h: u8, mi: u8, s: u8) -> Option<SystemTime> {
    let local = SYSTEMTIME {
        wYear: y,
        wMonth: mo.into(),
        wDayOfWeek: 0,
        wDay: d.into(),
        wHour: h.into(),
        wMinute: mi.into(),
        wSecond: s.into(),
        wMilliseconds: 0,
    };
    let mut utc = SYSTEMTIME::default();
    let mut ft = FILETIME::default();
    // SAFETY: each call reads and writes stack structures that outlive it; `None` asks for the
    // time zone Windows is set to.
    // https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-tzspecificlocaltimetosystemtime
    // https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetofiletime
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut ft).ok()?;
    }
    filetime_to_systemtime(ft)
}

/// `SystemTime` -> local (year, month, day, hour, minute, second).
pub fn systemtime_to_local_fields(t: SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let ft = systemtime_to_filetime(t)?;
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: as in `dos_local_to_systemtime`.
    // https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-filetimetosystemtime
    // https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetotzspecificlocaltime
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some((
        local.wYear,
        local.wMonth as u8,
        local.wDay as u8,
        local.wHour as u8,
        local.wMinute as u8,
        local.wSecond as u8,
    ))
}

/// What tells an open file from any other: its volume's serial and its index there.
///
/// # Errors
///
/// Windows' refusal.
pub fn file_id(f: &File) -> io::Result<(u32, u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `f` is an open handle that outlives the call; `info` is a live out value.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((info.dwVolumeSerialNumber, index))
}

/// Raises a low-priority decoder thread to normal priority, with Windows' wake-up boost,
/// while it creates / closes a file. Those calls barely use the CPU but each waits (the
/// antivirus scans a file on close); woken at the lowest priority without the boost on a busy
/// machine, the thread queues behind everything else. 20 000 small files from a ZIP with a
/// busy IDE running: lowest + no boost 77 s, lowest + boost 48 s, normal without boost 87 s,
/// normal + boost 21 s. Decoding itself stays low. Dropping it puts back what was.
pub struct IoPriority {
    old: i32,
    no_boost: bool,
    /// It speaks of the thread that made it: not `Send`.
    here: std::marker::PhantomData<*const ()>,
}

impl IoPriority {
    /// Raises the current thread until the value is dropped.
    pub fn raise() -> Self {
        let mut no_boost = BOOL(0);
        // SAFETY: the current thread's pseudo-handle is always valid and needs no closing;
        // `no_boost` is a live out value. A refusal leaves the thread as it is.
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getcurrentthread
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-setthreadpriority
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-setthreadpriorityboost
        unsafe {
            let t = GetCurrentThread();
            let old = GetThreadPriority(t);
            let _ = GetThreadPriorityBoost(t, &mut no_boost);
            if old < 0 {
                let _ = SetThreadPriority(t, THREAD_PRIORITY_NORMAL);
            }
            if no_boost.as_bool() {
                let _ = SetThreadPriorityBoost(t, false);
            }
            Self {
                old,
                no_boost: no_boost.as_bool(),
                here: std::marker::PhantomData,
            }
        }
    }
}

impl Drop for IoPriority {
    fn drop(&mut self) {
        // SAFETY: as in `raise`, on the same thread (the value is not `Send`).
        unsafe {
            if self.old < 0 {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(self.old));
            }
            if self.no_boost {
                let _ = SetThreadPriorityBoost(GetCurrentThread(), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_time_goes_to_utc_and_back() {
        let t = dos_local_to_systemtime(2026, 7, 14, 9, 5, 42).unwrap();
        assert_eq!(systemtime_to_local_fields(t), Some((2026, 7, 14, 9, 5, 42)));
        // no such month, no such day
        assert_eq!(dos_local_to_systemtime(2026, 0, 1, 0, 0, 0), None);
        assert_eq!(dos_local_to_systemtime(2026, 2, 31, 0, 0, 0), None);
    }

    #[test]
    fn old_names_are_read_in_the_page_asked_for() {
        assert_eq!(
            decode_codepage(&[0xB7, 0xD2], 850).as_deref(),
            Some("\u{c0}\u{ca}")
        );
        assert_eq!(decode_codepage(b"a", 9999), None);
        assert_ne!(legacy_oem_codepage(), 65001);
    }

    #[test]
    fn the_priority_comes_back() {
        std::thread::spawn(|| {
            // SAFETY: the current thread's pseudo-handle, as above.
            let now = || unsafe { GetThreadPriority(GetCurrentThread()) };
            // SAFETY: the same.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(-2)) }.unwrap();
            let raised = IoPriority::raise();
            assert_eq!(now(), 0);
            drop(raised);
            assert_eq!(now(), -2);
        })
        .join()
        .unwrap();
    }
}
