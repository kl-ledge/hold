//! The operations carried out on the disk by `hold-win`'s engine (taken from rustyfiles):
//! copy and move ([`fastcopy`]), the recycle bin ([`fastrecycle`]), restore ([`recycle`]),
//! rename and new items ([`fileops`]). What the engine reports is put in the state's words
//! here: its results become [`Done`], its errors French texts ([`words`]) or Windows' own
//! messages.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use hold_core::ops::dest::{self, Found};
use hold_core::ops::queue::Lanes;
use hold_core::ops::request::same_volume;
use hold_core::ops::{
    Done, Failure, Mode, OnConflict, Outcome, Progress, Resolve, Source, Step, Work,
};
use hold_core::path;
use hold_core::state::{Conflict, Facts, RoomChoice};
use hold_win::ops::engine_guard::{EngineStalled, NoShellEngine, PartlyDone};
use hold_win::ops::fastcopy::{self, NotVerified};
use hold_win::ops::fileops::{self, IntoOwnFolder, Kept, NoRoom, Tracker, Transfer};
use hold_win::ops::{fastrecycle, recycle};

use crate::ops::{OpCtl, OpSource, words};

/// The disk, through `hold-win`.
pub struct WinOps;

impl OpSource for WinOps {
    fn lanes(&self, paths: &[PathBuf]) -> Lanes {
        let mut lanes = Lanes::default();
        for p in paths {
            let p = existing(p);
            if hold_win::disk::is_network_path(&p) {
                lanes.network = true;
                continue;
            }
            let disk = hold_win::disk::disk_number(&p).unwrap_or_else(|| volume_lane(&p));
            if !lanes.disks.contains(&disk) {
                lanes.disks.push(disk);
            }
        }
        lanes
    }

    fn run(&self, work: &Work, ctl: &OpCtl) -> Outcome {
        let mut run = Run {
            ctl,
            out: Outcome::default(),
        };
        ctl.progress(Progress {
            planning: true,
            ..Progress::default()
        });
        match work {
            Work::Transfer {
                mode,
                sources,
                dest,
                on_conflict,
                answers,
            } => run.transfer(*mode, sources, dest, *on_conflict, answers),
            Work::Duplicate { sources, name } => run.duplicate(sources, name.as_deref()),
            Work::Recycle { sources } => run.recycle(sources),
            Work::Delete { sources } => run.delete(sources),
            Work::Rename { from, to } => run.rename(from, to),
            Work::NewFolder { path } => run.new_folder(path),
            Work::NewFile { path } => run.new_file(path),
            Work::Steps(steps) => run.steps(steps),
        }
        run.out.cancelled |= ctl.cancelled();
        run.out
    }

    fn bin_refused(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        paths
            .iter()
            .filter(|p| fastrecycle::bin_refuses_any(std::slice::from_ref(*p)))
            .cloned()
            .collect()
    }
}

/// `p`, or the nearest folder above it that exists (a destination not made yet).
fn existing(p: &Path) -> PathBuf {
    let mut cur = p.to_path_buf();
    while std::fs::symlink_metadata(&cur).is_err() {
        match path::parent(&cur) {
            Some(up) => cur = up,
            None => break,
        }
    }
    cur
}

