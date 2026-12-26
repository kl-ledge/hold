// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/edit.rs at 00303a5, adapted for Hold.

//! Changing an archive: [`add`], [`delete`], [`rename`], [`create_dir`] (lot 8, PR 22).
//!
//! The archive is written again into a hidden file of Hold's own beside it
//! (`.hold-<process>-e<n>.tmp`, made new), put on the disk, read back, and only then put in the
//! archive's place in one rename. A stop or an error at any moment leaves the archive as it was,
//! and the hidden file goes. (Not `<archive>.part`: a file of that name may be the person's, a
//! download that Firefox has not finished. Decision 190.)
//!
//! - zip: the members not touched are copied as they are stored, encrypted ones too; what is
//!   added is deflated (level 5), with AES-256 when the archive already holds encrypted members.
//! - 7z: the blocks not touched are copied as they are, so a rename writes a new header only; a
//!   block that loses a member is encoded again, as what is added (LZMA2, level 5). An encrypted
//!   archive keeps its password.
//! - tar, tar.gz, tar.zst, tar.xz, tar.bz2: the entries are copied and the whole compressed again
//!   (gz 6, zst 5 with its checksum, xz 6, bz2 6).
//!
//! A password only reads what is encrypted and keeps an encrypted archive so: an archive that has
//! none never gets one from an edit.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result, guarded};
use crate::format::{Kind, kind_of, known_kind, split_name};
use crate::list::{
    CHUNK, End, Found, What, open_7z_archive, open_stream, open_zip, scan, sz_is_encrypted,
    sz_password,
};
use crate::pack::{
    CompressCtx, Item, collect, create_hidden, sz_content_methods, sz_put_items, tar_add, tar_put,
    zip_put, zstd_encoder,
};
use crate::volume::{ReadSeek, open_source, source_len};
use crate::{Failure, Progress, Secret, check_password, fs, messages, names, pardeflate, volume};

/// What an edit did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditStats {
    /// Files added.
    pub added_files: u64,
    /// Folders added, those inside added folders too.
    pub added_dirs: u64,
    /// Members renamed; for [`add`], the added items given another name (`a (2).txt`).
    pub renamed: u64,
    /// Members removed (a folder counts with all it holds).
    pub removed: u64,
    /// The archive's size after the edit.
    pub archive_bytes: u64,
    /// Links and junctions left out of what was added.
    pub skipped_links: u64,
    /// The names of the first of them.
    pub links_named: Vec<String>,
    /// What could not be read of what was added: the rest is in the archive.
    pub failed: Vec<Failure>,
}

/// The process that names `name` as the hidden file it rewrites an archive into
/// (`.hold-<process>-e<n>.tmp`, decision 190); `None` for any other name. What a Hold ended badly
/// leaves is told by it, and only it is removed.
pub fn rewrite_process(name: &str) -> Option<u32> {
    let (process, rest) = name.strip_prefix(".hold-")?.split_once('-')?;
    let n = rest.strip_prefix('e')?.strip_suffix(".tmp")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(process) && digits(n)).then(|| process.parse().ok())?
}

/// Whether Hold can change the archive: zip (and its kin, `.jar`…), 7z, tar, tar.gz, tar.zst,
/// tar.xz and tar.bz2. Not RAR, ISO, a compressed file alone, nor a split archive (`.001`).
pub fn is_editable(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    volume::split_number(&name).is_none() && kind_of(path).is_some_and(editable_kind)
}

fn editable_kind(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Zip
            | Kind::SevenZ
            | Kind::Tar
            | Kind::TarGz
            | Kind::TarZst
            | Kind::TarXz
            | Kind::TarBz2
    )
}

