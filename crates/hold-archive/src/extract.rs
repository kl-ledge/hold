// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Extraction: the formats' common writer ([`Extractor`]), and the formats that have no module
//! of their own.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result};
use crate::format::Kind;
use crate::list::{
    CHUNK, is_tar, known_kind, map_7z_pw, nt_mtime, open_7z_archive, open_stream, single_name,
    sz_is_encrypted, sz_password, tar_mtime, zip_mtime,
};
use crate::names_on_disk::{sanitize, unique_path, unlinked};
use crate::place::put_over;
use crate::volume::{open_source, source_len};
use crate::{
    ExtractStats, MAX_BYTES, Only, Options, Progress, fs, iso, names, own, parwrite, rar, timeconv,
    too_big,
};

/// `FILE_ATTRIBUTE_REPARSE_POINT`, as a 7z made on Windows stores it: a link.
const REPARSE_POINT: u32 = 0x400;

pub(crate) struct Extractor<'a> {
    dest: &'a Path,
    progress: &'a mut dyn FnMut(Progress),
    cancelled: &'a dyn Fn() -> bool,
    total: u64,
    done: u64,
    /// When set, progress is measured in compressed bytes read from the archive file.
    packed: Option<Rc<Cell<u64>>>,
    pub(crate) stats: ExtractStats,
    buf: Vec<u8>,
    last_emit: u64,
    /// Set when reading from the archive (not writing to disk) failed.
    read_failed: bool,
    only: Only,
    /// [`Options::max_bytes`], and what the finished members wrote.
    max: u64,
    written_all: u64,
    /// A folder of the archive whose name was taken in the destination by a link, and the free name it is made under instead (both
    /// relative to `dest`): see [`Extractor::unlinked`].
    relinked: HashMap<PathBuf, PathBuf>,
}

impl<'a> Extractor<'a> {
    pub(crate) fn new(
        dest: &'a Path,
        total: u64,
        packed: Option<Rc<Cell<u64>>>,
        progress: &'a mut dyn FnMut(Progress),
        cancelled: &'a dyn Fn() -> bool,
    ) -> Self {
        Extractor {
            dest,
            progress,
            cancelled,
            total,
            done: 0,
            packed,
            stats: ExtractStats::default(),
            buf: vec![0u8; CHUNK],
            last_emit: 0,
            read_failed: false,
            only: Only::default(),
            max: MAX_BYTES.with(|m| m.get()),
            written_all: 0,
            relinked: HashMap::new(),
        }
    }

    /// `rel` with every folder that a link already holds in the destination made under a free name instead: see [`unlinked`].
    pub(crate) fn unlinked(&mut self, rel: &Path, last: bool) -> Result<PathBuf> {
        unlinked(self.dest, rel, last, &mut self.relinked)
    }

    pub(crate) fn only(mut self, only: Only) -> Self {
        self.only = only;
        self
    }

    pub(crate) fn emit(&mut self, current: &str, force: bool) {
        let done = self.packed.as_ref().map_or(self.done, |c| c.get());
        if force || done.saturating_sub(self.last_emit) >= 128 * 1024 || done >= self.total {
            self.last_emit = done;
            (self.progress)(Progress {
                done_bytes: done,
                total_bytes: self.total,
                current: current.to_string(),
            });
        }
    }

