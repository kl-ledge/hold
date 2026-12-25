// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/{lib,own,parwrite}.rs at 00303a5, adapted for Hold.

//! An extraction, or a test, at work: the threads that decode and write, and the calling one,
//! which follows them, gives finished files the place of those they replace, and tells the
//! [`Watcher`].

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::File;
use std::hash::RandomState;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::drive::{Source, Taker};
use crate::error::{ArchiveError, Result, guarded};
use crate::extract::{How, Plan, Stats, Target};
use crate::list::{CHUNK, Found};
use crate::names_on_disk::{is_within, unlinked};
use crate::own::failed_at;
use crate::parwrite::{Pool, SMALL, threads};
use crate::place::rename_free;
use crate::table::{Stamp, hash, numbered};
use crate::volume::{file_id, source_len};
use crate::{Failure, Secret, Table, Watcher, fs, messages, timeconv};

/// How often the calling thread looks up.
const TICK: Duration = Duration::from_millis(50);

/// Bytes written to an archive that does not say its size, between two looks at the free space.
const LOOK: u64 = 8 << 20;
/// What is written but not yet counted by the system, at most.
const UNCOUNTED: u64 = 2 << 20;

/// After this many encrypted members that did not decrypt, and none that did, the password is wrong.
const MAX_DOUBTS: usize = 8;

/// What the members are read for.
pub(crate) enum Aim<'a> {
    /// Nothing: to know whether they can be.
    Test,
    /// To be files.
    Write {
        plan: Plan,
        dest: &'a Path,
        /// The free space to leave, for an archive that does not say its size, or for any
        /// (`anyway`).
        keep_free: u64,
        anyway: bool,
    },
}

/// What the threads share.
pub(crate) struct Job<'a> {
    file: &'a Path,
    table: &'a Table,
    password: Option<&'a Secret>,
    watcher: &'a dyn Watcher,
    aim: Aim<'a>,
    /// The members someone took already.
    begun: Vec<AtomicBool>,
    stopped: AtomicBool,
    /// Why all stops: the first reason.
    stop: Mutex<Option<ArchiveError>>,
    /// Bytes of the members, and bytes of the archive for those read as a stream.
    done: AtomicU64,
    read: Arc<AtomicU64>,
    finished: AtomicU64,
    failed: Mutex<Vec<(usize, Failure)>>,
    doubts: Mutex<usize>,
    /// The password was seen to be right.
    decrypted: AtomicBool,
    folders: Mutex<Folders>,
    /// Bytes that may be written before the next look at the free space.
    room: Mutex<u64>,
    /// The files made here, when some that are there are to be replaced: two names that differ for
    /// Hold can be one for the disk, and what was just extracted is never what is to be replaced.
    made: Mutex<HashSet<(u64, u64)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// What a thread did on the disk, for the calling one to tell.
enum Event {
    /// A folder made here, and whether the one above it was there before.
    Made { at: PathBuf, highest: bool },
    /// A folder that is to be there, even empty.
    Folder(PathBuf),
    Wrote {
        at: PathBuf,
        /// Its name before.
        was: PathBuf,
        bytes: u64,
        renamed: bool,
    },
    /// The member `i` is whole in `new`, and takes the place of the file that has its name.
    Replace { i: usize, new: Out },
}

impl<'a> Job<'a> {
    pub(crate) fn new(
        file: &'a Path,
        table: &'a Table,
        password: Option<&'a Secret>,
        watcher: &'a dyn Watcher,
        aim: Aim<'a>,
    ) -> Self {
        Job {
            file,
            table,
            password,
            watcher,
            aim,
            begun: table.members.iter().map(|_| false.into()).collect(),
            stopped: AtomicBool::new(false),
            stop: Mutex::default(),
            done: AtomicU64::new(0),
            read: Arc::default(),
            finished: AtomicU64::new(0),
            failed: Mutex::default(),
            doubts: Mutex::default(),
            decrypted: AtomicBool::new(false),
            folders: Mutex::default(),
            room: Mutex::default(),
            made: Mutex::default(),
        }
    }

