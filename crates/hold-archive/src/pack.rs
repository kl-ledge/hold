// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Creating archives.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result};
use crate::format::split_name;
use crate::list::CHUNK;
use crate::names_on_disk::unique_path;
use crate::place::rename_free;
use crate::{
    CompressOptions, CompressStats, Format, Progress, fs, messages, pardeflate, timeconv, volume,
    zipwrite,
};

/// A file or folder to pack, and its name in the archive.
pub(crate) struct Item {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) is_dir: bool,
    pub(crate) size: u64,
    pub(crate) mtime: Option<SystemTime>,
}

#[cfg(windows)]
fn is_reparse(m: &std::fs::Metadata) -> bool {
    // FILE_ATTRIBUTE_REPARSE_POINT
    m.file_attributes() & 0x400 != 0
}

/// Off Windows the reparse-point counterpart is a symbolic link (callers pass `symlink_metadata`).
#[cfg(not(windows))]
fn is_reparse(m: &std::fs::Metadata) -> bool {
    m.file_type().is_symlink()
}

pub(crate) fn collect(sources: &[PathBuf], skip: &[PathBuf]) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let skip_names: Vec<_> = skip
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_os_string()))
        .collect();
    let skip_canon: Vec<PathBuf> = skip
        .iter()
        .filter_map(|p| Some(fs::canonicalize(p.parent()?).ok()?.join(p.file_name()?)))
        .collect();
    let is_skipped = |p: &Path| -> bool {
        let Some(n) = p.file_name() else { return false };
        if !skip_names.iter().any(|s| s.eq_ignore_ascii_case(n)) {
            return false;
        }
        fs::canonicalize(p)
            .map(|c| {
                skip_canon
                    .iter()
                    .any(|s| s.as_os_str().eq_ignore_ascii_case(c.as_os_str()))
            })
            .unwrap_or(false)
    };

    // (a list, not a recursion: a tree can be deeper than a thread's stack)
    let walk = |top: &Path, name: &str, items: &mut Vec<Item>| -> Result<()> {
        let mut left = vec![(top.to_path_buf(), name.to_string())];
        let mut is_top = true;
        while let Some((p, name)) = left.pop() {
            if !std::mem::take(&mut is_top) {
                let Ok(m) = fs::symlink_metadata(&p) else {
                    continue;
                };
                if is_reparse(&m) || is_skipped(&p) || !(m.is_dir() || m.is_file()) {
                    continue;
                }
                items.push(Item {
                    path: p.clone(),
                    name: name.clone(),
                    is_dir: m.is_dir(),
                    size: if m.is_dir() { 0 } else { m.len() },
                    mtime: m.modified().ok(),
                });
                if !m.is_dir() {
                    continue;
                }
            }
            let mut children: Vec<_> = fs::read_dir(&p)
                .at(&p)?
                .filter_map(|e| e.ok())
                .map(|e| e.name)
                .collect();
            children.sort();
            left.extend(
                children
                    .iter()
                    .rev()
                    .map(|c| (p.join(c), format!("{name}/{}", c.to_string_lossy()))),
            );
        }
        Ok(())
    };

    for src in sources {
        let m = fs::symlink_metadata(src).at(src)?;
        if is_reparse(&m) || is_skipped(src) {
            continue;
        }
        let base = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| ArchiveError::Io(messages::cannot_pack(src)))?;
        // Unique top-level names so two sources called "a" do not collide inside the archive.
        let mut name = base.clone();
        let mut n = 2;
        while !used.insert(name.to_lowercase()) {
            let (stem, ext) = split_name(&base);
            name = format!("{stem} ({n}){ext}");
            n += 1;
        }
        if m.is_dir() {
            items.push(Item {
                path: src.clone(),
                name: name.clone(),
                is_dir: true,
                size: 0,
                mtime: m.modified().ok(),
            });
            walk(src, &name, &mut items)?;
        } else if m.is_file() {
            items.push(Item {
                path: src.clone(),
                name,
                is_dir: false,
                size: m.len(),
                mtime: m.modified().ok(),
            });
        }
    }
    Ok(items)
}