    pub(crate) fn check_cancel(&self) -> Result<()> {
        if (self.cancelled)() {
            Err(ArchiveError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub(crate) fn dir(&mut self, rel: &Path, display: &str) -> Result<()> {
        self.check_cancel()?;
        if !self.only.wants(rel) {
            return Ok(());
        }
        let target = self.dest.join(self.unlinked(rel, true)?);
        fs::create_dir_all(&target).at(&target)?;
        self.stats.dirs += 1;
        self.emit(display, false);
        Ok(())
    }

    pub(crate) fn file(
        &mut self,
        rel: &Path,
        display: &str,
        r: &mut dyn Read,
        mtime: Option<SystemTime>,
    ) -> Result<()> {
        self.check_cancel()?;
        if !self.only.wants(rel) {
            // Read past it in chunks. Some readers expect each member to be consumed.
            // WHY (issue 1951): one copy to the sink never asked about cancel. Copying
            // one member out of a solid archive could decode a huge skipped member
            // first and both cancel buttons looked dead for all of it.
            loop {
                self.check_cancel()?;
                let k = r
                    .read(&mut self.buf)
                    .map_err(|e| ArchiveError::from(e).in_member(display))?;
                if k == 0 {
                    break;
                }
            }
            return Ok(());
        }
        let at = self.dest.join(self.unlinked(rel, false)?);
        let (wanted, over) = self.only.settle(rel, at);
        if let Some(parent) = wanted.parent() {
            fs::create_dir_all(parent).at(parent)?;
        }
        // Never overwrite: pick a free name; create_new closes the race window.
        let mut target = unique_path(&wanted, true);
        let mut file = loop {
            match fs::create_new(&target) {
                Ok(f) => break f,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    // (every free name taken: the same one again would loop for ever, a private security report)
                    let next = unique_path(&wanted, true);
                    if next == target {
                        return Err(e).at(&target);
                    }
                    target = next;
                }
                Err(e) => return Err(e).at(&target),
            }
        };
        let over = over && target != wanted;
        if target != wanted && !over {
            self.stats.renamed += 1;
        }
        self.emit(display, true);
        let res = (|| -> Result<u64> {
            let mut w = BufWriter::with_capacity(CHUNK, &mut file);
            let mut n = 0u64;
            loop {
                self.check_cancel()?;
                let k = match r.read(&mut self.buf) {
                    Ok(k) => k,
                    Err(e) => {
                        self.read_failed = true;
                        return Err(ArchiveError::from(e).in_member(display));
                    }
                };
                if k == 0 {
                    break;
                }
                w.write_all(&self.buf[..k]).at(&target)?;
                n += k as u64;
                self.done += k as u64;
                if self.written_all.saturating_add(n) > self.max {
                    return Err(too_big());
                }
                self.emit(display, false);
            }
            w.flush()?;
            drop(w);
            if let Some(t) = mtime {
                timeconv::set_created(&file, t);
                let _ = file.set_modified(t);
            }
            Ok(n)
        })();
        drop(file);
        match res.and_then(|n| {
            if over {
                put_over(&target, &wanted).map(|_| n)
            } else {
                Ok(n)
            }
        }) {
            Ok(n) => {
                self.written_all = self.written_all.saturating_add(n);
                self.stats.files += 1;
                self.stats.bytes += n;
                Ok(())
            }
            Err(e) => {
                let _ = fs::remove_file(&target); // partial file
                Err(e)
            }
        }
    }
}

/// Extracts `archive` into `dest_dir` (created if missing). See the module docs for the
/// path-safety and existing-file policy. `progress` is invoked from the calling thread,
/// roughly every 128 KiB; `cancelled` is polled between chunks (partial file is removed and
/// [`ArchiveError::Cancelled`] is returned).
pub fn extract(
    archive: &Path,
    dest_dir: &Path,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    extract_with(archive, dest_dir, &Options::default(), progress, cancelled)
}

/// [`extract`] with options (password). Encrypted archives without / with a wrong password fail
/// with a password error (the first encrypted entry is probed up front, so normally nothing
/// is written).
pub fn extract_with(
    archive: &Path,
    dest_dir: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    let kind = known_kind(archive)?;
    fs::create_dir_all(dest_dir).at(dest_dir)?;
    // the limit for this extraction's writers, put back however it ends
    struct Limit(u64);
    impl Drop for Limit {
        fn drop(&mut self) {
            MAX_BYTES.with(|m| m.set(self.0));
        }
    }
    let _limit = Limit(MAX_BYTES.with(|m| m.replace(opts.max_bytes.unwrap_or(u64::MAX))));
    match kind {
        Kind::Zip => extract_zip(archive, dest_dir, opts, progress, cancelled),
        Kind::SevenZ => extract_7z(archive, dest_dir, opts, progress, cancelled),
        Kind::Rar => rar::extract(archive, dest_dir, opts, progress, cancelled),
        Kind::Iso => iso::extract(archive, dest_dir, opts, progress, cancelled),
        k if is_tar(k) => extract_tar(k, archive, dest_dir, opts, progress, cancelled),
        k => extract_single(k, archive, dest_dir, progress, cancelled),
    }
}

fn extract_zip(
    archive: &Path,
    dest: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    // Our own decoder when it can do the whole archive: parallel, low priority.
    if let Some(done) = own::extract_zip(archive, dest, opts, progress, cancelled) {
        return done;
    }
    let mut za = zip::ZipArchive::new(BufReader::new(open_source(archive).at(archive)?))?;
    // Validate every name first so a hostile archive writes nothing at all.
    let mut total = 0u64;
    let mut first_encrypted = None;
    for i in 0..za.len() {
        let f = za.by_index_raw(i)?;
        sanitize(&names::entry_name(f.name_raw(), f.name()?))?;
        if f.encrypted() && !f.is_dir() && first_encrypted.is_none() {
            first_encrypted = Some(i);
        }
        total = total.saturating_add(f.size());
    }
    let pw = opts.pw().map(|p| p.as_bytes());
    if let Some(i) = first_encrypted {
        // Up-front password probe: opening the entry verifies the password check value.
        let Some(pw) = pw else {
            return Err(ArchiveError::PasswordNeeded);
        };
        zip_open(&mut za, i, Some(pw))?;
    }
    let mut ex = Extractor::new(dest, total, None, progress, cancelled).only(Only::new(opts));
    for i in 0..za.len() {
        let mut f = zip_open(&mut za, i, pw)?;
        let name = names::entry_name(f.name_raw(), f.name()?).into_owned();
        let Some(rel) = sanitize(&name)? else {
            continue;
        };
        let encrypted = f.encrypted();
        let r = if f.is_symlink() {
            ex.stats.skipped += 1;
            Ok(())
        } else if f.is_dir() {
            ex.dir(&rel, &name)
        } else {
            let mt = zip_mtime(f.last_modified());
            ex.file(&rel, &name, &mut f, mt)
        };
        if let Err(e) = r {
            // ZipCrypto's check byte lets 1 in 256 wrong passwords through: the CRC then fails.
            return Err(if encrypted && ex.read_failed {
                ArchiveError::PasswordWrong
            } else {
                e
            });
        }
    }
    ex.emit("", true);
    Ok(ex.stats)
}

/// Opens one zip entry, decrypting when needed; password problems become [`ArchiveError`]'s two.
fn zip_open<'a, R: Read + Seek>(
    za: &'a mut zip::ZipArchive<R>,
    i: usize,
    pw: Option<&[u8]>,
) -> Result<zip::read::ZipFile<'a, R>> {
    let res = match pw {
        Some(p) => za.by_index_decrypt(i, p),
        None => za.by_index(i),
    };
    Ok(res?)
}