/// Adds files and folders from the disk into `inner_dir` (`/` between its parts, `""` for the
/// archive's top). A name that is taken there gets a number (`a (2).txt`, `dossier (2)`); the
/// archive is never added to itself; links and junctions are left out, as [`crate::compress`]
/// does. What cannot be read is in [`EditStats::failed`] and the rest goes in.
///
/// # Errors
///
/// [`READ_ONLY`](messages::READ_ONLY) for another format; [`BAD_NAME`](messages::BAD_NAME) for a
/// folder that would leave the archive or that Windows refuses; a password missing or wrong when
/// the archive is encrypted; [`NothingPacked`](ArchiveError::NothingPacked) when nothing could be
/// read; a cancel; what the disk says.
pub fn add(
    archive: &Path,
    sources: &[PathBuf],
    inner_dir: &str,
    password: Option<&Secret>,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    editable(archive)?;
    let archive = &real(archive)?;
    let inner = folder(inner_dir)?;
    if sources.is_empty() {
        return Err(ArchiveError::Io(messages::NOTHING_TO_ADD.into()));
    }
    let held = held(archive, password, cancelled)?;
    let password = keep_password(archive, &held, password, true)?;
    let found = collect(sources, std::slice::from_ref(archive), cancelled)?;
    if found.items.is_empty() {
        return Err(match found.failed.is_empty() {
            true => ArchiveError::Io(messages::NOTHING_TO_ADD.into()),
            false => ArchiveError::NothingPacked(found.failed),
        });
    }
    let mut items = found.items;

    // the names taken at the top of what is added get a number, then all of it goes into `inner`
    let mut taken = taken(&held.members);
    let mut tops: Vec<(String, String)> = Vec::new();
    let mut renamed = 0;
    for item in &items {
        let top = item.name.split('/').next().unwrap_or_default().to_string();
        if tops.iter().any(|(old, _)| *old == top) {
            continue;
        }
        let is_dir = item.is_dir && !item.name.contains('/');
        let mut new = top.clone();
        let mut n = 2;
        while taken.contains(&join(&inner, &new).to_lowercase()) {
            let (stem, ext) = if is_dir {
                (top.as_str(), "")
            } else {
                split_name(&top)
            };
            new = format!("{stem} ({n}){ext}");
            n += 1;
        }
        renamed += u64::from(new != top);
        taken.insert(join(&inner, &new).to_lowercase());
        tops.push((top, new));
    }
    for item in &mut items {
        let (top, rest) = match item.name.split_once('/') {
            Some((top, rest)) => (top, Some(rest)),
            None => (item.name.as_str(), None),
        };
        let new = &tops
            .iter()
            .find(|(old, _)| old == top)
            .expect("each top has its name")
            .1;
        let name = match rest {
            Some(rest) => format!("{new}/{rest}"),
            None => new.clone(),
        };
        item.name = join(&inner, &name);
    }

    let plan = Plan {
        removed: &|_| false,
        renamed: &|_| None,
        items,
        failed: found.failed,
        password,
    };
    let done = rewrite(archive, &held, &plan, progress, cancelled)?;
    Ok(EditStats {
        added_files: done.files,
        added_dirs: done.dirs,
        renamed,
        archive_bytes: done.archive_bytes,
        skipped_links: found.links,
        links_named: found.links_named,
        failed: done.failed,
        ..EditStats::default()
    })
}

/// Removes members: a folder goes with all it holds. A path is as the archive has it (`/` between
/// its parts, the case as it is). When none is in the archive, nothing is written.
///
/// # Errors
///
/// As [`add`], but [`NothingPacked`](ArchiveError::NothingPacked).
pub fn delete(
    archive: &Path,
    inner_paths: &[String],
    password: Option<&Secret>,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    editable(archive)?;
    let archive = &real(archive)?;
    let paths: Vec<String> = inner_paths
        .iter()
        .map(|p| norm(p))
        .filter(|p| !p.is_empty())
        .collect();
    let held = held(archive, password, cancelled)?;
    let gone = |name: &str| paths.iter().any(|p| is_in(name, p));
    let removed = held.members.iter().filter(|m| gone(&m.name)).count() as u64;
    if removed == 0 {
        return unchanged(archive);
    }
    let password = keep_password(archive, &held, password, false)?;
    let plan = Plan {
        removed: &gone,
        renamed: &|_| None,
        items: Vec::new(),
        failed: Vec::new(),
        password,
    };
    let done = rewrite(archive, &held, &plan, progress, cancelled)?;
    Ok(EditStats {
        removed,
        archive_bytes: done.archive_bytes,
        ..EditStats::default()
    })
}

