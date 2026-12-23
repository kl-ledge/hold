// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/zipwrite.rs at 00303a5, adapted for Hold.

//! Our own ZIP writer: files are read, checksummed and Deflate-compressed on a pool of
//! threads; the calling thread writes the results in order (and reports progress, polls
//! cancellation). The `zip` crate compresses one file after another.
//!
//! * Memory: files up to [`IN_MEMORY`] are compressed whole in memory. Work is handed out in
//!   file order and its memory reserved in that order, so the next file to write always has
//!   its share: no deadlock, at most [`BUDGET`] (or one big file) in flight.
//! * Bigger files are compressed by the writer itself, streaming, and their local header is
//!   patched afterwards (the output is a file, so it can seek back).
//! * Format: UTF-8 names (flag bit 11), DOS time + the Unix "UT" extra field (NTFS' for a date they do not hold), Deflate or
//!   stored (whatever is smaller), ZIP64 where sizes, offsets or the entry count need it.
//! * A password goes through the `zip` crate (WinZip AES), see [`write_aes`]: the same pool
//!   has it seal each small file alone, so the key derivation every file needs runs in parallel.

use std::collections::BTreeMap;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::SystemTime;

use flate2::Compression;
use flate2::write::DeflateEncoder;

use crate::error::{ArchiveError, At, Result};
use crate::list::CHUNK;
use crate::pack::{CompressCtx, Item, Part, open_item, zip_options, zip_put};
use crate::{messages, timeconv};

// tests use a small threshold so the streaming path runs on small files
const IN_MEMORY: u64 = if cfg!(test) { 64 << 10 } else { 64 << 20 };
const BUDGET: u64 = 512 << 20;
const STORED: u16 = 0;
const DEFLATE: u16 = 8;

/// One file, compressed.
struct Packed {
    method: u16,
    crc: u32,
    size: u64,
    data: Vec<u8>,
}

/// What the writer needs to know about a written entry (for the central directory).
struct Written {
    name: Vec<u8>,
    method: u16,
    crc: u32,
    size: u64,
    packed: u64,
    offset: u64,
    dos: (u16, u16),
    dates: Vec<u8>,
    is_dir: bool,
}

fn dos_time(t: Option<SystemTime>) -> (u16, u16) {
    match t.and_then(timeconv::systemtime_to_local_fields) {
        Some((y, mo, d, h, mi, s)) if y >= 1980 => {
            let y = (y - 1980).min(127);
            (
                (u16::from(h) << 11) | (u16::from(mi) << 5) | (u16::from(s) / 2),
                (y << 9) | (u16::from(mo) << 5) | u16::from(d),
            )
        }
        _ => (0, (1 << 5) | 1), // 1980-01-01
    }
}

/// The extra fields of the modification time: "UT", in seconds since 1970, which has 31 bits for them;
/// and for a date that this one or MS-DOS' field (1980 to 2107) does not hold, NTFS' own.
fn date_fields(t: Option<SystemTime>) -> Vec<u8> {
    /// 1980-01-02: the first day may still be 1979 in the PC's own time.
    const DOS_BEGINS: i64 = 315_619_200;
    let Some(t) = t else { return Vec::new() };
    let secs = timeconv::unix_secs(t);
    let mut e = Le::default();
    if let Ok(secs @ 0..) = i32::try_from(secs) {
        e.u16(0x5455).u16(5).bytes(&[1]).u32(secs.cast_unsigned());
    }
    let plain = (DOS_BEGINS..=i64::from(i32::MAX)).contains(&secs);
    if let Some(ticks) = timeconv::to_filetime(t).filter(|_| !plain) {
        // (the dates of the last change, of the last use, and of its making)
        e.u16(0x000A).u16(32).u32(0).u16(1).u16(24);
        e.u64(ticks).u64(ticks).u64(ticks);
    }
    e.0
}

