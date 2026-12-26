// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Creating archives.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::{File, Metadata};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result, guarded};
use crate::extract::LINKS_NAMED;
use crate::format::{Kind, split_name};
use crate::list::{CHUNK, End, What, scan};
use crate::names_on_disk::unique_path;
use crate::place::rename_free;
use crate::{
    CompressOptions, CompressStats, Failure, Format, Progress, Secret, fs, messages, pardeflate,
    timeconv, volume, zipwrite,
};

/// A file or folder to pack, and its name in the archive.
pub(crate) struct Item {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) is_dir: bool,
    pub(crate) size: u64,
    pub(crate) mtime: Option<SystemTime>,
    /// All that was said of it when it was collected.
    pub(crate) meta: Metadata,
}

/// The file of `item`, open, and what is said of the file that is open: the path may be another's a
/// moment later, or nothing's.
///
/// # Errors
///
/// Those of the system, and a file that a folder or a link replaced since it was collected.
pub(crate) fn open_item(item: &Item) -> io::Result<(File, Metadata)> {
    let file = fs::open(&item.path)?;
    let meta = file.metadata()?;
    // (looked at once it is open: a link put there before was gone through)
    if !meta.is_file() || fs::symlink_metadata(&item.path)?.file_type().is_symlink() {
        let text = messages::NO_LONGER_A_FILE.into();
        return Err(io::Error::other(ArchiveError::Io(text)));
    }
    Ok((file, meta))
}

/// What was found to pack.
#[derive(Default)]
pub(crate) struct Collected {
    pub(crate) items: Vec<Item>,
    /// Links and junctions, which are not followed.
    pub(crate) links: u64,
    /// The names of the first of them.
    pub(crate) links_named: Vec<String>,
    /// What could not be looked at.
    pub(crate) failed: Vec<Failure>,
}

/// Where the making of an archive stands, for a test to change its sources there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moment {
    /// The sources are listed.
    Collected,
    /// The files of a 7z's block were looked at, and none of them read.
    Described,
    /// This file of a 7z's block is about to be read.
    Reading,
    /// The archive is written, under its hidden name.
    Written,
}

#[cfg(test)]
type OnMoment = Box<dyn FnMut(Moment, &Path)>;

#[cfg(test)]
thread_local! {
    /// What a test does at each [`Moment`] of the archives this thread makes.
    pub(crate) static AT: RefCell<Option<OnMoment>> = const { RefCell::new(None) };
}

#[cfg_attr(not(test), allow(unused_variables, clippy::missing_const_for_fn))]
fn at_moment(moment: Moment, path: &Path) {
    #[cfg(test)]
    AT.with_borrow_mut(|at| {
        if let Some(at) = at {
            at(moment, path);
        }
    });
}

/// The longest name of a member, in bytes: a zip has two for its length. (Windows' longest path can
/// have more of them in UTF-8.)
const MAX_NAME: usize = 60_000;

/// Why a source could not be read, without its path.
fn why(e: io::Error) -> String {
    match ArchiveError::from(e) {
        ArchiveError::Io(text) => text,
        e => messages::text(&e),
    }
}

/// Whether the last part of `name` is one that Hold gives to a file it is writing:
/// `.hold-<process>-<number>.tmp`, an `a` before the number for an archive, an `e` for an archive
/// being rewritten ([`edit`](crate::edit)), `.part` for a member. (Not
/// `.old`: a person's file, set aside while another takes its place.)
pub(crate) fn is_own_temporary(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or_default();
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let ours = || {
        let (process, rest) = name.strip_prefix(".hold-")?.split_once('-')?;
        let (n, kind) = rest.split_once('.')?;
        let n = match kind {
            "tmp" => n.strip_prefix(['a', 'e']).unwrap_or(n),
            "part" => n,
            _ => return None,
        };
        Some(number(process) && number(n))
    };
    ours().unwrap_or(false)
}

