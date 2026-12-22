//! 7z by the sevenz-rust2 crate: what rarchive cannot decode, and the members it gave up on after
//! a damaged one. On one thread. Also what a 7z asks of memory, looked at before rarchive decodes
//! it.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use sevenz_rust2::{Archive, BlockDecoder, EncoderMethod};

use crate::Secret;
use crate::drive::{Taker, drain, pour};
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
        let mut broken = false;
        let res = decoder.for_each_entries(&mut |e, r| {
            let i = index(e);
            seen[i] = true;
            let mut r = Watched {
                inner: r,
                broken: false,
            };
            let step = if t.wants(count[i]) {
                wanted -= 1;
                let found = found(e, encrypted);
                match t.begin(count[i], Some(&found)) {
                    Ok(true) => pour(t, count[i], &found.name, &mut r),
                    Ok(false) => skip(&mut r, t),
                    Err(e) => Err(e),
                }
            } else {
                skip(&mut r, t)
            };
            broken = r.broken;
            stop = step.err();
            // (going on, the crate reads the block again: never after its decoder failed)
            Ok(stop.is_none() && !broken && wanted > 0)
        });
        if let Some(e) = stop {
            return Err(e);
        }
        let lost = match res {
            Err(e) => Some(map_7z_pw(e, given)),
            Ok(_) if broken => Some(ArchiveError::Damaged(None)),
            Ok(_) => None,
        };
        if let Some(e) = lost {
            for i in files
                .clone()
                .filter(|&i| !seen[i] && ar.files[i].has_stream)
            {
                t.ask()?;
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

/// A member's bytes, and whether the block's decoder failed while they were read. Such a decoder is
/// never to be read again: some then loop for ever. A checksum that does not match is no failure
/// of it: the next member can be read.
struct Watched<'a> {
    inner: &'a mut dyn Read,
    broken: bool,
}

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let r = self.inner.read(buf);
        if let Err(e) = &r {
            self.broken |= e.kind() != io::ErrorKind::Interrupted && !is_checksum(e);
        }
        r
    }
}

fn is_checksum(e: &io::Error) -> bool {
    e.get_ref()
        .and_then(|e| e.downcast_ref::<sevenz_rust2::Error>())
        .is_some_and(|e| matches!(e, sevenz_rust2::Error::ChecksumVerificationFailed))
}

/// Reads past a member, to its end or its first error. That its content is damaged does not
/// matter; that the archive cannot be read does.
fn skip<T: Taker>(r: &mut dyn Read, t: &T) -> Result<()> {
    let mut buf = vec![0; CHUNK];
    loop {
        t.ask()?;
        match r.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => {
                return match ArchiveError::from(e) {
                    e @ ArchiveError::Io(_) => Err(e),
                    _ => Ok(()),
                };
            }
        }
    }
}

/// Checks a password on the first encrypted file: only its content tells.
pub(crate) fn verify(
    ar: &Archive,
    path: &Path,
    password: Option<&Secret>,
    go_on: &dyn Fn() -> Result<()>,
) -> Result<()> {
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
    let mut read = Ok(());
    let res = decoder.for_each_entries(&mut |_, r| {
        read = drain(r, go_on);
        Ok(false)
    });
    match read {
        Err(ArchiveError::Cancelled) => read,
        Ok(()) if res.is_ok() => Ok(()),
        _ => Err(ArchiveError::PasswordWrong),
    }
}

/// What reading the content of a 7z asks for.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Needs {
    /// The most memory a block's dictionaries take.
    pub dictionary: u64,
    /// rarchive must keep to one thread. It cuts an LZMA2 stream this big into pieces and decodes
    /// them ahead on threads of its own, each into a buffer as big as the piece says it is: a
    /// made-up piece can say terabytes, and a refused buffer ends the program; one of those threads
    /// that panics is waited for, for ever.
    pub alone: bool,
}

/// The size of an LZMA2 stream rarchive decodes ahead.
const AHEAD: u64 = 16 << 20;

pub(crate) fn needs(ar: &Archive) -> Needs {
    let mut needs = Needs::default();
    for block in &ar.blocks {
        let coders = || block.coders.iter().map(|c| (c.encoder_method_id(), c));
        let memory = coders().map(|(id, c)| dictionary(id, c.properties())).sum();
        needs.dictionary = needs.dictionary.max(memory);
        let lzma2 = coders().any(|(id, _)| id == EncoderMethod::ID_LZMA2);
        // (of any coder: the last one's need not be as big)
        let mut sizes = (0..block.coders.len()).map(|i| block.get_unpack_size_at_index(i));
        needs.alone |= lzma2 && sizes.any(|size| size >= AHEAD);
    }
    needs
}

/// The memory a coder of a 7z asks for, by its properties.
fn dictionary(id: &[u8], properties: &[u8]) -> u64 {
    match (id, properties) {
        (EncoderMethod::ID_LZMA | EncoderMethod::ID_PPMD, &[_, a, b, c, d, ..]) => {
            u32::from_le_bytes([a, b, c, d]).into()
        }
        (EncoderMethod::ID_LZMA2, &[p, ..]) if p < 40 => (2 | u64::from(p & 1)) << (p / 2 + 11),
        (EncoderMethod::ID_LZMA2, _) => u32::MAX.into(),
        _ => 0,
    }
}

