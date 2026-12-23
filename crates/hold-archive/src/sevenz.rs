//! 7z by the sevenz-rust2 crate: what rarchive cannot decode, and the members it gave up on after
//! a damaged one. On one thread. Also what a 7z asks of memory, looked at before rarchive decodes
//! it.

use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use sevenz_rust2::{Archive, BlockDecoder, EncoderMethod};

use crate::drive::{Taker, drain, pour};
use crate::error::{ArchiveError, At, Result};
use crate::list::{CHUNK, Found, What, map_7z_pw, nt_mtime, open_7z_archive, sz_password};
use crate::table::{MAX_MEMBERS, MAX_NAMES, MAX_PATH};
use crate::volume::open_source;
use crate::{Secret, own};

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
        checked: e.has_crc || e.size == 0,
    }
}

/// The archive, to decode it: refused when a block's dictionaries take too much.
pub(crate) fn open_to_decode(path: &Path, password: Option<&Secret>) -> Result<Archive> {
    let ar = open_7z_archive(path, password)?;
    own::fits(Some(needs(&ar).dictionary), rarchive::available_memory())?;
    Ok(ar)
}

/// Reads the members, block after block. A block that breaks loses its later members only.
pub(crate) fn drive<T: Taker>(path: &Path, password: Option<&Secret>, t: &mut T) -> Result<()> {
    let given = Secret::given(password).is_some();
    let ar = open_to_decode(path, password)?;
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
            let mut r = Watched::new(r);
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
    /// Any error, a checksum's too.
    failed: bool,
}

impl<'a> Watched<'a> {
    fn new(inner: &'a mut dyn Read) -> Self {
        Watched {
            inner,
            broken: false,
            failed: false,
        }
    }
}

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let r = self.inner.read(buf);
        if let Err(e) = &r {
            let failed = e.kind() != io::ErrorKind::Interrupted;
            self.failed |= failed;
            self.broken |= failed && !is_checksum(e);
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
#[derive(Default)]
pub(crate) struct Needs {
    /// The most memory a block's [dictionaries](Memory::dictionary) take.
    pub dictionary: u64,
    /// The most memory a block takes, everything counted.
    pub memory: u64,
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
        let mut memory = Memory::default();
        let mut lzma2 = false;
        for coder in &block.coders {
            memory.add(coder.encoder_method_id(), coder.properties());
            lzma2 |= coder.encoder_method_id() == EncoderMethod::ID_LZMA2;
        }
        needs.dictionary = needs.dictionary.max(memory.dictionary());
        needs.memory = needs.memory.max(memory.all());
        // (of any coder: the last one's need not be as big)
        let mut sizes = (0..block.coders.len()).map(|i| block.get_unpack_size_at_index(i));
        needs.alone |= lzma2 && sizes.any(|size| size >= AHEAD);
    }
    needs
}

const MB: u64 = 1 << 20;

/// What the coders of one block take, in either reader. They are all at work at once: it is their
/// sum that has a limit.
#[derive(Default)]
struct Memory {
    dictionaries: u64,
    /// Beside the dictionaries: their buffers, and the tables of what they learn.
    around: u64,
}

impl Memory {
    /// The most that honest coders take around their dictionaries: BCJ2 and what it reads take 20
    /// MB.
    const AROUND: u64 = 64 * MB;

    /// Counts one more coder, by its method and properties.
    fn add(&mut self, id: &[u8], properties: &[u8]) {
        let size = |a, b, c, d| u64::from(u32::from_le_bytes([a, b, c, d]));
        let (dictionary, around) = match (id, properties) {
            (EncoderMethod::ID_LZMA, &[p, a, b, c, d, ..]) => {
                // (`p` is lc + 9 lp + 45 pb: 768 numbers of two bytes for each value of lc + lp bits)
                let bits = p % 9 + p / 9 % 5;
                (size(a, b, c, d), 3 * MB + (1536 << bits))
            }
            (EncoderMethod::ID_LZMA2, &[p, ..]) if p < 40 => {
                ((2 | u64::from(p & 1)) << (p / 2 + 11), 3 * MB)
            }
            (EncoderMethod::ID_LZMA2, _) => (u32::MAX.into(), 0),
            (EncoderMethod::ID_PPMD, &[_, a, b, c, d, ..]) => (size(a, b, c, d), 0),
            // (its data says how much, and its decoder refuses more than this)
            (EncoderMethod::ID_ZSTD, _) => (128 * MB, 0),
            (EncoderMethod::ID_BZIP2 | EncoderMethod::ID_BCJ2, _) => (0, 4 * MB),
            // (AES, Deflate, filters: some tens of kilobytes)
            _ => (0, 0),
        };
        self.dictionaries += dictionary;
        // (rarchive reads each packed stream through a buffer of 1 MB; BCJ2's are counted above)
        self.around += around + MB;
    }

