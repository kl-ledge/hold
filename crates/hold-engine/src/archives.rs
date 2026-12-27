//! Archives browsed like folders: the listing of a path inside one ([`ArchiveDirs`]), what its
//! folders weigh ([`ArchiveSizes`]), and the tables of the last archives read, which both share
//! ([`Tables`]).
//!
//! The disk is always asked first: a real folder named `x.zip` stays one, and an ordinary folder
//! costs nothing more. Only a path the disk has no folder for is looked for inside an archive.
//!
//! A table is read once, by the first thread that asks for it, however many wait for it; the
//! reading is given up when nobody waits any more. The tables kept go once no tab is inside an
//! archive ([`Tables::in_use`]).

use std::cell::Cell;
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime};

use hold_archive::{ArchiveError, Secret, Table};
use hold_core::archive::{ArchiveFault, ArchivePlace, Password, Place, opens_on_enter};
use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::{FolderSize, ListError};
use hold_core::messages;
use hold_core::ops::{Mode, Work};
use hold_core::state::DestRefused;

use crate::lister::DirSource;
use crate::passwords::Passwords;
use crate::sizes::SizeSource;

/// How many tables are kept: those of the last archives read.
pub const TABLES_KEPT: usize = 4;

/// How long the tables are kept once no tab is inside an archive.
pub const FORGET_AFTER: Duration = Duration::from_secs(10);

/// How often a thread that waits for another's reading asks whether it is still wanted.
const ASK_EVERY: Duration = Duration::from_millis(50);

/// How many times an archive that changes while it is read is read again.
const READ_AGAIN: usize = 2;

/// What an archive has at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InArchive {
    /// A folder; its root is one.
    Folder,
    /// A file.
    File,
    /// Nothing.
    Nothing,
    /// The archive could not be read: its listing says why.
    Unread,
}

/// Finds archives from paths, without reading what they hold (the hub's needs): [`Tables`], or a
/// fake in tests. Blocks on the disk: never on the window's thread nor under the state's lock.
pub trait ArchiveFinder: Send + Sync + 'static {
    /// The archive `path` is, or is in, and where in it; nothing says yet that the archive has
    /// such a folder. `None` for a folder of the disk, or a path with no archive on it.
    fn locate(&self, path: &Path) -> Option<ArchivePlace>;

    /// What the archive of `place` has there; reads its table if it is not kept.
    fn entry(&self, place: &ArchivePlace) -> InArchive;

    /// Tries `password` on the archive `file`, and keeps it if it is the right one. `cancelled` is
    /// asked meanwhile: a password no longer wanted is not kept, right or not.
    ///
    /// # Errors
    ///
    /// [`ArchiveFault::PasswordWrong`], or why the archive cannot be read.
    fn unlock(
        &self,
        file: &Path,
        password: &Password,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), ListError>;

    /// Whether a tab is inside an archive now. Returns at once.
    fn in_use(&self, in_use: bool);

    /// Forgets the passwords kept (« Jamais retenus », once nothing uses an archive). Returns
    /// at once.
    fn forget_passwords(&self) {}
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An archive's parts as they are on the disk, by size and date: another one, another table, and
/// another password.
pub(crate) type Stamp = Vec<(u64, Option<SystemTime>)>;

pub(crate) fn stamp_of(file: &Path) -> Result<Stamp, ListError> {
    hold_archive::volume_set(file)
        .iter()
        .map(|part| {
            let meta = std::fs::metadata(part).map_err(io_error)?;
            Ok((meta.len(), meta.modified().ok()))
        })
        .collect()
}

pub(crate) fn io_error(e: io::Error) -> ListError {
    match (e.kind(), e.raw_os_error()) {
        (ErrorKind::NotFound | ErrorKind::NotADirectory, _) => ListError::NotFound,
        (ErrorKind::PermissionDenied, _) => ListError::AccessDenied,
        (_, Some(code)) => ListError::Os(code as u32),
        _ => ListError::Archive(ArchiveFault::Damaged),
    }
}

