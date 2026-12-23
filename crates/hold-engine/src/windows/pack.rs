//! Whole archives: a new one ([`Run::compress`]), several extracted one after the other
//! ([`Run::unpack`]) by the way F5 extracts what it is given (`extract`), or tested
//! ([`Run::check`]). What goes wrong with one archive never stops the others, and names it.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hold_archive::{ArchiveError, CompressOptions, Format, Table, Watcher};
use hold_core::messages::WRONG_PASSWORD;
use hold_core::ops::{Done, Failure, OnConflict, Outcome, PackFormat, Progress, Resolve, Source};
use hold_core::path;
use hold_win::wide::verbatim;

use super::extract::{PAUSED_TICK, Stop, io_text, needs_password};
use super::ops::{Run, free_path, name_of, stamp_of};
use crate::ops::OpCtl;

/// How hard a new archive is compressed, from 0 to 9: what 7-Zip and Explorer do by default.
const LEVEL: u32 = 5;

/// Blocks while the operation is paused; then, whether it is cancelled.
fn stopped(ctl: &OpCtl) -> bool {
    while ctl.paused() && !ctl.cancelled() {
        std::thread::sleep(PAUSED_TICK);
    }
    ctl.cancelled()
}

/// Makes the folder `at` and those missing above it; gives those it made, the highest first. On an
/// error none of them stays.
fn make_folders(at: &Path) -> io::Result<Vec<PathBuf>> {
    let mut missing = Vec::new();
    let mut up = at.to_path_buf();
    while !verbatim(&up).is_dir() {
        missing.push(up.clone());
        match path::parent(&up) {
            Some(above) => up = above,
            None => break,
        }
    }
    let mut made = Vec::new();
    for dir in missing.into_iter().rev() {
        match fs::create_dir(verbatim(&dir)) {
            Ok(()) => made.push(dir),
            // (another program's, meanwhile)
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && verbatim(&dir).is_dir() => {}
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
        let _ = fs::remove_dir(verbatim(dir));
    }
}

/// The folder of `dest` for an archive that has several items at its root: of its own name, gone
/// into when it is there. Never through a link or a file of that name, nor the folder of another
/// archive of the same operation (`used`): the next free name then.
fn own_folder(dest: &Path, archive: &Path, used: &[PathBuf]) -> PathBuf {
    let name = hold_archive::folder_name(archive);
    let at = path::join(dest, &name);
    let ours = used.iter().any(|u| path::same(u, &at));
    match fs::symlink_metadata(verbatim(&at)) {
        Err(_) => at,
        Ok(meta) if meta.is_dir() && !ours => at,
        Ok(_) => free_path(dest, &name, true),
    }
}

/// Follows a test: nothing is replaced, nothing written.
struct Testing<'a> {
    ctl: &'a OpCtl,
    tell: &'a (dyn Fn(u64, u64) + Sync),
}

impl Watcher for Testing<'_> {
    fn check(&self) -> hold_archive::Result<()> {
        match stopped(self.ctl) {
            true => Err(ArchiveError::Cancelled),
            false => Ok(()),
        }
    }

    fn progress(&self, done: u64, total: u64) {
        (self.tell)(done, total);
    }

    fn replacing(&self, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn wrote(&self, _: &Path, _: &Path) {}
}