    /// What the limits are about: the dictionaries, and what no honest block takes around them.
    fn dictionary(&self) -> u64 {
        self.dictionaries + self.around.saturating_sub(Self::AROUND)
    }

    fn all(&self) -> u64 {
        self.dictionaries + self.around
    }
}

/// The most memory for the [dictionaries](Memory::dictionary) of a packed header: 7-Zip gives it
/// one, of no more than its own size.
const HEADER_DICTIONARY_MAX: u64 = 256 << 20;
/// The most bytes of a header: a full [table](crate::Table) takes two for each letter of its names,
/// and some tens for each file.
const HEADER_MAX: u64 = 2 * MAX_NAMES as u64 + (128 << 20);
/// The most packed streams, blocks and coders, all together: a file alone in its block, encrypted,
/// has one, one and two.
const MAX_PIECES: u64 = 2 * MAX_MEMBERS as u64;
/// The most bytes that describe a packed header, and a coder's properties: some tens in both.
const DESCRIPTION_MAX: u64 = 1 << 16;
const PROPERTIES_MAX: u64 = 1 << 10;
/// The most AES coders in a block. The key of each is slow to make, by design, and no cancel is
/// heard meanwhile. 7-Zip has one for each stream that BCJ2 reads.
const KEYS_MAX: u64 = 4;

/// The most memory the readers, and the table made with them, may take for a header: while it is
/// unpacked, then while it is read.
const MEMORY_MAX: u64 = 1 << 30;

/// What a header describes, or the bytes one of each takes.
#[derive(Debug, Default, Clone, Copy)]
struct Weight {
    /// The header's own bytes, unpacked.
    header: u64,
    files: u64,
    /// Bytes of the names, in UTF-8.
    names: u64,
    blocks: u64,
    coders: u64,
    inputs: u64,
    streams: u64,
    /// Bytes of the coders' properties.
    properties: u64,
}

/// One reader after the other has it all in memory. Measured, in tenths of a byte, by the peak of a
/// program reading a header with up to a million of each, and rounded up: sevenz-rust2 0.24.2 (which
/// also holds the header)…
const FIRST: Weight = Weight {
    header: 20,
    files: 1800,
    names: 12,
    blocks: 2000,
    coders: 1100,
    inputs: 160,
    streams: 320,
    properties: 12,
};
/// … then rarchive 0.1.2, and the table.
const SECOND: Weight = Weight {
    header: 0,
    files: 6000,
    names: 36,
    blocks: 4200,
    coders: 1360,
    inputs: 360,
    streams: 320,
    properties: 24,
};

impl Weight {
    fn times(&self, each: &Weight) -> u64 {
        let tenths = self.header * each.header
            + self.files * each.files
            + self.names * each.names
            + self.blocks * each.blocks
            + self.coders * each.coders
            + self.inputs * each.inputs
            + self.streams * each.streams
            + self.properties * each.properties;
        tenths / 10
    }

    /// Refuses what takes more than [`MEMORY_MAX`]. (Each count is limited where it is read: none
    /// of the products overflows.)
    fn fits(&self) -> Result<()> {
        within(self.times(&FIRST).max(self.times(&SECOND)), MEMORY_MAX)
    }
}

const PACKED_HEADER: u8 = 0x17;

