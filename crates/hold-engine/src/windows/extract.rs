//! What comes out of an archive onto the disk: the members copied by F5 ([`Run::extract`]), the
//! temporary copy of one that is opened ([`Run::open_member`]) or that a preview needs
//! ([`temp_copy`]). `hold-archive` writes the files; this follows it, for the marks of the web,
//! the recycle bin and the undo.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hold_archive::{ArchiveError, Extract, Secret, Table, Taken, Watcher};
use hold_core::archive::ArchiveFault;
use hold_core::listing::ListError;
use hold_core::messages;
use hold_core::ops::messages::DANGEROUS_NAME;
use hold_core::ops::{Done, Failure, Member, OnConflict, Progress, Stamp};
use hold_core::path;
use hold_core::state::RoomChoice;
use hold_win::ops::fastcopy::{self, Seen};
use hold_win::ops::fileops::{bin_out_of_reach, recycle_replaced, rename_no_replace};
use hold_win::wide::verbatim;
use hold_win::{drives, open, zone};

use super::ops::{
    Arriving, Given, Run, ask, code_text, drive_of, existing, exists, free_path, name_of, stamp_of,
    target_at,
};
use crate::ops::words;
use crate::temp::{TempDir, TempFolder};

/// What stays free on a disk where a file of an unknown size is written (spec, « Sécurité », 4).
pub(super) const KEEP_FREE: u64 = 1 << 30;

/// How often a paused thread looks whether it may go on.
pub(super) const PAUSED_TICK: Duration = Duration::from_millis(50);

/// A member whose name was refused as it was written, when others were extracted.
const NAME_REFUSED: &str = "Son nom n'a pas pu être écrit sans risque.";

/// Why a file of an archive is not opened: Windows would take it for one of another type.
const NAME_TOO_LONG: &str =
    "Son nom est trop long pour que Windows l'ouvre d'ici : extrayez-le d'abord.";

/// The longest path of a copy that is opened: past it, Windows' programs are given a short name,
/// whose type is cut to three letters.
const MAX_OPENED: usize = 259;

/// What is said of a file left without the mark of its archive.
fn not_marked(why: &str) -> String {
    format!("Extrait, mais sans la marque « venu d'Internet » de l'archive : {why}")
}

pub(super) fn io_text(e: &io::Error) -> String {
    e.raw_os_error().map_or_else(|| e.to_string(), code_text)
}

/// A hidden name beside `at`, that no other operation gives.
fn beside(at: &Path, ext: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let name = format!(".hold-{}-{n}.{ext}", std::process::id());
    path::join(&path::parent(at).unwrap_or_default(), &name)
}

/// The mark of the web of an archive; for a set in several parts, that of the first that has one.
pub(super) fn zone_of_archive(archive: &Path) -> Option<Vec<u8>> {
    let parts = hold_archive::volume_set(archive);
    parts.iter().find_map(|part| zone::zone_of(part))
}

/// Whether the size of what is in an archive of this kind is not to be trusted.
pub(super) fn is_single(table: &Table) -> bool {
    matches!(table.kind, "gz" | "xz" | "zst" | "bz2")
}

/// What stays free on the disk: nothing when the size was measured, not only announced.
fn keep_free(table: &Table, size: u64) -> u64 {
    match table.kind {
        "xz" | "zst" | "bz2" if size > 0 => 0,
        _ => KEEP_FREE,
    }
}

/// What stays free, of `free` bytes, when the person goes on although it does not fit: less on a
/// disk that has little, or nothing would be written there.
fn left_anyway(table: &Table, free: u64) -> u64 {
    if is_single(table) {
        return KEEP_FREE;
    }
    KEEP_FREE.min(free / 10)
}

/// Whether one of `members`, or of what is in them, is encrypted. No member: all.
pub(super) fn needs_password(table: &Table, members: &[Member], base: &str) -> bool {
    let mut folders = Vec::new();
    if members.is_empty() {
        folders.push(base.to_string());
    }
    for m in members {
        if m.is_dir {
            folders.push(m.path.clone());
        } else {
            if entry(table, &m.path).is_some_and(|e| e.encrypted) {
                return true;
            }
        }
    }
    while let Some(folder) = folders.pop() {
        for e in table.children(&folder).unwrap_or_default() {
            if e.is_dir {
                folders.push(e.path);
            } else if e.encrypted {
                return true;
            }
        }
    }
    false
}