impl Run<'_> {
    /// A new archive of `sources` at `dest`, or beside what has that name.
    pub(super) fn compress(&mut self, sources: &[Source], dest: &Path, format: PackFormat) {
        let folder = path::parent(dest).unwrap_or_default();
        let folders = match make_folders(&folder) {
            Ok(folders) => folders,
            Err(e) => {
                self.out.fatal = Some(io_text(&e));
                return;
            }
        };
        let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        let format = match format {
            PackFormat::Zip => Format::Zip,
            PackFormat::SevenZ => Format::SevenZ,
            PackFormat::TarGz => Format::TarGz,
            PackFormat::TarZst => Format::TarZst,
        };
        let ctl = self.ctl;
        let mut tell = |p: hold_archive::Progress| {
            ctl.progress(Progress {
                bytes: p.done_bytes,
                total_bytes: p.total_bytes,
                ..Progress::default()
            });
        };
        let options = CompressOptions::default();
        let stop = || stopped(ctl);
        let made =
            hold_archive::compress_with(&paths, dest, format, LEVEL, &options, &mut tell, &stop);
        let failed = match made {
            Ok(stats) => {
                self.out.links = stats.skipped_links;
                self.out.done.push(archive_made(stats.path, &folders));
                stats.failed
            }
            Err(e) => {
                remove_folders(&folders);
                match e {
                    ArchiveError::Cancelled => {
                        self.out.cancelled = true;
                        return;
                    }
                    ArchiveError::NothingPacked(failed) => failed,
                    e => {
                        self.out.fatal = Some(e.to_string());
                        return;
                    }
                }
            }
        };
        for f in failed {
            self.fail(f.name.replace('/', "\\"), f.message);
        }
    }

    /// The tables of `archives`, read before anything is done; those that cannot be read are noted,
    /// and the others go on. `None`: nothing goes on, and why is noted.
    fn open_all(&mut self, archives: &[PathBuf]) -> Option<Vec<(PathBuf, Arc<Table>)>> {
        let ctl = self.ctl;
        let tables = &self.on.tables;
        let mut opened = Vec::new();
        for archive in archives {
            let read = tables.table(archive, &|| ctl.cancelled());
            let read = read.map_err(Stop::from).and_then(|table| {
                let known = tables.passwords().get(archive).is_some();
                match !known && needs_password(&table, &[], "") {
                    true => Err(Stop::Locked(false)),
                    false => Ok(table),
                }
            });
            match read {
                Ok(table) => opened.push((archive.clone(), table)),
                Err(stop) => {
                    let mut sub = Run::new(self.on, ctl);
                    sub.stopped(archive, stop, false);
                    if !self.absorb(sub.out, archive, archives.len() > 1, true) {
                        return None;
                    }
                }
            }
        }
        Some(opened)
    }

    /// Extracts all of each of `archives` to `dest`.
    pub(super) fn unpack(
        &mut self,
        archives: &[PathBuf],
        dest: &Path,
        how: (OnConflict, &[(PathBuf, Resolve)]),
    ) {
        let Some(opened) = self.open_all(archives) else {
            return;
        };
        let parts = |a: &PathBuf| hold_archive::volume_set(a);
        let kept: Vec<PathBuf> = archives.iter().flat_map(parts).collect();
        let mut used = Vec::new();
        self.each(&opened, archives.len() > 1, |sub, archive, table| {
            let into = match table.single_root() {
                Some(_) => dest.to_path_buf(),
                None => {
                    let folder = own_folder(dest, archive, &used);
                    used.push(folder.clone());
                    folder
                }
            };
            sub.kept = kept.clone();
            sub.extract_all(archive, table, &into, how);
        });
    }

    /// Reads all of each of `archives`, writing nothing.
    pub(super) fn check(&mut self, archives: &[PathBuf]) {
        let Some(opened) = self.open_all(archives) else {
            return;
        };
        self.each(&opened, archives.len() > 1, |sub, archive, table| {
            let password = sub.on.tables.passwords().get(archive);
            let tell = sub.tell(table.weight(""));
            let testing = Testing {
                ctl: sub.ctl,
                tell: &tell,
            };
            match hold_archive::check_table(archive, table, password.as_ref(), &testing) {
                Ok(checked) => {
                    sub.out.files = checked.files;
                    sub.out.unverified = !checked.verified;
                    for f in checked.damaged {
                        sub.fail(f.name.replace('/', "\\"), f.message);
                    }
                }
                Err(e) => sub.stopped(archive, e.into(), false),
            }
        });
    }

    /// Does `one` of each archive, with its place in the whole; stops when all is to stop.
    fn each(
        &mut self,
        opened: &[(PathBuf, Arc<Table>)],
        several: bool,
        mut one: impl FnMut(&mut Run, &Path, &Table),
    ) {
        let total = opened.iter().map(|(_, t)| t.weight("")).sum();
        let mut before = 0;
        for (i, (archive, table)) in opened.iter().enumerate() {
            if self.ctl.cancelled() {
                self.out.cancelled = true;
                return;
            }
            let mut sub = Run::new(self.on, self.ctl);
            sub.span = (before, total);
            one(&mut sub, archive, table);
            if !self.absorb(sub.out, archive, several, i == 0) {
                return;
            }
            before += table.weight("");
        }
    }

    /// Adds what was done of `archive`, one of `several` or alone; false when nothing is to follow.
    /// `first`: nothing was done of another one before, so that a password can still be asked for
    /// and all begun again.
    fn absorb(&mut self, out: Outcome, archive: &Path, several: bool, first: bool) -> bool {
        if out.cancelled {
            self.out.cancelled = true;
        }
        if out.locked.is_some() && first {
            self.out = Outcome {
                locked: out.locked,
                archive: Some(archive.to_path_buf()),
                ..Outcome::default()
            };
            return false;
        }
        let mut fatal = out.fatal;
        if out.locked.is_some() {
            // (it is asked for the next time)
            self.on.tables.passwords().forget(archive);
            fatal = Some(WRONG_PASSWORD.to_string());
        }
        let name = name_of(archive);
        match fatal {
            Some(message) if several => self.out.failed.push(Failure { name, message }),
            Some(message) => self.out.fatal = Some(message),
            None => {
                let named = |f: Failure| match several {
                    true => Failure {
                        name: format!("{name}\\{}", f.name),
                        ..f
                    },
                    false => f,
                };
                self.out.failed.extend(out.failed.into_iter().map(named));
            }
        }
        self.out.links += out.links;
        self.out.files += out.files;
        self.out.unverified |= out.unverified;
        self.add_done(out.done);
        self.out.seen.extend(out.seen);
        !self.out.cancelled
    }

    /// Adds `done`, of a later archive. A file of an earlier one that it replaced (by way of the bin,
    /// where that takes it) is no longer something to undo: neither to take away nor to bring back.
    fn add_done(&mut self, done: Vec<Done>) {
        let key = |p: &Path| p.to_string_lossy().to_lowercase();
        let mut again: HashSet<String> = done
            .iter()
            .filter_map(|d| match d {
                Done::Binned { from: at, .. } | Done::Created { path: at } => Some(key(at)),
                _ => None,
            })
            .collect();
        if !again.is_empty() {
            let made = self.out.done.iter().filter_map(|d| match d {
                Done::Created { path } => Some(key(path)),
                _ => None,
            });
            let made: HashSet<String> = made.collect();
            again.retain(|p| made.contains(p));
        }
        if !again.is_empty() {
            let gone = |d: &Done| matches!(d, Done::Created { path } if again.contains(&key(path)));
            self.out.done.retain(|d| !gone(d));
            self.out.seen.retain(|(p, _)| !again.contains(&key(p)));
        }
        let ours = |d: &Done| matches!(d, Done::Binned { from, .. } if again.contains(&key(from)));
        self.out.done.extend(done.into_iter().filter(|d| !ours(d)));
    }
}

/// The new archive `at`, for the undo; `folders`: those made for it, the highest first, which go
/// with it unless something else is in them.
fn archive_made(at: PathBuf, folders: &[PathBuf]) -> Done {
    let Some(top) = folders.first() else {
        return Done::Created { path: at };
    };
    let inside = folders[1..].iter().chain([&at]);
    let made = inside.filter_map(|p| {
        let rel = p.strip_prefix(top).ok()?.to_path_buf();
        Some((rel, stamp_of(&verbatim(p))?))
    });
    Done::Unpacked {
        path: top.clone(),
        made: made.collect(),
    }
}

#[cfg(test)]
mod tests;