/// Why `file` was not read, for the state.
pub(crate) fn list_error(e: ArchiveError, file: &Path) -> ListError {
    ListError::Archive(match e {
        ArchiveError::Cancelled => return ListError::Cancelled,
        ArchiveError::PasswordNeeded => ArchiveFault::PasswordNeeded,
        ArchiveError::PasswordWrong => ArchiveFault::PasswordWrong,
        ArchiveError::Unsupported(_) | ArchiveError::TooBig => ArchiveFault::Unsupported,
        // (the system's message has lost its code: the file itself is asked again)
        ArchiveError::Io(_) => match std::fs::File::open(file) {
            Err(e) => return io_error(e),
            Ok(_) => ArchiveFault::Damaged,
        },
        // (the last one is a new archive's, never one that is read)
        ArchiveError::Damaged(_) | ArchiveError::DangerousName | ArchiveError::NothingPacked(_) => {
            ArchiveFault::Damaged
        }
    })
}

/// Reads the table of an archive, with its password if it is known; asks now and then whether to
/// stop.
type Read =
    dyn Fn(&Path, Option<&Secret>, &dyn Fn() -> bool) -> hold_archive::Result<Table> + Send + Sync;

/// A table kept.
struct Held {
    file: PathBuf,
    stamp: Stamp,
    table: Arc<Table>,
}

/// A table being read, by the thread that asked for it first. There is one at most for a file.
struct Reading {
    file: PathBuf,
    state: Mutex<ReadState>,
    done: Condvar,
}

struct ReadState {
    /// How many want it, the thread that reads it included.
    waiting: usize,
    /// Nobody did, and the reading was told to stop: too late to join it.
    given_up: bool,
    result: Option<Result<Arc<Table>, ListError>>,
}

impl Reading {
    /// One more wants it; false when it was given up.
    fn join(&self) -> bool {
        let mut s = lock(&self.state);
        if s.given_up {
            return false;
        }
        s.waiting += 1;
        true
    }

    fn leave(&self) {
        lock(&self.state).waiting -= 1;
    }

    /// Whether nobody wants it any more; it is then given up for good.
    fn unwanted(&self) -> bool {
        let mut s = lock(&self.state);
        s.given_up |= s.waiting == 0;
        s.given_up
    }

    /// Waits for the end of a reading given up; false when `cancelled` says so first.
    fn over(&self, cancelled: &dyn Fn() -> bool) -> bool {
        loop {
            let s = lock(&self.state);
            let (s, _) = self
                .done
                .wait_timeout_while(s, ASK_EVERY, |s| s.result.is_none())
                .unwrap_or_else(PoisonError::into_inner);
            if s.result.is_some() {
                return true;
            }
            drop(s);
            if cancelled() {
                return false;
            }
        }
    }

    fn finish(&self, result: Result<Arc<Table>, ListError>) {
        lock(&self.state).result.get_or_insert(result);
        self.done.notify_all();
    }

    /// What another thread reads, for one that joined.
    fn wait(&self, cancelled: &dyn Fn() -> bool) -> Result<Arc<Table>, ListError> {
        loop {
            {
                let s = lock(&self.state);
                let (s, _) = self
                    .done
                    .wait_timeout_while(s, ASK_EVERY, |s| s.result.is_none())
                    .unwrap_or_else(PoisonError::into_inner);
                if let Some(result) = &s.result {
                    return result.clone();
                }
            }
            if cancelled() {
                self.leave();
                return Err(ListError::Cancelled);
            }
        }
    }
}

/// Ends a reading whose thread panicked: nobody waits for it for ever.
struct Finish<'a> {
    tables: &'a Tables,
    reading: &'a Arc<Reading>,
}

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        let panicked = ListError::Archive(ArchiveFault::Damaged);
        self.tables.end(self.reading, Err(panicked));
    }
}

#[derive(Default)]
struct Inner {
    /// The tables kept, the one asked last at the end.
    kept: Vec<Held>,
    reading: Vec<Arc<Reading>>,
    in_use: bool,
    /// When the tables kept go; `None` while a tab is inside an archive.
    forget_at: Option<Instant>,
    /// The thread that waits for that moment runs.
    forgetting: bool,
}

impl Inner {
    fn take(&mut self, file: &Path, stamp: &Stamp) -> Option<Arc<Table>> {
        let same = |h: &Held| h.stamp == *stamp && hold_core::path::same(&h.file, file);
        let at = self.kept.iter().position(same)?;
        let held = self.kept.remove(at);
        let table = held.table.clone();
        self.kept.push(held);
        Some(table)
    }