/// Gives the file or the folder `from` (a path in the archive) the name `to_name`, in the same
/// folder: a folder's members follow it. A change of case only is a rename like another.
///
/// # Errors
///
/// [`BAD_NAME`](messages::BAD_NAME), [`NOT_IN_ARCHIVE`](messages::NOT_IN_ARCHIVE),
/// [`NAME_TAKEN`](messages::NAME_TAKEN) (whatever the case), and those of [`delete`].
pub fn rename(
    archive: &Path,
    from: &str,
    to_name: &str,
    password: Option<&Secret>,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    editable(archive)?;
    let archive = &real(archive)?;
    valid_name(to_name)?;
    let from = norm(from);
    let held = held(archive, password, cancelled)?;
    let moved = held
        .members
        .iter()
        .filter(|m| is_in(&m.name, &from))
        .count() as u64;
    if from.is_empty() || moved == 0 {
        return Err(ArchiveError::Io(messages::NOT_IN_ARCHIVE.into()));
    }
    let parent = from.rsplit_once('/').map_or("", |(parent, _)| parent);
    let to = join(parent, to_name);
    if to == from {
        return unchanged(archive);
    }
    if to.to_lowercase() != from.to_lowercase() && taken(&held.members).contains(&to.to_lowercase())
    {
        return Err(ArchiveError::Io(messages::NAME_TAKEN.into()));
    }
    let password = keep_password(archive, &held, password, false)?;
    let prefix = format!("{from}/");
    let renamed = |name: &str| match name.strip_prefix(&prefix) {
        Some(rest) => Some(format!("{to}/{rest}")),
        None => (name == from).then(|| to.clone()),
    };
    let plan = Plan {
        removed: &|_| false,
        renamed: &renamed,
        items: Vec::new(),
        failed: Vec::new(),
        password,
    };
    let done = rewrite(archive, &held, &plan, progress, cancelled)?;
    Ok(EditStats {
        renamed: moved,
        archive_bytes: done.archive_bytes,
        ..EditStats::default()
    })
}

/// Adds the empty folder `name` into `inner_dir`. The folders above it that the archive does not
/// have stay implied.
///
/// # Errors
///
/// [`BAD_NAME`](messages::BAD_NAME), [`NAME_TAKEN`](messages::NAME_TAKEN) (whatever the case), and
/// those of [`delete`].
pub fn create_dir(
    archive: &Path,
    inner_dir: &str,
    name: &str,
    password: Option<&Secret>,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    editable(archive)?;
    let archive = &real(archive)?;
    valid_name(name)?;
    let inner = folder(inner_dir)?;
    let held = held(archive, password, cancelled)?;
    let full = join(&inner, name);
    if taken(&held.members).contains(&full.to_lowercase()) {
        return Err(ArchiveError::Io(messages::NAME_TAKEN.into()));
    }
    let password = keep_password(archive, &held, password, false)?;
    // (the writers say of a folder what the disk says of one: that of the archive is at hand)
    let beside = match archive.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let meta = fs::metadata(beside).at(beside)?;
    let item = Item {
        path: beside.to_path_buf(),
        name: full,
        is_dir: true,
        size: 0,
        mtime: Some(SystemTime::now()),
        meta,
    };
    let plan = Plan {
        removed: &|_| false,
        renamed: &|_| None,
        items: vec![item],
        failed: Vec::new(),
        password,
    };
    let done = rewrite(archive, &held, &plan, progress, cancelled)?;
    Ok(EditStats {
        added_dirs: 1,
        archive_bytes: done.archive_bytes,
        ..EditStats::default()
    })
}

fn editable(archive: &Path) -> Result<()> {
    match is_editable(archive) {
        true => Ok(()),
        false => Err(read_only()),
    }
}

/// The archive that a link on the disk leads to: that one is written again, and the link stays.
fn real(archive: &Path) -> Result<PathBuf> {
    match fs::symlink_metadata(archive) {
        Ok(m) if m.file_type().is_symlink() => fs::canonicalize(archive).at(archive),
        _ => Ok(archive.to_path_buf()),
    }
}

fn read_only() -> ArchiveError {
    ArchiveError::Io(messages::READ_ONLY.into())
}

fn bad_name() -> ArchiveError {
    ArchiveError::Io(messages::BAD_NAME.into())
}

/// A name typed for a member: one Windows gives a file, and that stays in its folder.
fn valid_name(name: &str) -> Result<()> {
    let bad = name.is_empty()
        || name == ".."
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| {
            matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control()
        })
        || is_device(name);
    if bad { Err(bad_name()) } else { Ok(()) }
}

/// A name that Windows takes for a device, whatever its extension: `NUL.txt` is NUL.
fn is_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let stem = stem.to_uppercase();
    let numbered = |prefix: &str| {
        let mut rest = stem.strip_prefix(prefix).unwrap_or_default().chars();
        matches!(
            (rest.next(), rest.next()),
            (Some('0'..='9' | '¹' | '²' | '³'), None)
        )
    };
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT")
}

/// A folder of the archive to put something in: `""` for its top, or names of [`valid_name`]
/// between `/`. Nothing can lead out of the archive.
fn folder(dir: &str) -> Result<String> {
    if !dir.is_empty() {
        dir.split('/').try_for_each(valid_name)?;
    }
    Ok(dir.to_string())
}

