// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/duplicates.rs at 00303a5, adapted for Hold.

//! Les doublons (lot 8, PR 20), the part that reads the disk: steps 2 and 3 of
//! [`hold_core::duplicates`] over the size groups of the measured tree (decision 77: the
//! folder is not walked again). Each candidate is looked at without being opened first: a
//! OneDrive file online only (or any placeholder, any link) is never opened, so that the search
//! never downloads it. Then the hash of its first 64 Ko and who it is on its volume (two names
//! of one file are one file), then, for those whose starts agree, the hash of the whole file
//! (BLAKE3, decision 31).
//!
//! A file that cannot be read (in use, access denied) or that changed since the measure is
//! skipped and counted, never an error for the whole search. It runs on one thread of its own,
//! lowered, never on the window's thread nor under the state's lock (decision 181).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Instant;

use hold_core::duplicates::{
    Candidate, Dup, DupNews, DupOutcome, Group, HEAD, is_protected, merge_links, order,
    size_groups, split_by,
};
use hold_core::state::DuplicatesJob;

use crate::disk_usage::Measurer;
use crate::finder::{PROGRESS_EVERY, is_online_only};

/// What one read asks at most.
const BUF: usize = 1 << 20;

/// `FILE_ATTRIBUTE_DIRECTORY`, `FILE_ATTRIBUTE_REPARSE_POINT`: never read as a copy.
const NOT_A_FILE: u32 = 0x10 | 0x400;

/// Who a file is on its volume: the volume's serial number and the file's number. Two names
/// with the same are one file (hard links).
pub type FileKey = (u64, u64);

/// What a file says of itself without being opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFacts {
    /// Its size.
    pub size: u64,
    /// Its last write time, in Unix milliseconds.
    pub modified_ms: i64,
    /// Its Windows attributes: an online-only file, a link are told by them.
    pub attrs: u32,
}

/// Where the doublons read the files: `hold-win` in the app, a fake in the tests.
pub trait DupSource: Send + Sync + 'static {
    /// Its size, date and attributes, without opening it (nothing is downloaded); `None` when
    /// it is gone or cannot be asked.
    fn facts(&self, file: &Path) -> Option<FileFacts>;
    /// Opens it for reading, shared so that nobody is stopped, with who it is on its volume.
    /// Never called for a file [`is_online_only`].
    fn open(&self, file: &Path) -> Option<(FileKey, Box<dyn Read + Send>)>;
    /// The folders of Windows and of the programs, as Windows says where they are (known
    /// folders `Windows`, `ProgramFiles`, `ProgramFilesX86`, decision 178). None by default.
    fn protected_roots(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Lowers the calling thread's priority, once. Nothing by default.
    fn lower_thread(&self) {}
}

/// Where the news go: the state, in the app. Called on the search's thread.
pub trait DupSink: Send + Sync {
    /// News of the search `token`: progress, then one [`DupNews::Done`], always.
    fn news(&self, token: u64, news: DupNews);
}

/// Bytes read and to read, told at most ten times a second.
struct Reading<'a> {
    done: u64,
    total: u64,
    told: Instant,
    tell: &'a mut dyn FnMut(u64, u64),
}

impl Reading<'_> {
    fn add(&mut self, n: u64) {
        self.done += n;
        if self.told.elapsed() >= PROGRESS_EVERY {
            self.told = Instant::now();
            (self.tell)(self.done, self.total);
        }
    }
}

/// A file after its first read.
struct Read1 {
    path: PathBuf,
    size: u64,
    modified_ms: i64,
    protected: bool,
    id: FileKey,
    head: [u8; 32],
}

/// Hashes `limit` bytes of `r`. `None`: stopped, a read failed, or the file ended early (it
/// changed).
fn hash(
    r: &mut dyn Read,
    limit: u64,
    cancelled: &dyn Fn() -> bool,
    reading: &mut Reading,
) -> Option<[u8; 32]> {
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; BUF.min(limit as usize).max(1)];
    let mut left = limit;
    while left > 0 {
        if cancelled() {
            return None;
        }
        let want = buf.len().min(left as usize);
        let n = r.read(&mut buf[..want]).ok()?;
        if n == 0 {
            return None;
        }
        h.update(&buf[..n]);
        left -= n as u64;
        reading.add(n as u64);
    }
    Some(*h.finalize().as_bytes())
}

/// Why a candidate was not read.
enum Unread {
    /// Online only: never read, by rule, and not counted as unreadable.
    Online,
    /// Gone, changed, refused, stopped.
    Skipped,
}

/// Whether a file may be opened: a file, with its content on the disk.
fn readable(f: &FileFacts) -> Result<(), Unread> {
    if is_online_only(f.attrs) {
        return Err(Unread::Online);
    }
    if f.attrs & NOT_A_FILE != 0 {
        return Err(Unread::Skipped);
    }
    Ok(())
}

fn read_start(
    source: &dyn DupSource,
    c: &Candidate,
    roots: &[PathBuf],
    cancelled: &dyn Fn() -> bool,
    reading: &mut Reading,
) -> Result<Read1, Unread> {
    let facts = source.facts(&c.path).ok_or(Unread::Skipped)?;
    readable(&facts)?;
    if facts.size != c.size {
        return Err(Unread::Skipped);
    }
    let (id, mut r) = source.open(&c.path).ok_or(Unread::Skipped)?;
    let head = hash(&mut *r, facts.size.min(HEAD), cancelled, reading).ok_or(Unread::Skipped)?;
    Ok(Read1 {
        path: c.path.clone(),
        size: facts.size,
        modified_ms: facts.modified_ms,
        protected: is_protected(&c.path, roots),
        id,
        head,
    })
}