    /// Keeps a table; gives those that leave their place, to free once the lock is released.
    fn keep(&mut self, new: Held) -> Vec<Held> {
        let (mut gone, kept): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.kept)
            .into_iter()
            .partition(|h| hold_core::path::same(&h.file, &new.file));
        self.kept = kept;
        self.kept.push(new);
        let extra = self.kept.len().saturating_sub(TABLES_KEPT);
        gone.extend(self.kept.drain(..extra));
        gone
    }
}

/// The tables of the last archives read. All its functions but [`in_use`](ArchiveFinder::in_use)
/// block on the disk.
pub struct Tables {
    read: Box<Read>,
    passwords: Arc<Passwords>,
    forget_after: Duration,
    inner: Mutex<Inner>,
    me: Weak<Tables>,
}

impl Tables {
    /// No table yet, and no password.
    pub fn new() -> Arc<Self> {
        Self::with(FORGET_AFTER, |file, secret, stop| {
            Table::read(file, secret, stop)
        })
    }

    /// The archives' passwords, which the tables are read with.
    pub fn passwords(&self) -> &Arc<Passwords> {
        &self.passwords
    }

    /// Tables read by `read`, kept `forget_after` once no tab is inside an archive.
    fn with(
        forget_after: Duration,
        read: impl Fn(&Path, Option<&Secret>, &dyn Fn() -> bool) -> hold_archive::Result<Table>
        + Send
        + Sync
        + 'static,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            read: Box::new(read),
            passwords: Arc::default(),
            forget_after,
            inner: Mutex::default(),
            me: me.clone(),
        })
    }

    /// The table of the archive `file`, as it is on the disk now: kept, or read here, or by the
    /// thread that reads it already. `cancelled` is asked meanwhile; the reading goes on for the
    /// others who want it.
    ///
    /// # Errors
    ///
    /// [`ListError::Archive`] for an archive that cannot be read, [`ListError::Cancelled`], or
    /// the disk's.
    pub fn table(
        &self,
        file: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Arc<Table>, ListError> {
        self.table_or_wait(file, cancelled, &mut || {})
    }

    /// [`table`](Self::table), calling `waits` first when it is not kept.
    fn table_or_wait(
        &self,
        file: &Path,
        cancelled: &dyn Fn() -> bool,
        waits: &mut dyn FnMut(),
    ) -> Result<Arc<Table>, ListError> {
        let mut waited = false;
        let (mine, stamp) = loop {
            let stamp = stamp_of(file)?;
            let mut inner = lock(&self.inner);
            if let Some(table) = inner.take(file, &stamp) {
                return Ok(table);
            }
            let same = |r: &&Arc<Reading>| hold_core::path::same(&r.file, file);
            let Some(other) = inner.reading.iter().find(same).cloned() else {
                let mine = Arc::new(Reading {
                    file: file.to_path_buf(),
                    state: Mutex::new(ReadState {
                        waiting: 1,
                        given_up: false,
                        result: None,
                    }),
                    done: Condvar::new(),
                });
                inner.reading.push(mine.clone());
                break (mine, stamp);
            };
            drop(inner);
            waits();
            // (a change since it began: it looks, and reads again)
            if other.join() {
                let read = other.wait(cancelled);
                // (the file changed once more since the reader looked, or its password came
                // since: looked at again, once)
                let old = matches!(
                    read,
                    Ok(_) | Err(ListError::Archive(ArchiveFault::PasswordNeeded))
                );
                if waited || !old {
                    return read;
                }
                waited = true;
                continue;
            }
            if !other.over(cancelled) {
                return Err(ListError::Cancelled);
            }
        };
        let _finish = Finish {
            tables: self,
            reading: &mine,
        };
        waits();
        let left = Cell::new(false);
        let stop = || {
            if !left.get() && cancelled() {
                left.set(true);
                mine.leave();
            }
            mine.unwanted()
        };
        let result = self
            .read_settled(file, stamp, None, &stop)
            .map(|(table, _)| table);
        self.end(&mine, result.clone());
        if left.get() {
            return Err(ListError::Cancelled);
        }
        result
    }

    /// Takes a reading out of the list, then answers those who wait for it.
    fn end(&self, reading: &Arc<Reading>, result: Result<Arc<Table>, ListError>) {
        let mut inner = lock(&self.inner);
        inner.reading.retain(|r| !Arc::ptr_eq(r, reading));
        drop(inner);
        reading.finish(result);
    }

    /// Reads the table of `file`, as `stamp` says it is, again if it changed meanwhile, and keeps
    /// it: with `secret`, or else the password known. Gives also what the file was.
    fn read_settled(
        &self,
        file: &Path,
        mut stamp: Stamp,
        secret: Option<&Secret>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Arc<Table>, Stamp), ListError> {
        let read_now = || match secret {
            Some(secret) => (self.read)(file, Some(secret), stop),
            None => (self.read)(file, self.passwords.get(file).as_ref(), stop),
        };
        let mut read = read_now();
        for _ in 0..READ_AGAIN {
            match stamp_of(file) {
                Ok(now) if now != stamp && !stop() => {
                    stamp = now;
                    read = read_now();
                }
                _ => break,
            }
        }
        let table = Arc::new(read.map_err(|e| list_error(e, file))?);
        let mut inner = lock(&self.inner);
        let gone = inner.keep(Held {
            file: file.to_path_buf(),
            stamp: stamp.clone(),
            table: table.clone(),
        });
        if !inner.in_use {
            self.forget_later(&mut inner);
        }
        drop(inner);
        drop(gone);
        Ok((table, stamp))
    }

    /// The tables kept go in a while, on a thread of their own, unless a tab is inside an archive
    /// again by then.
    fn forget_later(&self, inner: &mut Inner) {
        inner.forget_at = Some(Instant::now() + self.forget_after);
        if inner.forgetting {
            return;
        }
        let me = self.me.clone();
        inner.forgetting = std::thread::Builder::new()
            .name("hold-archives".into())
            .spawn(move || forget(&me))
            .is_ok();
    }

    /// Whether a table of `file` is kept, of any version of it.
    fn knows(&self, file: &Path) -> bool {
        let same = |h: &Held| hold_core::path::same(&h.file, file);
        lock(&self.inner).kept.iter().any(same)
    }

    /// How many tables are kept.
    #[cfg(test)]
    fn kept(&self) -> usize {
        lock(&self.inner).kept.len()
    }

    /// How many threads want a table being read.
    #[cfg(test)]
    fn waiting(&self) -> usize {
        let inner = lock(&self.inner);
        inner.reading.iter().map(|r| lock(&r.state).waiting).sum()
    }
}