/// A member's path as it is compared: `/` between its parts, none empty nor `.`.
fn norm(name: &str) -> String {
    let parts = name.split(['/', '\\']);
    parts
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// Whether `name` is `path` or in it.
fn is_in(name: &str, path: &str) -> bool {
    name.strip_prefix(path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The names the archive has, the folders its members imply included, in lower case.
fn taken(members: &[Found]) -> HashSet<String> {
    let mut taken = HashSet::new();
    for m in members {
        let mut at = String::new();
        for part in m.name.split('/') {
            at = join(&at, part);
            taken.insert(at.to_lowercase());
        }
    }
    taken
}

fn unchanged(archive: &Path) -> Result<EditStats> {
    Ok(EditStats {
        archive_bytes: fs::metadata(archive).at(archive)?.len(),
        ..EditStats::default()
    })
}

/// The archive as it is.
struct Held {
    kind: Kind,
    /// Its members, their names by [`norm`].
    members: Vec<Found>,
    /// Whether a member is encrypted.
    encrypted: bool,
}

/// Reads what the archive holds: a damaged one, or one cut, is refused before anything is written.
fn held(archive: &Path, password: Option<&Secret>, cancelled: &dyn Fn() -> bool) -> Result<Held> {
    guarded(|| {
        // (by its content: a 7z called .zip is a 7z, a RAR called .zip is not changed)
        let kind = known_kind(archive)?;
        if !editable_kind(kind) {
            return Err(read_only());
        }
        let mut members = Vec::new();
        let end = scan(kind, archive, password, cancelled, &mut |found| {
            let name = norm(&found.name);
            members.push(Found { name, ..found });
            Ok(())
        })?;
        if end != End::Whole {
            return Err(ArchiveError::Damaged(None));
        }
        let encrypted = members.iter().any(|m| m.encrypted);
        Ok(Held {
            kind,
            members,
            encrypted,
        })
    })
}

/// The password the edit needs, checked: a 7z that is encrypted needs it for anything (its new
/// header is encrypted with it), an encrypted zip only for what is added. `None` when none is needed.
fn keep_password<'a>(
    archive: &Path,
    held: &Held,
    password: Option<&'a Secret>,
    adding: bool,
) -> Result<Option<&'a Secret>> {
    let needed = match held.kind {
        Kind::SevenZ => held.encrypted,
        Kind::Zip => held.encrypted && adding,
        _ => false,
    };
    if !needed {
        // (a 7z whose names only are hidden: its header has opened with it)
        return Ok(password.filter(|_| held.kind == Kind::SevenZ));
    }
    if Secret::given(password).is_none() {
        return Err(ArchiveError::PasswordNeeded);
    }
    let password = password.expect("given");
    check_password(archive, password)?;
    Ok(Some(password))
}

/// What a rewrite changes. The names given to `removed` and `renamed` are by [`norm`].
struct Plan<'a> {
    removed: &'a dyn Fn(&str) -> bool,
    /// The new path of a member, or `None` when it keeps its own.
    renamed: &'a dyn Fn(&str) -> Option<String>,
    /// What is added, named as in the archive.
    items: Vec<Item>,
    /// What could not be read of what was to be added.
    failed: Vec<Failure>,
    /// For a zip, the password of what is added; for a 7z, that of the archive.
    password: Option<&'a Secret>,
}

/// What a rewrite did.
struct Done {
    archive_bytes: u64,
    files: u64,
    dirs: u64,
    failed: Vec<Failure>,
}

fn go_on(ctx: &mut CompressCtx) -> Result<()> {
    if (ctx.cancelled)() {
        ctx.was_cancelled = true;
        return Err(ArchiveError::Cancelled);
    }
    Ok(())
}