/// Refuses a 7z whose header asks for more memory than any honest one: the readers make room for
/// all that it says there is, before they look for it. So it is read here first, keeping nothing.
///
/// Only the order all writers use is accepted: what the readers find is then what was counted,
/// though each forgives other mistakes.
///
/// `false` when there is no header: an archive of nothing.
pub(crate) fn header_is_sane(
    src: &mut (impl Read + Seek),
    password: Option<&Secret>,
) -> Result<bool> {
    let damaged = || ArchiveError::Damaged(None);
    let len = src.seek(SeekFrom::End(0))?;
    src.rewind()?;
    let mut start = [0; 32];
    src.read_exact(&mut start)?;
    if start[8..].iter().all(|&b| b == 0) {
        // (its writing never ended: the crate would try as a header each byte that looks like one)
        return Err(damaged());
    }
    let (at, size) = (little_endian(&start[12..20]), little_endian(&start[20..28]));
    if size == 0 {
        let sum = u64::from(crc32fast::hash(&start[12..]));
        return match sum == little_endian(&start[8..12]) {
            true => Ok(false),
            false => Err(damaged()),
        };
    }
    let end = at.checked_add(32).and_then(|at| at.checked_add(size));
    if end.is_none_or(|end| end > len) || size > HEADER_MAX {
        return Err(damaged());
    }
    src.seek(SeekFrom::Start(32 + at))?;
    let mut first = [0];
    src.read_exact(&mut first)?;
    if first != [PACKED_HEADER] {
        src.seek(SeekFrom::Start(32 + at))?;
        Described::new(BufReader::new(src.take(size)), size).header()?;
        return Ok(true);
    }

    if size > DESCRIPTION_MAX {
        return Err(damaged());
    }
    let mut head = Vec::new();
    src.take(size - 1).read_to_end(&mut head)?;
    let mut streams = Described::new(&head[..], size);
    if streams.byte()? != PACK_INFO {
        return Err(damaged());
    }
    streams.pack_info()?;
    if streams.byte()? != UNPACK_INFO {
        return Err(damaged());
    }
    streams.unpack_info()?;
    // (some writers have the checksum there)
    let mut read = head.len() - streams.r.len();
    let mut next = streams.byte()?;
    let has_parts = next == PARTS;
    if has_parts {
        streams.parts()?;
        read = head.len() - streams.r.len();
        next = streams.byte()?;
    }
    is(next, END)?;
    let size = streams.biggest;
    if streams.memory.dictionary() > HEADER_DICTIONARY_MAX
        || size > HEADER_MAX
        || !matches!(streams.blocks[..], [(1, _)])
    {
        return Err(damaged());
    }
    // (the crate gives it twice its size, as it grows)
    within(streams.memory.all() + 2 * size, MEMORY_MAX)?;
    let parts: &[u8] = if has_parts { &[] } else { &[PARTS, END] };
    unpacked(src, &[&head[..read], parts].concat(), size, password)?;
    Ok(true)
}

/// Reads the header packed in the streams that `streams` describes, of `size` bytes. The crate has
/// no way to unpack only that: it is given an archive that has the header as its only file.
fn unpacked(
    src: &mut (impl Read + Seek),
    streams: &[u8],
    size: u64,
    password: Option<&Secret>,
) -> Result<()> {
    let given = Secret::given(password).is_some();
    let password = sz_password(password);
    // a header with these streams and one file
    let before = [HEADER, MAIN_STREAMS];
    let header = [&before[..], streams, &[END, FILES, 1, END, END]].concat();
    let mut start = 0u64.to_le_bytes().to_vec();
    start.extend((header.len() as u64).to_le_bytes());
    start.extend(crc32fast::hash(&header).to_le_bytes());
    let crc = crc32fast::hash(&start).to_le_bytes();
    let made = [b"7z\xBC\xAF\x27\x1C\0\x04", &crc[..], &start, &header].concat();
    let ar = Archive::read(&mut io::Cursor::new(made), &password)?;

    let mut read = Err(ArchiveError::Damaged(None));
    let decoder = BlockDecoder::new(1, 0, &ar, &password, src);
    let res = decoder.for_each_entries(&mut |_, r| {
        let mut r = Watched::new(r);
        read = Described::new(BufReader::new(&mut r), size).header();
        // with a wrong password it is noise, which its checksum tells, at its end
        let noise = read.is_err()
            && crate::list::sz_is_encrypted(&ar)
            && (r.failed || drain(&mut r, &|| Ok(())).is_err());
        if noise {
            read = Err(ArchiveError::PasswordWrong);
        }
        Ok(false)
    });
    res.map_err(|e| map_7z_pw(e, given))?;
    read
}