/// Reads and compresses one file in memory (stored when Deflate doesn't help). The inner error: it
/// cannot be read.
fn pack(item: &Item, level: u32) -> Result<io::Result<Packed>> {
    let read = open_item(item).and_then(|(mut file, meta)| {
        let mut raw = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
        file.read_to_end(&mut raw)?;
        Ok(raw)
    });
    Ok(match read {
        Ok(raw) => Ok(pack_bytes(raw, level)?),
        Err(e) => Err(e),
    })
}

fn pack_bytes(raw: Vec<u8>, level: u32) -> Result<Packed> {
    let crc = crc32fast::hash(&raw);
    let size = raw.len() as u64;
    if level == 0 || raw.is_empty() {
        return Ok(Packed {
            method: STORED,
            crc,
            size,
            data: raw,
        });
    }
    let mut enc = DeflateEncoder::new(
        Vec::with_capacity(raw.len() / 2 + 64),
        Compression::new(level.min(9)),
    );
    enc.write_all(&raw)?;
    let data = enc.finish()?;
    if data.len() as u64 >= size {
        Ok(Packed {
            method: STORED,
            crc,
            size,
            data: raw,
        })
    } else {
        Ok(Packed {
            method: DEFLATE,
            crc,
            size,
            data,
        })
    }
}

/// Hands out work in item order, with memory reserved in that order.
struct Dispatch {
    next: usize,
    reserved: u64,
}

struct Pool<'a, T> {
    items: &'a [Item],
    work: &'a (dyn Fn(&Item) -> Result<T> + Sync),
    dispatch: Mutex<Dispatch>,
    room: Condvar,
    done: Mutex<BTreeMap<usize, Result<T>>>,
    ready: Condvar,
    stop: AtomicBool,
}

impl<'a, T> Pool<'a, T> {
    fn new(items: &'a [Item], work: &'a (dyn Fn(&Item) -> Result<T> + Sync)) -> Self {
        Pool {
            items,
            work,
            dispatch: Mutex::new(Dispatch {
                next: 0,
                reserved: 0,
            }),
            room: Condvar::new(),
            done: Mutex::new(BTreeMap::new()),
            ready: Condvar::new(),
            stop: AtomicBool::new(false),
        }
    }

    fn in_memory(&self, i: usize) -> bool {
        let it = &self.items[i];
        !it.is_dir && it.size <= IN_MEMORY
    }

    fn worker(&self) {
        loop {
            // take the next in-memory file, once its memory fits (or nothing else is held)
            let i = {
                let mut d = self.dispatch.lock().unwrap();
                loop {
                    if self.stop.load(Ordering::Relaxed) {
                        return;
                    }
                    while d.next < self.items.len() && !self.in_memory(d.next) {
                        d.next += 1;
                    }
                    if d.next >= self.items.len() {
                        return;
                    }
                    let need = self.items[d.next].size.max(1) * 2;
                    if d.reserved == 0 || d.reserved + need <= BUDGET {
                        d.reserved += need;
                        d.next += 1;
                        break d.next - 1;
                    }
                    d = self.room.wait(d).unwrap();
                }
            };
            let r = (self.work)(&self.items[i]);
            self.done.lock().unwrap().insert(i, r);
            self.ready.notify_all();
        }
    }

    fn release(&self, i: usize) {
        let need = self.items[i].size.max(1) * 2;
        let mut d = self.dispatch.lock().unwrap();
        d.reserved = d.reserved.saturating_sub(need);
        drop(d);
        self.room.notify_all();
    }

    /// Waits for item `i`'s result, polling `cancelled` meanwhile.
    fn take(&self, i: usize, cancelled: &dyn Fn() -> bool) -> Option<Result<T>> {
        wait_for(&self.done, &self.ready, i, cancelled)
    }
}

/// Waits for result `i` in `done`, polling `cancelled` meanwhile; `None` when cancelled.
fn wait_for<T>(
    done: &Mutex<BTreeMap<usize, Result<T>>>,
    ready: &Condvar,
    i: usize,
    cancelled: &dyn Fn() -> bool,
) -> Option<Result<T>> {
    let mut done = done.lock().unwrap();
    loop {
        if let Some(r) = done.remove(&i) {
            return Some(r);
        }
        if cancelled() {
            return None;
        }
        done = ready
            .wait_timeout(done, std::time::Duration::from_millis(25))
            .unwrap()
            .0;
    }
}