/// The files an extraction replaces: to the recycle bin, or, where it takes none, aside until the
/// new one has their place. None is lost to a new file that does not come.
#[derive(Default)]
struct Replaced {
    /// The file's place, and where it waits.
    aside: Vec<(PathBuf, PathBuf)>,
    /// For an agent, by the person's answer.
    quiet: bool,
    /// Those that may go only if they are still the ones a question showed, by [`path::key`].
    only: HashMap<String, Seen>,
}

impl Replaced {
    /// An error when `old` is another file than the one that may go.
    fn still(&self, old: &Path) -> io::Result<()> {
        match self.only.get(&path::key(old)) {
            Some(only) if !Seen::now(old)?.is_none_or(|now| now.same(only)) => {
                // (in the archive's own error: its sentence is told as it is)
                let why = ArchiveError::Io(words::NOT_REPLACED.into());
                Err(io::Error::other(why))
            }
            _ => Ok(()),
        }
    }

    /// Moves `old` away; gives its place in the bin, if it is there.
    fn let_go(&mut self, old: &Path) -> io::Result<Option<Done>> {
        self.still(old)?;
        let bin = recycle_replaced(old, self.quiet);
        if !exists(&verbatim(old)) {
            return Ok(bin.map(|bin| Done::Binned {
                from: old.to_path_buf(),
                bin,
            }));
        }
        if bin_out_of_reach(old) {
            // ERROR_INVALID_NAME: only the shell could bin it, and it would take the one beside it
            return Err(io::Error::from_raw_os_error(123));
        }
        // (the bin that would not take it may have been long to say so)
        self.still(old)?;
        let aside = beside(old, "old");
        rename_no_replace(old, &aside)?;
        self.aside.push((old.to_path_buf(), aside));
        Ok(None)
    }

    /// The new file is at `at`: the one that had this place goes for good, as a copy's does.
    fn took(&mut self, at: &Path) {
        if let Some(i) = self.aside.iter().position(|(old, _)| old == at) {
            let aside = verbatim(&self.aside.swap_remove(i).1);
            if let Ok(meta) = fs::metadata(&aside)
                && meta.permissions().readonly()
            {
                let mut may = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)] // (Windows only: the attribute)
                may.set_readonly(false);
                let _ = fs::set_permissions(&aside, may);
            }
            let _ = fs::remove_file(&aside);
        }
    }

    /// The end: those whose place was not taken go back to it.
    fn give_back(&mut self) -> Vec<Failure> {
        let mut failed = Vec::new();
        for (old, aside) in self.aside.drain(..) {
            if let Err(e) = rename_no_replace(&aside, &old) {
                let kept = format!("Il est gardé sous le nom « {} ».", name_of(&aside));
                failed.push(Failure {
                    name: name_of(&old),
                    message: format!("{} {kept}", io_text(&e)),
                    check: None,
                });
            }
        }
        failed
    }
}

/// `name` in at most `most` bytes, its type whole; `None` when that leaves nothing of the rest.
fn shortened(name: &str, most: usize) -> Option<String> {
    if name.len() <= most {
        return Some(name.to_string());
    }
    let (stem, ext) = name.split_at(name.rfind('.').unwrap_or(name.len()));
    let stem = &stem[..stem.floor_char_boundary(most.saturating_sub(ext.len()))];
    let short = format!("{stem}{ext}");
    let short = short.trim_end_matches([' ', '.']);
    (!stem.is_empty() && short.len() <= most).then(|| short.to_string())
}

/// The files an extraction reads: what it writes never takes their place, whatever was answered.
struct Own(Vec<(u64, Option<u128>, PathBuf)>);

impl Own {
    fn of(archives: &[PathBuf]) -> Self {
        let file = |p: &PathBuf| {
            let size = fs::metadata(verbatim(p)).ok()?.len();
            Some((size, fastcopy::file_number(p), p.clone()))
        };
        Self(archives.iter().filter_map(file).collect())
    }

    /// Whether `at` is one of them, by this path or another.
    fn has(&self, at: &Path) -> bool {
        let Ok(there) = fs::metadata(verbatim(at)) else {
            return false;
        };
        let mut same = self.0.iter().filter(|(size, ..)| *size == there.len());
        same.any(|(_, id, p)| {
            path::same(p, at) || (id.is_some() && *id == fastcopy::file_number(at))
        })
    }
}