const END: u8 = 0;
const HEADER: u8 = 1;
const PROPERTIES: u8 = 2;
const MAIN_STREAMS: u8 = 4;
const FILES: u8 = 5;
const PACK_INFO: u8 = 6;
const UNPACK_INFO: u8 = 7;
const PARTS: u8 = 8;
const SIZES: u8 = 9;
const CHECKSUMS: u8 = 0x0A;
const BLOCKS: u8 = 0x0B;
const UNPACKED_SIZES: u8 = 0x0C;
const PART_COUNTS: u8 = 0x0D;
const NAMES: u8 = 0x11;

/// The description of an archive, read piece by piece: what it counts is compared with the limits as
/// soon as it is said, and nothing is made from it but [`blocks`](Self::blocks), as they come.
struct Described<R> {
    r: R,
    /// What the coders of the last block take, and the biggest size of a coder's output.
    memory: Memory,
    biggest: u64,
    /// What was read of until now.
    so_far: Weight,
    /// The files in each block, and whether it has a checksum.
    blocks: Vec<(u64, bool)>,
}

impl<R: Read> Described<R> {
    /// `size`: the bytes of the header.
    fn new(r: R, size: u64) -> Self {
        Described {
            r,
            memory: Memory::default(),
            biggest: 0,
            so_far: Weight {
                header: size,
                ..Weight::default()
            },
            blocks: Vec::new(),
        }
    }

    /// All of it, to its end.
    fn header(&mut self) -> Result<()> {
        self.so_far.fits()?;
        self.expect(HEADER)?;
        let mut next = self.byte()?;
        if next == PROPERTIES {
            while self.byte()? != END {
                let size = self.number()?;
                self.skip(size)?;
            }
            next = self.byte()?;
        }
        if next == MAIN_STREAMS {
            next = self.byte()?;
            if next == PACK_INFO {
                self.pack_info()?;
                next = self.byte()?;
            }
            if next == UNPACK_INFO {
                self.unpack_info()?;
                next = self.byte()?;
            }
            if next == PARTS {
                self.parts()?;
                next = self.byte()?;
            }
            is(next, END)?;
            next = self.byte()?;
        }
        if next == FILES {
            self.files()?;
            next = self.byte()?;
        }
        is(next, END)
    }

    /// Where the packed streams are: their position, count, sizes and checksums.
    fn pack_info(&mut self) -> Result<()> {
        self.number()?;
        let streams = self.number()?;
        self.so_far.streams = streams;
        self.pieces()?;
        let mut next = self.byte()?;
        if next == SIZES {
            self.numbers(streams)?;
            next = self.byte()?;
        }
        if next == CHECKSUMS {
            self.checksums(streams, |_| {})?;
            next = self.byte()?;
        }
        is(next, END)
    }

    /// The blocks and their coders.
    fn unpack_info(&mut self) -> Result<()> {
        self.expect(BLOCKS)?;
        let blocks = self.count(MAX_MEMBERS as u64)?;
        self.so_far.blocks = blocks;
        self.pieces()?;
        // (not kept elsewhere)
        self.expect(0)?;
        let mut packed = 0;
        for _ in 0..blocks {
            packed += self.block()?;
            // (they are those of `pack_info`, each used once)
            if packed > self.so_far.streams {
                return Err(ArchiveError::Damaged(None));
            }
            self.pieces()?;
            self.blocks.push((1, false));
        }
        self.expect(UNPACKED_SIZES)?;
        for _ in 0..self.so_far.coders {
            self.biggest = self.biggest.max(self.number()?);
        }
        let mut next = self.byte()?;
        if next == CHECKSUMS {
            let mut known = std::mem::take(&mut self.blocks);
            let mut each = known.iter_mut();
            self.checksums(blocks, |has| {
                if let Some(block) = each.next() {
                    block.1 = has;
                }
            })?;
            self.blocks = known;
            next = self.byte()?;
        }
        is(next, END)
    }