/// Everything in `sources`, folders before what is in them, but `skip`. Only the names and what the
/// folders say of them are read. What cannot be is noted, and the others go on.
///
/// # Errors
///
/// A cancel, and a source that has no name.
pub(crate) fn collect(
    sources: &[PathBuf],
    skip: &[PathBuf],
    cancelled: &dyn Fn() -> bool,
) -> Result<Collected> {
    let mut found = Collected::default();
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
    let mut left = Vec::new();
    for src in sources.iter().rev() {
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| ArchiveError::Io(messages::cannot_pack(src)))?;
        left.push((src.clone(), name, true));
    }
    while let Some((path, mut name, top)) = left.pop() {
        if cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        let m = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                let message = why(e);
                found.failed.push(Failure { name, message });
                continue;
            }
        };
        if !top && m.is_file() && is_own_temporary(&name) {
            continue;
        }
        // (a link or a junction only: a OneDrive file is a reparse point too, and is no link)
        if m.file_type().is_symlink() {
            found.links += 1;
            if found.links_named.len() < LINKS_NAMED {
                found.links_named.push(name);
            }
            continue;
        }
        if is_skipped(&path) || !(m.is_dir() || m.is_file()) {
            continue;
        }
        if top {
            // Unique top-level names so two sources called "a" do not collide inside the archive.
            let base = name.clone();
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                let (stem, ext) = split_name(&base);
                name = format!("{stem} ({n}){ext}");
                n += 1;
            }
        }
        if name.len() > MAX_NAME {
            let message = messages::NAME_TOO_LONG.into();
            found.failed.push(Failure { name, message });
            continue;
        }
        found.items.push(Item {
            path: path.clone(),
            name: name.clone(),
            is_dir: m.is_dir(),
            size: if m.is_dir() { 0 } else { m.len() },
            mtime: m.modified().ok(),
            meta: m.clone(),
        });
        if !m.is_dir() {
            continue;
        }
        let mut children = Vec::new();
        let read = fs::read_dir(&path).and_then(|inside| {
            for e in inside {
                children.push(e?.name);
            }
            Ok(())
        });
        if let Err(e) = read {
            let (name, message) = (name.clone(), why(e));
            found.failed.push(Failure { name, message });
        }
        children.sort();
        left.extend(children.iter().rev().map(|c| {
            let inner = format!("{name}/{}", c.to_string_lossy());
            (path.join(c), inner, false)
        }));
    }
    Ok(found)
}

pub(crate) struct CompressCtx<'a> {
    pub(crate) progress: &'a mut dyn FnMut(Progress),
    pub(crate) cancelled: &'a dyn Fn() -> bool,
    pub(crate) done: u64,
    pub(crate) total: u64,
    pub(crate) last_emit: u64,
    pub(crate) was_cancelled: bool,
    pub(crate) current: String,
    /// What is not in the archive, by its path, the others being.
    left_out: Vec<(PathBuf, Failure)>,
    /// The source whose reading ended the writing: the archive is begun again without it.
    broken: Option<(PathBuf, String)>,
    /// What is in the archive: its name, whether it is a folder, and the bytes that were read of it.
    wrote: Vec<(String, bool, u64)>,
}

impl<'a> CompressCtx<'a> {
    pub(crate) fn new(
        progress: &'a mut dyn FnMut(Progress),
        cancelled: &'a dyn Fn() -> bool,
        total: u64,
    ) -> Self {
        CompressCtx {
            progress,
            cancelled,
            done: 0,
            total,
            last_emit: 0,
            was_cancelled: false,
            current: String::new(),
            left_out: Vec::new(),
            broken: None,
            wrote: Vec::new(),
        }
    }

    /// `item` cannot be read, and nothing of it is in the archive yet: the others go on.
    pub(crate) fn leave_out(&mut self, item: &Item, e: io::Error) {
        let (name, message) = (item.name.clone(), why(e));
        self.left_out
            .push((item.path.clone(), Failure { name, message }));
        self.done += item.size;
    }

    /// `item` is in the archive, whole, with `size` bytes.
    pub(crate) fn wrote(&mut self, item: &Item, size: u64) {
        let name = as_compared(&item.name);
        self.wrote.push((name, item.is_dir, size));
    }

    /// What is in the archive so far, to read it back: emptied.
    pub(crate) fn take_wrote(&mut self) -> Vec<(String, bool, u64)> {
        std::mem::take(&mut self.wrote)
    }

    /// What could not be read and is not in the archive: emptied.
    pub(crate) fn take_left_out(&mut self) -> Vec<Failure> {
        self.left_out.drain(..).map(|(_, f)| f).collect()
    }