/// Writes the archive again as `plan` says, into a hidden file beside it, and puts that in its
/// place once it is whole, on the disk, and holds what it should.
fn rewrite(
    archive: &Path,
    held: &Held,
    plan: &Plan,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<Done> {
    let (file, hidden) = create_hidden(archive, 'e').at(archive)?;
    let total = plan.items.iter().map(|i| i.size).sum();
    let mut ctx = CompressCtx::new(progress, cancelled, total);
    // (were a decoder to panic, what is half written goes all the same)
    let written = guarded(|| {
        match held.kind {
            Kind::Zip => rewrite_zip(archive, &file, plan, &mut ctx)?,
            Kind::SevenZ => rewrite_7z(archive, &file, plan, &mut ctx)?,
            kind => rewrite_tar(kind, archive, &file, plan, &mut ctx)?,
        }
        if !plan.items.is_empty() && ctx.packed(&plan.items) == (0, 0) {
            let failed = plan.failed.iter().cloned().chain(ctx.take_left_out());
            return Err(ArchiveError::NothingPacked(failed.collect()));
        }
        // (a share, or a disk that is full, may say so only now)
        file.sync_all().at(archive)?;
        ctx.emit(true);
        let kept = held.members.iter().filter(|m| !(plan.removed)(&m.name));
        let mut want: Vec<(String, bool, u64)> = kept
            .map(|m| {
                let name = (plan.renamed)(&m.name).unwrap_or_else(|| m.name.clone());
                (name, m.what == What::Folder, m.size)
            })
            .collect();
        let added = ctx.take_wrote().into_iter();
        want.extend(added.map(|(name, dir, size)| (norm(&name), dir, size)));
        // (that of a 7z whose header is encrypted: that of a zip opens none of its names)
        let password = plan.password.filter(|_| held.kind == Kind::SevenZ);
        reads_back(held.kind, &hidden, password, cancelled, want)?;
        if cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        Ok(())
    });
    let was_cancelled = ctx.was_cancelled;
    match written {
        Ok(()) => {
            let archive_bytes = file.metadata().map_or(0, |m| m.len());
            drop(file);
            if let Err(e) = fs::replace(&hidden, archive) {
                let _ = fs::remove_file(&hidden);
                return Err(e).at(archive);
            }
            ctx.emit(true);
            let (files, dirs) = ctx.packed(&plan.items);
            let failed = plan.failed.iter().cloned().chain(ctx.take_left_out());
            Ok(Done {
                archive_bytes,
                files,
                dirs,
                failed: failed.collect(),
            })
        }
        Err(e) => {
            drop(file);
            let _ = fs::remove_file(&hidden);
            if was_cancelled || cancelled() {
                Err(ArchiveError::Cancelled)
            } else {
                Err(e)
            }
        }
    }
}

/// Reads back the archive written at `at`, and refuses it unless it holds `want`, to the name, the
/// kind and the size.
fn reads_back(
    kind: Kind,
    at: &Path,
    password: Option<&Secret>,
    cancelled: &dyn Fn() -> bool,
    mut want: Vec<(String, bool, u64)>,
) -> Result<()> {
    let refused = || Err(ArchiveError::Io(messages::NOT_AS_EDITED.into()));
    let mut got = Vec::with_capacity(want.len());
    let read = scan(kind, at, password, cancelled, &mut |found| {
        got.push((norm(&found.name), found.what == What::Folder, found.size));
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
    got.sort_unstable();
    want.sort_unstable();
    if got == want { Ok(()) } else { refused() }
}

fn zip_name<R: Read>(f: &zip::read::ZipFile<R>) -> Result<String> {
    Ok(norm(&names::entry_name(f.name_raw(), f.name()?)))
}

fn rewrite_zip(archive: &Path, out: &File, plan: &Plan, ctx: &mut CompressCtx) -> Result<()> {
    let mut za = open_zip(archive)?;
    for i in 0..za.len() {
        let f = za.by_index_raw(i)?;
        if !(plan.removed)(&zip_name(&f)?) {
            ctx.total += f.compressed_size();
        }
    }
    let mut zw = zip::ZipWriter::new(BufWriter::with_capacity(CHUNK, out));
    for i in 0..za.len() {
        go_on(ctx)?;
        let f = za.by_index_raw(i)?;
        let name = zip_name(&f)?;
        if (plan.removed)(&name) {
            continue;
        }
        let packed = f.compressed_size();
        match (plan.renamed)(&name) {
            Some(new) => {
                let slash = if f.is_dir() { "/" } else { "" };
                zw.raw_copy_file_rename(f, format!("{new}{slash}"))?;
            }
            None => zw.raw_copy_file(f)?,
        }
        ctx.current = name;
        ctx.done += packed;
        ctx.emit(false);
    }
    let password = Secret::given(plan.password);
    for item in &plan.items {
        zip_put(&mut zw, item, 5, password, ctx)?;
    }
    zw.finish()?.flush()?;
    Ok(())
}

/// The old archive, for its blocks to be copied: a seek to where it already is keeps what it has read.
struct Packed {
    r: BufReader<Box<dyn ReadSeek>>,
    at: Option<u64>,
}

/// [`Packed`], telling the bytes copied and heeding a cancel.
struct Copying<'a, 'b> {
    src: &'a mut Packed,
    ctx: &'a mut CompressCtx<'b>,
}

impl Read for Copying<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if (self.ctx.cancelled)() {
            self.ctx.was_cancelled = true;
            return Err(io::Error::other(ArchiveError::Cancelled));
        }
        let n = self.src.r.read(buf)?;
        self.src.at = self.src.at.map(|p| p + n as u64);
        self.ctx.done += n as u64;
        self.ctx.emit(false);
        Ok(n)
    }
}

impl Seek for Copying<'_, '_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if let SeekFrom::Start(p) = to
            && self.src.at == Some(p)
        {
            return Ok(p);
        }
        let p = self.src.r.seek(to)?;
        self.src.at = Some(p);
        Ok(p)
    }
}