    /// One block; gives the number of its packed streams. The limits are those of the readers.
    fn block(&mut self) -> Result<u64> {
        let coders = self.count(64)?;
        self.memory = Memory::default();
        let (mut inputs, mut keys) = (0, 0);
        for _ in 0..coders {
            let flags = self.byte()?;
            let mut id = [0; 15];
            let id = &mut id[..usize::from(flags & 0x0F)];
            self.r.read_exact(id)?;
            if flags & 0x10 == 0 {
                inputs += 1;
            } else {
                // (both readers know no other coder that reads several streams, and BCJ2 reads four;
                // that none is read twice is the crate's to say)
                let several = self.count(64)?;
                if several > 1 && (several != 4 || *id != *EncoderMethod::ID_BCJ2) {
                    return Err(ArchiveError::Damaged(None));
                }
                inputs += several;
                // (one output each)
                self.expect(1)?;
            }
            let mut properties = [0; 5];
            let mut known = 0;
            if flags & 0x20 != 0 {
                let size = self.number()?;
                if size > PROPERTIES_MAX {
                    return Err(ArchiveError::Damaged(None));
                }
                self.so_far.properties += size;
                known = size.min(5);
                self.r.read_exact(&mut properties[..known as usize])?;
                self.skip(size - known)?;
            }
            self.memory.add(id, &properties[..known as usize]);
            keys += u64::from(*id == *EncoderMethod::ID_AES256_SHA256);
            if keys > KEYS_MAX {
                return Err(ArchiveError::Damaged(None));
            }
            within(inputs, 64)?;
            // (no other way to pack it)
            is(flags & 0x80, 0)?;
        }
        // how the coders are bound, two numbers each, and which inputs are packed streams
        let binds = coders.checked_sub(1).ok_or(ArchiveError::Damaged(None))?;
        let packed = inputs
            .checked_sub(binds)
            .ok_or(ArchiveError::Damaged(None))?;
        self.numbers(2 * binds + if packed > 1 { packed } else { 0 })?;
        self.so_far.coders += coders;
        self.so_far.inputs += inputs;
        Ok(packed)
    }

    /// The files' contents in the blocks: how many, their sizes, their checksums.
    fn parts(&mut self) -> Result<()> {
        let mut next = self.byte()?;
        if next == PART_COUNTS {
            let mut all = 0;
            for i in 0..self.blocks.len() {
                let parts = self.count(MAX_MEMBERS as u64)?;
                all += parts;
                within(all, MAX_MEMBERS as u64)?;
                self.blocks[i].0 = parts;
            }
            next = self.byte()?;
        }
        if next == SIZES {
            // (the last of each block is what is left)
            let sizes = self.blocks.iter().map(|b| b.0.saturating_sub(1)).sum();
            self.numbers(sizes)?;
            next = self.byte()?;
        }
        if next == CHECKSUMS {
            let unknown = self.blocks.iter().filter(|b| **b != (1, true));
            let unknown = unknown.map(|b| b.0).sum();
            self.checksums(unknown, |_| {})?;
            next = self.byte()?;
        }
        is(next, END)
    }

    fn files(&mut self) -> Result<()> {
        let files = self.count(MAX_MEMBERS as u64)?;
        self.so_far.files = files;
        self.so_far.fits()?;
        let mut named = false;
        loop {
            let kind = self.byte()?;
            if kind == END {
                return Ok(());
            }
            let size = self.number()?;
            if kind == NAMES {
                // (the names of a second list would be held beside those of the first)
                if std::mem::replace(&mut named, true) {
                    return Err(ArchiveError::Damaged(None));
                }
                self.names(files, size)?;
            } else {
                // (a bit and eight bytes for each file at most, or some padding)
                within(size, 9 * files + (1 << 20))?;
                self.skip(size)?;
            }
        }
    }