/// Counts bytes written (the output position, for header offsets).
struct Out<W: Write + Seek> {
    w: W,
    pos: u64,
}

impl<W: Write + Seek> Out<W> {
    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.w.write_all(b)?;
        self.pos += b.len() as u64;
        Ok(())
    }
}

/// Little-endian field writer.
#[derive(Default)]
struct Le(Vec<u8>);

impl Le {
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.0.extend_from_slice(v);
        self
    }
}

const U32_MAX: u64 = 0xFFFF_FFFF;

/// Local header. `zip64`: sizes go in a ZIP64 extra field (0xFFFFFFFF in the header).
fn local_header(w: &Written, zip64: bool) -> Vec<u8> {
    let mut extra = w.dates.clone();
    let (s32, p32) = if zip64 {
        let mut z = Le::default();
        z.u16(1).u16(16).u64(w.size).u64(w.packed);
        extra.extend_from_slice(&z.0);
        (U32_MAX as u32, U32_MAX as u32)
    } else {
        (w.size as u32, w.packed as u32)
    };
    let mut h = Le::default();
    h.u32(0x0403_4b50)
        .u16(if zip64 { 45 } else { 20 })
        .u16(1 << 11)
        .u16(w.method)
        .u16(w.dos.0)
        .u16(w.dos.1)
        .u32(w.crc)
        .u32(p32)
        .u32(s32)
        .u16(w.name.len() as u16)
        .u16(extra.len() as u16)
        .bytes(&w.name)
        .bytes(&extra);
    h.0
}

fn central_entry(w: &Written, force64: bool) -> Vec<u8> {
    let mut z = Le::default();
    let big_size = force64 || w.size >= U32_MAX;
    let big_packed = force64 || w.packed >= U32_MAX;
    let big_off = force64 || w.offset >= U32_MAX;
    if big_size {
        z.u64(w.size);
    }
    if big_packed {
        z.u64(w.packed);
    }
    if big_off {
        z.u64(w.offset);
    }
    let mut extra = w.dates.clone();
    let zip64 = !z.0.is_empty();
    if zip64 {
        let mut x = Le::default();
        x.u16(1).u16(z.0.len() as u16).bytes(&z.0);
        extra.extend_from_slice(&x.0);
    }
    let pick = |big: bool, v: u64| if big { U32_MAX as u32 } else { v as u32 };
    let mut h = Le::default();
    h.u32(0x0201_4b50)
        .u16(45) // made by: MS-DOS, spec 4.5
        .u16(if zip64 { 45 } else { 20 })
        .u16(1 << 11)
        .u16(w.method)
        .u16(w.dos.0)
        .u16(w.dos.1)
        .u32(w.crc)
        .u32(pick(big_packed, w.packed))
        .u32(pick(big_size, w.size))
        .u16(w.name.len() as u16)
        .u16(extra.len() as u16)
        .u16(0)
        .u16(0)
        .u16(0)
        .u32(if w.is_dir { 0x10 } else { 0x20 })
        .u32(pick(big_off, w.offset))
        .bytes(&w.name)
        .bytes(&extra);
    h.0
}

