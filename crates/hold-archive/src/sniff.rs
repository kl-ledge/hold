//! Which files are entered like folders: by their name for Enter, by their content for Ctrl PgDn.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use crate::error::guarded;
use crate::format::{Kind, kind_of_name, sniff_kind};
use crate::list::open_stream;
use crate::{fs, volume};

/// Archives that are something else first: a program, a comic book.
const DOCUMENTS: [&str; 8] = ["jar", "apk", "nupkg", "vsix", "cbz", "cbr", "cb7", "cbt"];

/// Whether Enter opens a file of this name as a folder. Not a document that happens to be an
/// archive (docx, jar, epub, cbz…), which its own program opens. Reads nothing.
pub fn opens_on_enter(name: &str) -> bool {
    let name = name.to_lowercase();
    if let Some((_, part)) = volume::split_number(&name) {
        return part == 1;
    }
    let document = name
        .rsplit_once('.')
        .is_some_and(|(_, e)| DOCUMENTS.contains(&e));
    !document && kind_of_name(&name).is_some()
}

/// Whether `file` is an archive, whatever its name: its first bytes say. Reads a few kilobytes.
pub fn sniff(file: &Path) -> bool {
    content_kind(file).is_some()
}

/// The kind of archive `file` is by its content.
pub(crate) fn content_kind(file: &Path) -> Option<Kind> {
    if !fs::is_file(file) {
        return None;
    }
    if let Some(kind) = sniff_kind(file) {
        return Some(kind);
    }
    let mut start = Vec::new();
    let mut f = fs::open(file).ok()?;
    (&mut f).take(512).read_to_end(&mut start).ok()?;
    let pair = match start.as_slice() {
        [0x1f, 0x8b, 8, ..] => (Kind::TarGz, Kind::Gz),
        [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => (Kind::TarXz, Kind::Xz),
        [0x28, 0xb5, 0x2f, 0xfd, ..] => (Kind::TarZst, Kind::Zst),
        [
            b'B',
            b'Z',
            b'h',
            b'1'..=b'9',
            0x31,
            0x41,
            0x59,
            0x26,
            0x53,
            0x59,
            ..,
        ] => (Kind::TarBz2, Kind::Bz2),
        _ if is_tar_header(&start) => return Some(Kind::Tar),
        _ => return is_image(&mut f).then_some(Kind::Iso),
    };
    // a tar inside?
    let inner = guarded(|| {
        let mut start = Vec::new();
        let stream = open_stream(pair.0, file, Arc::default())?;
        stream.take(512).read_to_end(&mut start)?;
        Ok(start)
    });
    Some(match inner {
        Ok(start) if is_tar_header(&start) => pair.0,
        _ => pair.1,
    })
}

pub(crate) fn is_tar_header(block: &[u8]) -> bool {
    let Ok(block) = <&[u8; 512]>::try_from(block) else {
        return false;
    };
    let header = tar::Header::from_byte_slice(block);
    // (the sum of the bytes, those of the sum itself counted as spaces)
    let sum = |r: std::ops::Range<usize>| block[r].iter().map(|&b| u32::from(b)).sum::<u32>();
    block[0] != 0
        && header
            .cksum()
            .is_ok_and(|c| c == sum(0..148) + sum(156..512) + 8 * 32)
}

/// ISO 9660 or UDF: a volume descriptor in one of the sectors that hold them.
fn is_image(f: &mut (impl Read + Seek)) -> bool {
    (16..24).any(|sector| {
        let mut id = [0u8; 6];
        f.seek(SeekFrom::Start(sector * 2048)).is_ok()
            && f.read_exact(&mut id).is_ok()
            && matches!(&id[1..], b"CD001" | b"NSR02" | b"NSR03")
    })
}