/// What the thread decoding a block sends: a kept member's data in pieces, then `End`.
enum Piece {
    Data(Vec<u8>),
    End,
    Failed(sevenz_rust2::Error),
}

/// A kept member's data from the decoding thread, as the encoder reads it.
struct Piped<'a, 'b> {
    rx: &'a mpsc::Receiver<Piece>,
    ctx: &'a RefCell<&'a mut CompressCtx<'b>>,
    buf: Vec<u8>,
    at: usize,
    end: bool,
}

impl Read for Piped<'_, '_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.end {
            return Ok(0);
        }
        {
            let mut c = self.ctx.borrow_mut();
            if (c.cancelled)() {
                c.was_cancelled = true;
                return Err(io::Error::other(ArchiveError::Cancelled));
            }
        }
        if self.at == self.buf.len() {
            match self.rx.recv() {
                Ok(Piece::Data(v)) => (self.buf, self.at) = (v, 0),
                Ok(Piece::End) => {
                    self.end = true;
                    return Ok(0);
                }
                Ok(Piece::Failed(e)) => return Err(io::Error::other(ArchiveError::from(e))),
                Err(_) => return Err(io::Error::other(ArchiveError::Damaged(None))),
            }
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        let mut c = self.ctx.borrow_mut();
        c.done += n as u64;
        c.emit(false);
        Ok(n)
    }
}

/// The decoding thread's source: it fails once the encoder no longer wants its data.
struct Stoppable<'a> {
    r: BufReader<Box<dyn ReadSeek>>,
    stop: &'a AtomicBool,
}

impl Read for Stoppable<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(io::Error::other(ArchiveError::Cancelled));
        }
        self.r.read(buf)
    }
}

impl Seek for Stoppable<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.r.seek(to)
    }
}

/// Encodes the block `b` again without its removed members, decoded on a thread of its own.
fn sz_reencode<W: Write + Seek>(
    sw: &mut sevenz_rust2::ArchiveWriter<W>,
    archive: &Path,
    ar: &sevenz_rust2::Archive,
    b: usize,
    plan: &Plan,
    ctx: &mut CompressCtx,
) -> Result<()> {
    let first = ar.stream_map.block_first_file_index[b];
    let span = ar.stream_map.file_block_index[first..]
        .iter()
        .take_while(|x| **x == Some(b))
        .count();
    let members = &ar.files[first..first + span];
    let keep: Vec<bool> = members
        .iter()
        .map(|e| e.has_stream && !(plan.removed)(&norm(&e.name)))
        .collect();
    let mut entries = Vec::new();
    for (e, _) in members.iter().zip(&keep).filter(|(_, k)| **k) {
        let mut entry = e.clone();
        if let Some(new) = (plan.renamed)(&norm(&e.name)) {
            entry.name = new;
        }
        entries.push(entry);
    }
    let pw = sz_password(plan.password);
    let stop = AtomicBool::new(false);
    let keep = &keep;
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::sync_channel::<Piece>(4);
        let (stop, pw) = (&stop, &pw);
        s.spawn(move || {
            let mut k = 0;
            let decoded = open_source(archive)
                .map_err(sevenz_rust2::Error::from)
                .and_then(|f| {
                    let mut src = Stoppable {
                        r: BufReader::with_capacity(CHUNK, f),
                        stop,
                    };
                    let decoder = sevenz_rust2::BlockDecoder::new(1, b, ar, pw, &mut src);
                    decoder.for_each_entries(&mut |e, r| {
                        // (the decoder hands over the block's members in their order, once each)
                        let i = k;
                        k += 1;
                        if members.get(i).is_none_or(|m| !std::ptr::eq(e, m)) {
                            return Err(sevenz_rust2::Error::Other("7z block out of order".into()));
                        }
                        if !keep[i] {
                            return Ok(true);
                        }
                        let mut left = e.size;
                        while left > 0 {
                            let mut buf = vec![0u8; left.min(CHUNK as u64) as usize];
                            let n = r.read(&mut buf)?;
                            if n == 0 {
                                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
                            }
                            buf.truncate(n);
                            left -= n as u64;
                            if tx.send(Piece::Data(buf)).is_err() {
                                return Ok(false);
                            }
                        }
                        Ok(tx.send(Piece::End).is_ok())
                    })
                });
            if let Err(e) = decoded {
                let _ = tx.send(Piece::Failed(e));
            }
        });
        let cell = RefCell::new(&mut *ctx);
        let readers = (0..entries.len())
            .map(|_| {
                sevenz_rust2::SourceReader::new(Piped {
                    rx: &rx,
                    ctx: &cell,
                    buf: Vec::new(),
                    at: 0,
                    end: false,
                })
            })
            .collect();
        let pushed = sw.push_archive_entries(entries, readers).map(|_| ());
        stop.store(true, Ordering::Relaxed);
        drop(rx);
        pushed
    })?;
    Ok(())
}