fn extract_7z(
    archive: &Path,
    dest: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    if let Some(done) = own::extract_7z(archive, dest, opts, progress, cancelled) {
        return done;
    }
    let ar = open_7z_archive(archive, opts)?;
    let encrypted = sz_is_encrypted(&ar);
    if encrypted && opts.pw().is_none() {
        return Err(ArchiveError::PasswordNeeded);
    }
    let mut reader = sevenz_rust2::ArchiveReader::from_archive(
        ar,
        open_source(archive).at(archive)?,
        sz_password(opts),
    );
    let mut total = 0u64;
    for e in &reader.archive().files {
        sanitize(&e.name)?;
        if !e.is_directory {
            total = total.saturating_add(e.size);
        }
    }
    let mut ex = Extractor::new(dest, total, None, progress, cancelled).only(Only::new(opts));
    let mut failure: Option<ArchiveError> = None;
    let res = reader.for_each_entries(|e, r| {
        let mut step = || -> Result<()> {
            if e.is_anti_item {
                return Ok(());
            }
            let Some(rel) = sanitize(&e.name)? else {
                return Ok(());
            };
            if e.has_windows_attributes && e.windows_attributes & REPARSE_POINT != 0 {
                ex.stats.skipped += 1;
            } else if e.is_directory {
                ex.dir(&rel, &e.name)?;
            } else {
                ex.file(&rel, &e.name, r, nt_mtime(e))?;
            }
            Ok(())
        };
        match step() {
            Ok(()) => Ok(true),
            Err(err) => {
                failure = Some(err);
                Ok(false)
            }
        }
    });
    if let Some(e) = failure {
        return Err(if encrypted && ex.read_failed {
            ArchiveError::PasswordWrong
        } else {
            e
        });
    }
    res.map_err(|e| map_7z_pw(e, opts))?;
    ex.emit("", true);
    Ok(ex.stats)
}

