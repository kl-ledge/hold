// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/volume.rs at 00303a5, adapted for Hold.

//! Split archives (`name.7z.001`, `name.zip.001`, `name.001`, ...): a `Read + Seek` reader that
//! presents the numbered parts as one continuous file, and the writer that makes them.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::ArchiveError;
use crate::fs;
use crate::messages;

/// `Read + Seek` object safe alias used for archive sources (plain file or volume chain).
pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// If `name` (lowercase or not) ends with `.NNN` (3+ digits), returns `(base, number)`.
pub fn split_number(name: &str) -> Option<(&str, u32)> {
    let dot = name.rfind('.')?;
    let (base, digits) = (&name[..dot], &name[dot + 1..]);
    if dot == 0 || digits.len() < 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((base, digits.parse().ok()?))
}

/// Whether the file name is the first part of a numbered split set (`*.001`).
pub fn is_first_part(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(split_number)
        .is_some_and(|(_, n)| n == 1)
}

/// `x.part07.rar` -> (`x`, 7, 2): base name, volume number and digit width.
fn rar_part_name(name: &str) -> Option<(&str, u32, usize)> {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".rar")?;
    let i = stem.rfind(".part")?;
    let digits = &stem[i + 5..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((&name[..i], digits.parse().ok()?, digits.len()))
}

/// `x.r00` / `x.r01` (old-style continuation volumes) -> `x`.
fn rar_old_base(name: &str) -> Option<&str> {
    let dot = name.rfind('.')?;
    let ext = name[dot + 1..].to_ascii_lowercase();
    let d = ext.strip_prefix('r')?;
    (d.len() >= 2 && d.bytes().all(|b| b.is_ascii_digit())).then(|| &name[..dot])
}

/// All existing parts of the numbered set the given path belongs to, in order (`.001`, `.002`,
/// ... up to the first gap). Works from any part's path. A path that is not a numbered part
/// yields just itself.
pub fn volume_set(first: &Path) -> Vec<PathBuf> {
    let Some(name) = first.file_name().and_then(|n| n.to_str()) else {
        return vec![first.to_path_buf()];
    };
    let dir = first.parent().unwrap_or(Path::new(""));
    // RAR sets: x.part1.rar, x.part2.rar ... / x.rar, x.r00, x.r01 ...
    if let Some((base, _, width)) = rar_part_name(name) {
        let mut out = Vec::new();
        for i in 1..100_000u32 {
            let p = dir.join(format!("{base}.part{i:0width$}.rar"));
            if !fs::is_file(&p) {
                break;
            }
            out.push(p);
        }
        return if out.is_empty() {
            vec![first.to_path_buf()]
        } else {
            out
        };
    }
    let old_base = rar_old_base(name).or_else(|| {
        name.to_ascii_lowercase()
            .ends_with(".rar")
            .then(|| &name[..name.len() - 4])
    });
    if let Some(base) = old_base {
        let mut out = vec![dir.join(format!("{base}.rar"))];
        'outer: for letter in ['r', 's'] {
            for i in 0..100u32 {
                let p = dir.join(format!("{base}.{letter}{i:02}"));
                if !fs::is_file(&p) {
                    break 'outer;
                }
                out.push(p);
            }
        }
        return out;
    }
    let Some((base, num)) = split_number(name) else {
        return vec![first.to_path_buf()];
    };
    let width = name.len() - base.len() - 1;
    let mut out = Vec::new();
    for i in 1..100_000u32 {
        let p = dir.join(format!("{base}.{i:0width$}"));
        if fs::is_file(&p) {
            out.push(p);
        } else {
            break;
        }
    }
    if out.is_empty() {
        // e.g. only ".002" exists; fall back to what was asked for
        let _ = num;
        out.push(first.to_path_buf());
    }
    out
}

/// Chains several files into one seekable reader.
pub struct VolumeReader {
    parts: Vec<(File, u64)>,
    /// Absolute start offset of each part.
    starts: Vec<u64>,
    total: u64,
    pos: u64,
}

impl VolumeReader {
    pub fn open(paths: &[PathBuf]) -> io::Result<Self> {
        let mut parts = Vec::with_capacity(paths.len());
        let mut starts = Vec::with_capacity(paths.len());
        let mut total = 0u64;
        for p in paths {
            let f = fs::open(p)?;
            let len = f.metadata()?.len();
            starts.push(total);
            total += len;
            parts.push((f, len));
        }
        Ok(VolumeReader {
            parts,
            starts,
            total,
            pos: 0,
        })
    }
}

