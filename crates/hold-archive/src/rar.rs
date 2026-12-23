// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/rar.rs at 00303a5, adapted for Hold.

//! RAR (read-only), entirely through our own decoder, rarchive: RAR 1.5-5, encrypted or not,
//! volume sets (`x.part1.rar`, `x.rar` + `x.r00`…; any part opens the set). Members decode in
//! parallel and go straight into the destination files.
//!
//! What rarchive can't do (RAR 1.3/1.4, the old RAR 1.5/2.0 encryption, a missing part of a set,
//! RAR 7's dictionaries over 4 GB) is refused up front with an error that says why, before anything is
//! written.

use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::error::{ArchiveError, At, Result};
use crate::list::End;
use crate::volume::volume_set;
use crate::{Secret, fs, messages, own};

/// Opens the archive (any volume of a set), with the password when one is given. Works also for
/// archives that can't be extracted: their names still show.
pub(crate) fn open(path: &Path, password: Option<&Secret>) -> Result<rarchive::Archive> {
    rarchive::Archive::open_with_password(fs::system(path), Secret::given(password))
        .map_err(|e| own::map_open_err(e, path))
}

/// The refusal of an archive with a member that can't be extracted.
pub(crate) fn extractable(a: &rarchive::Archive) -> Result<()> {
    if let Some((_, why)) = a.unsupported() {
        return Err(own::map_err(why));
    }
    // a stored file is as long as its data: one that says less is cut by the decoder in silence
    let lies = |e: &rarchive::Entry| {
        e.method == 0 && !e.is_dir && !e.is_link && !e.encrypted && e.packed_size > e.size
    };
    if a.entries().iter().any(lies) {
        return Err(ArchiveError::TooBig);
    }
    Ok(())
}

/// What the end of a RAR says. That of a RAR 5 is wrong when the mark of the last volume that is there is
/// missing, or says that another one follows: rarchive takes the end of the file for the end of the
/// archive. Older archives may have no mark, and that of encrypted names cannot be read here.
pub(crate) fn end(path: &Path, go_on: &dyn Fn() -> Result<()>) -> Result<End> {
    let last = volume_set(path).pop().unwrap_or_else(|| path.into());
    let mut f = BufReader::new(fs::open(&last).at(&last)?);
    let mut mark = [0; 8];
    if f.read_exact(&mut mark).is_err() || &mark != b"Rar!\x1a\x07\x01\0" {
        return Ok(End::Unknown);
    }
    loop {
        go_on()?;
        // (each block was read once, and its checksum compared)
        let Ok((kind, flags)) = block(&mut f) else {
            return Ok(End::Wrong(messages::END_MISSING));
        };
        match kind {
            4 => return Ok(End::Unknown),
            5 if flags & 1 != 0 => return Ok(End::Wrong(messages::END_MISSING)),
            5 => return Ok(End::Whole),
            _ => {}
        }
    }
}

/// Passes over a block of a RAR 5; gives its kind, and for the last one its flags.
fn block(f: &mut (impl BufRead + Seek)) -> io::Result<(u64, u64)> {
    fn number(f: &mut impl Read) -> io::Result<u64> {
        let (mut n, mut shift) = (0, 0);
        loop {
            let mut b = [0];
            f.read_exact(&mut b)?;
            n |= u64::from(b[0] & 0x7f) << shift;
            shift += 7;
            if b[0] & 0x80 == 0 || shift > 56 {
                return Ok(n);
            }
        }
    }
    f.read_exact(&mut [0; 4])?;
    let len = number(f)?;
    let mut head = Vec::new();
    f.take(len.min(4 << 20)).read_to_end(&mut head)?;
    let head = &mut &head[..];
    let (kind, flags) = (number(head)?, number(head)?);
    if flags & 1 != 0 {
        number(head)?;
    }
    let data = if flags & 2 != 0 { number(head)? } else { 0 };
    f.seek(SeekFrom::Current(i64::try_from(data).unwrap_or(i64::MAX)))?;
    let about = if kind == 5 { number(head)? } else { 0 };
    Ok((kind, about))
}

#[cfg(test)]
pub(crate) mod fixture {
    //! Minimal RAR 5 writer (store method, optional multi-volume) so tests need no binary
    //! fixtures and no network.

    fn vint(mut n: u64) -> Vec<u8> {
        let mut o = Vec::new();
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                o.push(b);
                return o;
            }
            o.push(b | 0x80);
        }
    }

    fn block(body: Vec<u8>, data: &[u8]) -> Vec<u8> {
        let mut sized = vint(body.len() as u64);
        sized.extend_from_slice(&body);
        let mut out = crc32fast::hash(&sized).to_le_bytes().to_vec();
        out.extend_from_slice(&sized);
        out.extend_from_slice(data);
        out
    }

    pub enum Item<'a> {
        Dir(&'a str),
        File(&'a str, &'a [u8]),
        /// A symbolic link and its target.
        Link(&'a str, &'a str),
        /// A stored file that says it has this many bytes.
        Lying(&'a str, &'a [u8], u64),
    }

    /// One volume. `number` 0 = first (or only) volume; `more` = another volume follows.
    pub fn volume(items: &[Item], number: u64, more: bool) -> Vec<u8> {
        let mut out = vec![0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x01, 0x00];
        // main header: type 1, flags 0, archive flags
        let mut body = vint(1);
        body.extend(vint(0));
        if number == 0 && !more {
            body.extend(vint(0));
        } else if number == 0 {
            body.extend(vint(1)); // volume
        } else {
            body.extend(vint(3)); // volume + volume number present
            body.extend(vint(number));
        }
        out.extend(block(body, &[]));
        for it in items {
            let (name, data, dir) = match it {
                Item::Dir(n) => (*n, &[][..], true),
                Item::File(n, d) | Item::Lying(n, d, _) => (*n, *d, false),
                Item::Link(n, _) => (*n, &[][..], false),
            };
            let size = match it {
                Item::Lying(_, _, size) => *size,
                _ => data.len() as u64,
            };
            // redirection record: type 5, symbolic link, no flags, target
            let mut extra = Vec::new();
            if let Item::Link(_, to) = it {
                let mut record = [vint(5), vint(1), vint(0), vint(to.len() as u64)].concat();
                record.extend_from_slice(to.as_bytes());
                extra = [vint(record.len() as u64), record].concat();
            }
            let mut body = vint(2);
            // header flags: data area follows, extra area
            body.extend(vint(if dir { 0 } else { 2 } + u64::from(!extra.is_empty())));
            if !extra.is_empty() {
                body.extend(vint(extra.len() as u64));
            }
            if !dir {
                body.extend(vint(data.len() as u64));
            }
            body.extend(vint(if dir { 1 } else { 4 })); // file flags: directory / CRC present
            body.extend(vint(size)); // unpacked size
            body.extend(vint(0)); // attributes
            if !dir {
                body.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
            }
            body.extend(vint(0)); // compression info: v0, store
            body.extend(vint(0)); // host os
            body.extend(vint(name.len() as u64));
            body.extend_from_slice(name.as_bytes());
            body.extend(extra);
            out.extend(block(body, data));
        }
        let mut body = vint(5);
        body.extend(vint(0));
        body.extend(vint(if more { 1 } else { 0 }));
        out.extend(block(body, &[]));
        out
    }
}