/// Writes `items` as a ZIP to `part`. `force64` (tests) writes every ZIP64 record.
pub(crate) fn write(
    items: &[Item],
    part: &mut Part,
    level: u32,
    ctx: &mut CompressCtx,
    force64: bool,
) -> Result<()> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 32);
    let pack_one = |item: &Item| pack(item, level);
    let pool = Pool::new(items, &pack_one);
    let shown = part.path().display().to_string();
    let mut out = Out {
        w: BufWriter::with_capacity(1 << 20, part),
        pos: 0,
    };
    let mut written: Vec<Written> = Vec::with_capacity(items.len());
    let res = std::thread::scope(|s| -> Result<()> {
        for _ in 0..threads {
            s.spawn(|| pool.worker());
        }
        let r = (|| -> Result<()> {
            for (i, item) in items.iter().enumerate() {
                if (ctx.cancelled)() {
                    ctx.was_cancelled = true;
                    return Err(ArchiveError::Cancelled);
                }
                let name = if item.is_dir {
                    format!("{}/", item.name.trim_end_matches('/'))
                } else {
                    item.name.clone()
                };
                let mut w = Written {
                    name: name.into_bytes(),
                    method: STORED,
                    crc: 0,
                    size: 0,
                    packed: 0,
                    offset: out.pos,
                    dos: dos_time(item.mtime),
                    dates: date_fields(item.mtime),
                    is_dir: item.is_dir,
                };
                ctx.current = item.name.clone();
                if item.is_dir {
                    out.put(&local_header(&w, force64))?;
                } else if pool.in_memory(i) {
                    let Some(p) = pool.take(i, ctx.cancelled) else {
                        ctx.was_cancelled = true;
                        return Err(ArchiveError::Cancelled);
                    };
                    let p = match p? {
                        Ok(p) => p,
                        Err(e) => {
                            ctx.leave_out(item, e);
                            pool.release(i);
                            continue;
                        }
                    };
                    (w.method, w.crc, w.size, w.packed) =
                        (p.method, p.crc, p.size, p.data.len() as u64);
                    let zip64 = force64 || w.size >= U32_MAX || w.packed >= U32_MAX;
                    out.put(&local_header(&w, zip64))?;
                    out.put(&p.data).at(&shown)?;
                    drop(p);
                    pool.release(i);
                    ctx.done += w.size;
                } else {
                    let mut src = match open_item(item) {
                        Ok((src, _)) => src,
                        Err(e) => {
                            ctx.leave_out(item, e);
                            continue;
                        }
                    };
                    stream_big(&mut out, &mut w, &mut src, &item.path, level, ctx)?;
                }
                ctx.emit(false);
                ctx.wrote(item, w.size);
                written.push(w);
            }
            Ok(())
        })();
        // workers stop at their next file (after an error / cancel), or ran out of work
        pool.stop.store(true, Ordering::Relaxed);
        pool.room.notify_all();
        r
    });
    res?;
    central(&mut out, &written, force64)
}

/// The central directory and its end records, after the entries.
fn central<W: Write + Seek>(out: &mut Out<W>, written: &[Written], force64: bool) -> Result<()> {
    let cd_start = out.pos;
    for w in written {
        out.put(&central_entry(w, force64))?;
    }
    let cd_size = out.pos - cd_start;
    let n = written.len() as u64;
    if force64 || n >= 0xFFFF || cd_start >= U32_MAX || cd_size >= U32_MAX {
        let z64 = out.pos;
        let mut e = Le::default();
        e.u32(0x0606_4b50)
            .u64(44)
            .u16(45)
            .u16(45)
            .u32(0)
            .u32(0)
            .u64(n)
            .u64(n)
            .u64(cd_size)
            .u64(cd_start);
        e.u32(0x0706_4b50).u32(0).u64(z64).u32(1);
        out.put(&e.0)?;
    }
    let mut e = Le::default();
    let c16 = |v: u64| {
        if force64 || v >= 0xFFFF {
            0xFFFF
        } else {
            v as u16
        }
    };
    let c32 = |v: u64| {
        if force64 || v >= U32_MAX {
            U32_MAX as u32
        } else {
            v as u32
        }
    };
    e.u32(0x0605_4b50)
        .u16(0)
        .u16(0)
        .u16(c16(n))
        .u16(c16(n))
        .u32(c32(cd_size))
        .u32(c32(cd_start))
        .u16(0);
    out.put(&e.0)?;
    out.w.flush()?;
    Ok(())
}

