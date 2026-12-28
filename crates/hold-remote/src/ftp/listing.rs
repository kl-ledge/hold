//! The lines of an FTP listing, read: `MLSD` and `MLST` (RFC 3659, dates to the second, in
//! UTC) when the server gives them, else `LIST` (Unix or DOS lines, dates to the minute; spec,
//! « Les dates … FTP sans MLSD ne donne que la minute »).

use std::str::FromStr;
use std::time::UNIX_EPOCH;

use hold_core::entry::{Entry, EntryKind, attrs};

/// One item of a folder on the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    pub name: String,
    pub dir: bool,
    /// A symbolic link: [`dir`](Self::dir) says nothing of what it leads to until asked.
    pub link: bool,
    pub size: u64,
    /// Milliseconds since 1970, UTC; 0 when the server did not say.
    pub modified_ms: i64,
}

impl Item {
    /// The entry the list shows; a name starting with a dot is hidden, as Unix keeps it.
    pub fn entry(&self) -> Entry {
        let flags = if self.dir { attrs::DIRECTORY } else { 0 }
            | if self.name.starts_with('.') {
                attrs::HIDDEN
            } else {
                0
            };
        let kind = if self.dir {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        let size = if self.dir { 0 } else { self.size };
        Entry::new(&self.name, kind, size, self.modified_ms, flags)
    }
}

/// An `MLSD` line, or the entry line of an `MLST` answer: `type=file;size=12;modify=…; name`.
/// `None` for the folder itself and its parent (`cdir`, `pdir`), and for a line without a name
/// or of a type that is neither a file, a folder nor a link (a device).
pub(super) fn mlsx(line: &str) -> Option<Item> {
    let line = line.trim_end_matches(['\r', '\n']);
    let line = line.strip_prefix(' ').unwrap_or(line);
    // every fact ends with « ; », a value never holds one: the first « ; » then a space ends
    // them, and the rest is the name, spaces and « ; » included (RFC 3659, 7.2)
    let (facts, name) = match line.find("; ") {
        Some(end) => (&line[..=end], &line[end + 2..]),
        None => ("", line.strip_prefix(' ')?),
    };
    if name.is_empty() {
        return None;
    }
    let mut item = Item {
        name: name.to_string(),
        dir: false,
        link: false,
        size: 0,
        modified_ms: 0,
    };
    for fact in facts.split(';') {
        let Some((key, value)) = fact.split_once('=') else {
            continue;
        };
        match key.to_ascii_lowercase().as_str() {
            "type" => {
                let value = value.to_ascii_lowercase();
                match value.as_str() {
                    "file" => {}
                    "dir" => item.dir = true,
                    "cdir" | "pdir" => return None,
                    // « OS.unix=slink:/target » (pure-ftpd), « OS.unix=symlink », « link »
                    v if v == "link"
                        || v.starts_with("os.unix=slink")
                        || v.starts_with("os.unix=symlink") =>
                    {
                        item.link = true;
                    }
                    _ => return None,
                }
            }
            "size" | "sizd" => item.size = value.parse().unwrap_or(0),
            "modify" => item.modified_ms = mlsx_time(value).unwrap_or(0),
            _ => {}
        }
    }
    Some(item)
}

/// `20261227183015` or `20261227183015.123`, in UTC: milliseconds since 1970.
pub(super) fn mlsx_time(text: &str) -> Option<i64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.len() != 14 || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = |r: std::ops::Range<usize>| whole[r].parse::<i64>().ok();
    let seconds = civil_seconds(
        n(0..4)?,
        n(4..6)?,
        n(6..8)?,
        n(8..10)?,
        n(10..12)?,
        n(12..14)?,
    )?;
    let ms = fraction
        .bytes()
        .take(3)
        .chain(std::iter::repeat(b'0'))
        .take(3)
        .try_fold(0i64, |acc, b| {
            b.is_ascii_digit().then(|| acc * 10 + i64::from(b - b'0'))
        })?;
    Some(seconds * 1000 + ms)
}

/// The seconds since 1970 of a UTC date and time; `None` when it is not one.
fn civil_seconds(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> Option<i64> {
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    // (Howard Hinnant's days from civil)
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + s)
}