    /// How many files and how many folders of `items` are in the archive.
    pub(crate) fn packed(&self, items: &[Item]) -> (u64, u64) {
        let out: HashSet<&Path> = self.left_out.iter().map(|(p, _)| p.as_path()).collect();
        let packed = items.iter().filter(|i| !out.contains(&*i.path));
        let (dirs, files): (Vec<&Item>, Vec<&Item>) = packed.partition(|i| i.is_dir);
        (files.len() as u64, dirs.len() as u64)
    }

    /// The source `path` stopped being readable once some of it was in the archive.
    pub(crate) fn broke(&mut self, path: &Path, message: String) {
        self.broken = Some((path.to_path_buf(), message));
    }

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

/// A member's name as the readers all give it.
pub(crate) fn as_compared(name: &str) -> String {
    name.replace('\\', "/").trim_end_matches('/').to_string()
}

/// Reads back what the new archive `at` holds, and refuses it unless that is `wrote`, to the name and
/// the size. A zip and a 7z have this at their end; a compressed tar is decoded, its checksum with it.
fn reads_back(
    at: &Path,
    format: Format,
    password: Option<&str>,
    cancelled: &dyn Fn() -> bool,
    mut wrote: Vec<(String, bool, u64)>,
) -> Result<()> {
    let kind = match format {
        Format::Zip => Kind::Zip,
        Format::SevenZ => Kind::SevenZ,
        Format::Tar => Kind::Tar,
        Format::TarGz => Kind::TarGz,
        Format::TarZst => Kind::TarZst,
    };
    let refused = || Err(ArchiveError::Io(messages::NOT_AS_PACKED.into()));
    let mut held = Vec::with_capacity(wrote.len());
    let password = password.map(Secret::new);
    let read = scan(kind, at, password.as_ref(), cancelled, &mut |found| {
        held.push((
            as_compared(&found.name),
            found.what == What::Folder,
            found.size,
        ));
        Ok(())
    });
    match read {
        Ok(End::Whole) => {}
        Ok(_) => return refused(),
        // (more members than Hold opens: another program does)
        Err(ArchiveError::TooBig) => return Ok(()),
        Err(e @ (ArchiveError::Cancelled | ArchiveError::Io(_))) => return Err(e),
        Err(_) => return refused(),
    }
    held.sort_unstable();
    wrote.sort_unstable();
    if held == wrote { Ok(()) } else { refused() }
}

/// File reader that reports progress and honours cancellation.
struct Feed<'a, 'b> {
    file: File,
    path: &'a Path,
    ctx: &'a mut CompressCtx<'b>,
}

impl Read for Feed<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if (self.ctx.cancelled)() {
            self.ctx.was_cancelled = true;
            return Err(io::Error::other(ArchiveError::Cancelled));
        }
        let n = self.file.read(buf).inspect_err(|e| {
            self.ctx.broke(self.path, messages::os_text(e));
        })?;
        self.ctx.done += n as u64;
        self.ctx.emit(false);
        Ok(n)
    }
}

fn zstd_level(level: u32) -> i32 {
    [1, 3, 5, 7, 9, 11, 13, 15, 17, 19][level.min(9) as usize]
}

/// The zstd encoder a tar.zst is written through, for `level` 0 to 9.
pub(crate) fn zstd_encoder<W: Write>(out: W, level: u32) -> io::Result<zstd::Encoder<'static, W>> {
    let mut enc = zstd::Encoder::new(out, zstd_level(level))?;
    // (without it a changed byte gives other files, and nothing tells)
    enc.include_checksum(true)?;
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
/// see [`CompressStats::path`]. The archive is written under a hidden name beside its own and renamed
/// once it is whole and on the disk, so cancellation or failure never leaves a truncated archive
/// behind. Nothing that was there is written over or removed.
///
/// A source that cannot be read is in [`CompressStats::failed`], and the others go on. One that
/// stops being readable half way (or, in a tar, that is cut) is left out whole: the archive is then
/// begun again, at most 20 times. Before it has its name the archive is read back: one that does not hold
/// the names and the sizes of what was packed is an error, and goes.
/// (A zip with a password stops at the first file that cannot be read.)
///
/// # Errors
///
/// [`NothingPacked`](ArchiveError::NothingPacked) when no source could be read; a cancel; what the
/// destination's disk says.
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
    if volume.is_some() {
        volume::remove_leftover_parts(&final_path);
    }
    let found = collect(sources, std::slice::from_ref(&final_path), cancelled)?;
    if found.items.is_empty() {
        return Err(match found.failed.is_empty() {
            true => ArchiveError::Io(messages::ONLY_LINKS.into()),
            false => ArchiveError::NothingPacked(found.failed),
        });
    }
    at_moment(Moment::Collected, &final_path);
    // (once the sources are listed: it may be in one of them)
    let folder = final_path.parent().unwrap_or(Path::new(""));
    let folders = make_folders(folder).at(folder)?;
    match write_archive(found, &final_path, format, level, opts, progress, cancelled) {
        Ok(made) => Ok(CompressStats { folders, ..made }),
        Err(e) => {
            remove_folders(&folders);
            Err(e)
        }
    }
}

