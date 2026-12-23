// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/timeconv.rs at 00303a5, adapted for Hold.

//! Time conversions. ZIP stores DOS local time (no zone), so we convert through the Windows
//! time-zone APIs to match what Explorer shows.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Unix milliseconds, 0 for a date too far to be one.
pub(crate) fn unix_ms(t: SystemTime) -> i64 {
    let ms = |d: Duration| i64::try_from(d.as_millis()).unwrap_or(0);
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => ms(d),
        Err(e) => -ms(e.duration()),
    }
}

/// Seconds since 1970 as an archive gives them; `None` for a date the system cannot hold (`+`
/// would panic on a crafted archive).
pub(crate) fn from_unix(secs: i64) -> Option<SystemTime> {
    let d = Duration::from_secs(secs.unsigned_abs());
    if secs >= 0 {
        UNIX_EPOCH.checked_add(d)
    } else {
        UNIX_EPOCH.checked_sub(d)
    }
}

/// The other way: whole seconds since 1970, those before it negative.
pub(crate) fn unix_secs(t: SystemTime) -> i64 {
    let secs = |d: Duration| i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => secs(d),
        Err(e) => -secs(e.duration()) - i64::from(e.duration().subsec_nanos() > 0),
    }
}

/// `t` as a FILETIME; `None` before 1601.
pub(crate) fn to_filetime(t: SystemTime) -> Option<u64> {
    let ticks = |d: Duration| u64::try_from(d.as_nanos() / 100).ok();
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => UNIX_OFFSET.checked_add(ticks(d)?),
        Err(e) => UNIX_OFFSET.checked_sub(ticks(e.duration())?),
    }
}

/// 1970 as a FILETIME.
const UNIX_OFFSET: u64 = 116_444_736_000_000_000;

/// [`from_unix`] for a FILETIME (100 ns since 1601).
pub(crate) fn from_filetime(ticks: u64) -> Option<SystemTime> {
    let d = |t: u64| Duration::new(t / 10_000_000, (t % 10_000_000) as u32 * 100);
    if ticks >= UNIX_OFFSET {
        UNIX_EPOCH.checked_add(d(ticks - UNIX_OFFSET))
    } else {
        UNIX_EPOCH.checked_sub(d(UNIX_OFFSET - ticks))
    }
}

#[cfg(windows)]
pub(crate) use hold_win::archive_sys::{
    dos_local_to_systemtime, set_created, systemtime_to_local_fields,
};
#[cfg(not(windows))]
pub(crate) use portable::*;

/// Off Windows the local zone comes from the C library (TZ / /etc/localtime) through chrono.
#[cfg(not(windows))]
mod portable {
    use std::time::SystemTime;

    use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};

    /// DOS local time fields -> `SystemTime` (UTC based). In the hour a DST change repeats,
    /// the earlier instant wins, like Windows.
    pub(crate) fn dos_local_to_systemtime(
        y: u16,
        mo: u8,
        d: u8,
        h: u8,
        mi: u8,
        s: u8,
    ) -> Option<SystemTime> {
        let naive = NaiveDate::from_ymd_opt(y as i32, mo as u32, d as u32)?
            .and_hms_opt(h as u32, mi as u32, s as u32)?;
        let local = Local.from_local_datetime(&naive).earliest()?;
        Some(local.into())
    }

    /// Off Windows there is no portable way to stamp a birth time so extraction there
    /// restores the modified time only.
    pub(crate) fn set_created(_file: &std::fs::File, _t: SystemTime) {}

    /// `SystemTime` -> local (year, month, day, hour, minute, second).
    pub(crate) fn systemtime_to_local_fields(t: SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)> {
        let l: DateTime<Local> = t.into();
        let y = u16::try_from(l.year()).ok()?;
        Some((
            y,
            l.month() as u8,
            l.day() as u8,
            l.hour() as u8,
            l.minute() as u8,
            l.second() as u8,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_out_of_range_are_none_and_never_a_panic() {
        assert_eq!(from_unix(0), Some(UNIX_EPOCH));
        assert_eq!(unix_ms(from_unix(-1).unwrap()), -1000);
        // (what the system can hold differs: only no panic is asked, and a listing has a date or 0)
        for secs in [i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX] {
            if let Some(t) = from_unix(secs) {
                assert_eq!(unix_ms(t), 0, "{secs}");
            }
        }

        assert_eq!(from_filetime(UNIX_OFFSET), Some(UNIX_EPOCH));
        // 1601-01-01
        assert_eq!(unix_ms(from_filetime(0).unwrap()), -11_644_473_600_000);
        // the year 60056, which Windows itself cannot hold
        if let Some(t) = from_filetime(u64::MAX) {
            assert_eq!(unix_ms(t), 1_833_029_933_770_955);
        }
    }
}