/// Copies the blocks not touched as they are, so that a rename writes only a new header.
fn rewrite_7z(archive: &Path, out: &File, plan: &Plan, ctx: &mut CompressCtx) -> Result<()> {
    // (an archive whose names are hidden opens only with the password)
    let (ar, header_encrypted) = match open_7z_archive(archive, None) {
        Ok(ar) => (ar, false),
        Err(ArchiveError::PasswordNeeded) => (open_7z_archive(archive, plan.password)?, true),
        Err(e) => return Err(e),
    };
    let encrypted = header_encrypted || sz_is_encrypted(&ar);
    let password = Secret::given(plan.password).filter(|_| encrypted);
    if encrypted && password.is_none() {
        return Err(ArchiveError::PasswordNeeded);
    }
    let removed = |e: &sevenz_rust2::ArchiveEntry| (plan.removed)(&norm(&e.name));

    let blocks = ar.blocks.len();
    let (mut files, mut gone) = (vec![0usize; blocks], vec![0usize; blocks]);
    let (mut crcs, mut kept) = (vec![true; blocks], vec![0u64; blocks]);
    for (e, b) in ar.files.iter().zip(&ar.stream_map.file_block_index) {
        let Some(b) = b.filter(|_| e.has_stream) else {
            continue;
        };
        files[b] += 1;
        crcs[b] &= e.has_crc;
        if removed(e) {
            gone[b] += 1;
        } else {
            kept[b] += e.size;
        }
    }
    // a block is copied when it loses nothing and each of its members has its CRC (a lone one
    // may have it on the block)
    let raw: Vec<bool> = (0..blocks)
        .map(|b| gone[b] == 0 && (crcs[b] || files[b] == 1 && ar.blocks[b].has_crc))
        .collect();
    let (firsts, sizes) = (
        ar.stream_map.block_first_pack_stream_index(),
        ar.pack_sizes(),
    );
    for b in (0..blocks).filter(|&b| files[b] > gone[b]) {
        ctx.total += if raw[b] {
            let end = firsts.get(b + 1).copied().unwrap_or(sizes.len());
            sizes.get(firsts[b]..end).map_or(0, |s| s.iter().sum())
        } else {
            kept[b]
        };
    }

    let mut sw = sevenz_rust2::ArchiveWriter::new(BufWriter::with_capacity(CHUNK, out))?;
    sw.set_content_methods(sz_content_methods(5, password, true, None));
    let mut src = Packed {
        r: BufReader::with_capacity(CHUNK, open_source(archive).at(archive)?),
        at: None,
    };
    let mut written = vec![false; blocks];
    for (e, b) in ar.files.iter().zip(&ar.stream_map.file_block_index) {
        if e.is_anti_item || removed(e) {
            continue;
        }
        go_on(ctx)?;
        let Some(b) = b.filter(|_| e.has_stream) else {
            let mut entry = e.clone();
            if let Some(new) = (plan.renamed)(&norm(&e.name)) {
                entry.name = new;
            }
            sw.push_archive_entry::<&[u8]>(entry, None)?;
            continue;
        };
        // (a block goes whole, at its first member kept)
        if std::mem::replace(&mut written[b], true) {
            continue;
        }
        ctx.current = e.name.clone();
        if raw[b] {
            let mut from = Copying {
                src: &mut src,
                ctx: &mut *ctx,
            };
            let name = |e: &sevenz_rust2::ArchiveEntry| {
                (plan.renamed)(&norm(&e.name)).unwrap_or_else(|| e.name.clone())
            };
            sw.push_raw_block(&ar, b, &mut from, name)?;
        } else {
            sz_reencode(&mut sw, archive, &ar, b, plan, ctx)?;
        }
    }
    sz_put_items(&mut sw, &plan.items, ctx)?;
    let finished = sw.finish();
    go_on(ctx)?;
    finished?.flush()?;
    Ok(())
}