pub(crate) struct CompressCtx<'a> {
    pub(crate) progress: &'a mut dyn FnMut(Progress),
    pub(crate) cancelled: &'a dyn Fn() -> bool,
    pub(crate) done: u64,
    pub(crate) total: u64,
    pub(crate) last_emit: u64,
    pub(crate) was_cancelled: bool,
    pub(crate) current: String,
}

impl CompressCtx<'_> {
    pub(crate) fn emit(&mut self, force: bool) {
        if force
            || self.done.saturating_sub(self.last_emit) >= 128 * 1024
            || self.done >= self.total
        {
            self.last_emit = self.done;
            (self.progress)(Progress {
                done_bytes: self.done,
                total_bytes: self.total,
                current: self.current.clone(),
            });
        }
    }
}

/// File reader that reports progress and honours cancellation.
struct Feed<'a, 'b> {
    file: File,
    ctx: &'a mut CompressCtx<'b>,
}

impl Read for Feed<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if (self.ctx.cancelled)() {
            self.ctx.was_cancelled = true;
            return Err(io::Error::other(ArchiveError::Cancelled));
        }
        let n = self.file.read(buf)?;
        self.ctx.done += n as u64;
        self.ctx.emit(false);
        Ok(n)
    }
}

fn zstd_level(level: u32) -> i32 {
    [1, 3, 5, 7, 9, 11, 13, 15, 17, 19][level.min(9) as usize]
}

/// The zstd encoder a tar.zst is written through, for `level` 0 to 9.
fn zstd_encoder<W: Write>(out: W, level: u32) -> io::Result<zstd::Encoder<'static, W>> {
    let mut enc = zstd::Encoder::new(out, zstd_level(level))?;
    let _ = enc.long_distance_matching(level >= 7);
    // zstd's own worker threads (it compresses jobs of ~a few MB in parallel)
    let _ = enc.multithread(
        std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .clamp(1, 16) as u32,
    );
    Ok(enc)
}

/// Creates `dest_archive` from files / folders. `level` is 0 (store / fastest) to 9 (smallest);
/// 5 is a good default. Folders are added recursively under their own name; symlinks and
/// junctions are skipped. If `dest_archive` already exists a free name (`x (2).zip`) is used —
/// see [`CompressStats::path`]. The archive is written to `<name>.part` and renamed on success,
/// so cancellation or failure never leaves a truncated archive behind.
pub fn compress(
    sources: &[PathBuf],
    dest_archive: &Path,
    format: Format,
    level: u32,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<CompressStats> {
    compress_with(
        sources,
        dest_archive,
        format,
        level,
        &CompressOptions::default(),
        progress,
        cancelled,
    )
}

/// [`compress`] with options. With a password zip uses AES-256 and 7z uses AES-256 plus
/// header encryption (file names hidden); tar.zst cannot be encrypted and fails with
/// [`ArchiveError::Unsupported`].
pub fn compress_with(
    sources: &[PathBuf],
    dest_archive: &Path,
    format: Format,
    level: u32,
    opts: &CompressOptions,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<CompressStats> {
    if sources.is_empty() {
        return Err(ArchiveError::Io(messages::NOTHING_TO_PACK.into()));
    }
    let password = opts.password.as_deref().filter(|p| !p.is_empty());
    if password.is_some() && !format.encrypts() {
        return Err(ArchiveError::Unsupported(Some(
            messages::NO_PASSWORD_HERE.into(),
        )));
    }
    let level = level.min(9);
    let volume = opts.volume_size.filter(|v| *v > 0);
    let final_path = match volume {
        Some(_) => unique_split_path(dest_archive),
        None => unique_path(dest_archive, true),
    };
    let part_path = {
        let mut s = final_path.clone().into_os_string();
        s.push(".part");
        PathBuf::from(s)
    };
    if let Some(parent) = final_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).at(parent)?;
    }
    if volume.is_some() {
        volume::remove_leftover_parts(&final_path);
    }
    let items = collect(sources, &[final_path.clone(), part_path.clone()])?;
    let total: u64 = items.iter().map(|i| i.size).sum();
    let mut ctx = CompressCtx {
        progress,
        cancelled,
        done: 0,
        total,
        last_emit: 0,
        was_cancelled: false,
        current: String::new(),
    };

    let mut part = match volume {
        Some(v) => Part::Split(volume::VolumeWriter::new(&final_path, v)?),
        None => Part::One(create_part(&part_path).at(&part_path)?, part_path.clone()),
    };
    let dict = opts.dict_size;
    let res = write_items(&items, &mut part, format, level, password, dict, &mut ctx);
    match res {
        Ok(()) => {
            let (path, archive_bytes) = match part {
                Part::One(file, _) => {
                    drop(file);
                    let archive_bytes = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                    // (never over an archive that took the name meanwhile: the next free one)
                    let path = rename_free(&part_path, &final_path, true).at(&final_path)?;
                    (path, archive_bytes)
                }
                Part::Split(parts) => {
                    let archive_bytes = parts.len();
                    (parts.finish()?, archive_bytes)
                }
            };
            ctx.emit(true);
            Ok(CompressStats {
                path,
                files: items.iter().filter(|i| !i.is_dir).count() as u64,
                dirs: items.iter().filter(|i| i.is_dir).count() as u64,
                bytes: total,
                archive_bytes,
            })
        }
        Err(e) => {
            match part {
                Part::One(file, _) => {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                }
                Part::Split(parts) => parts.discard(),
            }
            if ctx.was_cancelled || (ctx.cancelled)() {
                Err(ArchiveError::Cancelled)
            } else {
                Err(e)
            }
        }
    }
}