/// The biggest dictionary, and the most bytes, of a header that is itself packed: 7-Zip gives it no
/// more than its own size, and 256 MB describe more files than [a table](crate::Table) holds.
const HEADER_MAX: u64 = 256 << 20;

/// Refuses a 7z whose header, itself packed, asks for more memory than any honest one: every reader
/// gives it what it asks. Nothing is decoded here.
pub(crate) fn header_is_sane(src: &mut (impl Read + Seek)) -> Result<()> {
    let damaged = || ArchiveError::Damaged(None);
    let len = src.seek(SeekFrom::End(0))?;
    src.rewind()?;
    let mut start = [0; 32];
    src.read_exact(&mut start)?;
    let number = |at: usize| {
        start[at..at + 8]
            .iter()
            .rev()
            .fold(0, |n, &b| n << 8 | u64::from(b))
    };
    if start[8..].iter().all(|&b| b == 0) {
        // (its writing never ended: the crate would try as a header each byte that looks like one)
        return Err(damaged());
    }
    let (at, size) = (number(12), number(20));
    if size == 0 {
        return Ok(());
    }
    let end = at.checked_add(32).and_then(|at| at.checked_add(size));
    if end.is_none_or(|end| end > len) || size > HEADER_MAX {
        return Err(damaged());
    }
    src.seek(SeekFrom::Start(32 + at))?;
    // (what describes a packed header is a hundred bytes long)
    let mut head = Vec::new();
    src.take(size.min(1 << 16)).read_to_end(&mut head)?;
    const PACKED: u8 = 0x17;
    match head.split_first() {
        Some((&PACKED, streams)) => match packed_header_asks(streams) {
            Some(most) if most <= HEADER_MAX => Ok(()),
            _ => Err(damaged()),
        },
        _ => Ok(()),
    }
}

/// The biggest dictionary or size in the description of a packed header; `None` when it makes no
/// sense.
fn packed_header_asks(mut b: &[u8]) -> Option<u64> {
    let b = &mut b;
    let mut next = byte(b)?;
    if next == 0x06 {
        // where the packed streams are: position, count, sizes, checksums
        number(b)?;
        let streams = number(b)?;
        loop {
            match byte(b)? {
                0 => break,
                0x09 => (0..streams).try_for_each(|_| number(b).map(|_| ()))?,
                0x0A => {
                    let known = match byte(b)? {
                        0 => {
                            let bits = take(b, streams.div_ceil(8))?;
                            bits.iter().map(|b| u64::from(b.count_ones())).sum()
                        }
                        _ => streams,
                    };
                    take(b, known.checked_mul(4)?)?;
                }
                _ => return None,
            }
        }
        next = byte(b)?;
    }
    // the blocks, not kept elsewhere
    if next != 0x07 || byte(b)? != 0x0B {
        return None;
    }
    let blocks = number(b)?;
    if byte(b)? != 0 {
        return None;
    }
    let (mut most, mut outputs) = (0, 0u64);
    for _ in 0..blocks {
        let (mut ins, mut outs) = (0u64, 0u64);
        for _ in 0..number(b)? {
            let flags = byte(b)?;
            let id = take(b, (flags & 0x0F).into())?;
            let (i, o) = match flags & 0x10 {
                0 => (1, 1),
                _ => (number(b)?, number(b)?),
            };
            (ins, outs) = (ins.checked_add(i)?, outs.checked_add(o)?);
            let properties = match flags & 0x20 {
                0 => &[],
                _ => {
                    let size = number(b)?;
                    take(b, size)?
                }
            };
            most = most.max(dictionary(id, properties));
        }
        // how the coders are bound, and which inputs are packed streams
        let binds = outs.checked_sub(1)?;
        let packed = ins.checked_sub(binds)?;
        let numbers = binds.checked_mul(2)? + if packed > 1 { packed } else { 0 };
        (0..numbers).try_for_each(|_| number(b).map(|_| ()))?;
        outputs = outputs.checked_add(outs)?;
    }
    if byte(b)? != 0x0C {
        return None;
    }
    for _ in 0..outputs {
        most = most.max(number(b)?);
    }
    Some(most)
}

fn take<'a>(b: &mut &'a [u8], n: u64) -> Option<&'a [u8]> {
    let (taken, rest) = b.split_at_checked(usize::try_from(n).ok()?)?;
    *b = rest;
    Some(taken)
}

fn byte(b: &mut &[u8]) -> Option<u8> {
    take(b, 1).map(|b| b[0])
}

/// 7z's number: the leading ones of the first byte count the bytes that follow.
fn number(b: &mut &[u8]) -> Option<u64> {
    let first = byte(b)?;
    let more = first.leading_ones();
    let low = take(b, more.into())?;
    let low = low.iter().rev().fold(0, |n, &b| n << 8 | u64::from(b));
    // (the bits left in the first byte are the highest)
    let high = u64::from(first) & (0x7F_u64 >> more);
    Some(high.checked_shl(8 * more).unwrap_or(0) | low)
}