/// A big file: Deflate-streamed by the writer, then its local header patched in place.
fn stream_big<W: Write + Seek>(
    out: &mut Out<W>,
    w: &mut Written,
    src: &mut dyn Read,
    path: &Path,
    level: u32,
    ctx: &mut CompressCtx,
) -> Result<()> {
    // ZIP64 header layout from the start, so the patch has room for any size
    w.method = if level == 0 { STORED } else { DEFLATE };
    let header = local_header(w, true);
    out.put(&header)?;
    let data_start = out.pos;
    let mut crc = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut size = 0u64;
    let mut feed = |sink: &mut dyn Write| -> Result<()> {
        loop {
            if (ctx.cancelled)() {
                ctx.was_cancelled = true;
                return Err(ArchiveError::Cancelled);
            }
            let read = src.read(&mut buf).inspect_err(|e| {
                ctx.broke(path, messages::os_text(e));
            });
            let k = read.at(path)?;
            if k == 0 {
                return Ok(());
            }
            crc.update(&buf[..k]);
            sink.write_all(&buf[..k])?;
            size += k as u64;
            ctx.done += k as u64;
            ctx.emit(false);
        }
    };
    if level == 0 {
        feed(&mut out.w)?;
    } else {
        let mut enc = crate::pardeflate::ParDeflate::new(&mut out.w, level);
        feed(&mut enc)?;
        enc.finish()?;
    }
    // where the encoder stopped = the end of the data
    out.w.flush()?;
    let end = out.w.stream_position()?;
    out.pos = end;
    (w.crc, w.size, w.packed) = (crc.finalize(), size, end - data_start);
    let patched = local_header(w, true);
    debug_assert_eq!(patched.len(), header.len());
    out.w.seek(SeekFrom::Start(w.offset))?;
    out.w.write_all(&patched)?;
    out.w.seek(SeekFrom::Start(end))?;
    Ok(())
}

/// A ZIP with WinZip AES-256: the pool seals small files alone, this thread merges them in order.
pub(crate) fn write_aes(
    items: &[Item],
    part: &mut Part,
    level: u32,
    password: &str,
    ctx: &mut CompressCtx,
) -> Result<()> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 32);
    let seal_one = |item: &Item| seal(item, level, password);
    let pool = Pool::new(items, &seal_one);
    let mut zw = zip::ZipWriter::new(BufWriter::with_capacity(CHUNK, part));
    std::thread::scope(|s| -> Result<()> {
        for _ in 0..threads {
            s.spawn(|| pool.worker());
        }
        let r = (|| -> Result<()> {
            for (i, item) in items.iter().enumerate() {
                if !pool.in_memory(i) {
                    zip_put(&mut zw, item, level, Some(password), ctx)?;
                    continue;
                }
                if (ctx.cancelled)() {
                    ctx.was_cancelled = true;
                    return Err(ArchiveError::Cancelled);
                }
                ctx.current = item.name.clone();
                let Some(sealed) = pool.take(i, ctx.cancelled) else {
                    ctx.was_cancelled = true;
                    return Err(ArchiveError::Cancelled);
                };
                let (one, size) = sealed?;
                // its local header and data are copied as they are
                zw.merge_archive(zip::ZipArchive::new(io::Cursor::new(one))?)?;
                pool.release(i);
                ctx.wrote(item, size);
                ctx.done += size;
                ctx.emit(false);
            }
            Ok(())
        })();
        pool.stop.store(true, Ordering::Relaxed);
        pool.room.notify_all();
        r
    })?;
    zw.finish()?.flush()?;
    Ok(())
}

/// One file as a one-entry archive in memory, with a salt of its own; and the bytes read.
fn seal(item: &Item, level: u32, password: &str) -> Result<(Vec<u8>, u64)> {
    let (src, _) = open_item(item).at(&item.path)?;
    let mut zw = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    zw.start_file(
        item.name.clone(),
        zip_options(item, level).with_aes_encryption(zip::AesMode::Aes256, password),
    )?;
    let n = io::copy(&mut io::BufReader::with_capacity(CHUNK, src), &mut zw)?;
    Ok((zw.finish()?.into_inner(), n))
}

#[cfg(test)]
#[path = "zipwrite_tests.rs"]
mod tests;