/// A free name for an archive that may be split: neither `x.zip` nor `x.zip.001` exists
/// (`x (2).zip` and so on otherwise).
fn unique_split_path(p: &Path) -> PathBuf {
    let first = |p: &Path| {
        let mut s = p.as_os_str().to_os_string();
        s.push(".001");
        PathBuf::from(s)
    };
    let free =
        |p: &Path| fs::symlink_metadata(p).is_err() && fs::symlink_metadata(first(p)).is_err();
    if free(p) {
        return p.to_path_buf();
    }
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, ext) = split_name(&name);
    let dir = p.parent().unwrap_or(Path::new(""));
    (2..100_000u32)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|c| free(c))
        .unwrap_or_else(|| p.to_path_buf())
}

/// Writes `items` as an archive of `format` into `part`. A file's size may have changed since it was collected.
pub(crate) fn write_items(
    items: &[Item],
    part: &mut Part,
    format: Format,
    level: u32,
    password: Option<&str>,
    dict: Option<u64>,
    ctx: &mut CompressCtx,
) -> Result<()> {
    match format {
        Format::Zip => write_zip(items, part, level, password, ctx),
        Format::SevenZ => write_7z(items, part, level, password, dict, ctx),
        Format::TarZst => write_tar_zst(items, part, level, ctx),
        Format::Tar => write_tar(items, part, ctx),
        Format::TarGz => write_tar_gz(items, part, level, ctx),
    }
}

fn feed<'a, 'b>(item: &Item, ctx: &'a mut CompressCtx<'b>) -> Result<Feed<'a, 'b>> {
    ctx.current = item.name.clone();
    ctx.emit(true);
    let file = fs::open(&item.path).at(&item.path)?;
    Ok(Feed { file, ctx })
}

/// The options the `zip` crate writes `item` with, before any encryption.
pub(crate) fn zip_options(item: &Item, level: u32) -> zip::write::SimpleFileOptions {
    use zip::write::SimpleFileOptions;
    let method = if level == 0 {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    };
    let mut opts = SimpleFileOptions::default().compression_method(method);
    if level > 0 {
        opts = opts.compression_level(Some(level as i64));
    }
    if let Some(dt) = item
        .mtime
        .and_then(timeconv::systemtime_to_local_fields)
        .and_then(|(y, mo, d, h, mi, s)| zip::DateTime::from_date_and_time(y, mo, d, h, mi, s).ok())
    {
        opts = opts.last_modified_time(dt);
    }
    if !item.is_dir {
        opts = opts.large_file(item.size >= 0xFFFF_0000);
    }
    opts
}