/// Makes the folder `at` and those missing above it; gives those it made, the highest first. On an
/// error none of them stays.
fn make_folders(at: &Path) -> io::Result<Vec<PathBuf>> {
    let above = at.ancestors().filter(|p| !p.as_os_str().is_empty());
    let missing: Vec<&Path> = above
        .take_while(|p| !fs::metadata(p).is_ok_and(|m| m.is_dir()))
        .collect();
    let mut made = Vec::new();
    for dir in missing.into_iter().rev() {
        match fs::create_dir(dir) {
            Ok(()) => made.push(dir.to_path_buf()),
            // (another program's, meanwhile)
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    && fs::metadata(dir).is_ok_and(|m| m.is_dir()) => {}
            Err(e) => {
                remove_folders(&made);
                return Err(e);
            }
        }
    }
    Ok(made)
}

/// Removes `made` again, but what is no longer empty.
fn remove_folders(made: &[PathBuf]) {
    for dir in made.iter().rev() {
        let _ = fs::remove_dir(dir);
    }
}

/// Writes what was `found` as the archive `final_path`, or beside what has taken that name.
fn write_archive(
    found: Collected,
    final_path: &Path,
    format: Format,
    level: u32,
    opts: &CompressOptions,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<CompressStats> {
    let password = opts.password.as_deref().filter(|p| !p.is_empty());
    let volume = opts.volume_size.filter(|v| *v > 0);
    let mut items = found.items;
    let mut failed = found.failed;
    let mut again = 0;
    loop {
        let total: u64 = items.iter().map(|i| i.size).sum();
        let mut ctx = CompressCtx::new(progress, cancelled, total);
        let (mut part, hidden) = match volume {
            Some(v) => (Part::Split(volume::VolumeWriter::new(final_path, v)?), None),
            None => {
                let (file, hidden) = create_hidden(final_path, 'a').at(final_path)?;
                (Part::One(file, final_path.to_path_buf()), Some(hidden))
            }
        };
        let dict = opts.dict_size;
        // (were a thread to panic, what is half written goes all the same)
        let written = guarded(|| {
            write_items(&items, &mut part, format, level, password, dict, &mut ctx)?;
            if ctx.packed(&items).0 == 0 && !(ctx.left_out.is_empty() && failed.is_empty()) {
                let left = ctx.left_out.drain(..).map(|(_, f)| f);
                let failed = failed.iter().cloned().chain(left).collect();
                return Err(ArchiveError::NothingPacked(failed));
            }
            // (a share, or a disk that is full, may say so only now)
            if let Part::One(file, _) = &part {
                file.sync_all().at(final_path)?;
            }
            at_moment(Moment::Written, hidden.as_deref().unwrap_or(final_path));
            // (the parts of a split one have no name to read them by yet; Hold makes none)
            if let Some(hidden) = &hidden {
                let wrote = std::mem::take(&mut ctx.wrote);
                reads_back(hidden, format, password, cancelled, wrote)?;
            }
            if (ctx.cancelled)() {
                return Err(ArchiveError::Cancelled);
            }
            Ok(())
        });
        let e = match written {
            Ok(()) => {
                let (path, archive_bytes) = match (part, &hidden) {
                    (Part::One(file, _), Some(hidden)) => {
                        let archive_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
                        drop(file);
                        // (never over an archive that took the name meanwhile: the next free one)
                        let path = rename_free(hidden, final_path, true)
                            .inspect_err(|_| drop(fs::remove_file(hidden)))
                            .at(final_path)?;
                        (path, archive_bytes)
                    }
                    (Part::Split(parts), _) => {
                        let archive_bytes = parts.len();
                        (parts.finish()?, archive_bytes)
                    }
                    (Part::One(..), None) => unreachable!("one file has its hidden name"),
                };
                ctx.emit(true);
                let (files, dirs) = ctx.packed(&items);
                failed.extend(ctx.left_out.into_iter().map(|(_, f)| f));
                return Ok(CompressStats {
                    path,
                    files,
                    dirs,
                    bytes: total,
                    archive_bytes,
                    skipped_links: found.links,
                    links_named: found.links_named,
                    failed,
                    folders: Vec::new(),
                });
            }
            Err(e) => e,
        };
        let (was_cancelled, broken) = (ctx.was_cancelled, ctx.broken.take());
        match part {
            Part::One(file, _) => {
                drop(file);
                if let Some(hidden) = hidden {
                    let _ = fs::remove_file(&hidden);
                }
            }
            Part::Split(parts) => parts.discard(),
        }
        if was_cancelled || cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        let Some((path, message)) = broken.filter(|_| again < BEGUN_AGAIN) else {
            return Err(e);
        };
        let Some(at) = items.iter().position(|i| i.path == path) else {
            return Err(e);
        };
        again += 1;
        let name = items.remove(at).name;
        failed.push(Failure { name, message });
        if items.is_empty() {
            return Err(ArchiveError::NothingPacked(failed));
        }
    }
}

/// How many times an archive is begun again without a source that stopped being readable. (More, and
/// it is the disk or the share that goes.)
const BEGUN_AGAIN: usize = 20;

/// A new file beside `archive`, under a name that nothing has, for the archive to be written into;
/// and its path. An open that finds anything at the name, a link too, fails. `tag`: `a` for a new
/// archive, `e` for one rewritten, `c` for a file « Comparer deux fichiers » saves (its own
/// name: nothing else makes it, decision 245).
///
/// # Errors
///
/// What the system answers but a name already taken, which goes on to the next.
pub fn create_hidden(archive: &Path, tag: char) -> io::Result<(File, PathBuf)> {
    static N: AtomicU32 = AtomicU32::new(0);
    loop {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let name = format!(".hold-{}-{tag}{n}.tmp", std::process::id());
        let at = archive.with_file_name(name);
        match fs::create_new(&at) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made.map(|file| (file, at)),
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

/// `item` open, to be read through `ctx`; `None` when it cannot be, which is noted.
fn feed<'a, 'b>(item: &'a Item, ctx: &'a mut CompressCtx<'b>) -> Option<Feed<'a, 'b>> {
    ctx.current = item.name.clone();
    ctx.emit(true);
    match open_item(item) {
        Ok((file, _)) => Some(Feed {
            file,
            path: &item.path,
            ctx,
        }),
        Err(e) => {
            ctx.leave_out(item, e);
            None
        }
    }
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
        ctx.wrote(item, 0);
    } else {
        let Some(src) = feed(item, ctx) else {
            return Ok(());
        };
        if let Some(pw) = password {
            let opts = opts.with_aes_encryption(zip::AesMode::Aes256, pw);
            zw.start_file(item.name.clone(), opts)?;
        } else {
            zw.start_file(item.name.clone(), opts)?;
        }
        let size = io::copy(&mut BufReader::with_capacity(CHUNK, src), zw)?;
        ctx.wrote(item, size);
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
    item: &'a Item,
    file: Option<File>,
    finished: bool,
    /// The bytes read so far.
    size: u64,
    ctx: &'a RefCell<&'a mut CompressCtx<'b>>,
}

impl LazySource<'_, '_> {
    fn broke(&self, e: &io::Error) {
        let message = messages::os_text(e);
        self.ctx.borrow_mut().broke(&self.item.path, message);
    }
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
            at_moment(Moment::Reading, &self.item.path);
            let (f, _) = open_item(self.item).inspect_err(|e| self.broke(e))?;
            self.file = Some(f);
            self.ctx.borrow_mut().current = self
                .item
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        let read = self.file.as_mut().unwrap().read(buf);
        let n = read.inspect_err(|e| self.broke(e))?;
        if n == 0 {
            self.file = None;
            self.finished = true;
        }
        self.size += n as u64;
        let mut c = self.ctx.borrow_mut();
        if n == 0 {
            c.wrote(self.item, self.size);
        }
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

/// Opens a file a part of an archive is written into before it is renamed into place (`<archive>.001.part`). Its name can be known in advance, so
/// whoever can write to the folder could put a link there between our removal of a leftover and the open, and a plain create would
/// follow it and write over the file it points to (a private security report: a folder shared with others). A leftover (a crashed run's, or
/// such a link: removing a link removes the link, not what it points to) is removed, then the file is made new: an open that finds
/// anything at the name fails instead of following it.
pub(crate) fn create_part(part: &Path) -> io::Result<File> {
    let _ = fs::remove_file(part);
    fs::create_new(part)
}

/// What [`compress_with`] writes an archive into before it gets its name: a file of a hidden name, with the name to give in messages, or
/// the parts it is split into.
pub(crate) enum Part {
    One(File, PathBuf),
    Split(volume::VolumeWriter),
}

impl Part {
    /// The archive's name, for messages.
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

/// `item` as a 7z's header has it, `meta` being said of it. (Not the crate's own `from_path`, which
/// asks the disk once more: an entry said to have no data, of a file missing at that moment, and
/// every file after it has the bytes of its neighbour.)
fn sz_entry(item: &Item, meta: &Metadata) -> sevenz_rust2::ArchiveEntry {
    use sevenz_rust2::{ArchiveEntry, NtTime};
    let date = |t: io::Result<SystemTime>| {
        let t = t.ok().and_then(|t| NtTime::try_from(t).ok());
        t.filter(|&t| u64::from(t) > 0)
    };
    let (modified, created, accessed) = (
        date(meta.modified()),
        date(meta.created()),
        date(meta.accessed()),
    );
    ArchiveEntry {
        name: item.name.clone(),
        has_stream: !item.is_dir,
        is_directory: item.is_dir,
        has_last_modified_date: modified.is_some(),
        last_modified_date: modified.unwrap_or_default(),
        has_creation_date: created.is_some(),
        creation_date: created.unwrap_or_default(),
        has_access_date: accessed.is_some(),
        access_date: accessed.unwrap_or_default(),
        ..ArchiveEntry::default()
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
    let cancelled = ctx.cancelled;
    let out = CancelOnWrite {
        inner: part,
        cancelled,
    };
    let mut sw = sevenz_rust2::ArchiveWriter::new(out)?;
    sw.set_content_methods(sz_content_methods(level, password, true, dict));
    sz_put_items(&mut sw, items, ctx)?;
    let finished = sw.finish();
    if cancelled() {
        ctx.was_cancelled = true;
        return Err(ArchiveError::Cancelled);
    }
    finished?.flush()?;
    Ok(())
}

/// Writes `items` into `sw`, with the methods it has: folders and empty files first, the others in
/// solid blocks.
pub(crate) fn sz_put_items<W: Write + Seek>(
    sw: &mut sevenz_rust2::ArchiveWriter<W>,
    items: &[Item],
    ctx: &mut CompressCtx,
) -> Result<()> {
    use sevenz_rust2::{ArchiveEntry, SourceReader};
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
        let entry = sz_entry(item, &item.meta);
        sw.push_archive_entry::<&[u8]>(entry, None)?;
        ctx.wrote(item, 0);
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
        // (nothing of the block is written yet: one that cannot be opened is left out here)
        let mut entries: Vec<ArchiveEntry> = Vec::new();
        let block: Vec<&Item> = files[start..end]
            .iter()
            .copied()
            .filter(|item| {
                let mut ctx = cell.borrow_mut();
                if (ctx.cancelled)() {
                    ctx.was_cancelled = true;
                }
                if ctx.was_cancelled {
                    return false;
                }
                match open_item(item) {
                    Ok((_, meta)) => {
                        entries.push(sz_entry(item, &meta));
                        true
                    }
                    Err(e) => {
                        ctx.leave_out(item, e);
                        false
                    }
                }
            })
            .collect();
        if cell.borrow().was_cancelled {
            return Err(ArchiveError::Cancelled);
        }
        start = end;
        if block.is_empty() {
            continue;
        }
        at_moment(Moment::Described, &block[0].path);
        let readers: Vec<SourceReader<LazySource>> = block
            .iter()
            .map(|i| {
                SourceReader::new(LazySource {
                    item: i,
                    file: None,
                    finished: false,
                    size: 0,
                    ctx: &cell,
                })
            })
            .collect();
        let r = sw.push_archive_entries(entries, readers);
        if cell.borrow().was_cancelled {
            return Err(ArchiveError::Cancelled);
        }
        r?;
    }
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
        let date = tar_metadata(&mut h, &item.meta);
        h.set_entry_type(tar::EntryType::Directory);
        h.set_size(0);
        let name = format!("{}/", item.name);
        tar_add(tb, &mut h, &name, date, io::empty())?;
        ctx.wrote(item, 0);
    } else {
        // the size of the file as it is open: a log may have grown since it was collected
        let Some(src) = feed(item, ctx) else {
            return Ok(());
        };
        let meta = match src.file.metadata() {
            Ok(meta) => meta,
            Err(e) => {
                src.ctx.leave_out(item, e);
                return Ok(());
            }
        };
        let size = meta.len();
        let date = tar_metadata(&mut h, &meta);
        h.set_entry_type(tar::EntryType::Regular);
        h.set_size(size);
        let src = Exactly {
            inner: src,
            left: size,
        };
        let src = BufReader::with_capacity(CHUNK, src);
        tar_add(tb, &mut h, &item.name, date, src)?;
        ctx.wrote(item, size);
    }
    Ok(())
}

/// Says in `header` what `meta` says. A date before 1970, which its field cannot hold, is given back, in
/// seconds: there it is 1970.
fn tar_metadata(header: &mut tar::Header, meta: &Metadata) -> Option<i64> {
    #[cfg(not(windows))]
    header.set_metadata(meta);
    // (what the crate says there, but that it cannot count back from 1970)
    #[cfg(windows)]
    {
        let all = if meta.is_dir() { 0o555 } else { 0o444 };
        let write = if meta.permissions().readonly() {
            0
        } else {
            0o200
        };
        header.set_uid(0);
        header.set_gid(0);
        header.set_mode(all | write);
    }
    let secs = meta.modified().map_or(0, timeconv::unix_secs);
    header.set_mtime(u64::try_from(secs).unwrap_or(0));
    (secs < 0).then_some(secs)
}

/// Adds an entry named `name`. One that has more than ASCII is said to be UTF-8, in a header of its own
/// (pax): Windows' `tar.exe` takes the bytes of the entry's header for letters of the PC's code page.
/// `date`: the one that has to be there too ([`tar_metadata`]).
pub(crate) fn tar_add<W: Write>(
    tb: &mut tar::Builder<W>,
    header: &mut tar::Header,
    name: &str,
    date: Option<i64>,
    data: impl Read,
) -> io::Result<()> {
    if name.is_ascii() && date.is_none() {
        return tb.append_data(header, name, data);
    }
    let date = date.map(|secs| secs.to_string());
    let date = date.as_ref().map(|secs| ("mtime", secs.as_bytes()));
    tb.append_pax_extensions([("path", name.as_bytes())].into_iter().chain(date))?;
    // (the entry's own has what fits, for a reader that knows no pax. Not the GNU way of a long name
    // besides: tar.exe reads nothing right of an entry that has both)
    let field = &mut header.as_old_mut().name;
    let shown = name
        .chars()
        .map(|c| if c.is_ascii() { c as u8 } else { b'_' });
    field.fill(0);
    let last = field.len() - 1;
    field[..last]
        .iter_mut()
        .zip(shown)
        .for_each(|(b, c)| *b = c);
    header.set_cksum();
    tb.append(header, data)
}

/// The bytes a tar header announced, no more and no less: the tar crate copies what it is given without comparing, and every
/// entry after a file that grew or shrank meanwhile would be out of its place. What was added since is left out; a file that
/// ends early is an error.
struct Exactly<'a, 'b> {
    inner: Feed<'a, 'b>,
    left: u64,
}

impl Read for Exactly<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = usize::try_from(self.left).map_or(buf.len(), |left| buf.len().min(left));
        if want == 0 {
            return Ok(0);
        }
        let n = self.inner.read(&mut buf[..want])?;
        if n == 0 {
            let Feed { path, ctx, .. } = &mut self.inner;
            ctx.broke(path, messages::FILE_SHRANK.into());
            let text = messages::at_path(path, messages::FILE_SHRANK);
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