    /// The files read to their end.
    pub(crate) fn finished(&self) -> u64 {
        self.finished.load(Ordering::Relaxed)
    }

    fn target(&self, i: usize) -> Option<&Target> {
        match &self.aim {
            Aim::Test => None,
            Aim::Write { plan, .. } => plan.targets.get(i)?.as_ref(),
        }
    }

    fn is_file(&self, i: usize) -> bool {
        match &self.aim {
            Aim::Test => self.table.is_file_member(i),
            Aim::Write { .. } => self.target(i).is_some_and(|t| !t.folder),
        }
    }

    fn is_taken(&self, i: usize) -> bool {
        self.is_file(i) || self.target(i).is_some()
    }

    fn size(&self, i: usize) -> u64 {
        self.table.members[i].size
    }

    /// Asks the watcher; blocks during a pause.
    fn ask(&self) -> Result<()> {
        if self.stopped.load(Ordering::Relaxed) {
            return Err(self.why());
        }
        self.watcher.check().map_err(|e| self.halt(e))
    }

    /// Stops all the threads for `e`, unless something else already did; gives the reason.
    fn halt(&self, e: ArchiveError) -> ArchiveError {
        lock(&self.stop).get_or_insert(e);
        self.stopped.store(true, Ordering::Relaxed);
        self.why()
    }

    fn why(&self) -> ArchiveError {
        lock(&self.stop).clone().unwrap_or(ArchiveError::Cancelled)
    }

    fn note(&self, i: usize, message: String) {
        let name = self.table.path_of(i).unwrap_or_default();
        lock(&self.failed).push((i, Failure { name, message }));
    }

    /// The member `i` cannot be read. An error when no other can be either.
    fn unreadable(&self, i: usize, e: ArchiveError) -> Result<()> {
        self.begun[i].store(true, Ordering::Relaxed);
        let kind = self.table.format;
        match e {
            ArchiveError::Damaged(_) | ArchiveError::Unsupported(_)
                if kind.is_tar() || kind.is_single() =>
            {
                return Err(self.halt(e));
            }
            ArchiveError::Unsupported(_) => self.note(i, messages::text(&e)),
            ArchiveError::Damaged(_) => self.note(i, messages::DAMAGED_MEMBER.into()),
            ArchiveError::PasswordWrong if !self.table.members[i].encrypted => {
                self.note(i, messages::DAMAGED_MEMBER.into());
            }
            ArchiveError::PasswordWrong => {
                // a damaged member looks the same: the other members tell
                self.note(i, messages::DAMAGED_MEMBER.into());
                let mut doubts = lock(&self.doubts);
                *doubts += 1;
                if *doubts >= MAX_DOUBTS && !self.decrypted.load(Ordering::Relaxed) {
                    return Err(self.halt(e));
                }
            }
            // the archive is gone, a member is bigger than it said, a cancel…
            e => return Err(self.halt(e)),
        }
        Ok(())
    }

    /// The member `i` cannot be written. An error when no other can be either.
    fn unwritable(&self, i: usize, e: io::Error) -> Result<()> {
        let Aim::Write { dest, .. } = &self.aim else {
            return Ok(());
        };
        let full = matches!(
            e.kind(),
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
        );
        if full || fs::metadata(dest).is_err() {
            return Err(self.halt(failed_at(e, dest)));
        }
        // (one of ours, wrapped)
        let text = match ArchiveError::from(e) {
            ArchiveError::Io(text) => text,
            e => messages::text(&e),
        };
        self.note(i, text);
        Ok(())
    }