/// Whether `file` is an archive: by its name, or by its content whatever its name.
fn is_archive(file: &Path, meta: &std::fs::Metadata) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    opens_on_enter(&name) || (!online_only(meta) && hold_archive::sniff(file))
}

/// Whether nothing can be told of `file` now: a program that writes it over empties it first, or
/// holds it.
fn says_nothing(file: &Path, meta: &std::fs::Metadata) -> bool {
    !online_only(meta) && (meta.len() == 0 || std::fs::File::open(file).is_err())
}

/// Whether reading the file would download it (OneDrive): its content is then not looked at.
fn online_only(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        hold_win::read::is_online_only(meta.file_attributes())
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

/// The `hold-archives` thread: frees the tables once their time has come.
fn forget(tables: &Weak<Tables>) {
    loop {
        let wait = {
            let Some(tables) = tables.upgrade() else {
                return;
            };
            let mut inner = lock(&tables.inner);
            let now = Instant::now();
            match inner.forget_at {
                Some(at) if at > now => at - now,
                due => {
                    inner.forgetting = false;
                    inner.forget_at = None;
                    let gone = match due {
                        Some(_) => std::mem::take(&mut inner.kept),
                        None => Vec::new(),
                    };
                    drop(inner);
                    drop(gone);
                    return;
                }
            }
        };
        // (in short steps, to notice that Hold quits)
        std::thread::sleep(wait.min(Duration::from_secs(1)));
    }
}

impl ArchiveFinder for Tables {
    fn locate(&self, path: &Path) -> Option<ArchivePlace> {
        for file in path.ancestors() {
            // (not there: what is above it may be the archive)
            let Ok(meta) = std::fs::metadata(file) else {
                continue;
            };
            if meta.is_dir() {
                return None;
            }
            if is_archive(file, &meta) || (self.knows(file) && says_nothing(file, &meta)) {
                let inner = path.strip_prefix(file).ok()?;
                let names: Vec<_> = inner.iter().map(|n| n.to_string_lossy()).collect();
                return Some(ArchivePlace {
                    file: file.to_path_buf(),
                    inner: names.join("/"),
                    kind: String::new(),
                    editable: hold_archive::is_editable(file),
                });
            }
        }
        None
    }

    fn entry(&self, place: &ArchivePlace) -> InArchive {
        match self.table(&place.file, &|| false) {
            Ok(table) if table.is_file(&place.inner) => InArchive::File,
            Ok(table) if table.children(&place.inner).is_some() => InArchive::Folder,
            Ok(_) => InArchive::Nothing,
            Err(_) => InArchive::Unread,
        }
    }

    fn unlock(
        &self,
        file: &Path,
        password: &Password,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), ListError> {
        let secret = Secret::new(password.expose());
        let wrong = ListError::Archive(ArchiveFault::PasswordWrong);
        // (taken first: names that asked for a password are those of this very file)
        let before = stamp_of(file)?;
        match self.table(file, cancelled) {
            // (names in clear say nothing of the password)
            Ok(_) => self.passwords.unlock(file, secret, cancelled),
            // names that open with it prove it: no member is decoded, which can take seconds
            Err(ListError::Archive(ArchiveFault::PasswordNeeded | ArchiveFault::PasswordWrong)) => {
                match self.read_settled(file, before.clone(), Some(&secret), cancelled) {
                    Err(ListError::Archive(ArchiveFault::PasswordNeeded)) => Err(wrong),
                    Err(e) => Err(e),
                    Ok(_) if cancelled() => Err(ListError::Cancelled),
                    // (another file since, whose names may be in clear)
                    Ok((_, stamp)) if stamp != before => {
                        self.passwords.unlock(file, secret, cancelled)
                    }
                    Ok((_, stamp)) => {
                        self.passwords.set(file, stamp, secret);
                        Ok(())
                    }
                }
            }
            Err(e) => Err(e),
        }
    }

    fn forget_passwords(&self) {
        self.passwords.forget_all();
    }

    fn in_use(&self, in_use: bool) {
        let mut inner = lock(&self.inner);
        match (std::mem::replace(&mut inner.in_use, in_use), in_use) {
            (_, true) => inner.forget_at = None,
            (true, false) => self.forget_later(&mut inner),
            (false, false) => {}
        }
    }
}

/// Why `work` is not carried out: it would go through a file as if it were a folder, an archive or
/// another. Such a path reaches the operations from a hidden pane, whose folder nobody checked,
/// or typed; Windows' shell would go into a zip and change it. Blocks on the disk.
pub(crate) fn refused(work: &Work) -> Option<DestRefused> {
    let paths = work.paths();
    let folder = work
        .dest()
        .and_then(|(dest, folder)| folder.then_some(dest));
    let above = paths.iter().filter_map(|p| p.parent());
    let mut asked = HashSet::new();
    for start in folder.into_iter().chain(above) {
        for at in start.ancestors() {
            if !asked.insert(at) {
                break;
            }
            // (not there yet: what is above it tells)
            let Ok(meta) = std::fs::metadata(at) else {
                continue;
            };
            if !meta.is_file() {
                break;
            }
            let name = at.file_name().unwrap_or_default().to_string_lossy();
            return Some(if is_archive(at, &meta) {
                read_only(at)
            } else {
                DestRefused {
                    text: messages::not_a_folder(&name),
                    archive: None,
                }
            });
        }
    }
    None
}

/// `archive` is one: nothing is written in it.
fn read_only(archive: &Path) -> DestRefused {
    DestRefused {
        text: messages::ARCHIVE_READ_ONLY.to_string(),
        archive: Some(archive.to_path_buf()),
    }
}

/// Why the Copy or Move window refuses `work`: what [`refused`] says, and an archive typed as the
/// destination, however it is typed. (Another file typed is the copy's new name.) Blocks on the
/// disk.
pub(crate) fn refused_as_typed(work: &Work) -> Option<DestRefused> {
    let archive = || {
        let (dest, _) = work.dest()?;
        let name = dest.file_name()?.to_string_lossy();
        let is_one = opens_on_enter(&name) && std::fs::metadata(dest).ok()?.is_file();
        is_one.then(|| read_only(dest))
    };
    refused(work)
        .or_else(archive)
        .map(|r| in_the_window(r, work))
}

/// What the window says of `refused`: an archive Hold changes is written in, but only by the
/// destination the Copy window proposes, and never by a move (lot 8, decisions 223 and 224); one it
/// does not change stays read only.
fn in_the_window(refused: DestRefused, work: &Work) -> DestRefused {
    let editable = refused
        .archive
        .as_deref()
        .is_some_and(hold_archive::is_editable);
    if !editable {
        return refused;
    }
    let copy = matches!(
        work,
        Work::Transfer {
            mode: Mode::Copy,
            ..
        }
    );
    let text = match copy {
        true => messages::COPY_INTO_ARCHIVE_AS_PROPOSED,
        false => messages::NOT_IN_ARCHIVE,
    };
    DestRefused {
        text: text.to_string(),
        ..refused
    }
}

/// The folders of the disk and, where it has none, those of archives.
pub struct ArchiveDirs {
    disk: Arc<dyn DirSource>,
    tables: Arc<Tables>,
}

impl ArchiveDirs {
    /// `disk`'s folders, and those inside the archives `tables` reads.
    pub fn new(disk: Arc<dyn DirSource>, tables: Arc<Tables>) -> Self {
        Self { disk, tables }
    }

    fn list_inside(
        &self,
        mut place: ArchivePlace,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        on_place(Place::Archive(place.clone()));
        let table = self.tables.table(&place.file, cancelled)?;
        place.kind = table.kind.to_string();
        let Some(children) = table.children(&place.inner) else {
            return Err(if table.is_file(&place.inner) {
                ListError::NotADirectory
            } else {
                ListError::NotFound
            });
        };
        on_place(Place::Archive(place));
        #[cfg(windows)]
        let mut types = std::collections::HashSet::new();
        for some in children.chunks(batch.max(1)) {
            if cancelled() {
                return Err(ListError::Cancelled);
            }
            let entries: Vec<Entry> = some.iter().map(entry).collect();
            // (as the disk's listing does: the rows' icon keys read no registry)
            #[cfg(windows)]
            crate::windows::learn_types(&entries, &mut types);
            on_batch(entries);
        }
        Ok(children.len())
    }
}

fn entry(e: &hold_archive::Entry) -> Entry {
    let name = e.path.rsplit('/').next().unwrap_or_default();
    let kind = if e.is_dir {
        EntryKind::Dir
    } else {
        EntryKind::File
    };
    Entry::new(name, kind, e.size, e.modified_ms, 0)
}

impl DirSource for ArchiveDirs {
    fn list(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_placed(dir, batch, cancelled, &mut |_| {}, on_batch)
    }

    fn list_placed(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_stepped(dir, batch, cancelled, &mut |_| {}, on_place, on_batch)
    }

    fn list_stepped(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_step: &mut dyn FnMut(&'static str),
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let error = match self
            .disk
            .list_stepped(dir, batch, cancelled, on_step, on_place, on_batch)
        {
            // (a name the disk does not take may be one an archive has)
            Err(e @ (ListError::NotADirectory | ListError::NotFound | ListError::InvalidName)) => e,
            other => return other,
        };
        match self.tables.locate(dir) {
            Some(place) => self.list_inside(place, batch, cancelled, on_place, on_batch),
            None => Err(error),
        }
    }
}

/// What folders weigh: walked on the disk, or told by the table inside an archive.
pub struct ArchiveSizes {
    disk: Arc<dyn SizeSource>,
    tables: Arc<Tables>,
}

impl ArchiveSizes {
    /// `disk`'s sizes, and those of the archives `tables` reads.
    pub fn new(disk: Arc<dyn SizeSource>, tables: Arc<Tables>) -> Self {
        Self { disk, tables }
    }
}

impl SizeSource for ArchiveSizes {
    fn size(&self, dir: &Path, cancelled: &dyn Fn() -> bool) -> FolderSize {
        self.size_or_wait(dir, cancelled, &mut || {})
    }

    fn size_or_wait(
        &self,
        dir: &Path,
        cancelled: &dyn Fn() -> bool,
        waits: &mut dyn FnMut(),
    ) -> FolderSize {
        let on_disk = std::fs::metadata(dir).is_ok_and(|m| m.is_dir());
        let inside = if on_disk {
            None
        } else {
            self.tables.locate(dir)
        };
        let Some(place) = inside else {
            return self.disk.size(dir, cancelled);
        };
        match self.tables.table_or_wait(&place.file, cancelled, waits) {
            Ok(table) => FolderSize {
                bytes: table.weight(&place.inner),
                partial: false,
            },
            Err(_) => FolderSize {
                bytes: 0,
                partial: true,
            },
        }
    }
}

#[cfg(test)]
mod tests;