/// A lane for a volume whose physical disk Windows does not say (a volume over several
/// disks, a RAM disk): its own, by drive letter, so that two operations there still wait
/// for each other.
fn volume_lane(p: &Path) -> u32 {
    let letter = p
        .to_string_lossy()
        .chars()
        .next()
        .map_or(0, |c| u32::from(c.to_ascii_uppercase()));
    10_000 + letter
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

fn name_of(p: &Path) -> String {
    path::file_name(p).unwrap_or_default().to_string()
}

/// Milliseconds since 1970, for a conflict's dates.
fn ms(t: Option<SystemTime>) -> i64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// `E:` for a path on E:, `\\serveur\partage` for a share.
fn drive_of(p: &Path) -> String {
    path::root(p).map_or_else(String::new, |r| {
        r.to_string_lossy().trim_end_matches('\\').to_string()
    })
}

/// The first free `name (n).ext` beside `name` in `folder` (`name` itself when free).
fn free_path(folder: &Path, name: &str, is_dir: bool) -> PathBuf {
    let (stem, ext) = split_name(name, is_dir);
    fileops::unique_name(folder, &stem, &ext)
}

/// `rapport.pdf` → (`rapport`, `.pdf`); a folder, or a name without a dot after its first
/// letter, keeps its whole name.
fn split_name(name: &str, is_dir: bool) -> (String, String) {
    match name.rfind('.') {
        Some(at) if !is_dir && at > 0 => (name[..at].to_string(), name[at..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

/// Windows' message for an error code (an `HRESULT` or a Win32 code).
fn code_text(code: i32) -> String {
    let text = words::os_text(&hold_win::open::system_message(code as u32));
    if !text.is_empty() {
        return text;
    }
    let text = words::os_text(&hold_win::open::system_message((code & 0xFFFF) as u32));
    if text.is_empty() {
        format!("erreur 0x{code:08X}")
    } else {
        text
    }
}

/// Windows' message for an engine error, without Rust's code.
fn error_text(e: &anyhow::Error) -> String {
    if let Some(io) = e.downcast_ref::<std::io::Error>()
        && let Some(code) = io.raw_os_error()
    {
        return code_text(code);
    }
    words::os_text(&e.to_string())
}

/// A folder made with those above it that were missing: the highest one made (`None` when
/// it existed).
fn make_dirs(folder: &Path) -> std::io::Result<Option<PathBuf>> {
    if folder.is_dir() {
        return Ok(None);
    }
    let mut highest = folder.to_path_buf();
    while let Some(up) = path::parent(&highest) {
        if up.is_dir() || up == highest {
            break;
        }
        highest = up;
    }
    std::fs::create_dir_all(folder)?;
    Ok(Some(highest))
}

/// Folder and the names under it, `a\b\c`, for the highest folder of `path` that is missing.
fn split_existing(p: &Path) -> (PathBuf, String) {
    let mut dir = path::parent(p).unwrap_or_else(|| p.to_path_buf());
    while !dir.is_dir() {
        match path::parent(&dir) {
            Some(up) if up != dir => dir = up,
            _ => break,
        }
    }
    let full = p.to_string_lossy();
    let base = dir.to_string_lossy();
    let rest = full
        .get(base.trim_end_matches('\\').len()..)
        .unwrap_or_default()
        .trim_start_matches('\\')
        .to_string();
    (dir, rest)
}

static STAGE: AtomicU64 = AtomicU64::new(0);

/// One operation being carried out, and what it did so far.
struct Run<'a> {
    ctl: &'a OpCtl,
    out: Outcome,
}

impl Run<'_> {
    fn fail(&mut self, name: impl Into<String>, message: impl Into<String>) {
        self.out.failed.push(Failure {
            name: name.into(),
            message: message.into(),
        });
    }

    /// A tracker for the engine: the operation's flags, its progress, and (for a copy) its
    /// questions, every file a « Replace » writes over kept in the recycle bin.
    fn tracker(&self, questions: Option<(OnConflict, &[(PathBuf, Resolve)])>) -> Arc<Tracker> {
        let mut t = Tracker::new(Box::new(|_, _, _| {}), self.ctl.cancel_flag());
        t.paused = self.ctl.pause_flag();
        let (bytes, ctl) = (t.bytes.clone(), self.ctl.clone());
        t.on_progress = Box::new(move |total, done, _| {
            let (b, tb) = bytes.get();
            ctl.progress(Progress {
                planning: false,
                bytes: b,
                total_bytes: tb,
                items: u64::from(done),
                total_items: u64::from(total),
            });
        });
        let Some((rule, answers)) = questions else {
            return Arc::new(t);
        };
        let (ctl, answers) = (self.ctl.clone(), answers.to_vec());
        t.ask = Some(Box::new(move |list| ask(&ctl, rule, &answers, list)));
        let ctl = self.ctl.clone();
        t.no_room = Some(Box::new(move |dest, need, free| {
            match ctl.room(need, free, &drive_of(dest)) {
                Some(RoomChoice::Retry) => NoRoom::Retry,
                Some(RoomChoice::Anyway) => NoRoom::Anyway,
                None => NoRoom::Cancel,
            }
        }));
        Arc::new(t.keeping_replaced_in_bin())
    }

    /// What the engine did and said: the files replaced (to the bin) first, then the copies
    /// or the items moved, so that the undo takes the copies away before it brings the old
    /// files back.
    fn collect(
        &mut self,
        t: &Tracker,
        mode: Mode,
        result: anyhow::Result<bool>,
        sources: &[Source],
    ) {
        self.take_binned(t);
        for (from, to) in lock(&t.results).iter().cloned() {
            self.out.done.push(match mode {
                Mode::Copy => Done::Copied { from, to },
                Mode::Move => Done::Moved { from, to },
            });
        }
        self.result(t, result, sources);
    }

    fn take_binned(&mut self, t: &Tracker) {
        for (from, bin) in lock(&t.binned).drain(..) {
            self.out.done.push(Done::Binned { from, bin });
        }
    }

    /// An engine's answer: its errors, and what the shell's engine could not do.
    fn result(&mut self, t: &Tracker, result: anyhow::Result<bool>, sources: &[Source]) {
        for (hr, item) in lock(&t.failures).iter() {
            let name = item.as_deref().map(name_of).unwrap_or_default();
            self.out.failed.push(Failure {
                name,
                message: code_text(hr.0),
            });
        }
        match result {
            Ok(true) => {}
            Ok(false) => {
                if !self.ctl.cancelled() && lock(&t.failures).is_empty() {
                    // the shell's engine left them: its window for the rights was declined
                    for s in sources {
                        self.fail(&s.name, words::ACCESS_DENIED);
                    }
                }
            }
            Err(e) => self.error(&e, sources),
        }
    }

    fn error(&mut self, e: &anyhow::Error, sources: &[Source]) {
        if e.downcast_ref::<IntoOwnFolder>().is_some() {
            self.out.fatal = Some(words::INTO_ITSELF.into());
        } else if e.downcast_ref::<NoShellEngine>().is_some() {
            for s in sources {
                self.fail(&s.name, words::NO_SHELL);
            }
        } else if let Some(p) = e.downcast_ref::<PartlyDone>() {
            let left = p.left.unwrap_or(sources.len());
            self.fail(words::left(left), words::NO_SHELL);
        } else if let Some(n) = e.downcast_ref::<NotVerified>() {
            for s in &n.sources {
                self.fail(name_of(s), words::NOT_VERIFIED);
            }
        } else if e.downcast_ref::<EngineStalled>().is_some() {
            self.out.fatal = Some(words::STALLED.into());
        } else {
            self.out.fatal = Some(error_text(e));
        }
    }

    fn transfer(
        &mut self,
        mode: Mode,
        sources: &[Source],
        dest: &Path,
        rule: OnConflict,
        answers: &[(PathBuf, Resolve)],
    ) {
        let found = match std::fs::metadata(dest) {
            Ok(m) if m.is_dir() => Found::Folder,
            Ok(_) => Found::File,
            Err(_) => Found::Nothing {
                parent: path::parent(dest).is_some_and(|p| p.is_dir()),
            },
        };
        let target = dest::target(dest, sources.len() == 1, found);
        if target.create {
            match make_dirs(&target.folder) {
                Ok(Some(made)) => self.out.done.push(Done::Created { path: made }),
                Ok(None) => {}
                Err(e) => {
                    self.out.fatal = Some(code_text(e.raw_os_error().unwrap_or(0)));
                    return;
                }
            }
        }
        let t = self.tracker(Some((rule, answers)));
        let kind = match mode {
            Mode::Copy => Transfer::Copy,
            Mode::Move => Transfer::Move,
        };
        match (&target.name, sources) {
            (Some(name), [one]) if !name.eq_ignore_ascii_case(&one.name) => {
                self.transfer_as(mode, one, &target.folder, name, &t);
            }
            _ => {
                let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
                let result = fastcopy::transfer(kind, &paths, &target.folder, t.clone());
                self.collect(&t, mode, result, sources);
            }
        }
    }

    /// One entry copied or moved into `folder` under another name: through a staging
    /// folder there (the engine keeps names), then renamed into place. A name taken asks
    /// first, as the engine asks its own conflicts.
    fn transfer_as(
        &mut self,
        mode: Mode,
        src: &Source,
        folder: &Path,
        name: &str,
        t: &Arc<Tracker>,
    ) {
        let mut to = path::join(folder, name);
        let mut replace = false;
        if exists(&to) {
            let there = std::fs::symlink_metadata(&to).ok();
            let here = std::fs::symlink_metadata(&src.path).ok();
            let conflict = fastcopy::Conflict {
                src: src.path.clone(),
                dst: to.clone(),
                src_dir: src.is_dir,
                dst_dir: there.as_ref().is_some_and(std::fs::Metadata::is_dir),
                src_size: here.as_ref().map_or(0, std::fs::Metadata::len),
                dst_size: there.as_ref().map_or(0, std::fs::Metadata::len),
                src_time: here.as_ref().and_then(|m| m.modified().ok()),
                dst_time: there.as_ref().and_then(|m| m.modified().ok()),
            };
            let mismatched = conflict.mismatched();
            let answer = t.ask.as_ref().and_then(|ask| ask(&[conflict]));
            let Some(answer) = answer.and_then(|a| a.into_iter().next()) else {
                self.out.cancelled = true;
                return;
            };
            match answer {
                fastcopy::Resolve::Skip => return,
                fastcopy::Resolve::Replace if !mismatched => replace = true,
                fastcopy::Resolve::As(other) => {
                    to = path::join(folder, &other);
                    if exists(&to) {
                        to = free_path(folder, &other, src.is_dir);
                    }
                }
                _ => to = free_path(folder, name, src.is_dir),
            }
        }
        let keep_old = |run: &mut Self, t: &Tracker| -> bool {
            if !replace {
                return true;
            }
            let kept = t.on_replaced.as_ref().map_or(Kept::No, |f| f(&to));
            run.take_binned(t);
            if kept == Kept::No
                && exists(&to)
                && let Err(e) = std::fs::remove_file(&to)
            {
                run.fail(&src.name, code_text(e.raw_os_error().unwrap_or(0)));
                return false;
            }
            true
        };
        if mode == Mode::Move && same_volume(&src.path, folder) {
            if !keep_old(self, t) {
                return;
            }
            match fileops::rename_no_replace(&src.path, &to) {
                Ok(()) => self.out.done.push(Done::Moved {
                    from: src.path.clone(),
                    to,
                }),
                Err(e) => self.fail(&src.name, code_text(e.raw_os_error().unwrap_or(0))),
            }
            return;
        }
        let stage = folder.join(format!(
            ".{name}.{}-{}.holdstage",
            std::process::id(),
            STAGE.fetch_add(1, Ordering::Relaxed)
        ));
        if let Err(e) = std::fs::create_dir(&stage) {
            self.out.fatal = Some(code_text(e.raw_os_error().unwrap_or(0)));
            return;
        }
        let kind = match mode {
            Mode::Copy => Transfer::Copy,
            Mode::Move => Transfer::Move,
        };
        let result = fastcopy::transfer(kind, std::slice::from_ref(&src.path), &stage, t.clone());
        let staged = path::join(&stage, &src.name);
        if exists(&staged) && !self.ctl.cancelled() && keep_old(self, t) {
            match fileops::rename_no_replace(&staged, &to) {
                Ok(()) => self.out.done.push(match mode {
                    Mode::Copy => Done::Copied {
                        from: src.path.clone(),
                        to,
                    },
                    Mode::Move => Done::Moved {
                        from: src.path.clone(),
                        to,
                    },
                }),
                Err(e) => self.fail(&src.name, code_text(e.raw_os_error().unwrap_or(0))),
            }
        }
        self.result(t, result, std::slice::from_ref(src));
        // (a copy cut short is only a copy: it goes; what a move left there is the item
        // itself, and stays)
        if std::fs::remove_dir(&stage).is_err() && mode == Mode::Copy {
            let _ = std::fs::remove_dir_all(&stage);
        }
    }

    fn duplicate(&mut self, sources: &[Source], name: Option<&str>) {
        let t = self.tracker(Some((OnConflict::Ask, &[])));
        if let (Some(name), [one]) = (name, sources) {
            let folder = path::parent(&one.path).unwrap_or_default();
            self.transfer_as(Mode::Copy, one, &folder, name, &t);
            return;
        }
        // each in its own folder, under its free name (`nom (2).ext`)
        let mut folders: Vec<(PathBuf, Vec<Source>)> = Vec::new();
        for s in sources {
            let folder = path::parent(&s.path).unwrap_or_default();
            match folders.iter_mut().find(|(f, _)| path::same(f, &folder)) {
                Some((_, v)) => v.push(s.clone()),
                None => folders.push((folder, vec![s.clone()])),
            }
        }
        for (folder, group) in folders {
            if self.ctl.cancelled() {
                break;
            }
            let paths: Vec<PathBuf> = group.iter().map(|s| s.path.clone()).collect();
            lock(&t.results).clear();
            lock(&t.failures).clear();
            let result = fastcopy::transfer(Transfer::Copy, &paths, &folder, t.clone());
            let mut sub = Run {
                ctl: self.ctl,
                out: Outcome::default(),
            };
            sub.collect(&t, Mode::Copy, result, &group);
            self.merge(sub.out);
        }
    }

    fn merge(&mut self, other: Outcome) {
        self.out.done.extend(other.done);
        self.out.failed.extend(other.failed);
        self.out.fatal = self.out.fatal.take().or(other.fatal);
        self.out.changed += other.changed;
    }

    fn recycle(&mut self, sources: &[Source]) {
        let t = self.tracker(None);
        let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        let result = fileops::delete_tracked(&paths, false, t.clone());
        for (from, bin) in lock(&t.results).iter().cloned() {
            self.out.done.push(Done::Binned { from, bin });
        }
        self.result(&t, result, sources);
    }

    fn delete(&mut self, sources: &[Source]) {
        let t = self.tracker(None);
        let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        let result = fileops::delete_tracked(&paths, true, t.clone());
        self.result(&t, result, sources);
    }

    fn rename(&mut self, from: &Path, to: &Path) {
        match fileops::rename(from, &name_of(to)) {
            Ok(true) => self.out.done.push(Done::Renamed {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
            }),
            Ok(false) => self.fail(name_of(from), words::ACCESS_DENIED),
            Err(e) => self.fail(name_of(from), error_text(&e)),
        }
    }

    fn new_folder(&mut self, at: &Path) {
        let (dir, names) = split_existing(at);
        match fileops::new_folder(&dir, &names) {
            Ok(made) => self.out.done.push(Done::Created { path: made.made }),
            Err(e) => self.fail(name_of(at), error_text(&e)),
        }
    }

    fn new_file(&mut self, at: &Path) {
        let dir = path::parent(at).unwrap_or_default();
        match fileops::new_text_file(&dir, &name_of(at)) {
            Ok(p) => self.out.done.push(Done::Created { path: p }),
            Err(e) => self.fail(name_of(at), error_text(&e)),
        }
    }

    /// An undo: each step on what is there now; an item changed since (gone, its place
    /// taken) is skipped and counted. Nothing is deleted for good: what the recycle bin
    /// does not take is left.
    fn steps(&mut self, steps: &[Step]) {
        let total = steps.len() as u64;
        for (i, step) in steps.iter().enumerate() {
            if self.ctl.cancelled() {
                break;
            }
            self.ctl.progress(Progress {
                items: i as u64,
                total_items: total,
                ..Progress::default()
            });
            match step {
                Step::Recycle(p) => self.undo_recycle(p),
                Step::Restore { bin, to } => {
                    let back = recycle::restore_moved(&[(to.clone(), bin.clone())], &|| {
                        self.ctl.cancelled()
                    });
                    if back.done == 1 {
                        self.out.done.push(Done::Restored {
                            bin: bin.clone(),
                            to: to.clone(),
                        });
                    } else {
                        self.out.changed += 1;
                    }
                }
                Step::Move { from, to } => self.undo_move(from, to),
                Step::Rename { from, to } => {
                    let case_only = path::same(from, to);
                    if !exists(from) || (exists(to) && !case_only) {
                        self.out.changed += 1;
                    } else {
                        self.rename(from, to);
                    }
                }
            }
        }
    }

    fn undo_recycle(&mut self, p: &Path) {
        if !exists(p) {
            self.out.changed += 1;
            return;
        }
        if fastrecycle::bin_refuses_any(&[p.to_path_buf()]) {
            self.fail(name_of(p), words::BIN_REFUSES);
            return;
        }
        let source = Source {
            path: p.to_path_buf(),
            name: name_of(p),
            is_dir: p.is_dir(),
        };
        self.recycle(&[source]);
    }

    fn undo_move(&mut self, from: &Path, to: &Path) {
        if !exists(from) || exists(to) {
            self.out.changed += 1;
            return;
        }
        let Some(folder) = path::parent(to) else {
            self.out.changed += 1;
            return;
        };
        if same_volume(from, to) {
            let _ = std::fs::create_dir_all(&folder);
            match fileops::rename_no_replace(from, to) {
                Ok(()) => self.out.done.push(Done::Moved {
                    from: from.to_path_buf(),
                    to: to.to_path_buf(),
                }),
                Err(e) => self.fail(name_of(from), code_text(e.raw_os_error().unwrap_or(0))),
            }
            return;
        }
        let source = Source {
            path: from.to_path_buf(),
            name: name_of(from),
            is_dir: from.is_dir(),
        };
        let t = self.tracker(Some((OnConflict::KeepBoth, &[])));
        let _ = make_dirs(&folder);
        let name = name_of(to);
        if name.eq_ignore_ascii_case(&source.name) {
            let result =
                fastcopy::transfer(Transfer::Move, &[from.to_path_buf()], &folder, t.clone());
            self.take_binned(&t);
            if !exists(from) && exists(to) {
                self.out.done.push(Done::Moved {
                    from: from.to_path_buf(),
                    to: to.to_path_buf(),
                });
            }
            self.result(&t, result, std::slice::from_ref(&source));
        } else {
            self.transfer_as(Mode::Move, &source, &folder, &name, &t);
        }
    }
}

/// The engine's conflicts answered: those given before (a redo's), those the rule « Si un
/// fichier existe » settles, then the rest asked of the view; `None` cancels the copy.
fn ask(
    ctl: &OpCtl,
    rule: OnConflict,
    given: &[(PathBuf, Resolve)],
    list: &[fastcopy::Conflict],
) -> Option<Vec<fastcopy::Resolve>> {
    let preset = |c: &fastcopy::Conflict| -> Option<Resolve> {
        if let Some((_, r)) = given.iter().find(|(p, _)| path::same(p, &c.dst)) {
            return Some(r.clone());
        }
        match rule {
            OnConflict::Ask => None,
            OnConflict::Replace if c.mismatched() => Some(Resolve::KeepBoth),
            OnConflict::Replace => Some(Resolve::Replace),
            OnConflict::Skip => Some(Resolve::Skip),
            OnConflict::KeepBoth => Some(Resolve::KeepBoth),
        }
    };
    let mut answers: Vec<Option<Resolve>> = list.iter().map(preset).collect();
    let open: Vec<Conflict> = list
        .iter()
        .zip(&answers)
        .filter(|(_, a)| a.is_none())
        .map(|(c, _)| conflict_of(c))
        .collect();
    if !open.is_empty() {
        let given = ctl.ask(open)?;
        for (c, a) in list.iter().zip(answers.iter_mut()) {
            if a.is_none() {
                *a = given
                    .iter()
                    .find(|(p, _)| path::same(p, &c.dst))
                    .map(|(_, r)| r.clone());
            }
        }
    }
    Some(
        answers
            .into_iter()
            .map(|a| match a.unwrap_or(Resolve::Skip) {
                Resolve::Replace => fastcopy::Resolve::Replace,
                Resolve::Skip => fastcopy::Resolve::Skip,
                Resolve::KeepBoth => fastcopy::Resolve::KeepBoth,
                Resolve::As(name) => fastcopy::Resolve::As(name),
            })
            .collect(),
    )
}

/// The engine's conflict, as the state shows it.
fn conflict_of(c: &fastcopy::Conflict) -> Conflict {
    let folder = path::parent(&c.dst).unwrap_or_default();
    let name = name_of(&c.dst);
    let free = free_path(&folder, &name, c.dst_dir);
    Conflict {
        free_name: name_of(&free),
        name,
        folder,
        new: Facts {
            size: c.src_size,
            modified_ms: ms(c.src_time),
        },
        existing: Facts {
            size: c.dst_size,
            modified_ms: ms(c.dst_time),
        },
        mismatched: c.mismatched(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_split_at_their_last_dot() {
        assert_eq!(
            split_name("rapport.pdf", false),
            ("rapport".into(), ".pdf".into())
        );
        assert_eq!(
            split_name(".gitignore", false),
            (".gitignore".into(), String::new())
        );
        assert_eq!(split_name("v1.2", true), ("v1.2".into(), String::new()));
    }

    #[test]
    fn a_new_folder_s_missing_part_is_split_from_what_exists() {
        let root = std::env::temp_dir();
        let at = root.join("hold-missing-a").join("b").join("c");
        let (dir, rest) = split_existing(&at);
        assert!(path::same(&dir, &root), "{}", dir.display());
        assert_eq!(rest, r"hold-missing-a\b\c");
    }

    #[test]
    fn the_drive_of_a_path() {
        assert_eq!(drive_of(Path::new(r"E:\Sauvegarde")), "E:");
        assert_eq!(
            drive_of(Path::new(r"\\serveur\partage\x")),
            r"\\serveur\partage"
        );
    }
}