/// What an extraction did so far.
#[derive(Default)]
struct Did {
    done: Vec<Done>,
    /// What each file and folder of `done` was once made.
    seen: Vec<(PathBuf, Stamp)>,
    failed: Vec<Failure>,
    /// The files that are whole and have not their name yet, by the one they have.
    finished: HashMap<PathBuf, Finished>,
    /// The folders made, whichever their depth.
    made: Vec<(PathBuf, Stamp)>,
    /// The new folders that `done` tells, the highest ones, and what was made in each.
    folders: HashMap<PathBuf, Vec<(PathBuf, Stamp)>>,
    /// How many files, and the last one.
    files: u64,
    last: Option<PathBuf>,
    /// A file could not be given the mark.
    unmarked: Option<String>,
    replaced: Replaced,
}

/// A file as the extraction left it.
struct Finished {
    /// Taken before the file has its name: what the person does with it since is seen.
    stamp: Option<Stamp>,
    marked: io::Result<()>,
}

impl Did {
    /// The new folder of `done` that `at` is in.
    fn folder_of(&mut self, at: &Path) -> Option<(&mut Vec<(PathBuf, Stamp)>, PathBuf)> {
        let top = at
            .ancestors()
            .skip(1)
            .find(|up| self.folders.contains_key(*up))?;
        let rel = at.strip_prefix(top).ok()?.to_path_buf();
        Some((self.folders.get_mut(top)?, rel))
    }
}

/// Follows an extraction. Every file has the mark of its archive before it has its name.
pub(super) struct Follow<'a> {
    stop: &'a (dyn Fn() -> bool + Sync),
    paused: &'a (dyn Fn() -> bool + Sync),
    progress: &'a (dyn Fn(u64, u64) + Sync),
    zone: Option<Vec<u8>>,
    /// The thread that extracts: the one that is told of the files.
    caller: ThreadId,
    did: Mutex<Did>,
}

impl<'a> Follow<'a> {
    /// To be made on the thread that calls the extraction.
    pub(super) fn new(
        archive: &Path,
        stop: &'a (dyn Fn() -> bool + Sync),
        paused: &'a (dyn Fn() -> bool + Sync),
        progress: &'a (dyn Fn(u64, u64) + Sync),
    ) -> Self {
        Self {
            stop,
            paused,
            progress,
            zone: zone_of_archive(archive),
            caller: std::thread::current().id(),
            did: Mutex::default(),
        }
    }

    /// Of the files it replaces, those of `only` go only if they are still as given there.
    fn replacing_only(self, only: HashMap<String, Seen>) -> Self {
        self.did().replaced.only = only;
        self
    }

    fn did(&self) -> MutexGuard<'_, Did> {
        super::ops::lock(&self.did)
    }

    fn finish(self) -> Did {
        let mut did = self
            .did
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        did.failed.extend(did.replaced.give_back());
        for (at, stamp) in std::mem::take(&mut did.made) {
            if did.folders.contains_key(&at) {
                did.seen.push((at, stamp));
            } else if let Some((made, rel)) = did.folder_of(&at) {
                made.push((rel, stamp));
            }
        }
        for d in &mut did.done {
            if let Done::Unpacked { path, made } = d
                && let Some(all) = did.folders.remove(path)
            {
                *made = all.into();
            }
        }
        did
    }
}

impl Watcher for Follow<'_> {
    fn check(&self) -> hold_archive::Result<()> {
        loop {
            if (self.stop)() {
                return Err(ArchiveError::Cancelled);
            }
            // (the caller's thread goes on during a pause: it only tells what was finished just
            // before it)
            if !(self.paused)() || std::thread::current().id() == self.caller {
                return Ok(());
            }
            std::thread::sleep(PAUSED_TICK);
        }
    }

    fn progress(&self, done: u64, total: u64) {
        (self.progress)(done, total);
    }

    fn replacing(&self, old: &Path) -> io::Result<()> {
        let mut did = self.did();
        let binned = did.replaced.let_go(old)?;
        did.done.extend(binned);
        Ok(())
    }

    fn finished(&self, at: &Path) {
        let marked = match &self.zone {
            Some(zone) => zone::set_zone(at, zone),
            None => Ok(()),
        };
        let stamp = stamp_of(at);
        let at = at.to_path_buf();
        self.did().finished.insert(at, Finished { stamp, marked });
    }

    fn made(&self, dir: &Path) {
        if let Some(stamp) = stamp_of(dir) {
            self.did().made.push((dir.to_path_buf(), stamp));
        }
    }

    fn wrote(&self, at: &Path, was: &Path) {
        #[cfg(test)]
        if at != was {
            tests::told_of(at);
        }
        let mut did = self.did();
        if at == was {
            did.folders.insert(at.to_path_buf(), Vec::new());
            did.done.push(Done::Unpacked {
                path: at.to_path_buf(),
                made: Vec::new().into(),
            });
            return;
        }
        let finished = did.finished.remove(was);
        let (stamp, marked) = finished.map_or((None, Ok(())), |f| (f.stamp, f.marked));
        if let Err(e) = marked {
            let why = io_text(&e);
            // (a disk that holds no mark holds none for any file: it is not said for each)
            if !zone::has_no_streams(&e) {
                did.failed.push(Failure {
                    name: name_of(at),
                    message: not_marked(&why),
                    check: None,
                });
            }
            did.unmarked = Some(why);
        }
        did.files += 1;
        did.last = Some(at.to_path_buf());
        did.replaced.took(at);
        if let Some((made, rel)) = did.folder_of(at) {
            // (without a stamp it is not known for ours: the undo leaves it, and says so)
            made.extend(stamp.map(|stamp| (rel, stamp)));
            return;
        }
        did.done.push(Done::Created {
            path: at.to_path_buf(),
        });
        did.seen
            .extend(stamp.map(|stamp| (at.to_path_buf(), stamp)));
    }
}