impl Read for VolumeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.total {
            return Ok(0);
        }
        // Part containing `pos` (the last start <= pos; empty parts are skipped naturally).
        let idx = self.starts.partition_point(|&s| s <= self.pos) - 1;
        let (file, len) = &mut self.parts[idx];
        let off = self.pos - self.starts[idx];
        let want = buf.len().min((*len - off) as usize);
        if want == 0 {
            return Ok(0);
        }
        file.seek(SeekFrom::Start(off))?;
        let n = file.read(&mut buf[..want])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for VolumeReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let new = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(d) => self.total as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if new < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a position before the start",
            ));
        }
        self.pos = new as u64;
        Ok(self.pos)
    }
}

/// Opens a plain file, or the chained parts when `path` is a `.001` part with siblings.
pub fn open_source(path: &Path) -> io::Result<Box<dyn ReadSeek>> {
    if is_first_part(path) {
        let set = volume_set(path);
        return Ok(Box::new(VolumeReader::open(&set)?));
    }
    Ok(Box::new(fs::open(path)?))
}

/// Total size of the archive on disk (sum of all parts for a split set).
pub fn source_len(path: &Path) -> io::Result<u64> {
    if is_first_part(path) {
        let mut t = 0;
        for p in volume_set(path) {
            t += fs::metadata(p)?.len();
        }
        return Ok(t);
    }
    Ok(fs::metadata(path)?.len())
}

/// Writes an archive straight into its parts (`x.zip.001.part`, ..., named `x.zip.001`, ... by [`VolumeWriter::finish`]), as one
/// `Write + Seek` file: zip goes back to fill in each entry's header, 7z its first 32 bytes.
pub(crate) struct VolumeWriter {
    /// The archive's name (`x.zip`), which the parts are named after.
    path: PathBuf,
    size: u64,
    parts: Vec<Written>,
    pos: u64,
    len: u64,
    open_max: usize,
    /// Counts the parts' uses, to close the one used longest ago.
    clock: u64,
}

/// At most this many parts are open at once (a Mac app may have 256 files open in all); a closed part is opened again to fill in
/// a header.
const OPEN_MAX: usize = 64;

struct Written {
    file: Option<File>,
    /// Where the file's own position is, so that a write following the last one needs no seek.
    cursor: u64,
    used: u64,
    /// The file made for the part, to know it again (see [`VolumeWriter::part`]).
    id: (u64, u64),
}

const ZEROS: [u8; 4096] = [0; 4096];

impl VolumeWriter {
    /// Parts of `size` bytes for the archive `path`; the first is made at once, so an unwritable folder fails before compressing.
    pub(crate) fn new(path: &Path, size: u64) -> io::Result<Self> {
        Self::with_open_max(path, size, OPEN_MAX)
    }

    fn with_open_max(path: &Path, size: u64, open_max: usize) -> io::Result<Self> {
        let mut w = VolumeWriter {
            path: path.to_path_buf(),
            size: size.max(1),
            parts: Vec::new(),
            pos: 0,
            len: 0,
            open_max: open_max.max(1),
            clock: 0,
        };
        w.part(0)?;
        Ok(w)
    }

    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Part `i`, open: made when it is the next one, opened again when it was closed.
    fn part(&mut self, i: usize) -> io::Result<&mut Written> {
        self.clock += 1;
        if self.parts.get(i).is_none_or(|p| p.file.is_none()) {
            if self.parts.iter().filter(|p| p.file.is_some()).count() >= self.open_max
                && let Some(oldest) = self
                    .parts
                    .iter_mut()
                    .filter(|p| p.file.is_some())
                    .min_by_key(|p| p.used)
            {
                oldest.file = None;
            }
            let path = part_name(&self.path, i, true);
            if i == self.parts.len() {
                let file = crate::pack::create_part(&path).map_err(|e| at_path(e, &path))?;
                let id = file_id(&file)?;
                self.parts.push(Written {
                    file: Some(file),
                    cursor: 0,
                    used: 0,
                    id,
                });
            } else {
                // only the file made for the part: another file, or a link, may have been put at its name since
                let file = fs::open_to_write(&path).map_err(|e| at_path(e, &path))?;
                if file_id(&file)? != self.parts[i].id {
                    return Err(at_path(name_taken(), &path));
                }
                self.parts[i].file = Some(file);
                self.parts[i].cursor = 0;
            }
        }
        let p = &mut self.parts[i];
        p.used = self.clock;
        Ok(p)
    }