/// `MFMT`'s time: `YYYYMMDDHHMMSS`, in UTC.
pub(super) fn mfmt_time(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // (Howard Hinnant's civil from days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}{:02}{:02}{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// A `LIST` line, Unix (`-rw-r--r-- 1 u g 12 Dec 27 18:30 name`) or DOS (`12-27-26 06:30PM
/// 12 name`); `None` for what is not an item (`total 12`, `.`, `..`).
pub(super) fn list_line(line: &str) -> Option<Item> {
    let line = line.trim_end_matches(['\r', '\n']);
    // (« total 12 », the blocks Unix's ls counts first, which suppaftp takes for a name)
    if line
        .strip_prefix("total ")
        .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let file = suppaftp::list::File::from_str(line).ok()?;
    let name = file.name();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    let modified_ms = file
        .modified()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0);
    Some(Item {
        name: name.to_string(),
        dir: file.is_directory(),
        link: file.is_symlink(),
        size: file.size() as u64,
        modified_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_mlsd_line_gives_its_type_size_date_and_whole_name() {
        let f =
            mlsx("type=file;size=4096;modify=20261227183015.250;UNIX.mode=0644; Noël 01; a.jpg")
                .unwrap();
        assert_eq!(f.name, "Noël 01; a.jpg");
        assert!(!f.dir && !f.link);
        assert_eq!(f.size, 4096);
        assert_eq!(f.modified_ms, 1_798_396_215_250);
        let d = mlsx("type=dir;sizd=4096;modify=20261227183015; www\r\n").unwrap();
        assert!(d.dir);
        assert_eq!(d.name, "www");
        assert_eq!(d.modified_ms, 1_798_396_215_000);
        let l = mlsx("type=OS.unix=slink:/srv/www;modify=20261227183015; site").unwrap();
        assert!(l.link);
        assert_eq!(l.name, "site");
        // the MLST answer's entry line starts with a space
        let m = mlsx(" type=file;size=3;modify=20261227183015; /srv/a.txt").unwrap();
        assert_eq!(m.name, "/srv/a.txt");
        assert_eq!(m.size, 3);
    }

    #[test]
    fn the_folder_its_parent_and_devices_are_no_items() {
        assert_eq!(mlsx("type=cdir;modify=20261227183015; ."), None);
        assert_eq!(mlsx("type=pdir;modify=20261227183015; .."), None);
        assert_eq!(mlsx("type=OS.unix=chr-13/29; tty"), None);
        assert_eq!(mlsx("type=file;size=3;"), None);
    }

    #[test]
    fn a_bad_date_is_no_date() {
        assert_eq!(
            mlsx("type=file;modify=2026122718; a").unwrap().modified_ms,
            0
        );
        assert_eq!(
            mlsx("type=file;modify=20261327183015; a")
                .unwrap()
                .modified_ms,
            0
        );
        assert_eq!(mlsx_time("19700101000000"), Some(0));
        assert_eq!(mlsx_time("20000229120000.5"), Some(951_825_600_500));
    }

    #[test]
    fn mfmt_writes_the_date_back_as_mlsd_reads_it() {
        for ms in [0, 951_825_600_000, 1_798_396_215_000, 4_102_444_799_000] {
            assert_eq!(mlsx_time(&mfmt_time(ms)), Some(ms), "{ms}");
        }
        assert_eq!(mfmt_time(1_798_396_215_999), "20261227183015");
    }

    #[test]
    fn list_lines_unix_and_dos() {
        let f =
            list_line("-rw-r--r--    1 1001     100          12 Dec 27  2025 rapport final.pdf")
                .unwrap();
        assert_eq!(f.name, "rapport final.pdf");
        assert_eq!(f.size, 12);
        assert!(!f.dir);
        assert!(f.modified_ms > 0);
        let d = list_line("drwxr-xr-x    2 1001     100        4096 Dec 27 18:30 www").unwrap();
        assert!(d.dir);
        let l = list_line("lrwxrwxrwx    1 0        0           8 Dec 27 18:30 site -> /srv/www")
            .unwrap();
        assert!(l.link);
        assert_eq!(l.name, "site");
        let dos = list_line("12-27-25  06:30PM       <DIR>          photos").unwrap();
        assert!(dos.dir);
        assert_eq!(dos.name, "photos");
        assert_eq!(list_line("total 12"), None);
        assert_eq!(
            list_line("drwxr-xr-x    2 1001     100        4096 Dec 27 18:30 .."),
            None
        );
    }

    #[test]
    fn a_dot_hides_an_entry_and_a_folder_has_no_size() {
        let e = mlsx("type=file;size=3; .env").unwrap().entry();
        assert_eq!(e.attrs, attrs::HIDDEN);
        assert_eq!(e.size, 3);
        let e = mlsx("type=dir;sizd=4096; www").unwrap().entry();
        assert_eq!(e.kind, EntryKind::Dir);
        assert_eq!(e.size, 0);
        assert_eq!(e.attrs, attrs::DIRECTORY);
    }
}