/// The whole-content hash of a file whose start was read: it must still be the file read then.
fn read_whole(
    source: &dyn DupSource,
    r: &Read1,
    cancelled: &dyn Fn() -> bool,
    reading: &mut Reading,
) -> Option<[u8; 32]> {
    let facts = source.facts(&r.path)?;
    if readable(&facts).is_err() || facts.size != r.size || facts.modified_ms != r.modified_ms {
        return None;
    }
    let (id, mut f) = source.open(&r.path)?;
    if id != r.id {
        return None;
    }
    let h = hash(&mut *f, r.size, cancelled, reading)?;
    // (one byte more: it grew meanwhile)
    let mut more = [0u8; 1];
    matches!(f.read(&mut more), Ok(0)).then_some(h)
}

fn to_group(g: Vec<(Read1, Vec<PathBuf>)>) -> Group {
    Group {
        size: g[0].0.size,
        files: g
            .into_iter()
            .map(|(r, links)| Dup {
                path: r.path,
                modified_ms: r.modified_ms,
                links,
                protected: r.protected,
            })
            .collect(),
    }
}

/// Steps 2 and 3 over the size groups, on the calling thread. `cancelled` is asked between
/// reads; `progress` gets the bytes read and to read, at most ten times a second.
pub fn find(
    source: &dyn DupSource,
    groups: Vec<Vec<Candidate>>,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(u64, u64),
) -> DupOutcome {
    let stopped = DupOutcome {
        cancelled: true,
        ..DupOutcome::default()
    };
    let roots = source.protected_roots();
    let all: Vec<Candidate> = groups.into_iter().flatten().collect();
    let mut reading = Reading {
        done: 0,
        total: all.iter().map(|c| c.size.min(HEAD)).sum(),
        told: Instant::now(),
        tell: progress,
    };
    (reading.tell)(0, reading.total);
    let mut skipped = 0u32;
    // step 2: the starts, every file once
    let mut read = Vec::new();
    for c in &all {
        if cancelled() {
            return stopped;
        }
        match read_start(source, c, &roots, cancelled, &mut reading) {
            Ok(r) => read.push(r),
            Err(Unread::Skipped) if !cancelled() => skipped += 1,
            Err(_) => {}
        }
    }
    if cancelled() {
        return stopped;
    }
    // the same size and start; names of one file made one
    let mut pending: Vec<Vec<(Read1, Vec<PathBuf>)>> = Vec::new();
    for g in split_by(read, |r| (r.size, r.head)) {
        let g = merge_links(g, |r| r.id, |r| r.path);
        if g.len() > 1 {
            pending.push(g);
        }
    }
    let (done, whole): (Vec<_>, Vec<_>) = pending.into_iter().partition(|g| g[0].0.size <= HEAD);
    let mut out: Vec<Group> = done.into_iter().map(to_group).collect();
    // step 3: whole files, where the start was not all of them
    reading.total += whole.iter().flatten().map(|(r, _)| r.size).sum::<u64>();
    (reading.tell)(reading.done, reading.total);
    for g in whole {
        let mut known = Vec::new();
        for e in g {
            if cancelled() {
                return stopped;
            }
            match read_whole(source, &e.0, cancelled, &mut reading) {
                Some(h) => known.push((h, e)),
                None if !cancelled() => skipped += 1,
                None => {}
            }
        }
        out.extend(
            split_by(known, |(h, _)| *h)
                .into_iter()
                .map(|g| to_group(g.into_iter().map(|(_, e)| e).collect())),
        );
    }
    if cancelled() {
        return stopped;
    }
    (reading.tell)(reading.done, reading.total);
    order(&mut out);
    DupOutcome {
        groups: out,
        skipped,
        cancelled: false,
    }
}

/// The whole search of `job`: the sizes from the tree, then [`find`].
pub fn search(
    source: &dyn DupSource,
    job: &DuplicatesJob,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(u64, u64),
) -> DupOutcome {
    let groups = size_groups(&job.tree, job.under, job.min, cancelled);
    if cancelled() {
        return DupOutcome {
            cancelled: true,
            ..DupOutcome::default()
        };
    }
    find(source, groups, cancelled, progress)
}

impl Measurer {
    /// Searches the doublons of `job` on a new thread; stops the search under way. Without a
    /// source (or a thread), it ends at once, stopped.
    pub fn find_duplicates(&self, job: DuplicatesJob, sink: Arc<dyn DupSink>) {
        let halt = Arc::new(AtomicBool::new(false));
        let last = self
            .dup_current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace((job.token, halt.clone()));
        if let Some((_, last)) = last {
            last.store(true, Ordering::Relaxed);
        }
        let token = job.token;
        let stopped = DupOutcome {
            cancelled: true,
            ..DupOutcome::default()
        };
        let Some(source) = self.dups.clone() else {
            sink.news(token, DupNews::Done(stopped));
            return;
        };
        let back = sink.clone();
        let spawned = std::thread::Builder::new()
            .name("hold-duplicates".into())
            .spawn(move || {
                source.lower_thread();
                let out = search(
                    &*source,
                    &job,
                    &|| halt.load(Ordering::Relaxed),
                    &mut |done, total| sink.news(token, DupNews::Progress { done, total }),
                );
                // (the tree is the measure's: let it go before telling)
                drop(job);
                sink.news(token, DupNews::Done(out));
            });
        if spawned.is_err() {
            back.news(token, DupNews::Done(stopped));
        }
    }

    /// Stops the search `token`, if it is the one under way: it ends with nothing.
    pub fn stop_duplicates(&self, token: u64) {
        let current = self
            .dup_current
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((t, halt)) = current.as_ref()
            && *t == token
        {
            halt.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests;
