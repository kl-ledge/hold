//! The mark of the web: the stream `Zone.Identifier` Windows' browsers add to a file that came
//! from the Internet, which makes Windows and Office careful with it.

use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::wide::verbatim;

/// No real mark is longer (it holds two addresses at most): what follows is not read.
const MAX: u64 = 64 << 10;

/// The mark for a file whose own cannot be read: it is held to come from the Internet.
const INTERNET: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

/// Windows' errors for a disk that has no streams (FAT, exFAT, some shares).
const NO_STREAMS: [i32; 4] = [1, 50, 87, 123];

fn stream(file: &Path) -> PathBuf {
    let mut name = verbatim(file).into_os_string();
    name.push(":Zone.Identifier");
    name.into()
}

/// The mark of `file`, to give to what comes out of it; `None` when it has none. One that is there
/// and cannot be read counts as the Internet's. Blocks on the disk.
pub fn zone_of(file: &Path) -> Option<Vec<u8>> {
    let mut zone = Vec::new();
    let read = OpenOptions::new()
        .read(true)
        .open(stream(file))
        .and_then(|s| s.take(MAX).read_to_end(&mut zone));
    match read {
        Ok(_) => Some(zone),
        Err(e) if has_no_streams(&e) || e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(INTERNET.to_vec()),
    }
}

/// Gives `file` the mark `zone`; the date of the file stays.
///
/// # Errors
///
/// Windows' own; [`has_no_streams`] tells a disk that cannot hold a mark.
pub fn set_zone(file: &Path, zone: &[u8]) -> io::Result<()> {
    let modified = std::fs::metadata(verbatim(file))?.modified()?;
    let mut stream = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(stream(file))?;
    stream.write_all(zone)?;
    // (the date is the whole file's, whichever stream is written)
    stream.set_modified(modified)
}

/// Whether `e`, of [`set_zone`], is that of a disk without streams.
pub fn has_no_streams(e: &io::Error) -> bool {
    e.raw_os_error().is_some_and(|c| NO_STREAMS.contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_mark_is_read_and_given() {
        let dir = std::env::temp_dir().join(format!("hold-zone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.zip"), dir.join("b.txt."));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(verbatim(&b), "b").unwrap();
        assert_eq!(zone_of(&a), None, "none of its own");
        assert_eq!(zone_of(&dir.join("absent")), None);
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let file = OpenOptions::new().write(true).open(verbatim(&b)).unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        let zone = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://exemple.fr/\r\n";
        set_zone(&b, zone).unwrap();
        assert_eq!(zone_of(&b).as_deref(), Some(&zone[..]));
        let meta = std::fs::metadata(verbatim(&b)).unwrap();
        assert_eq!((meta.modified().unwrap(), meta.len()), (old, 1));
        // one that is held by another program: the Internet's, never none
        use std::os::windows::fs::OpenOptionsExt;
        let held = OpenOptions::new().read(true).share_mode(0).open(stream(&b));
        assert_eq!(zone_of(&b).as_deref(), Some(INTERNET));
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
