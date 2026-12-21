//! The local time zone, as Windows' rules give it at each date (daylight saving included),
//! for the list's Modified column.

use hold_core::format::LocalOffset;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};

/// 100-nanosecond intervals between 1601-01-01 (Windows' epoch) and 1970-01-01.
const EPOCH_DIFF: i64 = 116_444_736_000_000_000;

/// The time zone Windows is set to.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsTime;

fn to_filetime(ticks: i64) -> FILETIME {
    FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    }
}

fn ticks_of(ft: FILETIME) -> i64 {
    (i64::from(ft.dwHighDateTime) << 32) | i64::from(ft.dwLowDateTime)
}

impl LocalOffset for WindowsTime {
    fn offset_seconds(&self, unix_ms: i64) -> i32 {
        let Some(ticks) = unix_ms
            .checked_mul(10_000)
            .and_then(|t| t.checked_add(EPOCH_DIFF))
            .filter(|&t| t >= 0)
        else {
            return 0;
        };
        let utc_ft = to_filetime(ticks);
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        let mut local_ft = FILETIME::default();
        // SAFETY: each call reads and writes stack structures that outlive it; `None` asks for
        // the time zone Windows is set to.
        // https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-filetimetosystemtime
        // https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetotzspecificlocaltime
        // https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetofiletime
        let converted = unsafe {
            FileTimeToSystemTime(&utc_ft, &mut utc)
                .and_then(|()| SystemTimeToTzSpecificLocalTime(None, &utc, &mut local))
                .and_then(|()| SystemTimeToFileTime(&local, &mut local_ft))
        };
        if converted.is_err() {
            return 0;
        }
        // (milliseconds are carried through SYSTEMTIME; the difference is whole minutes)
        ((ticks_of(local_ft) - ticks) / 10_000_000) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offset_is_whole_minutes_within_a_day() {
        for ms in [0, 1_766_244_780_000, 1_751_328_000_000] {
            let s = WindowsTime.offset_seconds(ms);
            assert!(s.abs() <= 14 * 3600, "{s}");
            assert_eq!(s % 60, 0, "{s}");
        }
    }

    #[test]
    fn a_date_windows_cannot_take_gives_utc() {
        assert_eq!(WindowsTime.offset_seconds(i64::MIN), 0);
    }
}