pub(crate) fn zip_put<W: Write + Seek>(
    zw: &mut zip::ZipWriter<W>,
    item: &Item,
    level: u32,
    password: Option<&str>,
    ctx: &mut CompressCtx,
) -> Result<()> {
    if (ctx.cancelled)() {
        ctx.was_cancelled = true;
        return Err(ArchiveError::Cancelled);
    }
    let opts = zip_options(item, level);
    if item.is_dir {
        zw.add_directory(item.name.clone(), opts)?;
    } else {
        if let Some(pw) = password {
            let opts = opts.with_aes_encryption(zip::AesMode::Aes256, pw);
            zw.start_file(item.name.clone(), opts)?;
        } else {
            zw.start_file(item.name.clone(), opts)?;
        }
        let src = feed(item, ctx)?;
        io::copy(&mut BufReader::with_capacity(CHUNK, src), zw)?;
    }
    Ok(())
}

fn write_zip(
    items: &[Item],
    part: &mut Part,
    level: u32,
    password: Option<&str>,
    ctx: &mut CompressCtx,
) -> Result<()> {
    // our parallel writer; a password needs WinZip AES from the zip crate
    match password {
        None => zipwrite::write(items, part, level, ctx, false),
        Some(pw) => zipwrite::write_aes(items, part, level, pw, ctx),
    }
}

/// `mt`: LZMA2 in independent chunks on several threads (for big solid blocks).
pub(crate) fn sz_content_methods(
    level: u32,
    password: Option<&str>,
    mt: bool,
    dict: Option<u64>,
) -> Vec<sevenz_rust2::EncoderConfiguration> {
    use sevenz_rust2::{EncoderConfiguration, EncoderMethod, encoder_options::*};
    let cfg = if level == 0 {
        EncoderConfiguration::new(EncoderMethod::COPY)
    } else {
        let dict = dict.map(|d| d.clamp(DICT_MIN, DICT_MAX));
        let mut opts = match sz_threads(level, dict) {
            (t, chunk) if mt && t > 1 => Lzma2Options::from_level_mt(level, t, chunk),
            _ => Lzma2Options::from_level(level),
        };
        if let Some(d) = dict {
            opts.set_dictionary_size(d as u32);
        }
        EncoderConfiguration::new(EncoderMethod::LZMA2).with_options(EncoderOptions::Lzma2(opts))
    };
    match password {
        // AES first, then the compressor (the order the sevenz-rust2 docs use); the header is
        // encrypted too (default), so names are hidden.
        Some(pw) => vec![AesEncoderOptions::new(pw.into()).into(), cfg],
        None => vec![cfg],
    }
}

/// A source file opened on its first read and closed at its end (a solid block takes the
/// readers of all its files up front: thousands of open handles otherwise). Reports
/// progress and honours cancellation from the calling thread.
struct LazySource<'a, 'b> {
    path: PathBuf,
    file: Option<File>,
    finished: bool,
    ctx: &'a RefCell<&'a mut CompressCtx<'b>>,
}

impl Read for LazySource<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.finished {
            return Ok(0);
        }
        {
            let mut c = self.ctx.borrow_mut();
            if (c.cancelled)() {
                c.was_cancelled = true;
                return Err(io::Error::other(ArchiveError::Cancelled));
            }
        }
        if self.file.is_none() {
            let f = fs::open(&self.path)
                .at(&self.path)
                .map_err(io::Error::other)?;
            self.file = Some(f);
            self.ctx.borrow_mut().current = self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        let n = self.file.as_mut().unwrap().read(buf)?;
        if n == 0 {
            self.file = None;
            self.finished = true;
        }
        let mut c = self.ctx.borrow_mut();
        c.done += n as u64;
        c.emit(false);
        Ok(n)
    }
}

/// LZMA2 threads and chunk size: 7-Zip-style, each chunk (4 × the dictionary, 32 MB at
/// least) is compressed on its own thread. The encoder needs ~11 × the dictionary per thread,
/// so the thread count keeps that near 1 GB.
fn sz_threads(level: u32, dict: Option<u64>) -> (u32, u64) {
    let dict: u64 = dict.unwrap_or(
        [
            1 << 18,
            1 << 20,
            1 << 21,
            1 << 22,
            1 << 22,
            1 << 23,
            1 << 23,
            1 << 24,
            1 << 25,
            1 << 26,
        ][level.min(9) as usize],
    );
    let chunk = (dict * 4).max(32 << 20);
    let per_thread = dict * 11 + chunk;
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get()) as u64;
    let threads = cores.min((1u64 << 30) / per_thread).clamp(1, 32);
    (threads as u32, chunk)
}

