//! 7z by the sevenz-rust2 crate: what rarchive cannot decode, and the members it gave up on after
//! a damaged one. On one thread. Also what a 7z asks of memory, looked at before rarchive decodes
//! it.

use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use sevenz_rust2::{Archive, BlockDecoder, EncoderMethod};

use crate::Secret;
use crate::drive::{Taker, pour};
use crate::error::{ArchiveError, At, Result};
use crate::list::{CHUNK, Found, What, map_7z_pw, nt_mtime, open_7z_archive, sz_password};
use crate::volume::open_source;

/// `FILE_ATTRIBUTE_REPARSE_POINT`, as a 7z made on Windows stores it: a link.
pub(crate) const REPARSE_POINT: u32 = 0x400;

/// The archive's files as rarchive orders them, which is how they are counted: those without
/// content (folders, empty files) first.
pub(crate) fn order(ar: &Archive) -> Vec<usize> {
    let (empty, full): (Vec<usize>, Vec<usize>) =
        (0..ar.files.len()).partition(|&i| !ar.files[i].has_stream);
    [empty, full].concat()
}

pub(crate) fn found(e: &sevenz_rust2::ArchiveEntry, encrypted: bool) -> Found {
    let attributes = match e.has_windows_attributes {
        true => e.windows_attributes,
        false => 0,
    };
    // (a Unix mode is in the high half, when bit 15 says so)
    let unix_link = attributes & 0x8000 != 0 && (attributes >> 16) & 0o170_000 == 0o120_000;
    Found {
        name: e.name.clone(),
        what: match () {
            () if attributes & REPARSE_POINT != 0 || unix_link => What::Link,
            () if e.is_directory => What::Folder,
            () => What::File,
        },
        size: if e.is_directory { 0 } else { e.size },
        packed: e.compressed_size,
        modified: nt_mtime(e),
        encrypted: encrypted && e.has_stream,
    }
}

/// Reads the members, block after block. A block that breaks loses its later members only.
pub(crate) fn drive<T: Taker>(path: &Path, password: Option<&Secret>, t: &mut T) -> Result<()> {
    let given = Secret::given(password).is_some();
    let ar = open_7z_archive(path, password)?;
    let encrypted = crate::list::sz_is_encrypted(&ar);
    let mut count = vec![0; ar.files.len()];
    for (n, i) in order(&ar).into_iter().enumerate() {
        count[i] = n;
    }
    // where the reader's `&ArchiveEntry` is in `files`
    let base = ar.files.as_ptr() as usize;
    let size = size_of::<sevenz_rust2::ArchiveEntry>();
    let index = |e: &sevenz_rust2::ArchiveEntry| (std::ptr::from_ref(e) as usize - base) / size;
    let mut seen = vec![false; ar.files.len()];
    let password = sz_password(password);
    let mut src = open_source(path).at(path)?;
    for block in 0..ar.blocks.len() {
        if t.finished() {
            return Ok(());
        }
        let decoder = BlockDecoder::new(1, block, &ar, &password, &mut src);
        let entries = decoder.entries();
        let first = entries.first().map_or(0, index);
        let files = first..first + entries.len();
        let mut wanted = files.clone().filter(|&i| t.wants(count[i])).count();
        if wanted == 0 {
            files.for_each(|i| seen[i] = true);
            continue;
        }
        let mut stop = None;
        let res = decoder.for_each_entries(&mut |e, r| {
            let i = index(e);
            seen[i] = true;
            let step = t.wants(count[i]).then(|| -> Result<()> {
                wanted -= 1;
                let found = found(e, encrypted);
                if t.begin(count[i], Some(&found))? {
                    pour(t, count[i], &found.name, r)?;
                }
                Ok(())
            });
            match step {
                Some(Err(e)) => {
                    stop = Some(e);
                    Ok(false)
                }
                Some(Ok(())) => Ok(wanted > 0),
                None => match skip(r, t) {
                    Err(e) => {
                        stop = Some(e);
                        Ok(false)
                    }
                    Ok(()) => Ok(true),
                },
            }
        });
        if let Some(e) = stop {
            return Err(e);
        }
        if let Err(e) = res {
            let e = map_7z_pw(e, given);
            for i in files
                .clone()
                .filter(|&i| !seen[i] && ar.files[i].has_stream)
            {
                if t.wants(count[i]) {
                    t.failed(count[i], e.clone().in_member(&ar.files[i].name))?;
                }
            }
            files.for_each(|i| seen[i] |= ar.files[i].has_stream);
        } else {
            files.for_each(|i| seen[i] = true);
        }
    }
    // folders and empty files
    for (i, e) in ar.files.iter().enumerate().filter(|&(i, _)| !seen[i]) {
        if t.begin(count[i], Some(&found(e, encrypted)))? {
            t.end()?;
        }
    }
    Ok(())
}