/// What one file extracted under another name replaces.
#[derive(Clone, Copy, PartialEq)]
enum Over {
    Nothing,
    /// Whatever is there.
    Any,
    /// This file, that a question showed, and no other.
    Only(Seen),
}

/// What an extraction may take of the disk.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Room {
    /// [`Extract::keep_free`].
    pub(super) keep_free: u64,
    /// [`Extract::anyway`].
    pub(super) anyway: bool,
}

/// Why nothing, or not all, was extracted.
pub(super) enum Stop {
    /// It is no longer wanted.
    Cancelled,
    /// A password is needed; `true`: the one given is wrong.
    Locked(bool),
    /// More than it may be.
    TooBig,
    /// Something else, in a sentence.
    Because(String),
}

impl From<ArchiveError> for Stop {
    fn from(e: ArchiveError) -> Self {
        match e {
            ArchiveError::Cancelled => Stop::Cancelled,
            ArchiveError::PasswordNeeded => Stop::Locked(false),
            ArchiveError::PasswordWrong => Stop::Locked(true),
            ArchiveError::TooBig => Stop::TooBig,
            e => Stop::Because(e.to_string()),
        }
    }
}

impl From<ListError> for Stop {
    fn from(e: ListError) -> Self {
        match e {
            ListError::Cancelled => Stop::Cancelled,
            ListError::Archive(ArchiveFault::PasswordNeeded) => Stop::Locked(false),
            ListError::Archive(ArchiveFault::PasswordWrong) => Stop::Locked(true),
            e => Stop::Because(messages::error_text(e, &open::system_message)),
        }
    }
}

impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        Stop::Because(io_text(&e))
    }
}

/// The file `member` of `archive`, alone in a new folder of `temp`: marked as its archive is, and
/// read only. Under `name`, or its own, made shorter when Windows would not take the path.
pub(super) fn temp_copy(
    (temp, name): (&TempDir, Option<&str>),
    archive: &Path,
    table: &Table,
    password: Option<&Secret>,
    member: &str,
    room: Room,
    follow: Follow,
) -> Result<(TempFolder, PathBuf), Stop> {
    let folder = temp.folder()?;
    let only = [member.to_string()];
    let x = Extract {
        file: archive,
        only: &only,
        strip: member.rsplit_once('/').map_or("", |(above, _)| above),
        dest: folder.path(),
        taken: &HashMap::new(),
        password,
        keep_free: room.keep_free,
        anyway: room.anyway,
    };
    let ended = hold_archive::extract(&x, table, &follow);
    let did = follow.finish();
    let stats = ended?;
    if let Some(failure) = stats.failed.into_iter().next() {
        return Err(Stop::Because(failure.message));
    }
    // (without its mark Windows would not warn: it is not opened)
    if let Some(why) = did.unmarked {
        return Err(Stop::Because(why));
    }
    let Some(mut file) = did.last.filter(|_| did.files == 1) else {
        return Err(Stop::Because(code_text(2)));
    };
    let own = name_of(&file);
    // (counted as `open` counts it)
    let most = MAX_OPENED.saturating_sub(folder.path().as_os_str().len() + 1);
    let name = shortened(name.unwrap_or(&own), most)
        .ok_or_else(|| Stop::Because(NAME_TOO_LONG.to_string()))?;
    if name != own {
        let at = path::join(folder.path(), &name);
        rename_no_replace(&file, &at)?;
        file = at;
    }
    let at = verbatim(&file);
    let mut may = fs::metadata(&at)?.permissions();
    may.set_readonly(true);
    fs::set_permissions(&at, may)?;
    Ok((folder, file))
}