/// The smallest 7z dictionary a caller may ask for ([`CompressOptions::dict_size`]).
pub const DICT_MIN: u64 = 64 << 10;
/// The biggest of them.
pub const DICT_MAX: u64 = 1 << 30;

/// Files per solid block at most (bytes): one damaged block or one file to extract never
/// means decoding everything.
const SOLID_BLOCK: u64 = 1 << 30;

/// Opens the file an archive is written into before it is renamed into place (`<archive>.part`). Its name can be known in advance, so
/// whoever can write to the folder could put a link there between our removal of a leftover and the open, and a plain create would
/// follow it and write over the file it points to (a private security report: a folder shared with others). A leftover (a crashed run's, or
/// such a link: removing a link removes the link, not what it points to) is removed, then the file is made new: an open that finds
/// anything at the name fails instead of following it.
pub(crate) fn create_part(part: &Path) -> io::Result<File> {
    let _ = fs::remove_file(part);
    fs::create_new(part)
}

/// What [`compress_with`] writes an archive into before it gets its name: its `.part` file, or the parts it is split into.
pub(crate) enum Part {
    One(File, PathBuf),
    Split(volume::VolumeWriter),
}

impl Part {
    /// The file's name for messages: the `.part` file's, or the archive's for its parts.
    pub(crate) fn path(&self) -> &Path {
        match self {
            Part::One(_, path) => path,
            Part::Split(v) => v.path(),
        }
    }
}

impl Write for Part {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Part::One(f, _) => f.write(buf),
            Part::Split(v) => v.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Part::One(f, _) => f.flush(),
            Part::Split(v) => v.flush(),
        }
    }
}

impl Seek for Part {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        match self {
            Part::One(f, _) => f.seek(from),
            Part::Split(v) => v.seek(from),
        }
    }
}

/// The archive file under a 7z writer, refusing to be written to once Cancel was pressed. The LZMA2 encoder keeps several
/// chunks of 32 MB and more in flight on its threads, so all the sources can be read (the card at 100 %) while the last chunks
/// are still compressed inside `finish`; the readers' cancel check is never reached again then, and Cancel did nothing until
/// the end (issue 4195). A refused write ends the encoder at its next finished chunk.
struct CancelOnWrite<'a> {
    inner: &'a mut Part,
    cancelled: &'a dyn Fn() -> bool,
}

impl Write for CancelOnWrite<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if (self.cancelled)() {
            return Err(io::Error::other(ArchiveError::Cancelled));
        }
        self.inner.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl Seek for CancelOnWrite<'_> {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

fn write_7z(
    items: &[Item],
    part: &mut Part,
    level: u32,
    password: Option<&str>,
    dict: Option<u64>,
    ctx: &mut CompressCtx,
) -> Result<()> {
    use sevenz_rust2::{ArchiveEntry, SourceReader};
    let cancelled = ctx.cancelled;
    let out = CancelOnWrite {
        inner: part,
        cancelled,
    };
    let mut sw = sevenz_rust2::ArchiveWriter::new(out)?;
    sw.set_content_methods(sz_content_methods(level, password, true, dict));
    // folders and empty files carry no data
    // (asked again: an empty log may have been written to since it was collected)
    let holds_data =
        |i: &&Item| !i.is_dir && (i.size > 0 || fs::metadata(&i.path).is_ok_and(|m| m.len() > 0));
    let (files, empty): (Vec<&Item>, Vec<&Item>) = items.iter().partition(holds_data);
    for item in empty {
        if (ctx.cancelled)() {
            ctx.was_cancelled = true;
            return Err(ArchiveError::Cancelled);
        }
        let entry = ArchiveEntry::from_path(fs::system(&item.path), item.name.clone());
        sw.push_archive_entry::<&[u8]>(entry, None)?;
    }
    // the rest solid (like 7-Zip), in blocks; LZMA2 compresses each block on several threads
    let cell = RefCell::new(ctx);
    let mut start = 0;
    while start < files.len() {
        let mut end = start;
        let mut bytes = 0u64;
        while end < files.len() && (end == start || bytes + files[end].size <= SOLID_BLOCK) {
            bytes += files[end].size;
            end += 1;
        }
        let block = &files[start..end];
        let entries: Vec<ArchiveEntry> = block
            .iter()
            .map(|i| ArchiveEntry::from_path(fs::system(&i.path), i.name.clone()))
            .collect();
        let readers: Vec<SourceReader<LazySource>> = block
            .iter()
            .map(|i| {
                SourceReader::new(LazySource {
                    path: i.path.clone(),
                    file: None,
                    finished: false,
                    ctx: &cell,
                })
            })
            .collect();
        let r = sw.push_archive_entries(entries, readers);
        if cell.borrow().was_cancelled {
            return Err(ArchiveError::Cancelled);
        }
        r?;
        start = end;
    }
    let finished = sw.finish();
    if cancelled() {
        cell.borrow_mut().was_cancelled = true;
        return Err(ArchiveError::Cancelled);
    }
    finished?.flush()?;
    Ok(())
}

