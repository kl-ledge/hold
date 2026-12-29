//! Whole archives: a new one ([`Run::compress`]), several extracted one after the other
//! ([`Run::unpack`]) by the way F5 extracts what it is given (`extract`), or tested
//! ([`Run::check`]). What goes wrong with one archive never stops the others, and names it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hold_archive::{ArchiveError, CompressOptions, Format, LINKS_NAMED, Table, Watcher};
use hold_core::messages::{ARCHIVE_LOCKED, WRONG_PASSWORD};
use hold_core::ops::{
    ArchiveEdit, Done, Failure, OnConflict, Outcome, PackFormat, Progress, Source, Stamp,
};
use hold_core::path;
use hold_core::settings::PackLevel;
use hold_win::wide::verbatim;

use super::extract::{PAUSED_TICK, Stop, needs_password};
use super::ops::{Given, Run, folder_there, free_path, name_of, stamp_of};
use crate::ops::OpCtl;

/// How hard a new archive is compressed, from 0 to 9 (`archives.level`): « Normale » is what
/// 7-Zip and Explorer do by default.
fn level_of(level: PackLevel) -> u32 {
    match level {
        PackLevel::Fast => 1,
        PackLevel::Normal => 5,
        PackLevel::Strong => 9,
    }
}

/// Blocks while the operation is paused; then, whether it is cancelled.
fn stopped(ctl: &OpCtl) -> bool {
    while ctl.paused() && !ctl.cancelled() {
        std::thread::sleep(PAUSED_TICK);
    }
    ctl.cancelled()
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
    pub(super) fn compress(
        &mut self,
        sources: &[Source],
        dest: &Path,
        format: PackFormat,
        level: PackLevel,
    ) {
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
        let made = hold_archive::compress_with(
            &paths,
            dest,
            format,
            level_of(level),
            &options,
            &mut tell,
            &stop,
        );
        let failed = match made {
            Ok(stats) => {
                self.left_out(stats.skipped_links, stats.links_named);
                self.out.done.push(archive_made(stats.path, &stats.folders));
                stats.failed
            }
            Err(ArchiveError::Cancelled) => {
                self.out.cancelled = true;
                return;
            }
            Err(ArchiveError::NothingPacked(failed)) => failed,
            Err(e) => {
                self.out.fatal = Some(e.to_string());
                return;
            }
        };
        for f in failed {
            self.fail(f.name.replace('/', "\\"), f.message);
        }
    }

    /// Changes `archive` (lot 8): written again beside it in a hidden file of Hold's, read back,
    /// and put in its place at once. Before that, the journal names the archive's folder and this
    /// process: what a hard end leaves there is removed at the next start, and only that
    /// (decision 190). The archive's own password, as for extracting.
    pub(super) fn edit_archive(&mut self, archive: &Path, edit: &ArchiveEdit) {
        let ctl = self.ctl;
        let mut tell = |p: hold_archive::Progress| {
            ctl.progress(Progress {
                bytes: p.done_bytes,
                total_bytes: p.total_bytes,
                ..Progress::default()
            });
        };
        let stop = || stopped(ctl);
        let password = self.password(archive);
        let pw = password.as_ref();
        let noted = crate::edits::note(archive);
        let done = match edit {
            ArchiveEdit::Add { sources, inner } => {
                let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
                hold_archive::add(archive, &paths, inner, pw, &mut tell, &stop)
            }
            ArchiveEdit::NewFolder { inner, name } => {
                hold_archive::create_dir(archive, inner, name, pw, &mut tell, &stop)
            }
            ArchiveEdit::Rename { from, name } => {
                hold_archive::rename(archive, from, name, pw, &mut tell, &stop)
            }
            ArchiveEdit::Delete { members } => {
                hold_archive::delete(archive, members, pw, &mut tell, &stop)
            }
        };
        crate::edits::done(noted);
        let failed = match done {
            Ok(stats) => {
                self.left_out(stats.skipped_links, stats.links_named);
                stats.failed
            }
            Err(ArchiveError::NothingPacked(failed)) => failed,
            Err(e) => {
                if matches!(e, ArchiveError::PasswordWrong) {
                    self.forget_password(archive);
                }
                self.stopped(archive, Stop::from(e), false);
                return;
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
                let known = self.password(archive).is_some();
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
    pub(super) fn unpack(&mut self, archives: &[PathBuf], dest: &Path, how: (OnConflict, &Given)) {
        let Some(opened) = self.open_all(archives) else {
            return;
        };
        let parts = |a: &PathBuf| hold_archive::volume_set(a);
        let kept: Vec<PathBuf> = archives.iter().flat_map(parts).collect();
        let mut used = Vec::new();
        // (looked at by a redo only)
        let mut wrote = HashMap::new();
        self.each(&opened, archives.len() > 1, |sub, archive, table| {
            // (gone since the last archive)
            if sub.ctl.quiet()
                && let Err(gone) = folder_there(dest)
            {
                sub.out.fatal = Some(gone);
                return;
            }
            let into = match table.single_root() {
                Some(_) => dest.to_path_buf(),
                None => {
                    let folder = own_folder(dest, archive, &used);
                    used.push(folder.clone());
                    folder
                }
            };
            sub.kept = kept.clone();
            sub.wrote = std::mem::take(&mut wrote);
            sub.extract_all(archive, table, &into, how);
            if !how.1.is_empty() || how.0 == OnConflict::ReplaceSame {
                wrote = std::mem::take(&mut sub.wrote);
                wrote.extend(written(&sub.out));
            }
        });
    }

    /// Reads all of each of `archives`, writing nothing.
    pub(super) fn check(&mut self, archives: &[PathBuf]) {
        let Some(opened) = self.open_all(archives) else {
            return;
        };
        self.each(&opened, archives.len() > 1, |sub, archive, table| {
            let password = sub.password(archive);
            let tell = sub.tell(table.weight(""));
            let testing = Testing {
                ctl: sub.ctl,
                tell: &tell,
            };
            match hold_archive::check_table(archive, table, password.as_ref(), &testing) {
                Ok(checked) => {
                    sub.out.files = checked.files;
                    sub.out.unverified = !checked.verified;
                    sub.out.open_ended = !checked.complete;
                    sub.out.unread = checked.unread;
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
            self.forget_password(archive);
            fatal = Some(match self.ctl.quiet() {
                true => ARCHIVE_LOCKED.to_string(),
                false => WRONG_PASSWORD.to_string(),
            });
        }
        let name = name_of(archive);
        match fatal {
            Some(message) if several => self.out.failed.push(Failure {
                name,
                message,
                check: None,
            }),
            Some(message) => self.out.fatal = Some(message),
            None => {
                // (what is said of the archive itself has its name already)
                let named = |f: Failure| match several && f.name != name {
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
        let named = out.links_named.into_iter().map(|link| match several {
            true => format!("{}\\{link}", name_of(archive)),
            false => link,
        });
        self.out.links_named.extend(named);
        self.out.links_named.truncate(LINKS_NAMED);
        self.out.skipped += out.skipped;
        self.out.files += out.files;
        self.out.unverified |= out.unverified;
        self.out.open_ended |= out.open_ended;
        self.out.unread += out.unread;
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

/// The files and folders an extraction made, by [`path::key`], as it left them.
fn written(out: &Outcome) -> impl Iterator<Item = (String, Stamp)> {
    let made = out.done.iter().flat_map(|d| match d {
        Done::Unpacked { path, made } => (made.iter())
            .map(|(rel, stamp)| (path.join(rel), *stamp))
            .collect(),
        _ => Vec::new(),
    });
    let alone = out.seen.iter().cloned();
    made.chain(alone).map(|(p, stamp)| (path::key(&p), stamp))
}

#[cfg(test)]
mod tests;