impl Run<'_> {
    /// Copies `members` of `archive` to `dest`, their paths starting from `base`. No member: all
    /// that is in `base`.
    pub(super) fn extract(
        &mut self,
        archive: &Path,
        members: &[Member],
        base: &str,
        dest: &Path,
        (rule, answers): (OnConflict, &Given),
    ) {
        if let Err(stop) = self.extract_to(archive, members, base, dest, (rule, answers)) {
            self.stopped(archive, stop, false);
        }
    }

    /// All of `archive`, whose table is read, to the folder `dest`.
    pub(super) fn extract_all(
        &mut self,
        archive: &Path,
        table: &Table,
        dest: &Path,
        how: (OnConflict, &Given),
    ) {
        if let Err(stop) = self.extract_table(archive, table, &[], "", dest, how) {
            self.stopped(archive, stop, false);
        }
    }

    /// Notes why an extraction ended before its end; `partly`: it had written files.
    pub(super) fn stopped(&mut self, archive: &Path, stop: Stop, partly: bool) {
        let why = match stop {
            Stop::Cancelled => {
                self.out.cancelled = true;
                return;
            }
            Stop::Locked(wrong) if !partly => {
                self.out.locked = Some(wrong);
                return;
            }
            Stop::Locked(_) if self.ctl.quiet() => messages::ARCHIVE_LOCKED.to_string(),
            Stop::Locked(_) => {
                self.forget_password(archive);
                messages::WRONG_PASSWORD.to_string()
            }
            Stop::TooBig => ArchiveError::TooBig.to_string(),
            Stop::Because(why) if partly && why == DANGEROUS_NAME => NAME_REFUSED.to_string(),
            Stop::Because(why) => why,
        };
        if partly {
            self.fail(name_of(archive), why);
        } else {
            self.out.fatal = Some(why);
        }
    }

    fn extract_to(
        &mut self,
        archive: &Path,
        members: &[Member],
        base: &str,
        dest: &Path,
        how: (OnConflict, &Given),
    ) -> Result<(), Stop> {
        let ctl = self.ctl;
        let table = self.on.tables.table(archive, &|| ctl.cancelled())?;
        self.extract_table(archive, &table, members, base, dest, how)
    }

    fn extract_table(
        &mut self,
        archive: &Path,
        table: &Table,
        members: &[Member],
        base: &str,
        dest: &Path,
        (rule, answers): (OnConflict, &Given),
    ) -> Result<(), Stop> {
        let ctl = self.ctl;
        let password = self.password(archive);
        self.kept.extend(hold_archive::volume_set(archive));
        let own = Own::of(&self.kept);
        if password.is_none() && needs_password(table, members, base) {
            return Err(Stop::Locked(false));
        }
        let mut need = match members {
            [] => table.weight(base),
            some => some.iter().map(|m| table.weight(&m.path)).sum(),
        };
        // (all of an archive goes in a folder that `unpack` looked for, or made up)
        let target = match members {
            [] => target_at(dest, false),
            some => self.target(dest, some.len() == 1).map_err(Stop::Because)?,
        };
        let mut only: Vec<String> = members.iter().map(|m| m.path.clone()).collect();
        let mut strip = base.to_string();
        let mut into = target.folder;
        // (one member under another name)
        let mut place = None;
        if let (Some(name), [one]) = (target.name, members)
            && name != one.name()
        {
            let to = path::join(&into, &name);
            let Some(chosen) = self.place_for((archive, table), one, to, &own, (rule, answers))?
            else {
                return Ok(());
            };
            if one.is_dir {
                // (what is in the folder goes in the new one)
                (only, strip, into) = (Vec::new(), one.path.clone(), chosen.0);
            } else {
                place = Some(chosen);
            }
        }
        let mut x = Extract {
            file: archive,
            only: &only,
            strip: &strip,
            dest: &into,
            taken: &HashMap::new(),
            password: password.as_ref(),
            keep_free: 0,
            anyway: false,
        };
        let mut taken = HashMap::new();
        let mut shown = HashMap::new();
        if place.is_none() {
            let clashes = hold_archive::clashes(&x, table);
            let (read, clashes): (Vec<_>, Vec<_>) =
                clashes.into_iter().partition(|c| own.has(&c.there));
            taken.extend(read.into_iter().map(|c| (c.there, Taken::KeepBoth)));
            let list: Vec<_> = clashes.iter().map(|c| conflict(archive, c)).collect();
            let given = if list.is_empty() {
                Vec::new()
            } else {
                let asked = ask(ctl, rule, answers, &list, Arriving::InArchive, &self.wrote);
                let asked = asked.ok_or(Stop::Cancelled)?;
                self.not_answered(&asked.unanswered);
                self.out.skipped += asked.skipped;
                asked.answers
            };
            for (clash, answer) in clashes.into_iter().zip(given) {
                let answer = match answer {
                    // (a folder took the name: nothing of it goes)
                    fastcopy::Resolve::ReplaceOnly(seen) if seen.dir => Taken::KeepBoth,
                    fastcopy::Resolve::ReplaceOnly(seen) => {
                        shown.insert(path::key(&clash.there), seen);
                        Taken::Replace
                    }
                    fastcopy::Resolve::Replace => Taken::Replace,
                    fastcopy::Resolve::Skip => Taken::Skip,
                    fastcopy::Resolve::KeepBoth => Taken::KeepBoth,
                    fastcopy::Resolve::As(name) => Taken::As(name),
                };
                if answer == Taken::Skip {
                    need = need.saturating_sub(clash.size);
                }
                taken.insert(clash.there, answer);
            }
            x.taken = &taken;
        }
        let room = self.room(table, need, &into)?;
        (x.keep_free, x.anyway) = (room.keep_free, room.anyway);
        match place {
            None => self.write(archive, table, &x, need, shown)?,
            Some((to, over)) => self.write_as(archive, table, &x, need, (&to, over))?,
        }
        // (files asked for by name are there: only of a folder, or of all, may some be missing)
        let by_name = !members.is_empty() && members.iter().all(|m| !m.is_dir);
        if let Some(why) = table.cut().filter(|_| !by_name && !self.out.cancelled) {
            self.fail(name_of(archive), why);
        }
        Ok(())
    }

    /// Where the member `one` goes when it is given the new name `to`, and what it replaces of what
    /// is there: a name taken asks, as a copy's does. `None`: ignored.
    fn place_for(
        &mut self,
        (archive, table): (&Path, &Table),
        one: &Member,
        to: PathBuf,
        own: &Own,
        (rule, answers): (OnConflict, &Given),
    ) -> Result<Option<(PathBuf, Over)>, Stop> {
        let Ok(there) = fs::symlink_metadata(verbatim(&to)) else {
            return Ok(Some((to, Over::Nothing)));
        };
        let folder = path::parent(&to).unwrap_or_default();
        let free = |name: &str| (free_path(&folder, name, one.is_dir), Over::Nothing);
        if own.has(&to) {
            return Ok(Some(free(&name_of(&to))));
        }
        let asked = fastcopy::Conflict {
            src: archive.join(&one.path),
            dst: to.clone(),
            src_dir: one.is_dir,
            dst_dir: there.is_dir(),
            src_size: table.weight(&one.path),
            dst_size: there.len(),
            src_time: entry(table, &one.path).and_then(|e| date(e.modified_ms)),
            dst_time: there.modified().ok(),
        };
        let mismatched = asked.mismatched();
        let given = ask(
            self.ctl,
            rule,
            answers,
            &[asked],
            Arriving::InArchive,
            &self.wrote,
        );
        let given = given.ok_or(Stop::Cancelled)?;
        self.not_answered(&given.unanswered);
        self.out.skipped += given.skipped;
        Ok(match given.answers.into_iter().next() {
            None | Some(fastcopy::Resolve::Skip) => None,
            Some(fastcopy::Resolve::Replace) if !mismatched => Some((to, Over::Any)),
            Some(fastcopy::Resolve::ReplaceOnly(seen)) if !mismatched && seen.dir == one.is_dir => {
                Some((to, Over::Only(seen)))
            }
            Some(fastcopy::Resolve::As(other)) => {
                let other_at = path::join(&folder, &other);
                Some(match exists(&verbatim(&other_at)) {
                    true => free(&other),
                    false => (other_at, Over::Nothing),
                })
            }
            Some(_) => Some(free(&name_of(&to))),
        })
    }

    /// Asks until `need` bytes fit where `dir` is, or the person goes on anyway: some room is then
    /// left all the same, less on a disk that has little.
    fn room(&self, table: &Table, need: u64, dir: &Path) -> Result<Room, Stop> {
        let at = existing(dir);
        let mut room = Room {
            keep_free: keep_free(table, need),
            anyway: false,
        };
        while let Some((free, total)) = drives::space_of(&at)
            && total > 0
            && free < need
        {
            match self.ctl.room(need, free, &drive_of(&at)) {
                Some(RoomChoice::Retry) => {}
                Some(RoomChoice::Anyway) => {
                    room.anyway = true;
                    room.keep_free = left_anyway(table, free);
                    break;
                }
                None => return Err(Stop::Cancelled),
            }
        }
        Ok(room)
    }

    /// Tells how far an extraction of `need` bytes is: only its proportion is known.
    pub(super) fn tell(&self, need: u64) -> impl Fn(u64, u64) + Sync + use<> {
        let ctl = self.ctl.clone();
        let (before, all) = self.span;
        move |done, total| {
            let part =
                |of: u64| (u128::from(done) * u128::from(of) / u128::from(total.max(1))) as u64;
            let (bytes, total_bytes) = match (need, all) {
                (0, 0) => (done, total),
                (need, 0) => (part(need), need),
                (need, all) => (before + part(need), all),
            };
            ctl.progress(Progress {
                bytes,
                total_bytes,
                ..Progress::default()
            });
        }
    }

    /// `shown`: the files a question showed, by [`path::key`]; no other is replaced in their place.
    fn write(
        &mut self,
        archive: &Path,
        table: &Table,
        x: &Extract,
        need: u64,
        shown: HashMap<String, Seen>,
    ) -> Result<(), Stop> {
        let ctl = self.ctl;
        let (stop, paused, tell) = (|| ctl.cancelled(), || ctl.paused(), self.tell(need));
        let follow = Follow::new(archive, &stop, &paused, &tell).replacing_only(shown);
        let ended = hold_archive::extract(x, table, &follow);
        let did = follow.finish();
        // (a folder made and nothing in it is no extraction; an old file gone to the bin is one to
        // undo, even if the new one never came)
        let binned = |d: &Done| matches!(d, Done::Binned { .. });
        let partly = did.files > 0 || did.done.iter().any(binned);
        self.out.done.extend(did.done);
        self.out.seen.extend(did.seen);
        self.out.failed.extend(did.failed);
        self.settle(archive, ended, partly);
        Ok(())
    }

    /// How an extraction ended; `partly`: it changed something that is to be undone.
    fn settle(
        &mut self,
        archive: &Path,
        ended: hold_archive::Result<hold_archive::Stats>,
        partly: bool,
    ) {
        match ended {
            Ok(stats) => {
                self.left_out(stats.skipped_links, stats.links_named);
                self.note_failed(stats.failed, partly);
            }
            Err(e) => {
                let stop = Stop::from(e);
                if matches!(stop, Stop::Locked(_)) && !partly {
                    // (asked for, then all starts again: a folder just made goes)
                    self.out.seen.clear();
                    for folder in self.out.done.drain(..).rev() {
                        if let Done::Unpacked { path, made } = folder {
                            let mut inside: Vec<PathBuf> =
                                made.iter().map(|(rel, _)| path.join(rel)).collect();
                            inside.sort_unstable();
                            // (those in others first)
                            for dir in inside.iter().rev().chain([&path]) {
                                let _ = fs::remove_dir(verbatim(dir));
                            }
                        }
                    }
                }
                self.stopped(archive, stop, partly);
            }
        }
    }

    /// The members that were not extracted, others being (`some`).
    fn note_failed(&mut self, failed: Vec<hold_archive::Failure>, some: bool) {
        for f in failed {
            let message = match f.message {
                m if m == DANGEROUS_NAME && some => NAME_REFUSED.to_string(),
                m => m,
            };
            self.fail(f.name.replace('/', "\\"), message);
        }
    }

    /// The one file `x` extracts, given the place `to`: written beside it first, in a folder of
    /// its own, and moved there once whole.
    fn write_as(
        &mut self,
        archive: &Path,
        table: &Table,
        x: &Extract,
        need: u64,
        (to, over): (&Path, Over),
    ) -> Result<(), Stop> {
        let ctl = self.ctl;
        let stage = beside(to, "part");
        fs::create_dir(verbatim(&stage))?;
        let (stop, paused, tell) = (|| ctl.cancelled(), || ctl.paused(), self.tell(need));
        let follow = Follow::new(archive, &stop, &paused, &tell);
        let x = Extract { dest: &stage, ..*x };
        let ended = hold_archive::extract(&x, table, &follow);
        let did = follow.finish();
        let result = match (ended, did.last) {
            (Err(e), _) => Err(Stop::from(e)),
            (Ok(_), _) if ctl.cancelled() => Err(Stop::Cancelled),
            (Ok(stats), Some(file)) if stats.failed.is_empty() => {
                // (what is told of a file without its mark)
                self.out.failed.extend(did.failed);
                let stamp = did.seen.into_iter().next().map(|(_, stamp)| stamp);
                self.put(&file, to, over, stamp);
                Ok(())
            }
            (Ok(stats), _) => {
                self.left_out(stats.skipped_links, stats.links_named);
                self.note_failed(stats.failed, false);
                Ok(())
            }
        };
        let _ = fs::remove_dir_all(verbatim(&stage));
        result
    }

    /// Moves the new file `from` to `to`, in the place of the file there when it was asked to; a
    /// name taken since gives a free one. `stamp`: what it is.
    fn put(&mut self, from: &Path, to: &Path, over: Over, stamp: Option<Stamp>) {
        let mut old = Replaced {
            quiet: self.ctl.quiet(),
            ..Replaced::default()
        };
        if let Over::Only(seen) = over {
            old.only.insert(path::key(to), seen);
        }
        let moved = (|| {
            if over != Over::Nothing && exists(&verbatim(to)) {
                self.out.done.extend(old.let_go(to)?);
            }
            let mut at = to.to_path_buf();
            while let Err(e) = rename_no_replace(from, &at) {
                if e.kind() != io::ErrorKind::AlreadyExists {
                    return Err(e);
                }
                let folder = path::parent(to).unwrap_or_default();
                let next = free_path(&folder, &name_of(to), false);
                if next == at {
                    return Err(e);
                }
                at = next;
            }
            Ok(at)
        })();
        match moved {
            Ok(at) => {
                old.took(&at);
                self.out.seen.extend(stamp.map(|stamp| (at.clone(), stamp)));
                self.out.done.push(Done::Created { path: at });
            }
            Err(e) => self.fail(name_of(to), io_text(&e)),
        }
        self.out.failed.extend(old.give_back());
    }

    /// A temporary copy of the file `member` of `archive`, for the state to open. Never of a
    /// program: its name is looked at before, and the name it was written under after.
    pub(super) fn open_member(&mut self, archive: &Path, member: &Member) {
        if open::runs(member.name()) {
            self.out.program = true;
            return;
        }
        match self.copy_of(archive, member) {
            Ok((folder, file)) if open::runs(&name_of(&file)) => {
                drop(folder);
                self.out.program = true;
            }
            // (cancelled as it ended: the copy goes)
            Ok(_) if self.ctl.cancelled() => self.out.cancelled = true,
            Ok((folder, file)) => {
                folder.keep();
                self.out.copy = Some(file);
            }
            Err(stop) => self.stopped(archive, stop, false),
        }
    }

    fn copy_of(&self, archive: &Path, member: &Member) -> Result<(TempFolder, PathBuf), Stop> {
        let ctl = self.ctl;
        let tables = &self.on.tables;
        let table = tables.table(archive, &|| ctl.cancelled())?;
        let password = self.password(archive);
        if password.is_none() && needs_password(&table, std::slice::from_ref(member), "") {
            return Err(Stop::Locked(false));
        }
        let need = table.weight(&member.path);
        let room = self.room(&table, need, self.on.temp.path())?;
        let (stop, paused, tell) = (|| ctl.cancelled(), || ctl.paused(), self.tell(need));
        let follow = Follow::new(archive, &stop, &paused, &tell);
        let (temp, password) = ((&*self.on.temp, None), password.as_ref());
        temp_copy(temp, archive, &table, password, &member.path, room, follow)
    }
}

/// The date an archive gives, in milliseconds since 1970; 0: none.
fn date(ms: i64) -> Option<SystemTime> {
    let ms = u64::try_from(ms).ok().filter(|&ms| ms > 0)?;
    UNIX_EPOCH.checked_add(Duration::from_millis(ms))
}

/// The file `path` of the archive, as its folder lists it.
fn entry(table: &Table, path: &str) -> Option<hold_archive::Entry> {
    let above = path.rsplit_once('/').map_or("", |(above, _)| above);
    let beside = table.children(above)?;
    beside.into_iter().find(|e| !e.is_dir && e.path == path)
}

/// A name taken, as the copies' engine tells it.
fn conflict(archive: &Path, c: &hold_archive::Clash) -> fastcopy::Conflict {
    let there = fs::symlink_metadata(verbatim(&c.there)).ok();
    fastcopy::Conflict {
        src: archive.join(&c.name),
        dst: c.there.clone(),
        src_dir: false,
        dst_dir: false,
        src_size: c.size,
        dst_size: there.as_ref().map_or(0, fs::Metadata::len),
        src_time: date(c.modified_ms),
        dst_time: there.and_then(|m| m.modified().ok()),
    }
}

#[cfg(test)]
pub(super) mod tests;