pub(crate) fn tar_put<W: Write>(
    tb: &mut tar::Builder<W>,
    item: &Item,
    ctx: &mut CompressCtx,
) -> Result<()> {
    if (ctx.cancelled)() {
        ctx.was_cancelled = true;
        return Err(ArchiveError::Cancelled);
    }
    let mut h = tar::Header::new_gnu();
    if item.is_dir {
        h.set_metadata(&fs::metadata(&item.path).at(&item.path)?);
        h.set_entry_type(tar::EntryType::Directory);
        h.set_size(0);
        tb.append_data(&mut h, format!("{}/", item.name), io::empty())?;
    } else {
        // the size of the file as it is open: a log may have grown since it was collected
        let src = feed(item, ctx)?;
        let meta = src.file.metadata().at(&item.path)?;
        let size = meta.len();
        h.set_metadata(&meta);
        h.set_entry_type(tar::EntryType::Regular);
        h.set_size(size);
        let src = Exactly {
            inner: src,
            left: size,
            path: &item.path,
        };
        tb.append_data(&mut h, &item.name, BufReader::with_capacity(CHUNK, src))?;
    }
    Ok(())
}

/// The bytes a tar header announced, no more and no less: the tar crate copies what it is given without comparing, and every
/// entry after a file that grew or shrank meanwhile would be out of its place. What was added since is left out; a file that
/// ends early is an error.
struct Exactly<'a, R> {
    inner: R,
    left: u64,
    path: &'a Path,
}

impl<R: Read> Read for Exactly<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = usize::try_from(self.left).map_or(buf.len(), |left| buf.len().min(left));
        if want == 0 {
            return Ok(0);
        }
        let n = self.inner.read(&mut buf[..want])?;
        if n == 0 {
            let text = messages::at_path(self.path, messages::FILE_SHRANK);
            return Err(io::Error::other(ArchiveError::Io(text)));
        }
        self.left -= n as u64;
        Ok(n)
    }
}

fn write_tar_zst(items: &[Item], part: &mut Part, level: u32, ctx: &mut CompressCtx) -> Result<()> {
    let mut tb = tar::Builder::new(zstd_encoder(BufWriter::with_capacity(CHUNK, part), level)?);
    for item in items {
        tar_put(&mut tb, item, ctx)?;
    }
    let enc = tb.into_inner()?;
    enc.finish()?.flush()?;
    Ok(())
}

fn write_tar(items: &[Item], part: &mut Part, ctx: &mut CompressCtx) -> Result<()> {
    let mut tb = tar::Builder::new(BufWriter::with_capacity(CHUNK, part));
    for item in items {
        tar_put(&mut tb, item, ctx)?;
    }
    tb.into_inner()?.flush()?;
    Ok(())
}

fn write_tar_gz(items: &[Item], part: &mut Part, level: u32, ctx: &mut CompressCtx) -> Result<()> {
    let enc = pardeflate::ParGz::new(BufWriter::with_capacity(CHUNK, part), level.min(9))?;
    let mut tb = tar::Builder::new(enc);
    for item in items {
        tar_put(&mut tb, item, ctx)?;
    }
    tb.into_inner()?.finish()?.flush()?;
    Ok(())
}