    /// Writes what fits of `buf` into the part that `at` falls in (`at` is not past the end).
    fn put(&mut self, at: u64, buf: &[u8]) -> io::Result<usize> {
        let off = at % self.size;
        let n = (buf.len() as u64).min(self.size - off) as usize;
        let p = self.part((at / self.size) as usize)?;
        let file = p.file.as_mut().expect("part() leaves it open");
        if p.cursor != off {
            file.seek(SeekFrom::Start(off))?;
        }
        file.write_all(&buf[..n])?;
        p.cursor = off + n as u64;
        self.len = self.len.max(at + n as u64);
        Ok(n)
    }

    /// Closes the parts and names them `x.zip.001` and on (`x.zip` when there is only one); returns the first. A name taken
    /// meanwhile is not written over: that is an error, and the parts are removed.
    pub(crate) fn finish(mut self) -> io::Result<PathBuf> {
        for p in &mut self.parts {
            p.file = None;
        }
        let names: Vec<(PathBuf, PathBuf)> = match self.parts.len() {
            1 => vec![(part_name(&self.path, 0, true), self.path.clone())],
            n => (0..n)
                .map(|i| {
                    (
                        part_name(&self.path, i, true),
                        part_name(&self.path, i, false),
                    )
                })
                .collect(),
        };
        let mut renamed = 0;
        let mut rename_all = || -> io::Result<()> {
            // a single part takes the archive's own name, found free at the start
            if names.len() > 1
                && let Some((_, taken)) = names
                    .iter()
                    .find(|(_, to)| fs::symlink_metadata(to).is_ok())
            {
                return Err(at_path(name_taken(), taken));
            }
            for (from, to) in &names {
                fs::rename_new(from, to).map_err(|e| at_path(e, to))?;
                renamed += 1;
            }
            Ok(())
        };
        if let Err(e) = rename_all() {
            for (i, (from, to)) in names.iter().enumerate() {
                let _ = fs::remove_file(if i < renamed { to } else { from });
            }
            return Err(e);
        }
        Ok(names[0].1.clone())
    }

    /// Removes the parts written so far (the archive failed or was cancelled).
    pub(crate) fn discard(mut self) {
        for p in &mut self.parts {
            p.file = None;
        }
        for i in 0..self.parts.len() {
            let _ = fs::remove_file(part_name(&self.path, i, true));
        }
    }
}

impl Write for VolumeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        // 7z begins past its header: the gap is zeros
        while self.len < self.pos {
            let gap = (self.pos - self.len).min(ZEROS.len() as u64) as usize;
            self.put(self.len, &ZEROS[..gap])?;
        }
        let n = self.put(self.pos, buf)?;
        self.pos += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        for p in &mut self.parts {
            if let Some(f) = &mut p.file {
                f.flush()?;
            }
        }
        Ok(())
    }
}

impl Seek for VolumeWriter {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let new = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(d) => self.len as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if new < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a position before the start",
            ));
        }
        self.pos = new as u64;
        Ok(self.pos)
    }
}

/// Part `i` (from 0) of the archive `path`: `x.zip.001`, or `x.zip.001.part` while it is written.
fn part_name(path: &Path, i: usize, writing: bool) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".{:03}", i + 1));
    if writing {
        s.push(".part");
    }
    PathBuf::from(s)
}

/// Removes the parts a stopped run left at the archive's names, which would otherwise be packed into the new archive.
pub(crate) fn remove_leftover_parts(path: &Path) {
    for i in 0.. {
        if fs::remove_file(part_name(path, i, true)).is_err() {
            break;
        }
    }
}

/// The system's own error for a name that is taken.
fn name_taken() -> io::Error {
    // (ERROR_ALREADY_EXISTS, EEXIST)
    io::Error::from_raw_os_error(if cfg!(windows) { 183 } else { 17 })
}

/// `e` about `path`, carried through the writers' `io::Error` as it will be shown.
fn at_path(e: io::Error, path: &Path) -> io::Error {
    match ArchiveError::from(e) {
        ArchiveError::Io(text) => {
            io::Error::other(ArchiveError::Io(messages::at_path(path, &text)))
        }
        e => io::Error::other(e),
    }
}

/// What tells a file from any other: its device and inode, on Windows its volume and its index there.
#[cfg(unix)]
pub(crate) fn file_id(f: &File) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = f.metadata()?;
    Ok((m.dev(), m.ino()))
}

#[cfg(windows)]
pub(crate) fn file_id(f: &File) -> io::Result<(u64, u64)> {
    let (volume, index) = hold_win::archive_sys::file_id(f)?;
    Ok((volume.into(), index))
}

#[cfg(test)]
#[path = "volume_tests.rs"]
mod tests;