/// Reads past a member. Its checksum does not matter: the crate would end the block for it.
fn skip<T: Taker>(r: &mut dyn Read, t: &T) -> Result<()> {
    let mut buf = vec![0; CHUNK];
    let mut errors = 0;
    // (a stream that is broken gives its error again and again)
    while errors < 2 {
        t.ask()?;
        match r.read(&mut buf) {
            Ok(0) => break,
            Ok(_) => errors = 0,
            Err(_) => errors += 1,
        }
    }
    Ok(())
}

/// Checks a password on the first encrypted file: only its content tells.
pub(crate) fn verify(ar: &Archive, path: &Path, password: Option<&Secret>) -> Result<()> {
    let mut src = open_source(path).at(path)?;
    let password = sz_password(password);
    let is_aes = |b: &sevenz_rust2::Block| {
        b.coders
            .iter()
            .any(|c| c.encoder_method_id() == EncoderMethod::ID_AES256_SHA256)
    };
    let smallest = (0..ar.blocks.len())
        .filter(|&b| is_aes(&ar.blocks[b]))
        .min_by_key(|&b| ar.blocks[b].get_unpack_size());
    let Some(block) = smallest else {
        return Ok(());
    };
    let decoder = BlockDecoder::new(1, block, ar, &password, &mut src);
    let mut right = true;
    let res = decoder.for_each_entries(&mut |_, r| {
        right = io::copy(r, &mut io::sink()).is_ok();
        Ok(false)
    });
    match right && res.is_ok() {
        true => Ok(()),
        false => Err(ArchiveError::PasswordWrong),
    }
}

/// What rarchive may be asked for a 7z.
pub(crate) struct Needs {
    /// The most memory a block's dictionaries take.
    pub memory: u64,
    /// The biggest piece of an LZMA2 stream that would be decoded ahead, in memory.
    pub piece: u64,
}

