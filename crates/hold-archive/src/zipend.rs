//! What a zip says of itself at its end, compared with what was read of it. rarchive stops at the
//! first entry of the central directory it does not know, and says nothing: one changed byte there,
//! and the files after it would be missing without a word.

use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::error::{ArchiveError, At, Result};
use crate::volume::open_source;

const END: u32 = 0x0605_4b50;
const END_64: u32 = 0x0606_4b50;
const LOCATOR: u32 = 0x0706_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;
const LOCATOR_LEN: usize = 20;
const END_64_LEN: usize = 56;

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from(u32_at(b, i)) | u64::from(u32_at(b, i + 4)) << 32
}

/// The end record.
struct End {
    entries: u64,
    /// `entries` is from the 64-bit record. (Otherwise it has 16 bits, and some old programs wrote
    /// what is left of a greater number.)
    exact: bool,
    /// Where the central directory is in the file, and its length.
    directory: (u64, u64),
    /// How much there is before the archive: a program that extracts itself.
    before: u64,
    /// Entries of a directory come after it: it is that of a zip stored in this one, whose own end
    /// is damaged.
    inner: bool,
}

impl End {
    /// `None` when there is none, or none that can be understood.
    fn read(src: &mut (impl Read + Seek)) -> io::Result<Option<End>> {
        let len = src.seek(SeekFrom::End(0))?;
        // (its comment has 64 KB at most)
        let from = len.saturating_sub((LOCATOR_LEN + 22 + 0xFFFF) as u64);
        src.seek(SeekFrom::Start(from))?;
        let mut tail = Vec::new();
        src.read_to_end(&mut tail)?;
        let Some(at) = (0..tail.len().saturating_sub(21)).rev().find(|&i| {
            u32_at(&tail, i) == END && i + 22 + usize::from(u16_at(&tail, i + 20)) <= tail.len()
        }) else {
            return Ok(None);
        };
        let e = &tail[at..];
        let mut end = End {
            entries: u16_at(e, 10).into(),
            exact: false,
            directory: (u32_at(e, 16).into(), u32_at(e, 12).into()),
            before: 0,
            inner: e[22 + usize::from(u16_at(e, 20))..]
                .windows(4)
                .any(|b| u32_at(b, 0) == CENTRAL),
        };
        let mut ends = from + at as u64;
        if at >= LOCATOR_LEN && u32_at(&tail, at - LOCATOR_LEN) == LOCATOR {
            ends -= LOCATOR_LEN as u64;
            // (where it says, or right before when something was put in front of the archive)
            let said = u64_at(&tail, at - LOCATOR_LEN + 8);
            let mut record = [0; END_64_LEN];
            let mut found = None;
            for place in [Some(said), ends.checked_sub(END_64_LEN as u64)] {
                let Some(place) = place.filter(|p| *p <= len) else {
                    continue;
                };
                src.seek(SeekFrom::Start(place))?;
                match src.read_exact(&mut record) {
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => continue,
                    r => r?,
                }
                if u32_at(&record, 0) == END_64 {
                    found = Some(place);
                    break;
                }
            }
            let Some(place) = found else {
                return Ok(None);
            };
            ends = place;
            end.entries = u64_at(&record, 32);
            end.exact = true;
            end.directory = (u64_at(&record, 48), u64_at(&record, 40));
        }
        let (at, size) = end.directory;
        end.before = at
            .checked_add(size)
            .and_then(|e| ends.checked_sub(e))
            .unwrap_or(0);
        end.directory.0 = at.saturating_add(end.before);
        Ok(Some(end))
    }
}

/// Refuses a zip of which `read` entries were read when it says that it has another number of them.
pub(crate) fn all_read(path: &Path, read: usize) -> Result<()> {
    let mut src = open_source(path).at(path)?;
    let Some(end) = End::read(&mut src).at(path)? else {
        return Ok(());
    };
    let read = read as u64;
    let cut = !end.exact && read > 0xFFFF && read & 0xFFFF == end.entries;
    match !end.inner && (read == end.entries || cut) {
        true => Ok(()),
        false => Err(ArchiveError::Damaged(None)),
    }
}

/// Refuses a zip whose central directory was found elsewhere (`at`) than its end record says: that of
/// a zip stored in it, when its own is damaged.
pub(crate) fn found_at(path: &Path, at: u64) -> Result<()> {
    let mut src = open_source(path).at(path)?;
    match End::read(&mut src).at(path)? {
        Some(end) if end.inner || end.directory.0 != at => Err(ArchiveError::Damaged(None)),
        _ => Ok(()),
    }
}

/// The number of each entry whose name or kind is not what its own header, before its data, or its
/// checksum say: nothing else in a zip checks a name.
pub(crate) fn altered(path: &Path, go_on: &dyn Fn() -> Result<()>) -> Result<Vec<usize>> {
    let mut src = BufReader::new(open_source(path).at(path)?);
    let Some(end) = End::read(&mut src).at(path)? else {
        return Ok(Vec::new());
    };
    let (at, size) = end.directory;
    src.seek(SeekFrom::Start(at)).at(path)?;
    let mut directory = Vec::new();
    (&mut src).take(size).read_to_end(&mut directory).at(path)?;
    let (mut altered, mut i, mut n) = (Vec::new(), 0, 0);
    let mut own = Vec::new();
    while i + 46 <= directory.len() && u32_at(&directory, i) == CENTRAL {
        go_on()?;
        let h = &directory[i..];
        let [name, extra, comment] = [28, 30, 32].map(|at| usize::from(u16_at(h, at)));
        let total = 46 + name + extra + comment;
        if total > h.len() {
            break;
        }
        let (flags, name) = (u16_at(h, 8), &h[46..46 + name]);
        // (MS-DOS' mark of a folder: one has no content, and so no checksum)
        let folder = h[5] == 0 && u32_at(h, 38) & 0x10 != 0 && !name.ends_with(b"/");
        let mut other = folder && u32_at(h, 16) != 0;
        let offset = u32_at(h, 42);
        // (one past 4 GB is not looked for; bit 13: the names are hidden)
        if offset != u32::MAX && flags & 0x2000 == 0 {
            src.seek(SeekFrom::Start(u64::from(offset) + end.before))
                .at(path)?;
            let mut head = [0; 30];
            own.clear();
            if src.read_exact(&mut head).is_ok() && u32_at(&head, 0) == LOCAL {
                let len = u16_at(&head, 26).into();
                (&mut src).take(len).read_to_end(&mut own).at(path)?;
                let slash = |b: &u8| if *b == b'\\' { b'/' } else { *b };
                other |= !own.iter().map(slash).eq(name.iter().map(slash));
            }
        }
        if other {
            altered.push(n);
        }
        n += 1;
        i += total;
    }
    Ok(altered)
}