fn rewrite_tar(
    kind: Kind,
    archive: &Path,
    out: &File,
    plan: &Plan,
    ctx: &mut CompressCtx,
) -> Result<()> {
    let old = source_len(archive).at(archive)?;
    ctx.total += old;
    let read = Arc::new(AtomicU64::new(0));
    let mut ar = tar::Archive::new(open_stream(kind, archive, read.clone())?);
    let w = BufWriter::with_capacity(CHUNK, out);
    match kind {
        Kind::Tar => tar_copy(w, &mut ar, &read, old, plan, ctx)?.flush()?,
        Kind::TarGz => {
            let enc = tar_copy(
                pardeflate::ParGz::new(w, 6)?,
                &mut ar,
                &read,
                old,
                plan,
                ctx,
            )?;
            enc.finish()?.flush()?;
        }
        Kind::TarZst => {
            let enc = tar_copy(zstd_encoder(w, 5)?, &mut ar, &read, old, plan, ctx)?;
            enc.finish()?.flush()?;
        }
        Kind::TarXz => {
            let options = lzma_rust2::XzOptions::with_preset(6);
            let enc = lzma_rust2::XzWriter::new(w, options)?;
            let enc = tar_copy(enc, &mut ar, &read, old, plan, ctx)?;
            enc.finish()?.flush()?;
        }
        Kind::TarBz2 => {
            let enc = bzip2::write::BzEncoder::new(w, bzip2::Compression::new(6));
            let enc = tar_copy(enc, &mut ar, &read, old, plan, ctx)?;
            enc.finish()?.flush()?;
        }
        _ => return Err(read_only()),
    }
    Ok(())
}

/// A member's data, given up once a cancel is asked.
struct Heeding<'a, R> {
    inner: R,
    cancelled: &'a dyn Fn() -> bool,
}

impl<R: Read> Read for Heeding<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if (self.cancelled)() {
            return Err(io::Error::other(ArchiveError::Cancelled));
        }
        self.inner.read(buf)
    }
}

/// Copies the old entries, but those removed, into a new tar, then what is added.
fn tar_copy<W: Write, R: Read>(
    w: W,
    ar: &mut tar::Archive<R>,
    read: &AtomicU64,
    old: u64,
    plan: &Plan,
    ctx: &mut CompressCtx,
) -> Result<W> {
    let mut tb = tar::Builder::new(w);
    let cancelled = ctx.cancelled;
    // (a hard link leads to an earlier entry, which holds what the link holds)
    let mut gone = HashSet::new();
    for e in ar.entries()? {
        go_on(ctx)?;
        let mut e = e?;
        let t = e.header().entry_type();
        // (the records that say more of the next entry: the builder writes them again)
        if t.is_pax_global_extensions()
            || t.is_pax_local_extensions()
            || t.is_gnu_longname()
            || t.is_gnu_longlink()
        {
            continue;
        }
        let stored = String::from_utf8_lossy(&e.path_bytes()).into_owned();
        let name = norm(&stored);
        if (plan.removed)(&name) {
            gone.insert(name);
            continue;
        }
        let new = match (plan.renamed)(&name) {
            Some(new) if stored.ends_with('/') => format!("{new}/"),
            Some(new) => new,
            None => stored,
        };
        let mut h = e.header().clone();
        if t.is_symlink() || t.is_hard_link() {
            let Some(mut target) = e.link_name()?.map(|l| l.into_owned()) else {
                return Err(ArchiveError::Damaged(Some(name)));
            };
            // (a symbolic link is relative to its folder, and goes with it)
            if t.is_hard_link() {
                let to = norm(&target.to_string_lossy());
                if gone.contains(&to) {
                    return Err(ArchiveError::Io(messages::hard_link_to(&name, &to)));
                }
                if let Some(moved) = (plan.renamed)(&to) {
                    target = PathBuf::from(moved);
                }
            }
            tb.append_link(&mut h, &new, target)?;
        } else {
            let data = Heeding {
                inner: &mut e,
                cancelled,
            };
            tar_add(&mut tb, &mut h, &new, None, data)?;
        }
        ctx.current = name;
        ctx.done = read.load(Ordering::Relaxed);
        ctx.emit(false);
    }
    ctx.done = old;
    for item in &plan.items {
        tar_put(&mut tb, item, ctx)?;
    }
    Ok(tb.into_inner()?)
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