/// rarchive cuts a big LZMA2 stream into pieces and decodes them ahead, each into a buffer as big
/// as the pieces say they are: a few megabytes of made-up pieces can say terabytes, and a refused
/// buffer ends the program. So their headers are read here first.
pub(crate) fn needs(
    path: &Path,
    password: Option<&Secret>,
    go_on: &dyn Fn() -> Result<()>,
) -> Result<Needs> {
    let ar = open_7z_archive(path, password)?;
    let dictionary = |c: &sevenz_rust2::Coder| -> u64 {
        match (c.encoder_method_id(), c.properties()) {
            (EncoderMethod::ID_LZMA | EncoderMethod::ID_PPMD, &[_, a, b, c, d, ..]) => {
                u32::from_le_bytes([a, b, c, d]).into()
            }
            (EncoderMethod::ID_LZMA2, &[p, ..]) if p < 40 => (2 | u64::from(p & 1)) << (p / 2 + 11),
            (EncoderMethod::ID_LZMA2, _) => u32::MAX.into(),
            _ => 0,
        }
    };
    let mut needs = Needs {
        memory: 0,
        piece: 0,
    };
    let firsts = ar.stream_map.block_first_pack_stream_index();
    let mut src = BufReader::with_capacity(16, open_source(path).at(path)?);
    for (b, block) in ar.blocks.iter().enumerate() {
        let memory = block.coders.iter().map(dictionary).sum::<u64>() + (1 << 20);
        needs.memory = needs.memory.max(memory);
        let lzma2 = |c: &sevenz_rust2::Coder| c.encoder_method_id() == EncoderMethod::ID_LZMA2;
        if !block.coders.iter().any(lzma2) {
            continue;
        }
        let sizes = ar.pack_sizes();
        let offsets = ar.stream_map.pack_stream_offsets();
        let first = firsts.get(b).copied().unwrap_or(sizes.len());
        let last = firsts.get(b + 1).copied().unwrap_or(sizes.len());
        let streams = offsets.iter().zip(sizes).take(last).skip(first);
        for (&offset, &size) in streams {
            let at = offset.saturating_add(ar.pack_pos()).saturating_add(32);
            src.seek(SeekFrom::Start(at)).at(path)?;
            if let Some(piece) = biggest_piece(&mut src, size, go_on)? {
                needs.piece = needs.piece.max(piece);
            }
        }
    }
    Ok(needs)
}

/// The most bytes between two resets of the dictionary, by the stream's chunk headers; `None` for
/// what is no LZMA2 stream, which rarchive does not cut either.
fn biggest_piece(
    src: &mut (impl Read + Seek),
    packed: u64,
    go_on: &dyn Fn() -> Result<()>,
) -> Result<Option<u64>> {
    let (mut left, mut piece, mut biggest) = (packed, 0u64, 0u64);
    let mut chunks = 0u32;
    while left > 0 {
        if chunks.is_multiple_of(1024) {
            go_on()?;
        }
        chunks = chunks.wrapping_add(1);
        let mut h = [0u8; 6];
        if src.read_exact(&mut h[..1]).is_err() || h[0] == 0 {
            break;
        }
        let (head, reset) = match h[0] {
            1 => (3, true),
            2 => (3, false),
            c @ 0x80.. => (5 + u64::from(c >= 0xC0), c >= 0xE0),
            _ => return Ok(None),
        };
        if src.read_exact(&mut h[1..head as usize]).is_err() {
            break;
        }
        let two = |i: usize| u64::from(u16::from_be_bytes([h[i], h[i + 1]])) + 1;
        let (unpacked, skip) = match h[0] {
            c @ 0x80.. => ((u64::from(c & 0x1F) << 16) + two(1), two(3)),
            _ => (two(1), two(1)),
        };
        if reset {
            piece = 0;
        }
        piece += unpacked;
        biggest = biggest.max(piece);
        if src.seek(SeekFrom::Current(skip as i64)).is_err() {
            break;
        }
        left = left.saturating_sub(head + skip);
    }
    Ok(Some(biggest))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seven bytes of LZMA2 say 2 MB: the pieces are measured by what they say.
    #[test]
    fn the_biggest_piece_is_what_the_headers_say() {
        let measure = |stream: &[u8]| {
            let mut src = io::Cursor::new(stream);
            biggest_piece(&mut src, stream.len() as u64, &|| Ok(())).unwrap()
        };
        let (reset, more) = (
            [0xFF, 0xFF, 0xFF, 0, 0, 0x5D, 9],
            [0x9F, 0xFF, 0xFF, 0, 0, 9],
        );
        assert_eq!(measure(&reset), Some(2 << 20));
        let long = [&reset[..], &more.repeat(1000), &reset, &[0]].concat();
        assert_eq!(measure(&long), Some(1001 * (2 << 20)));
        // stored chunks, the second one after a reset
        assert_eq!(measure(&[1, 0, 1, 7, 7, 1, 0, 0, 7, 0]), Some(2));
        assert_eq!(measure(&[0x55, 1, 2]), None);
    }
}