fn extract_tar(
    kind: Kind,
    archive: &Path,
    dest: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    let total = source_len(archive).at(archive)?;
    let counter = Rc::new(Cell::new(0u64));
    let mut ex = Extractor::new(dest, total, Some(counter.clone()), progress, cancelled)
        .only(Only::new(opts));
    let mut ar = tar::Archive::new(open_stream(kind, archive, counter)?);
    // small files are written by a pool while the stream keeps decoding (see parwrite)
    let pw = parwrite::ParWriter::new(parwrite::threads());
    // bytes of the small members already handed to the pool (those writers never see `Options`)
    let mut pooled = 0u64;
    let res = (|| -> Result<()> {
        for e in ar.entries()? {
            let mut e = e?;
            pw.check()?;
            let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
            let t = e.header().entry_type();
            let mt = e.header().mtime().ok().and_then(tar_mtime);
            if t.is_dir() {
                if let Some(rel) = sanitize(&name)? {
                    ex.dir(&rel, &name)?;
                }
            } else if t.is_file() || t.is_contiguous() {
                let Some(rel) = sanitize(&name)? else {
                    continue;
                };
                let size = e.header().size().unwrap_or(u64::MAX);
                if !ex.only.wants(&rel) {
                    // not selected: the tar reader skips its data
                    continue;
                }
                // (one that replaces a file is written below: the pool only writes new ones)
                if size <= parwrite::SMALL && !ex.only.settle(&rel, PathBuf::new()).1 {
                    ex.check_cancel()?;
                    let mut data = Vec::with_capacity(size as usize);
                    if let Err(err) = e.read_to_end(&mut data) {
                        ex.read_failed = true;
                        return Err(ArchiveError::from(err).in_member(&name));
                    }
                    // the pool writes on other threads, so `max_bytes` (what keeps a crafted archive from filling TEMP for
                    // the preview) has to count these bytes here, together with the big members `Extractor` wrote itself
                    if ex.max != u64::MAX
                        && ex
                            .written_all
                            .saturating_add(pooled)
                            .saturating_add(data.len() as u64)
                            > ex.max
                    {
                        return Err(too_big());
                    }
                    pooled += data.len() as u64;
                    ex.emit(&name, false);
                    pw.submit(dest.join(ex.unlinked(&rel, false)?), data, mt)?;
                } else {
                    ex.file(&rel, &name, &mut e, mt)?;
                }
            } else if t.is_symlink() || t.is_hard_link() {
                sanitize(&name)?;
                ex.stats.skipped += 1;
            }
            // pax / GNU metadata entries are consumed by the tar crate itself.
        }
        Ok(())
    })();
    if res.is_err() {
        pw.abandon();
        drop(pw);
        return res.map(|_| ex.stats);
    }
    let (files, bytes, renamed) = pw.finish()?;
    ex.stats.files += files;
    ex.stats.bytes += bytes;
    ex.stats.renamed += renamed;
    ex.emit("", true);
    Ok(ex.stats)
}

fn extract_single(
    kind: Kind,
    archive: &Path,
    dest: &Path,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractStats> {
    let meta = fs::metadata(archive).at(archive)?;
    let counter = Rc::new(Cell::new(0u64));
    let mut ex = Extractor::new(
        dest,
        source_len(archive).at(archive)?,
        Some(counter.clone()),
        progress,
        cancelled,
    );
    let mut s = open_stream(kind, archive, counter)?;
    let name = single_name(archive);
    let rel = sanitize(&name)?.ok_or(ArchiveError::DangerousName)?;
    ex.file(&rel, &name, &mut s, meta.modified().ok())?;
    ex.emit("", true);
    Ok(ex.stats)
}