    /// Before `n` bytes are written: whether they leave [`Aim::Write::keep_free`].
    fn room_for(&self, n: u64) -> Result<()> {
        let Aim::Write {
            dest, keep_free, ..
        } = &self.aim
        else {
            return Ok(());
        };
        let mut room = lock(&self.room);
        if *room < n {
            // (unknown: as if there were room)
            let free = free_bytes(dest).unwrap_or(u64::MAX);
            let spare = free.saturating_sub(*keep_free).saturating_sub(UNCOUNTED);
            if spare < n {
                return Err(self.halt(failed_at(disk_full(), dest)));
            }
            *room = spare.min(LOOK.max(n));
        }
        *room -= n;
        Ok(())
    }

    /// Reads all the members the aim wants. Blocks; [`Watcher::check`] is called on every thread,
    /// the rest of the watcher on this one.
    pub(crate) fn run(&self) -> Result<Stats> {
        if Stamp::of(self.file)? != self.table.stamp {
            return Err(self.changed());
        }
        let kind = self.table.format;
        let members = 0..self.table.members.len();
        let files = || members.clone().filter(|&i| self.is_file(i));
        let source = Source::open(self.file, kind, self.password, &|| self.ask())?;
        if let Source::Own(a, ..) = &source {
            // (the other readers give each name as they come to it)
            let same = |(i, e)| self.table.is(i, &crate::own::display_name(e));
            if a.entries().len() != members.len() || !a.entries().iter().enumerate().all(same) {
                return Err(self.changed());
            }
        }
        if files().any(|i| self.table.members[i].encrypted) {
            let sure = source.verify(self.file, self.password, &|| self.ask())?;
            self.decrypted.store(sure, Ordering::Relaxed);
        }
        let sum = files().fold(0u64, |sum, i| sum.saturating_add(self.size(i)));
        if let Aim::Write {
            dest,
            anyway: false,
            ..
        } = &self.aim
            && !kind.is_single()
            && free_bytes(dest).is_some_and(|free| sum > free)
        {
            return Err(failed_at(disk_full(), dest));
        }
        let streamed = kind.is_tar() || kind.is_single();
        let total = if streamed {
            source_len(self.file)?
        } else {
            sum
        };
        let small = match &self.aim {
            Aim::Write { .. } if source.is_serial() && !kind.is_single() => {
                files().filter(|&i| self.size(i) <= SMALL).count()
            }
            _ => 0,
        };

        let mut stats = Stats::default();
        let mut empty = Empty::default();
        std::thread::scope(|s| {
            // (made here: were this thread to panic, those at work would find it gone and end)
            let (tx, rx) = sync_channel(256);
            s.spawn(move || {
                if let Err(e) = guarded(|| self.work(&source, small, &tx)) {
                    self.halt(e);
                }
            });
            let mut told = Instant::now();
            loop {
                match rx.recv_timeout(TICK) {
                    Ok(event) => self.settle(event, &mut stats, &mut empty),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                // (a pause holds this thread too)
                if self.ask().is_ok() && told.elapsed() >= TICK {
                    told = Instant::now();
                    let done = if streamed { &self.read } else { &self.done };
                    let done = done.load(Ordering::Relaxed).min(total);
                    self.watcher.progress(done, total);
                }
            }
        });
        self.sweep(empty);
        if self.stopped.load(Ordering::Relaxed) {
            return Err(self.why());
        }
        if *lock(&self.doubts) > 0 && !self.decrypted.load(Ordering::Relaxed) {
            return Err(ArchiveError::PasswordWrong);
        }
        self.watcher.progress(total, total);
        let mut failed = std::mem::take(&mut *lock(&self.failed));
        failed.sort_by_key(|&(i, _)| i);
        stats.failed = failed.into_iter().map(|(_, f)| f).collect();
        match &self.aim {
            Aim::Test => stats.files = self.finished(),
            Aim::Write { plan, .. } => {
                stats.skipped_links = plan.links;
                stats.links_named.clone_from(&plan.links_named);
            }
        }
        Ok(stats)
    }

    fn changed(&self) -> ArchiveError {
        ArchiveError::Io(messages::at_path(self.file, messages::ARCHIVE_CHANGED))
    }

    /// The decoding thread's work, and with it that of the threads it starts.
    fn work(&self, source: &Source, small: usize, tx: &SyncSender<Event>) -> Result<()> {
        self.ask()?;
        if let Aim::Write { dest, .. } = &self.aim {
            let made = lock(&self.folders).enter(dest, Path::new(""), tx);
            let dest = made.map_err(|e| failed_at(e, dest))?;
            let _ = tx.send(Event::Folder(dest));
        }
        let read = |pool: Option<&Pool>| {
            source.drive(self.file, self.password, &self.read, &|| Writer {
                job: self,
                tx: tx.clone(),
                pool,
                open: None,
            })
        };
        if small < 2 {
            return read(None);
        }
        let write = |i: usize, data: Vec<u8>| {
            if let Err(e) = guarded(|| self.write_small(i, &data, tx)) {
                self.halt(e);
            }
        };
        Pool::run(threads().min(small), &write, |pool| read(Some(pool)))
    }

    /// Writes a small file whole, on a thread of the pool.
    fn write_small(&self, i: usize, data: &[u8], tx: &SyncSender<Event>) -> Result<()> {
        self.ask()?;
        let mut out = match self.create(i, tx) {
            Ok(out) => out,
            Err(e) => return self.unwritable(i, e),
        };
        for piece in data.chunks(CHUNK) {
            self.ask()?;
            if let Err(e) = out.write(piece) {
                drop(out);
                return self.unwritable(i, e);
            }
        }
        self.close(i, out, tx)
    }

    /// Makes the file of the member `i`, and the folders it needs.
    fn create(&self, i: usize, tx: &SyncSender<Event>) -> io::Result<Out> {
        let (Aim::Write { dest, .. }, Some(target)) = (&self.aim, self.target(i)) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let dir = target.rel.parent().unwrap_or(Path::new(""));
        let name = target.rel.file_name().unwrap_or_default();
        let wanted = lock(&self.folders).enter(dest, dir, tx)?.join(name);
        let over = target.how == How::Replace && is_plain_file(&wanted);
        let wanted = match &target.how {
            How::As(name) => wanted.with_file_name(name),
            _ => wanted,
        };
        // under a name of its own until it is whole
        static N: AtomicU32 = AtomicU32::new(0);
        loop {
            let n = N.fetch_add(1, Ordering::Relaxed);
            let new = wanted.with_file_name(format!(".hold-{}-{n}.tmp", std::process::id()));
            match self.create_new(&new) {
                Ok(file) => return Ok(Out::new(file, dest, new, wanted, over)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Makes a file, and remembers it where [`made`](Self::made) matters.
    fn create_new(&self, at: &Path) -> io::Result<File> {
        if !matches!(&self.aim, Aim::Write { plan, .. } if plan.replaces) {
            return fs::create_new(at);
        }
        // (held meanwhile: no file is there that is ours and not known to be)
        let mut made = lock(&self.made);
        let file = fs::create_new(at)?;
        if let Ok(id) = file_id(&file) {
            made.insert(id);
        }
        Ok(file)
    }

    /// Whether this extraction made the file `at`.
    fn is_ours(&self, at: &Path) -> bool {
        let made = lock(&self.made);
        !made.is_empty()
            && fs::open(at)
                .and_then(|f| file_id(&f))
                .is_ok_and(|id| made.contains(&id))
    }

    /// The file is whole: closes it, dated, gives it its name, and tells.
    fn close(&self, i: usize, mut out: Out, tx: &SyncSender<Event>) -> Result<()> {
        let named = out.finish(self.table.members[i].modified).and_then(|()| {
            self.watcher.finished(&out.at);
            match out.over {
                true => Ok(None),
                // never over anything: a name taken gives the next free one
                false => rename_free(&out.at, &out.wanted, true).map(Some),
            }
        });
        let event = match named {
            Ok(None) => Event::Replace { i, new: out },
            Ok(Some(at)) => Event::Wrote {
                renamed: at != out.wanted,
                bytes: out.bytes,
                was: out.keep(),
                at,
            },
            Err(e) => {
                drop(out);
                return self.unwritable(i, e);
            }
        };
        // (the calling thread is only gone when it panicked)
        tx.send(event)
            .map_err(|_| self.halt(ArchiveError::Damaged(None)))
    }

    /// On the calling thread: what another did on the disk.
    fn settle(&self, event: Event, stats: &mut Stats, empty: &mut Empty) {
        let (at, was, bytes, renamed) = match event {
            Event::Made { at, highest } => {
                self.watcher.made(&at);
                empty.made(&at, highest);
                return;
            }
            Event::Folder(at) => return self.fill(Some(&at), empty),
            Event::Wrote {
                at,
                was,
                bytes,
                renamed,
            } => (at, was, bytes, renamed),
            Event::Replace { i, new } => {
                // (dropped, `new` is removed)
                if self.ask().is_err() {
                    return;
                }
                let (bytes, was, old) = (new.bytes, new.at.clone(), new.wanted.clone());
                match self.replace(i, new, &old) {
                    Ok(at) => {
                        let renamed = at != old;
                        (at, was, bytes, renamed)
                    }
                    Err(e) => {
                        // (when nothing else can be written, all has been told to stop)
                        let _ = self.unwritable(i, e);
                        return;
                    }
                }
            }
        };
        self.fill(at.parent(), empty);
        stats.files += 1;
        stats.bytes += bytes;
        stats.renamed += u64::from(renamed);
        self.watcher.wrote(&at, &was);
    }

    /// Gives `new`, the member `i`, the place of `old`, or a free name after it when it cannot have
    /// it; gives the name.
    fn replace(&self, i: usize, new: Out, old: &Path) -> io::Result<PathBuf> {
        // (between this look and the moves only an instant is left to whoever changes the folder)
        if !is_within(&new.dest, old) {
            let text = messages::FOLDER_MOVED.to_string();
            return Err(io::Error::other(ArchiveError::Io(text)));
        }
        // (it may be gone since, or no longer be what the answer was about)
        let moved = is_plain_file(old) && !self.is_ours(old);
        if moved {
            self.watcher.replacing(old)?;
        }
        let e = match rename_free(&new.at, old, true) {
            Ok(at) => {
                new.keep();
                return Ok(at);
            }
            Err(e) if !moved || !is_plain_file(&new.at) => return Err(e),
            Err(e) => e,
        };
        // the old one is gone: the new one is all there is
        let at = new.keep();
        let name = old.file_name().unwrap_or_default().to_string_lossy();
        let other = old.with_file_name(numbered(&name, 2, false));
        let at = rename_free(&at, &other, true).unwrap_or(at);
        let name = at.file_name().unwrap_or_default().to_string_lossy();
        self.note(i, messages::kept_as(&messages::os_text(&e), &name));
        Ok(at)
    }

    /// Something stays in the folder `dir`: tells the highest one made for it.
    fn fill(&self, dir: Option<&Path>, empty: &mut Empty) {
        let Some(dir) = dir else {
            return;
        };
        for (dir, hash) in hashed(&empty.keys, dir) {
            match empty.fill(hash) {
                Some(true) => self.watcher.wrote(dir, dir),
                Some(false) => {}
                None => break,
            }
        }
    }

    /// Removes the folders made for files that did not come, the deepest first. One that holds
    /// something, which is not ours, stays.
    fn sweep(&self, empty: Empty) {
        let Aim::Write { dest, .. } = &self.aim else {
            return;
        };
        // (the look at a folder is one at those above it too: it is good for an instant)
        let mut looked: Option<(PathBuf, Instant)> = None;
        for (i, made) in empty.dirs.iter().enumerate().rev() {
            if made.filled {
                continue;
            }
            let dir = empty.path(i);
            let known = looked
                .as_ref()
                .is_some_and(|(at, when)| when.elapsed() < LOOK_AGAIN && at.starts_with(&dir));
            let within = known || is_within(dest, &dir);
            if within && !known {
                looked = Some((dir.clone(), Instant::now()));
            }
            let gone = within && fs::remove_dir(&dir).is_ok();
            if !gone && made.highest && fs::symlink_metadata(&dir).is_ok() {
                self.watcher.wrote(&dir, &dir);
            }
        }
    }
}

/// How long the folders above one that is removed are held to be no links.
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// The folders made here, in the order they were, and those in which nothing stays yet. An archive
/// can ask for millions, each a thousand deep: only their names are held.
#[derive(Default)]
struct Empty {
    dirs: Vec<Made>,
    /// Where each is in `dirs`, by its path.
    at: HashMap<u128, usize>,
    keys: [RandomState; 2],
}

struct Made {
    /// The one it is in, when that was made here too.
    above: Option<usize>,
    /// Its name; its path when `above` does not say it.
    name: OsString,
    /// Whether it is the highest one made.
    highest: bool,
    filled: bool,
}

/// `dir` and the folders above it, each with the hash that stands for its path.
fn hashed<'a>(
    keys: &[RandomState; 2],
    dir: &'a Path,
) -> impl Iterator<Item = (&'a Path, u128)> + use<'a> {
    let parts = dir.components().scan(0, |above, part| {
        *above = hash(keys, (*above, part.as_os_str()));
        Some(*above)
    });
    let hashes: Vec<u128> = parts.collect();
    dir.ancestors().zip(hashes.into_iter().rev())
}

impl Empty {
    fn made(&mut self, dir: &Path, highest: bool) {
        let mut hashes = hashed(&self.keys, dir).map(|(_, hash)| hash);
        let Some(own) = hashes.next() else {
            return;
        };
        let above = hashes.next().and_then(|above| self.at.get(&above).copied());
        let name = match above {
            Some(_) => dir.file_name().unwrap_or_default(),
            None => dir.as_os_str(),
        };
        self.at.insert(own, self.dirs.len());
        self.dirs.push(Made {
            above,
            name: name.into(),
            highest,
            filled: false,
        });
    }

    /// Something stays in the folder of this hash: whether it is the highest one made, if nothing
    /// did before and it was made here.
    fn fill(&mut self, dir: u128) -> Option<bool> {
        let made = &mut self.dirs[*self.at.get(&dir)?];
        let first = !std::mem::replace(&mut made.filled, true);
        first.then_some(made.highest)
    }

    fn path(&self, i: usize) -> PathBuf {
        let mut names = Vec::new();
        let mut next = Some(i);
        while let Some(i) = next {
            names.push(&self.dirs[i].name);
            next = self.dirs[i].above;
        }
        names.iter().rev().collect()
    }
}

fn is_plain_file(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
}

/// A file being written. Dropped before it is [kept](Out::keep), it is removed.
struct Out {
    /// `None` once closed.
    file: Option<BufWriter<File>>,
    /// The destination.
    dest: PathBuf,
    /// Its name until it is whole; empty once kept.
    at: PathBuf,
    /// The name it is to have.
    wanted: PathBuf,
    /// It takes the place of the file that has that name.
    over: bool,
    bytes: u64,
}

impl Out {
    fn new(file: File, dest: &Path, at: PathBuf, wanted: PathBuf, over: bool) -> Out {
        Out {
            file: Some(BufWriter::with_capacity(1 << 20, file)),
            dest: dest.to_path_buf(),
            at,
            wanted,
            over,
            bytes: 0,
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes += bytes.len() as u64;
        match &mut self.file {
            Some(file) => file.write_all(bytes),
            None => Ok(()),
        }
    }

    fn finish(&mut self, modified: Option<std::time::SystemTime>) -> io::Result<()> {
        if let Some(file) = &mut self.file {
            file.flush()?;
            if let Some(t) = modified {
                timeconv::set_created(file.get_ref(), t);
                let _ = file.get_ref().set_modified(t);
            }
        }
        self.file = None;
        Ok(())
    }

    /// The file stays; gives its path.
    fn keep(mut self) -> PathBuf {
        std::mem::take(&mut self.at)
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        if self.at.as_os_str().is_empty() {
            return;
        }
        if let Some(file) = self.file.take() {
            // (without writing what is still in the buffer)
            drop(file.into_parts());
        }
        // (behind a link that came meanwhile, the file of that name is not this one)
        if is_within(&self.dest, &self.at) {
            let _ = fs::remove_file(&self.at);
        }
    }
}

/// One decoding thread's side of a [`Job`].
struct Writer<'a> {
    job: &'a Job<'a>,
    tx: SyncSender<Event>,
    pool: Option<&'a Pool<'a>>,
    open: Option<Open>,
}

struct Open {
    i: usize,
    got: u64,
    to: To,
}

enum To {
    /// A test, or a member that could not be written.
    Nowhere,
    /// For the pool.
    Memory(Vec<u8>),
    File(Out),
}

impl Taker for Writer<'_> {
    fn ask(&self) -> Result<()> {
        self.job.ask()
    }

    fn wants(&self, i: usize) -> bool {
        self.job.is_taken(i) && !self.job.begun[i].load(Ordering::Relaxed)
    }

    fn begin(&mut self, i: usize, found: Option<&Found>) -> Result<bool> {
        let job = self.job;
        if found.is_some_and(|f| !job.table.is(i, &f.name)) {
            return Err(job.halt(job.changed()));
        }
        if !self.wants(i) {
            return Ok(false);
        }
        job.ask()?;
        if job.begun[i].swap(true, Ordering::Relaxed) {
            return Ok(false);
        }
        if let (Some(target), Aim::Write { dest, .. }) = (job.target(i), &job.aim)
            && target.folder
        {
            let made = lock(&job.folders).enter(dest, &target.rel, &self.tx);
            match made {
                Ok(dir) => {
                    let _ = self.tx.send(Event::Folder(dir));
                }
                Err(e) => job.unwritable(i, e)?,
            }
            return Ok(false);
        }
        let to = match (&job.aim, self.pool) {
            (Aim::Test, _) => To::Nowhere,
            (_, Some(_)) if job.size(i) <= SMALL => {
                To::Memory(Vec::with_capacity(job.size(i) as usize))
            }
            _ => match job.create(i, &self.tx) {
                Ok(out) => To::File(out),
                Err(e) => {
                    job.unwritable(i, e)?;
                    return Ok(false);
                }
            },
        };
        self.open = Some(Open { i, got: 0, to });
        Ok(true)
    }

    fn data(&mut self, bytes: &[u8]) -> Result<()> {
        let job = self.job;
        job.ask()?;
        let Some(open) = self.open.as_mut().filter(|_| !bytes.is_empty()) else {
            return Ok(());
        };
        let n = bytes.len() as u64;
        open.got += n;
        let anyway = matches!(job.aim, Aim::Write { anyway: true, .. });
        if job.table.format.is_single() || anyway {
            job.room_for(n)?;
        }
        if !job.table.format.is_single() && open.got > job.size(open.i) {
            return Err(job.halt(ArchiveError::TooBig));
        }
        job.done.fetch_add(n, Ordering::Relaxed);
        match &mut open.to {
            To::Nowhere => {}
            To::Memory(all) => all.extend_from_slice(bytes),
            To::File(out) => {
                if let Err(e) = out.write(bytes) {
                    // (the rest is read for nothing: another member may need it decoded)
                    open.to = To::Nowhere;
                    job.unwritable(open.i, e)?;
                }
            }
        }
        Ok(())
    }

    fn end(&mut self) -> Result<()> {
        let (job, Some(open)) = (self.job, self.open.take()) else {
            return Ok(());
        };
        let member = &job.table.members[open.i];
        if !job.table.format.is_single() && open.got != member.size {
            let name = job.table.path_of(open.i);
            return job.unreadable(open.i, ArchiveError::Damaged(name));
        }
        if member.encrypted {
            job.decrypted.store(true, Ordering::Relaxed);
        }
        job.finished.fetch_add(1, Ordering::Relaxed);
        match (open.to, self.pool) {
            (To::File(out), _) => job.close(open.i, out, &self.tx),
            (To::Memory(data), Some(pool)) => {
                pool.submit(open.i, data);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn failed(&mut self, i: usize, e: ArchiveError) -> Result<()> {
        // (its file is removed)
        self.open = None;
        self.job.unreadable(i, e)
    }
}

/// The folders of the destination.
#[derive(Default)]
struct Folders {
    /// Folders whose name a link or a file held, and the free name each is made under (see
    /// [`unlinked`]).
    relinked: HashMap<PathBuf, PathBuf>,
    /// Those known to be there, by a hash of their path (it can be long, and they can be many), and
    /// whether this extraction made them.
    known: HashMap<u128, bool>,
    keys: [RandomState; 2],
}

impl Folders {
    /// The folder `rel` of `dest` for a file to be made in: itself, or its stand-in where a link or
    /// a file holds a name of it. What is missing is made, each folder told before anything can be
    /// put in it (the caller holds the lock).
    fn enter(&mut self, dest: &Path, rel: &Path, tx: &SyncSender<Event>) -> io::Result<PathBuf> {
        let real = unlinked(dest, rel, &mut self.relinked).map_err(io::Error::other)?;
        let dir = match real.as_os_str().is_empty() {
            true => dest.to_path_buf(),
            false => dest.join(real),
        };
        self.make(&dir, tx)?;
        Ok(dir)
    }

    /// Makes `dir`; gives whether this extraction made it, now or before.
    fn make(&mut self, dir: &Path, tx: &SyncSender<Event>) -> io::Result<bool> {
        let mut missing = Vec::new();
        let mut above = false;
        for (at, hash) in hashed(&self.keys, dir) {
            if let Some(&ours) = self.known.get(&hash) {
                above = ours;
                break;
            }
            if fs::metadata(at).is_ok_and(|m| m.is_dir()) {
                self.known.insert(hash, false);
                break;
            }
            missing.push((at, hash));
        }
        for (at, hash) in missing.into_iter().rev() {
            match fs::create_dir(at) {
                Ok(()) => {
                    // (no one left to tell: all is stopping)
                    let _ = tx.send(Event::Made {
                        at: at.to_path_buf(),
                        highest: !above,
                    });
                    above = true;
                }
                // (made by another program meanwhile)
                Err(_) if fs::metadata(at).is_ok_and(|m| m.is_dir()) => above = false,
                Err(e) => return Err(e),
            }
            self.known.insert(hash, above);
        }
        Ok(above)
    }
}

/// Free bytes on the drive holding `dir` or the first folder above it that exists, for this user
/// (`None` where unknown: the check is then skipped).
pub(crate) fn free_bytes(dir: &Path) -> Option<u64> {
    let there = dir.ancestors().find(|d| fs::metadata(d).is_ok())?;
    #[cfg(windows)]
    return hold_win::drives::space_of(&fs::system(there)).map(|(free, _)| free);
    #[cfg(not(windows))]
    return rustix::fs::statvfs(there)
        .ok()
        .map(|s| s.f_bavail.saturating_mul(s.f_frsize));
}

/// The system's own "disk full".
fn disk_full() -> io::Error {
    // (ERROR_DISK_FULL, ENOSPC)
    io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 })
}