    /// The names, in UTF-16, each ended by a zero: no more, nor longer, than a table takes.
    fn names(&mut self, files: u64, size: u64) -> Result<()> {
        // (not kept elsewhere)
        self.expect(0)?;
        let units = size.checked_sub(1).filter(|size| size % 2 == 0);
        let units = units.ok_or(ArchiveError::Damaged(None))? / 2;
        let (mut names, mut long, mut bytes) = (0, 0, 0);
        let mut left = 2 * units;
        let mut buf = vec![0; CHUNK];
        while left > 0 {
            let piece = &mut buf[..left.min(CHUNK as u64) as usize];
            self.r.read_exact(piece)?;
            left -= piece.len() as u64;
            for unit in piece.as_chunks::<2>().0 {
                // (its bytes in UTF-8; half of a pair is two)
                let more = match u16::from_le_bytes(*unit) {
                    0 => {
                        (names, long) = (names + 1, 0);
                        continue;
                    }
                    1..0x80 => 1,
                    0x80..0x800 | 0xD800..0xE000 => 2,
                    _ => 3,
                };
                (long, bytes) = (long + 1, bytes + more);
                if long > MAX_PATH {
                    return Err(ArchiveError::Damaged(None));
                }
            }
            within(bytes, MAX_NAMES as u64)?;
            self.so_far.names = bytes;
            self.so_far.fits()?;
        }
        match names == files {
            true => Ok(()),
            false => Err(ArchiveError::Damaged(None)),
        }
    }

    /// The checksums of the `n` things that have one, `each` being told which do.
    fn checksums(&mut self, n: u64, mut each: impl FnMut(bool)) -> Result<()> {
        let all = self.byte()? != 0;
        let (mut bits, mut known) = (0, 0);
        for i in 0..n {
            if !all && i % 8 == 0 {
                bits = self.byte()?;
            }
            let has = all || bits & (0x80 >> (i % 8)) != 0;
            known += u64::from(has);
            each(has);
        }
        self.skip(4 * known)
    }

    fn byte(&mut self) -> Result<u8> {
        let mut b = [0];
        self.r.read_exact(&mut b)?;
        Ok(b[0])
    }

    fn expect(&mut self, byte: u8) -> Result<()> {
        is(self.byte()?, byte)
    }

    /// 7z's number: the leading ones of the first byte count the bytes that follow.
    fn number(&mut self) -> Result<u64> {
        let first = self.byte()?;
        let more = first.leading_ones();
        let mut low = [0; 8];
        let low = &mut low[..more as usize];
        self.r.read_exact(low)?;
        // (the bits left in the first byte are the highest)
        let high = u64::from(first) & (0x7F_u64 >> more);
        Ok(high.checked_shl(8 * more).unwrap_or(0) | little_endian(low))
    }

    /// Looks at the number of streams, blocks and coders.
    fn pieces(&self) -> Result<()> {
        let Weight {
            streams,
            blocks,
            coders,
            ..
        } = self.so_far;
        within(streams.saturating_add(blocks + coders), MAX_PIECES)?;
        self.so_far.fits()
    }

    /// How many of something there are: [`TooBig`](ArchiveError::TooBig) over `max`.
    fn count(&mut self, max: u64) -> Result<u64> {
        let n = self.number()?;
        within(n, max)?;
        Ok(n)
    }

    fn numbers(&mut self, n: u64) -> Result<()> {
        (0..n).try_for_each(|_| self.number().map(|_| ()))
    }

    fn skip(&mut self, n: u64) -> Result<()> {
        match io::copy(&mut self.r.by_ref().take(n), &mut io::sink())? == n {
            true => Ok(()),
            false => Err(ArchiveError::Damaged(None)),
        }
    }
}

fn is(byte: u8, wanted: u8) -> Result<()> {
    match byte == wanted {
        true => Ok(()),
        false => Err(ArchiveError::Damaged(None)),
    }
}

fn within(n: u64, max: u64) -> Result<()> {
    match n <= max {
        true => Ok(()),
        false => Err(ArchiveError::TooBig),
    }
}

fn little_endian(bytes: &[u8]) -> u64 {
    bytes.iter().rev().fold(0, |n, &b| n << 8 | u64::from(b))
}
