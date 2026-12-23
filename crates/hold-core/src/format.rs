//! French formats of what the list shows: sizes and dates. Written for Hold: rustyfiles'
//! formats are set by global variables and start from Turkish.

/// A no-break space, between a number and its unit (`24,0 Ko`).
pub const NBSP: char = '\u{a0}';

/// The local time zone's offset from UTC at a given instant, in seconds east of UTC.
///
/// A trait so that formats are testable at a fixed offset; `hold-win` answers with
/// Windows' own time zone rules (daylight saving included).
pub trait LocalOffset {
    /// The offset in effect at `unix_ms` (milliseconds since 1970-01-01 UTC).
    fn offset_seconds(&self, unix_ms: i64) -> i32;
}

/// A constant offset: UTC is `FixedOffset(0)`, Paris in winter `FixedOffset(3600)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedOffset(pub i32);

impl LocalOffset for FixedOffset {
    fn offset_seconds(&self, _unix_ms: i64) -> i32 {
        self.0
    }
}

/// A size as the list's Size column writes it: `260 o`, `24,0 Ko`, `148,3 Ko`, `1,2 Mo`,
/// `1,8 To`. Base 1024, one decimal from Ko on, a decimal comma, a no-break space before
/// the unit.
pub fn size_fr(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["Ko", "Mo", "Go", "To", "Po", "Eo"];
    if bytes < 1024 {
        return format!("{bytes}{NBSP}o");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let mut tenths = (value * 10.0).round() as u64;
    // 1023,96 Ko is written 1,0 Mo, never 1024,0 Ko
    if tenths >= 10_240 && unit + 1 < UNITS.len() {
        unit += 1;
        tenths = (value / 1024.0 * 10.0).round() as u64;
    }
    format!("{},{}{NBSP}{}", tenths / 10, tenths % 10, UNITS[unit])
}

/// A size as a sentence writes it: [`size_fr`] without a decimal that says nothing
/// (`2 Mo`, `1,5 Mo`).
pub fn size_short_fr(bytes: u64) -> String {
    size_fr(bytes).replacen(",0", "", 1)
}

/// A drive's free space as the sidebar writes it: `188,0 Go libres` (the size rule, one
/// decimal).
pub fn free_fr(free: u64) -> String {
    format!("{} libres", size_fr(free))
}

/// A drive's free space as the path line writes it: `612,0 Go libres sur 1,8 To`.
pub fn free_of_fr(free: u64, total: u64) -> String {
    format!("{} sur {}", free_fr(free), size_fr(total))
}

/// A date as the Modified column writes it, in local time: `20/12/2026 15:33`. An unknown
/// date (`0`, as the listing gives it) is written as nothing.
pub fn datetime_fr(unix_ms: i64, tz: &dyn LocalOffset) -> String {
    if unix_ms == 0 {
        return String::new();
    }
    let local = unix_ms.saturating_add(i64::from(tz.offset_seconds(unix_ms)) * 1000);
    let secs = local.div_euclid(1000);
    let (days, of_day) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    format!(
        "{day:02}/{month:02}/{year:04} {:02}:{:02}",
        of_day / 3600,
        of_day % 3600 / 60
    )
}

/// The proleptic Gregorian date of a day counted from 1970-01-01 (Howard Hinnant's
/// `civil_from_days`, <https://howardhinnant.github.io/date_algorithms.html>).
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nb(s: &str) -> String {
        s.replace(' ', "\u{a0}")
    }

    #[test]
    fn sizes_in_french() {
        assert_eq!(size_fr(0), nb("0 o"));
        assert_eq!(size_fr(260), nb("260 o"));
        assert_eq!(size_fr(1023), nb("1023 o"));
        assert_eq!(size_fr(1024), nb("1,0 Ko"));
        assert_eq!(size_fr(24_576), nb("24,0 Ko"));
        assert_eq!(size_fr(151_859), nb("148,3 Ko"));
        assert_eq!(size_fr(1_258_291), nb("1,2 Mo"));
        assert_eq!(size_fr(5 * 1024 * 1024 * 1024), nb("5,0 Go"));
        assert_eq!(size_fr(1_979_120_929_996), nb("1,8 To"));
    }

    #[test]
    fn a_sentence_drops_an_empty_decimal() {
        assert_eq!(size_short_fr(2 << 20), nb("2 Mo"));
        assert_eq!(size_short_fr(1_572_864), nb("1,5 Mo"));
        assert_eq!(size_short_fr(10 << 20), nb("10 Mo"));
        assert_eq!(size_short_fr(260), nb("260 o"));
    }

    #[test]
    fn a_size_that_rounds_up_to_1024_takes_the_next_unit() {
        assert_eq!(size_fr(1024 * 1024 - 1), nb("1,0 Mo"));
        assert_eq!(size_fr(1024 * 1024 - 60), nb("1023,9 Ko"));
    }

    #[test]
    fn free_space_follows_the_size_rule() {
        const GO: u64 = 1024 * 1024 * 1024;
        // (a no-break space before each unit only)
        assert_eq!(free_fr(188 * GO), format!("188,0{NBSP}Go libres"));
        assert_eq!(
            free_of_fr(612 * GO, 1_979_120_929_996),
            format!("612,0{NBSP}Go libres sur 1,8{NBSP}To")
        );
        assert_eq!(free_fr(1_209_462_790_554), format!("1,1{NBSP}To libres"));
    }

    #[test]
    fn the_unit_is_separated_by_a_no_break_space() {
        assert!(size_fr(24_576).contains(NBSP));
        assert!(!size_fr(24_576).contains(' '));
    }

    #[test]
    fn dates_in_french_at_a_fixed_offset() {
        // 2026-12-20 14:33:00 UTC
        let t = 1_797_777_180_000;
        assert_eq!(datetime_fr(t, &FixedOffset(0)), "20/12/2026 14:33");
        assert_eq!(datetime_fr(t, &FixedOffset(3600)), "20/12/2026 15:33");
        // across midnight and a year
        assert_eq!(
            datetime_fr(1_798_761_540_000, &FixedOffset(3600)),
            "01/01/2027 00:59"
        );
        // a leap day
        assert_eq!(
            datetime_fr(1_709_208_000_000, &FixedOffset(0)),
            "29/02/2024 12:00"
        );
        // seconds are cut, not rounded
        assert_eq!(datetime_fr(t + 59_999, &FixedOffset(0)), "20/12/2026 14:33");
    }

    #[test]
    fn dates_before_1970_and_unknown_ones() {
        assert_eq!(
            datetime_fr(-86_400_000, &FixedOffset(0)),
            "31/12/1969 00:00"
        );
        assert_eq!(datetime_fr(0, &FixedOffset(3600)), "");
    }
}
