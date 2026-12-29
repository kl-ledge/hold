//! The operations service (lot 3): one thread per operation; its lanes are found on the
//! `hold-lanes` thread, one operation after the other in the order they came (so that the
//! queue's « first come, first served » holds), then it waits for the queue's go ([`Core::on_op_lanes`](hold_core::state::Core::on_op_lanes) and
//! [`Effects::op_run`](hold_core::state::Effects::op_run)), carries it out through an
//! [`OpSource`] and says how it ended. A question (a conflict, the room) blocks the
//! operation's thread until the view answers, never the hub nor the window. Progress is kept
//! here, the latest per operation, and taken by the hub a few times a second
//! ([`Operations::take_progress`]): it never sends more than that many snapshots.
//!
//! The source is a trait so that the service is tested on Linux with a fake one; the real
//! one is `hold-win`'s engine (`windows::WinOps`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hold_core::links::LinkFacts;
use hold_core::listing::{ListError, TabId};
use hold_core::open_request::OpenRequest;
use hold_core::ops::queue::Lanes;
use hold_core::ops::{CutCopy, OpId, Outcome, Progress, Resolve, SendBackQuestion, Stamp, Work};
use hold_core::settings::Copies;
use hold_core::state::{
    BinCheckJob, Conflict, DestCheckJob, DestRefused, LinkCheckJob, OpAnswer, OpControl, OpJob,
    RenameCheckJob, ReplaceAsk, RoomChoice,
};

/// Adds what a part of an operation did, `part`, to what it did before. Every field is named: one
/// added to [`Outcome`] does not compile until it is known what becomes of it here.
pub(crate) fn merge(all: &mut Outcome, part: Outcome) {
    let Outcome {
        done,
        failed,
        cancelled,
        fatal,
        changed,
        seen,
        locked,
        archive,
        files,
        unverified,
        open_ended,
        unread,
        links,
        links_named,
        skipped,
        no_streams,
        copy,
        program,
        cut_kept,
        verified,
        kept_sources,
        kept_old,
        restarted,
        absent,
        send_back,
        account,
    } = part;
    all.done.extend(done);
    all.failed.extend(failed);
    all.cancelled |= cancelled;
    all.fatal = all.fatal.take().or(fatal);
    all.changed += changed;
    all.seen.extend(seen);
    all.locked = all.locked.or(locked);
    all.archive = all.archive.take().or(archive);
    all.files += files;
    all.unverified |= unverified;
    all.open_ended |= open_ended;
    all.unread += unread;
    all.links += links;
    all.links_named.extend(links_named);
    all.links_named.truncate(hold_archive::LINKS_NAMED);
    all.skipped += skipped;
    all.no_streams = all.no_streams.take().or(no_streams);
    all.copy = all.copy.take().or(copy);
    all.program |= program;
    all.cut_kept |= cut_kept;
    // (a server's: the disk's parts never set them)
    all.verified |= verified;
    all.kept_sources.extend(kept_sources);
    all.kept_old.extend(kept_old);
    all.restarted += restarted;
    all.absent.extend(absent);
    all.send_back = all.send_back.take().or(send_back);
    all.account = all.account.take().or(account);
}

/// What [`OpSource::look`] finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    /// A folder; a link to one is one, as in the lists.
    pub is_dir: bool,
    /// Where it really is, under the name the disk has for it: the folders above are gone through
    /// as [`OpSource::settled`] does, and a link is itself, not what it leads to. The path looked at
    /// when the disk does not say.
    pub real: PathBuf,
}

/// Why the recycle bin does not take an agent's item ([`OpSource::not_for_bin`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinRefusal {
    /// It never does: no bin there, or the item is larger than all of it.
    Never,
    /// It has no room left: Windows would make some by deleting the oldest items for good.
    NoRoom,
    /// The size of the item, or what the bin holds, could not be read.
    Unmeasured,
}

/// Where operations are carried out: the disk (`hold-win`), or a test's fake.
pub trait OpSource: Send + Sync + 'static {
    /// The lanes the paths of an operation hold (their physical disks, the network). Blocks:
    /// called on the operation's thread.
    fn lanes(&self, paths: &[PathBuf]) -> Lanes;
    /// Carries out `work`, reporting through `ctl` and asking it the questions; returns what
    /// it did. Blocks: called on the operation's thread.
    fn run(&self, work: &Work, ctl: &OpCtl) -> Outcome;
    /// What the recycle bin refuses of `paths` (a network drive, a USB key, an item larger
    /// than the bin, the bin switched off). Blocks: called on a worker.
    fn bin_refused(&self, paths: &[PathBuf]) -> Vec<PathBuf>;
    /// Those of `paths` the recycle bin is not sure to take and to keep with all it holds, and why,
    /// for an agent: more than [`bin_refused`](Self::bin_refused) says. Blocks, for as long as
    /// reading the size of all that is in them takes: called on a request's thread. Once `stop` says
    /// so, it ends, and what it gives is nothing to go by.
    fn not_for_bin(
        &self,
        paths: &[PathBuf],
        stop: &dyn Fn() -> bool,
    ) -> Vec<(PathBuf, BinRefusal)> {
        let _ = stop;
        let refused = self.bin_refused(paths).into_iter();
        refused.map(|p| (p, BinRefusal::Never)).collect()
    }
    /// What tells the item at `path` from another that takes its name later, for a deletion an agent
    /// asks ([`agent_ask_delete`](hold_core::state::Core::agent_ask_delete)); `None` when it is not
    /// there or nothing tells it (a folder on a disk that numbers none): nobody can then be sure of
    /// what would be deleted. Blocks: called on a worker.
    fn identity(&self, path: &Path) -> Option<Stamp> {
        let _ = path;
        None
    }
    /// What is at `path` on the disk. Blocks: called on a request's thread.
    ///
    /// # Errors
    ///
    /// [`ListError::NotFound`] for nothing there, else why it cannot be looked at.
    fn look(&self, path: &Path) -> Result<Looked, ListError> {
        let _ = path;
        Err(ListError::NotFound)
    }
    /// Where the folder `path` really is: through every link, `subst` drive and short name; `None`
    /// when the disk does not say. Blocks: called on a request's thread.
    fn settled(&self, path: &Path) -> Option<PathBuf> {
        let _ = path;
        None
    }
    /// A name for the file or folder at `path`, when one is there (names compared without
    /// case, as Windows does): the name as typed, which may differ in case from the disk's.
    /// Blocks: called on a worker, left behind past [`RENAME_CHECK_LIMIT`].
    fn name_taken(&self, path: &Path) -> Option<String>;
    /// Hold is closing (`true`), or does not after all: the copies it stops then keep their journal, to
    /// be offered again at the next start (lot 8, decision 129).
    fn exiting(&self, yes: bool) {
        let _ = yes;
    }
    /// The copies and moves an earlier Hold left cut off (lot 8). Blocks: called on a worker.
    fn interrupted(&self) -> Vec<CutCopy> {
        Vec::new()
    }
    /// Forgets the cut copy of `journal`: its temporary files, then its journal. Blocks: called on a
    /// worker.
    fn discard(&self, journal: &Path) {
        let _ = journal;
    }
    /// The editions of F4 an earlier Hold kept (PR 8b2), settled first. Blocks: called on a
    /// worker.
    fn unsent(&self) -> Vec<hold_core::state::UnsentFound> {
        Vec::new()
    }
    /// The edition in `dir` was sent back from « Modifications non renvoyées »: its folder goes
    /// if it is settled. Blocks: called on a worker.
    fn unsent_settle(&self, dir: &Path) {
        let _ = dir;
    }
    /// What Windows allows for links to `sources` in `dest` (Ctrl Maj F5), of `names` those
    /// already there. Blocks: called on a worker. Elsewhere than on Windows, nothing but the
    /// shortcut.
    fn link_facts(&self, sources: &[PathBuf], dest: &Path, names: &[String]) -> LinkFacts {
        let _ = (sources, dest, names);
        LinkFacts::default()
    }
}

/// Where the service's news goes: the hub, which hands them to the state.
pub trait OpSink: Send + Sync + 'static {
    /// The lanes of operation `id` are known.
    fn lanes(&self, id: OpId, lanes: Lanes);
    /// Operation `id` asks about these names; its thread waits for the answer.
    fn conflicts(&self, id: OpId, list: Vec<Conflict>);
    /// Operation `id` needs `need` bytes on `drive`, where `free` are; its thread waits.
    fn room(&self, id: OpId, need: u64, free: u64, drive: String);
    /// The send back `id` asks before it goes, `why` (« Renvoyer nginx.conf → vps-prod »);
    /// `free_name` is what « Garder les deux » sends it as. Its thread waits.
    fn send_back(&self, id: OpId, why: SendBackQuestion, free_name: String);
    /// Operation `id`, a move, would lose the extra data of `files` files, which `drive` cannot
    /// keep; its thread waits.
    fn streams(&self, id: OpId, files: u64, drive: String);
    /// Operation `id` would replace files on a server that cannot promise it: « Remplacer sur
    /// … »; its thread waits.
    fn replace_confirm(&self, id: OpId, ask: ReplaceAsk);
    /// Operation `id` is over.
    fn done(&self, id: OpId, outcome: Outcome);
    /// What the recycle bin refuses of a Delete window's items.
    fn bin_check(&self, check: u64, refused: Vec<PathBuf>);
    /// Why the operation a Copy or Move window asks cannot go to its destination, if it cannot.
    fn dest_check(&self, check: u64, refused: Option<DestRefused>);
    /// The name found where the rename field of results tab `tab` would put its result, if
    /// one is there.
    fn rename_check(&self, tab: TabId, check: u64, existing: Option<String>);
    /// The copies an earlier Hold left cut off, found at the start.
    fn interrupted(&self, found: Vec<CutCopy>) {
        let _ = found;
    }
    /// The editions an earlier Hold kept, found at the start (PR 8b2).
    fn unsent(&self, found: Vec<hold_core::state::UnsentFound>) {
        let _ = found;
    }
    /// What Windows allows for the links of Ctrl Maj F5's window `id`.
    fn link_check(&self, id: u64, facts: LinkFacts) {
        let _ = (id, facts);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How the answering handle of the tests answers « Remplacer sur … »: « Remplacer » unless set.
#[cfg(test)]
#[derive(Clone)]
struct Confirms {
    /// `Some(keep_both)`, or `None` for « Annuler ».
    confirm: Option<bool>,
    /// Each question asked.
    asked: Arc<Mutex<Vec<ReplaceAsk>>>,
}

#[cfg(test)]
impl Default for Confirms {
    fn default() -> Self {
        Self {
            confirm: Some(false),
            asked: Arc::default(),
        }
    }
}

/// What an operation's thread waits for.
enum Reply {
    /// The queue lets it start.
    Run,
    /// The answer to its question.
    Answer(OpAnswer),
    /// It is cancelled (its button, « Annuler la copie », quitting).
    Cancel,
}

/// An operation under way, as the service holds it.
struct Slot {
    cancel: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    replies: Sender<Reply>,
}

/// What a test does with each progress told.
#[cfg(all(test, windows))]
type Watch = Box<dyn Fn(&Progress) + Send>;

#[derive(Default)]
struct Shared {
    slots: Mutex<HashMap<OpId, Slot>>,
    /// The latest progress of each operation, not yet taken by the hub.
    progress: Mutex<HashMap<OpId, Progress>>,
    /// Given each progress, in a test.
    #[cfg(all(test, windows))]
    watch: Mutex<Option<Watch>>,
    /// Told when the last operation ends.
    idle: Condvar,
    /// The speed limit of copies and moves, bytes per second (0: none), shared with the
    /// operations under way.
    limit: Arc<AtomicU64>,
    /// Copies are read back and compared, from the next operation on.
    verify: AtomicBool,
    /// Hold is about to end: nothing starts any more. Changed under the lock of `slots`, so that
    /// what is not seen there does not come after.
    shut: AtomicBool,
}

/// An operation whose lanes to find, with its paths.
type LanesJob = (OpId, Vec<PathBuf>);

/// The operations under way, each on a thread of its own.
pub struct Operations {
    source: Arc<dyn OpSource>,
    sink: Arc<dyn OpSink>,
    shared: Arc<Shared>,
    /// To the `hold-lanes` thread: the operations whose lanes to find, in order.
    lanes: Mutex<Option<Sender<LanesJob>>>,
}

impl Operations {
    /// A service carrying operations out through `source`, telling `sink`.
    pub fn new(source: Arc<dyn OpSource>, sink: Arc<dyn OpSink>) -> Self {
        let (send, jobs) = mpsc::channel::<LanesJob>();
        let (s, k) = (source.clone(), sink.clone());
        let spawned = std::thread::Builder::new()
            .name("hold-lanes".into())
            .spawn(move || {
                for (id, paths) in jobs {
                    k.lanes(id, s.lanes(&paths));
                }
            });
        Self {
            source,
            sink,
            shared: Arc::default(),
            lanes: Mutex::new(spawned.is_ok().then_some(send)),
        }
    }

    /// What shows an agent's operation, as [`crate::agents::still_there`].
    pub fn still_there(
        &self,
        made: Option<PathBuf>,
        place: Option<PathBuf>,
    ) -> Option<OpenRequest> {
        crate::agents::still_there(self.source.as_ref(), made, place)
    }

    /// Starts `job` on a `hold-op` thread: a short one runs at once; the others find their
    /// lanes, say them, and wait for [`run`](Self::run).
    pub fn start(&self, job: OpJob) {
        let (replies, waiting) = mpsc::channel();
        let ctl = OpCtl(Arc::new(CtlInner {
            id: job.id,
            cancel: Arc::default(),
            paused: Arc::default(),
            verify: self.shared.verify.load(Ordering::SeqCst),
            quiet: job.quiet,
            shared: self.shared.clone(),
            sink: self.sink.clone(),
            replies: Mutex::new(waiting),
        }));
        {
            let mut slots = lock(&self.shared.slots);
            if self.shared.shut.load(Ordering::SeqCst) {
                drop(slots);
                let cancelled = Outcome {
                    cancelled: true,
                    ..Outcome::default()
                };
                return self.sink.done(job.id, cancelled);
            }
            let (cancel, paused) = (ctl.0.cancel.clone(), ctl.0.paused.clone());
            slots.insert(
                job.id,
                Slot {
                    cancel,
                    paused,
                    replies,
                },
            );
        }
        let (source, sink, shared) = (self.source.clone(), self.sink.clone(), self.shared.clone());
        let id = job.id;
        let paths = (!job.short).then(|| job.work.paths());
        let spawned = std::thread::Builder::new()
            .name("hold-op".into())
            .spawn(move || {
                let outcome = carry_out(&*source, &job, &ctl);
                lock(&shared.progress).remove(&id);
                sink.done(id, outcome);
                let mut slots = lock(&shared.slots);
                slots.remove(&id);
                if slots.is_empty() {
                    shared.idle.notify_all();
                }
            });
        if let (Ok(_), Some(paths)) = (&spawned, paths)
            && let Some(lanes) = lock(&self.lanes).as_ref()
        {
            let _ = lanes.send((id, paths));
        }
        if spawned.is_err() {
            lock(&self.shared.slots).remove(&id);
            self.sink.done(
                id,
                Outcome {
                    fatal: Some(words::NO_THREAD.into()),
                    ..Outcome::default()
                },
            );
        }
    }

    /// The copies' settings (`copies`): the speed limit holds at once for the operations under
    /// way, the check for those that start. A megabyte is 1 048 576 bytes, as the cards count.
    pub fn set_copies(&self, copies: Copies) {
        let limit = copies.speed_limit.map_or(0, |n| u64::from(n) << 20);
        self.shared.limit.store(limit, Ordering::SeqCst);
        self.shared.verify.store(copies.verify, Ordering::SeqCst);
    }

    /// The queue lets operation `id` start.
    pub fn run(&self, id: OpId) {
        self.reply(id, Reply::Run);
    }

    /// Pauses, resumes or cancels operation `id`.
    pub fn control(&self, id: OpId, control: OpControl) {
        let slots = lock(&self.shared.slots);
        let Some(slot) = slots.get(&id) else {
            return;
        };
        match control {
            OpControl::Pause => slot.paused.store(true, Ordering::SeqCst),
            OpControl::Resume => slot.paused.store(false, Ordering::SeqCst),
            OpControl::Cancel => {
                slot.cancel.store(true, Ordering::SeqCst);
                // (a paused operation would never notice)
                slot.paused.store(false, Ordering::SeqCst);
                let _ = slot.replies.send(Reply::Cancel);
            }
        }
    }

    /// The answer operation `id`'s thread waits for.
    pub fn answer(&self, id: OpId, answer: OpAnswer) {
        self.reply(id, Reply::Answer(answer));
    }

    fn reply(&self, id: OpId, reply: Reply) {
        if let Some(slot) = lock(&self.shared.slots).get(&id) {
            let _ = slot.replies.send(reply);
        }
    }

    /// Looks for the copies an earlier Hold left cut off, on a `hold-cut` thread, and tells the sink.
    pub fn find_interrupted(&self) {
        let (source, sink) = (self.source.clone(), self.sink.clone());
        let _ = std::thread::Builder::new()
            .name("hold-cut".into())
            .spawn(move || sink.interrupted(source.interrupted()));
    }

    /// Looks for the editions an earlier Hold kept, on a `hold-editions` thread, and tells the
    /// sink.
    pub fn find_unsent(&self) {
        let (source, sink) = (self.source.clone(), self.sink.clone());
        let _ = std::thread::Builder::new()
            .name("hold-editions".into())
            .spawn(move || sink.unsent(source.unsent()));
    }

    /// The edition in `dir`, sent back: removed if settled, on a `hold-editions` thread.
    pub fn settle_unsent(&self, dir: PathBuf) {
        let source = self.source.clone();
        let _ = std::thread::Builder::new()
            .name("hold-editions".into())
            .spawn(move || source.unsent_settle(&dir));
    }

    /// Forgets the cut copy of `journal`, on a `hold-cut` thread.
    pub fn discard(&self, journal: PathBuf) {
        let source = self.source.clone();
        let _ = std::thread::Builder::new()
            .name("hold-cut".into())
            .spawn(move || source.discard(&journal));
    }

    /// Asks the source what the recycle bin refuses, on a `hold-bin-check` thread.
    pub fn check_bin(&self, job: BinCheckJob) {
        let (source, sink) = (self.source.clone(), self.sink.clone());
        let _ = std::thread::Builder::new()
            .name("hold-bin-check".into())
            .spawn(move || {
                let refused = source.bin_refused(&job.paths);
                sink.bin_check(job.check, refused);
            });
    }

    /// Looks at the destination a Copy or Move window asks for, on a `hold-dest-check` thread.
    pub fn check_dest(&self, job: DestCheckJob) {
        self.check_dest_with(job, crate::archives::refused_as_typed);
    }

    fn check_dest_with(
        &self,
        job: DestCheckJob,
        look: impl FnOnce(&Work) -> Option<DestRefused> + Send + 'static,
    ) {
        let answer = DestAnswer {
            sink: self.sink.clone(),
            check: job.check,
            refused: Some(DestRefused {
                text: words::DEST_UNKNOWN.into(),
                archive: None,
            }),
        };
        let _ = std::thread::Builder::new()
            .name("hold-dest-check".into())
            .spawn(move || answer.give(look(&job.work)));
    }

    /// Looks for the name a rename in a results tab would give, in the result's folder, on a
    /// `hold-rename-check` thread.
    pub fn check_rename(&self, job: RenameCheckJob) {
        let source = self.source.clone();
        self.check_rename_with(job, RENAME_CHECK_LIMIT, move |to| source.name_taken(to));
    }

    /// What Windows allows for a link window, on a `hold-link-check` thread. (A share that
    /// does not answer leaves the window offering the shortcut alone.)
    pub fn check_links(&self, job: LinkCheckJob) {
        let (source, sink) = (self.source.clone(), self.sink.clone());
        let _ = std::thread::Builder::new()
            .name("hold-link-check".into())
            .spawn(move || {
                let facts = source.link_facts(&job.sources, &job.dest, &job.names);
                sink.link_check(job.id, facts);
            });
    }

    /// `look` runs on a `hold-rename-look` thread; the answer goes from a `hold-rename-check`
    /// thread once it came, or as free once `limit` has passed (a share that does not
    /// answer: the rename itself then says what Windows says), the look left behind.
    fn check_rename_with(
        &self,
        job: RenameCheckJob,
        limit: Duration,
        look: impl FnOnce(&Path) -> Option<String> + Send + 'static,
    ) {
        let answer = RenameAnswer {
            sink: self.sink.clone(),
            tab: job.tab,
            check: job.check,
            existing: None,
        };
        let _ = std::thread::Builder::new()
            .name("hold-rename-check".into())
            .spawn(move || {
                let (tx, rx) = mpsc::channel();
                let to = job.to;
                let _ = std::thread::Builder::new()
                    .name("hold-rename-look".into())
                    .spawn(move || {
                        let _ = tx.send(look(&to));
                    });
                answer.give(rx.recv_timeout(limit).ok().flatten());
            });
    }

    /// The latest progress of each operation since the last call.
    pub fn take_progress(&self) -> Vec<(OpId, Progress)> {
        lock(&self.shared.progress).drain().collect()
    }

    /// How many operations have a thread.
    pub fn count(&self) -> usize {
        lock(&self.shared.slots).len()
    }

    /// Cancels every operation (Hold is closing): those waiting for a go or an answer stop
    /// waiting.
    pub fn cancel_all(&self) {
        let ids: Vec<OpId> = lock(&self.shared.slots).keys().copied().collect();
        for id in ids {
            self.control(id, OpControl::Cancel);
        }
    }

    /// Before Hold ends: nothing starts any more, every operation is cancelled and their threads
    /// waited for, at most `limit`. Returns whether none is left, so that nothing is being written.
    pub fn close(&self, limit: Duration) -> bool {
        {
            let _slots = lock(&self.shared.slots);
            self.shared.shut.store(true, Ordering::SeqCst);
        }
        // (before the cancel: the copies it stops keep their journal)
        self.source.exiting(true);
        self.cancel_all();
        self.wait_idle(limit)
    }

    /// Hold does not end after all: operations start again.
    pub fn reopen(&self) {
        self.source.exiting(false);
        self.shared.shut.store(false, Ordering::SeqCst);
    }

    /// Waits until no operation has a thread, at most `limit`. Returns whether none has.
    pub fn wait_idle(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        let mut slots = lock(&self.shared.slots);
        while !slots.is_empty() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            slots = self
                .shared
                .idle
                .wait_timeout(slots, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }
}

/// Answers a look at a destination as it goes: also when its thread panics or never starts, so
/// that the window never waits for ever.
struct DestAnswer {
    sink: Arc<dyn OpSink>,
    check: u64,
    refused: Option<DestRefused>,
}

impl DestAnswer {
    fn give(mut self, refused: Option<DestRefused>) {
        self.refused = refused;
    }
}

impl Drop for DestAnswer {
    fn drop(&mut self) {
        self.sink.dest_check(self.check, self.refused.take());
    }
}

/// Answers a look for a rename's name as it goes: also when its thread panics or never starts
/// (as free: the rename itself then says what is wrong), so that the field never waits for
/// ever.
/// How long the rename field waits for its name to be looked for before the rename goes on.
pub const RENAME_CHECK_LIMIT: Duration = Duration::from_secs(2);

struct RenameAnswer {
    sink: Arc<dyn OpSink>,
    tab: TabId,
    check: u64,
    existing: Option<String>,
}

impl RenameAnswer {
    fn give(mut self, existing: Option<String>) {
        self.existing = existing;
    }
}

impl Drop for RenameAnswer {
    fn drop(&mut self) {
        self.sink
            .rename_check(self.tab, self.check, self.existing.take());
    }
}

impl Drop for Operations {
    fn drop(&mut self) {
        lock(&self.lanes).take();
        self.cancel_all();
    }
}

/// An operation's life on its thread: the go for a queued one, then the work.
fn carry_out(source: &dyn OpSource, job: &OpJob, ctl: &OpCtl) -> Outcome {
    let cancelled = || Outcome {
        cancelled: true,
        ..Outcome::default()
    };
    if !job.short {
        loop {
            match ctl.wait() {
                Some(Reply::Run) => break,
                Some(Reply::Answer(_)) => {}
                Some(Reply::Cancel) | None => return cancelled(),
            }
        }
    }
    if ctl.cancelled() {
        return cancelled();
    }
    // (the state knows neither what a hidden pane's folder is, nor a path typed)
    if let Some(why) = crate::archives::refused(&job.work) {
        return Outcome {
            fatal: Some(why.text),
            ..Outcome::default()
        };
    }
    let mut outcome = source.run(&job.work, ctl);
    outcome.cancelled |= ctl.cancelled();
    outcome
}

struct CtlInner {
    id: OpId,
    cancel: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    /// `copies.verify` when it started.
    verify: bool,
    /// An agent's ([`OpJob::quiet`]).
    quiet: bool,
    shared: Arc<Shared>,
    sink: Arc<dyn OpSink>,
    replies: Mutex<Receiver<Reply>>,
}

/// An operation's handle for its source: its flags, its progress, its questions. Cheap to
/// clone, for the engine's callbacks.
#[derive(Clone)]
pub struct OpCtl(Arc<CtlInner>);

impl OpCtl {
    /// The operation.
    pub fn id(&self) -> OpId {
        self.0.id
    }

    /// Set when the operation is cancelled: the engine's own flag.
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.0.cancel.clone()
    }

    /// Whether an agent asked for it: Windows then opens no window, whatever it refuses
    /// (`hold-win`'s `Tracker::quiet`), and no password the
    /// person gave is used.
    pub fn quiet(&self) -> bool {
        self.0.quiet
    }

    /// Set while the operation is paused: the engine's own flag.
    pub fn pause_flag(&self) -> Arc<AtomicBool> {
        self.0.paused.clone()
    }

    /// The speed limit of copies and moves, bytes per second (0: none): the engine's own
    /// counter, which a change of the setting moves at once.
    pub fn limit_flag(&self) -> Arc<AtomicU64> {
        self.0.shared.limit.clone()
    }

    /// Whether its copies are read back and compared (`copies.verify`, as it started).
    pub fn verify(&self) -> bool {
        self.0.verify
    }

    /// Whether it is cancelled.
    pub fn cancelled(&self) -> bool {
        self.0.cancel.load(Ordering::SeqCst)
    }

    /// Whether it is paused.
    pub fn paused(&self) -> bool {
        self.0.paused.load(Ordering::SeqCst)
    }

    /// Where it stands: kept until the hub takes it (a few times a second).
    pub fn progress(&self, progress: Progress) {
        #[cfg(all(test, windows))]
        if let Some(watch) = &*lock(&self.0.shared.watch) {
            watch(&progress);
        }
        lock(&self.0.shared.progress).insert(self.0.id, progress);
    }

    /// Asks the view about `list` and waits: every conflict answered, by the path of the
    /// file that existed; `None` when the operation is cancelled meanwhile.
    pub fn ask(&self, list: Vec<Conflict>) -> Option<Vec<(PathBuf, Resolve)>> {
        if self.cancelled() {
            return None;
        }
        self.0.sink.conflicts(self.0.id, list);
        loop {
            match self.wait()? {
                Reply::Answer(OpAnswer::Conflicts(given)) => return Some(given),
                Reply::Cancel => return None,
                _ => {}
            }
        }
    }

    /// « Pas assez de place »: `need` bytes on `drive` (`E:`), `free` there. Waits; `None`
    /// is « Annuler la copie ».
    pub fn room(&self, need: u64, free: u64, drive: &str) -> Option<RoomChoice> {
        if self.cancelled() {
            return None;
        }
        self.0.sink.room(self.0.id, need, free, drive.to_string());
        loop {
            match self.wait()? {
                Reply::Answer(OpAnswer::Room(choice)) => return Some(choice),
                Reply::Cancel => return None,
                _ => {}
            }
        }
    }

    /// « Renvoyer nginx.conf → vps-prod »: the file may have changed on the server, `why`.
    /// Waits; `Some(None)` is « Annuler », `None` the operation cancelled meanwhile.
    pub fn send_back(&self, why: SendBackQuestion, free_name: &str) -> Option<Option<Resolve>> {
        if self.cancelled() {
            return None;
        }
        self.0.sink.send_back(self.0.id, why, free_name.to_string());
        loop {
            match self.wait()? {
                Reply::Answer(OpAnswer::SendBack(choice)) => return Some(choice),
                Reply::Cancel => return None,
                _ => {}
            }
        }
    }

    /// « Données annexes perdues »: a move of `files` files whose extra data `drive` (`E:`) cannot
    /// keep. Waits; whether it goes on.
    pub fn streams(&self, files: u64, drive: &str) -> bool {
        if self.cancelled() {
            return false;
        }
        self.0.sink.streams(self.0.id, files, drive.to_string());
        loop {
            match self.wait() {
                Some(Reply::Answer(OpAnswer::Streams)) => return true,
                Some(Reply::Cancel) | None => return false,
                _ => {}
            }
        }
    }

    /// « Remplacer sur … » about `ask`. Waits; `Some(keep_both)`, or `None` for « Annuler » or
    /// the operation cancelled meanwhile.
    pub fn replace_confirm(&self, ask: ReplaceAsk) -> Option<bool> {
        if self.cancelled() {
            return None;
        }
        self.0.sink.replace_confirm(self.0.id, ask);
        loop {
            match self.wait()? {
                Reply::Answer(OpAnswer::ReplaceConfirm { keep_both, .. }) => {
                    return Some(keep_both);
                }
                Reply::Cancel => return None,
                _ => {}
            }
        }
    }

    /// The next reply; `None` when the service is gone.
    fn wait(&self) -> Option<Reply> {
        let reply = lock(&self.0.replies).recv().ok();
        if self.cancelled() {
            return Some(Reply::Cancel);
        }
        reply
    }
}

#[cfg(all(test, windows))]
impl OpCtl {
    /// What was told last of the progress, once.
    pub(crate) fn told(&self) -> Option<Progress> {
        lock(&self.0.shared.progress).remove(&self.0.id)
    }

    /// Gives `watch` each progress told, on the thread that tells it.
    pub(crate) fn watch(&self, watch: impl Fn(&Progress) + Send + 'static) {
        *lock(&self.0.shared.watch) = Some(Box::new(watch));
    }
}

// (Linux too: the remote operations are tested there, PR 7)
#[cfg(test)]
impl OpCtl {
    /// The last progress told.
    pub(crate) fn last_progress(&self) -> Option<Progress> {
        lock(&self.0.shared.progress).get(&self.0.id).copied()
    }

    /// A handle for a test of a source alone: its conflicts answered by `answer`, the room
    /// question by « Copier quand même ».
    pub(crate) fn answering(
        answer: impl Fn(&[Conflict]) -> Vec<(PathBuf, Resolve)> + Send + Sync + 'static,
    ) -> Self {
        Self::answering_as(false, answer)
    }

    /// A handle whose send back's question (« Renvoyer nginx.conf → vps-prod ») is answered
    /// `back` (`None`: « Annuler »), each question asked noted in `asked`.
    pub(crate) fn answering_back(
        back: Option<Resolve>,
        asked: Arc<Mutex<Vec<(SendBackQuestion, String)>>>,
    ) -> Self {
        Self::make_answering(false, |_| Vec::new(), back, asked)
    }

    /// A handle whose « données annexes » questions are noted in `asked` (files, drive) and
    /// answered « go on ».
    #[cfg(test)]
    pub(crate) fn answering_streams(asked: Arc<Mutex<Vec<(u64, String)>>>) -> Self {
        Self::make_answering_all(
            false,
            |_| Vec::new(),
            None,
            Arc::default(),
            asked,
            Confirms::default(),
        )
    }

    /// A handle whose conflicts are answered by `answer`, and « Remplacer sur … » by `confirm`
    /// (`Some(false)`: « Remplacer », `Some(true)`: « Garder les deux », `None`: « Annuler »),
    /// each one asked noted in `asked`.
    #[cfg(test)]
    pub(crate) fn answering_confirm(
        answer: impl Fn(&[Conflict]) -> Vec<(PathBuf, Resolve)> + Send + Sync + 'static,
        confirm: Option<bool>,
        asked: Arc<Mutex<Vec<ReplaceAsk>>>,
    ) -> Self {
        let confirms = Confirms { confirm, asked };
        Self::make_answering_all(
            false,
            answer,
            None,
            Arc::default(),
            Arc::default(),
            confirms,
        )
    }

    /// [`answering`](Self::answering), for an agent's operation when `quiet`.
    pub(crate) fn answering_as(
        quiet: bool,
        answer: impl Fn(&[Conflict]) -> Vec<(PathBuf, Resolve)> + Send + Sync + 'static,
    ) -> Self {
        Self::make_answering(quiet, answer, None, Arc::default())
    }

    fn make_answering(
        quiet: bool,
        answer: impl Fn(&[Conflict]) -> Vec<(PathBuf, Resolve)> + Send + Sync + 'static,
        back: Option<Resolve>,
        asked: Arc<Mutex<Vec<(SendBackQuestion, String)>>>,
    ) -> Self {
        Self::make_answering_all(
            quiet,
            answer,
            back,
            asked,
            Arc::default(),
            Confirms::default(),
        )
    }

    fn make_answering_all(
        quiet: bool,
        answer: impl Fn(&[Conflict]) -> Vec<(PathBuf, Resolve)> + Send + Sync + 'static,
        back: Option<Resolve>,
        asked: Arc<Mutex<Vec<(SendBackQuestion, String)>>>,
        streams_asked: Arc<Mutex<Vec<(u64, String)>>>,
        confirms: Confirms,
    ) -> Self {
        struct Answers<F> {
            answer: F,
            back: Option<Resolve>,
            asked: Arc<Mutex<Vec<(SendBackQuestion, String)>>>,
            streams_asked: Arc<Mutex<Vec<(u64, String)>>>,
            confirms: Confirms,
            replies: Mutex<Sender<Reply>>,
        }
        impl<F: Fn(&[Conflict]) -> Vec<(PathBuf, Resolve)> + Send + Sync + 'static> OpSink for Answers<F> {
            fn lanes(&self, _: OpId, _: Lanes) {}
            fn conflicts(&self, _: OpId, list: Vec<Conflict>) {
                let given = (self.answer)(&list);
                let _ = lock(&self.replies).send(Reply::Answer(OpAnswer::Conflicts(given)));
            }
            fn room(&self, _: OpId, _: u64, _: u64, _: String) {
                let _ = lock(&self.replies).send(Reply::Answer(OpAnswer::Room(RoomChoice::Anyway)));
            }
            fn send_back(&self, _: OpId, why: SendBackQuestion, free_name: String) {
                lock(&self.asked).push((why, free_name));
                let _ =
                    lock(&self.replies).send(Reply::Answer(OpAnswer::SendBack(self.back.clone())));
            }
            fn streams(&self, _: OpId, files: u64, drive: String) {
                lock(&self.streams_asked).push((files, drive));
                let _ = lock(&self.replies).send(Reply::Answer(OpAnswer::Streams));
            }
            fn replace_confirm(&self, _: OpId, ask: ReplaceAsk) {
                lock(&self.confirms.asked).push(ask);
                let reply = match self.confirms.confirm {
                    Some(keep_both) => Reply::Answer(OpAnswer::ReplaceConfirm {
                        keep_both,
                        dont_ask: false,
                    }),
                    None => Reply::Cancel,
                };
                let _ = lock(&self.replies).send(reply);
            }
            fn done(&self, _: OpId, _: Outcome) {}
            fn bin_check(&self, _: u64, _: Vec<PathBuf>) {}
            fn dest_check(&self, _: u64, _: Option<DestRefused>) {}
            fn rename_check(&self, _: TabId, _: u64, _: Option<String>) {}
        }
        let (send, replies) = mpsc::channel();
        OpCtl(Arc::new(CtlInner {
            id: OpId(1),
            cancel: Arc::default(),
            paused: Arc::default(),
            verify: false,
            quiet,
            shared: Arc::default(),
            sink: Arc::new(Answers {
                answer,
                back,
                asked,
                streams_asked,
                confirms,
                replies: Mutex::new(send),
            }),
            replies: Mutex::new(replies),
        }))
    }
}

/// The French words the engine's errors become, for the cards and the alert line (spec,
/// « L'élévation pour une opération »). Windows' own messages pass as they are.
pub mod words {
    /// What the shell's engine cannot do without a shell window.
    pub const NO_SHELL: &str = "Windows ne peut pas demander les droits sans l'Explorateur.";
    /// The shell's engine left items undone: the person said no to its window.
    pub const ACCESS_DENIED: &str = "Accès refusé.";
    /// A folder into itself, refused by the engine too.
    pub const INTO_ITSELF: &str = "un dossier ne peut pas aller dans lui-même.";
    /// The shell's engine never started.
    pub const STALLED: &str = "Windows ne répond pas.";
    /// An undo would delete for good what the recycle bin does not take: left as it is.
    pub const BIN_REFUSES: &str = "La corbeille ne prend pas cet élément : il est laissé.";
    /// An agent's item for which the bin has no room left.
    pub const BIN_FULL: &str = "La corbeille n'a plus assez de place pour cet élément : il est laissé tel quel. La vider, ou lui donner plus de place, le permettrait.";
    /// An agent's item whose size, or the bin's, is not known: it could push out what the bin holds.
    pub const BIN_UNMEASURED: &str = "Hold n'a pas pu vérifier que la corbeille a la place de cet élément : il est laissé tel quel.";
    /// The shell's engine stopped before this item.
    pub const NOT_DONE: &str = "Windows s'est arrêté avant cet élément : il est laissé tel quel.";
    /// Something in a folder an agent copied, which the copy has not.
    pub const NOT_COPIED: &str = "Cet élément n'a pas été copié : il manque dans la copie de son dossier. L'original est intact.";
    /// A file cut short in an agent's copy, which could not be taken out of it.
    pub const CUT_SHORT: &str = "Cet élément n'a été copié qu'en partie, et ce morceau n'a pas pu être retiré de la copie : ne vous y fiez pas. L'original est intact.";
    /// A move to another volume, of a file that is no longer the one copied, or that a program writes.
    pub const CHANGED_MEANWHILE: &str = "Cet élément a changé pendant le déplacement, ou un programme y écrit encore : l'original reste à sa place, et la copie à destination peut ne pas avoir le changement.";
    /// An undo: the copy of what a move had left where it was.
    pub const LAST_COPY: &str = "L'original de cette copie n'est plus là, ou ne se lit pas : la copie est laissée à sa place.";
    /// An agent's move to another volume of what is or holds a link.
    pub const HAS_LINK: &str = "Cet élément est un lien ou en contient un, qui ne passe pas d'un disque à l'autre : il n'a pas été déplacé.";
    /// An agent's move to another volume that could not copy everything.
    pub const NOT_WHOLE: &str =
        "Tout n'a pas pu être copié sur l'autre disque : rien de cet élément n'a été déplacé.";
    /// An agent's move to another volume whose source did not all go.
    pub const SOURCE_STAYS: &str = "Cet élément est copié en entier à destination, mais l'original n'a pas pu être supprimé en entier : ce qui en reste est à sa place.";
    /// Only the shell's engine can do it, and it would have to ask about a name taken.
    pub const TAKEN: &str = "Un élément porte déjà ce nom dans le dossier de destination, et celui-ci contient un lien ou n'est pas lisible en entier : il est laissé tel quel.";
    /// An agent's item that only the shell's engine can do, when there is no shell.
    pub const NEEDS_EXPLORER: &str =
        "Hold ne peut pas traiter cet élément sans l'Explorateur : il est laissé tel quel.";
    /// A « Remplacer » found another file than the one its question showed.
    pub const NOT_REPLACED: &str =
        "Ce fichier a changé depuis la question : il n'a pas été remplacé.";
    /// A resume found another file at this one's place, come there since Hold stopped (lot 8).
    pub const CAME_SINCE: &str = "Un autre fichier a pris sa place depuis l’arrêt de Hold : il est gardé, et celui-ci n’est pas copié.";
    /// A resume found its journal open: the copy goes on elsewhere.
    pub const CUT_GOING_ON: &str = "Cette copie est déjà en cours dans un autre Hold.";
    /// A resume found its journal unreadable: the cut copy is forgotten.
    pub const CUT_UNREADABLE: &str =
        "Cette copie ne peut plus être reprise : son journal est illisible.";
    /// A resume whose source or destination is not there: nothing is done, the card stays.
    pub fn cut_not_there(path: &str) -> String {
        format!("{path} est introuvable : rien n’a été repris, la copie reste coupée.")
    }
    /// What has that name there has the item's number: the same one by another path, most often.
    pub const LOOKS_THE_SAME: &str = "Cet élément et celui qui porte son nom dans le dossier de destination semblent être le même : il est laissé tel quel.";
    /// A question got no answer for this item.
    pub const NOT_ANSWERED: &str =
        "La question sur cet élément est restée sans réponse : il a été laissé.";
    /// A deletion allowed found another item than the one shown, none, or one it cannot look at.
    pub const NOT_DELETED: &str = "Cet élément n'est plus celui de la demande, ou ne peut pas être vérifié : il n'a pas été supprimé.";
    /// No thread could be started for the operation.
    pub const NO_THREAD: &str = "Hold n'a pas pu lancer l'opération.";

    /// The destination could not be looked at.
    pub const DEST_UNKNOWN: &str = "Impossible de vérifier cette destination.";

    /// Windows' message without the ` (os error 5)` Rust adds, and without its line end.
    pub fn os_text(message: &str) -> String {
        let text = message.trim();
        let text = match text.rfind(" (os error ") {
            Some(at) if text.ends_with(')') => &text[..at],
            _ => text,
        };
        text.trim().to_string()
    }

    /// A move onto another volume whose item could neither reach its place nor go back:
    /// it is in the hidden staging folder `stage`.
    pub fn staged(stage: &std::path::Path) -> String {
        format!(
            "L'élément n'a pas pu être mis à sa place ni revenir : il est dans « {} ».",
            stage.display()
        )
    }

    /// `3 éléments` left to the shell when there is none.
    pub fn left(n: usize) -> String {
        if n == 1 {
            "1 élément".into()
        } else {
            format!("{n} éléments")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Notes what it is asked to carry out.
    #[derive(Default)]
    struct Disk(Mutex<Vec<Work>>);

    impl OpSource for Disk {
        fn lanes(&self, _: &[PathBuf]) -> Lanes {
            Lanes::default()
        }

        fn run(&self, work: &Work, _: &OpCtl) -> Outcome {
            lock(&self.0).push(work.clone());
            Outcome::default()
        }

        fn bin_refused(&self, _: &[PathBuf]) -> Vec<PathBuf> {
            Vec::new()
        }

        fn name_taken(&self, _: &Path) -> Option<String> {
            None
        }
    }

    struct Ends(Mutex<Sender<Outcome>>);

    impl OpSink for Ends {
        fn lanes(&self, _: OpId, _: Lanes) {}
        fn conflicts(&self, _: OpId, _: Vec<Conflict>) {}
        fn room(&self, _: OpId, _: u64, _: u64, _: String) {}
        fn send_back(&self, _: OpId, _: SendBackQuestion, _: String) {}
        fn streams(&self, _: OpId, _: u64, _: String) {}
        fn replace_confirm(&self, _: OpId, _: ReplaceAsk) {}
        fn done(&self, _: OpId, outcome: Outcome) {
            let _ = lock(&self.0).send(outcome);
        }
        fn bin_check(&self, _: u64, _: Vec<PathBuf>) {}
        fn dest_check(&self, _: u64, _: Option<DestRefused>) {}
        fn rename_check(&self, _: TabId, _: u64, _: Option<String>) {}
    }

    #[test]
    fn what_goes_through_a_file_is_never_carried_out() {
        let file = std::env::temp_dir().join(format!("hold-through-{}.txt", std::process::id()));
        std::fs::write(&file, "x").unwrap();
        let disk = Arc::new(Disk::default());
        let (tx, ended) = mpsc::channel();
        let ops = Operations::new(disk.clone(), Arc::new(Ends(Mutex::new(tx))));
        let run = |id: u64, path: PathBuf| {
            ops.start(OpJob {
                id: OpId(id),
                work: Work::NewFolder { path },
                short: true,
                quiet: false,
            });
            ended.recv_timeout(Duration::from_secs(20)).unwrap()
        };
        let out = run(1, file.join("neuf"));
        assert!(
            out.fatal
                .unwrap()
                .ends_with("est un fichier, pas un dossier.")
        );
        assert!(lock(&disk.0).is_empty());
        assert_eq!(run(2, file.with_extension("neuf")).fatal, None);
        assert_eq!(lock(&disk.0).len(), 1);
        std::fs::remove_file(&file).unwrap();
    }

    /// The copies' settings reach the operations: the check as each starts, the speed limit
    /// at once, those under way included.
    #[test]
    fn the_copies_settings_reach_the_operations() {
        struct Seen(Mutex<Vec<(bool, Arc<AtomicU64>)>>);
        impl OpSource for Seen {
            fn lanes(&self, _: &[PathBuf]) -> Lanes {
                Lanes::default()
            }
            fn run(&self, _: &Work, ctl: &OpCtl) -> Outcome {
                lock(&self.0).push((ctl.verify(), ctl.limit_flag()));
                Outcome::default()
            }
            fn bin_refused(&self, _: &[PathBuf]) -> Vec<PathBuf> {
                Vec::new()
            }
            fn name_taken(&self, _: &Path) -> Option<String> {
                None
            }
        }
        let seen = Arc::new(Seen(Mutex::default()));
        let (tx, ended) = mpsc::channel();
        let ops = Operations::new(seen.clone(), Arc::new(Ends(Mutex::new(tx))));
        let run = |id: u64| {
            ops.start(OpJob {
                id: OpId(id),
                work: Work::NewFolder {
                    path: std::env::temp_dir()
                        .join(format!("hold-copies-{}-{id}", std::process::id())),
                },
                short: true,
                quiet: false,
            });
            ended.recv_timeout(Duration::from_secs(20)).unwrap();
        };
        run(1);
        ops.set_copies(Copies {
            speed_limit: Some(20),
            verify: true,
        });
        run(2);
        let seen = lock(&seen.0);
        assert_eq!((seen[0].0, seen[1].0), (false, true));
        // (one counter: a change holds for the operation started before it)
        assert_eq!(seen[0].1.load(Ordering::SeqCst), 20 << 20);
        drop(seen);
        ops.set_copies(Copies::default());
        assert_eq!(ops.shared.limit.load(Ordering::SeqCst), 0);
        for id in [1, 2] {
            let _ = std::fs::remove_dir(
                std::env::temp_dir().join(format!("hold-copies-{}-{id}", std::process::id())),
            );
        }
    }

    /// A look at a destination that ends without an answer, or never starts, still gives one.
    #[test]
    fn a_destination_always_has_an_answer() {
        struct Said(Mutex<Sender<(u64, Option<DestRefused>)>>);
        impl OpSink for Said {
            fn lanes(&self, _: OpId, _: Lanes) {}
            fn conflicts(&self, _: OpId, _: Vec<Conflict>) {}
            fn room(&self, _: OpId, _: u64, _: u64, _: String) {}
            fn send_back(&self, _: OpId, _: SendBackQuestion, _: String) {}
            fn streams(&self, _: OpId, _: u64, _: String) {}
            fn replace_confirm(&self, _: OpId, _: ReplaceAsk) {}
            fn done(&self, _: OpId, _: Outcome) {}
            fn bin_check(&self, _: u64, _: Vec<PathBuf>) {}
            fn dest_check(&self, check: u64, refused: Option<DestRefused>) {
                let _ = lock(&self.0).send((check, refused));
            }
            fn rename_check(&self, _: TabId, _: u64, _: Option<String>) {}
        }
        let (tx, said) = mpsc::channel();
        let ops = Operations::new(Arc::new(Disk::default()), Arc::new(Said(Mutex::new(tx))));
        let job = |check| DestCheckJob {
            check,
            work: Work::NewFolder { path: "x".into() },
        };
        ops.check_dest_with(job(1), |_| panic!("on purpose"));
        let unknown = Some(DestRefused {
            text: words::DEST_UNKNOWN.into(),
            archive: None,
        });
        let next = || said.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(next(), (1, unknown));
        ops.check_dest_with(job(2), |_| None);
        assert_eq!(next(), (2, None));
        assert!(
            said.recv_timeout(Duration::from_millis(50)).is_err(),
            "once"
        );
    }

    #[test]
    fn windows_messages_lose_rust_s_code() {
        assert_eq!(
            words::os_text("Accès refusé. (os error 5)"),
            "Accès refusé."
        );
        assert_eq!(
            words::os_text("Le fichier existe.\r\n"),
            "Le fichier existe."
        );
        assert_eq!(words::left(1), "1 élément");
        assert_eq!(words::left(3), "3 éléments");
    }

    /// A look for a rename's name that ends without an answer still gives one (free), on its
    /// own thread.
    #[test]
    fn a_rename_name_always_has_an_answer() {
        type Got = (TabId, u64, Option<String>, Option<String>);
        struct Said(Mutex<Sender<Got>>);
        impl OpSink for Said {
            fn lanes(&self, _: OpId, _: Lanes) {}
            fn conflicts(&self, _: OpId, _: Vec<Conflict>) {}
            fn room(&self, _: OpId, _: u64, _: u64, _: String) {}
            fn send_back(&self, _: OpId, _: SendBackQuestion, _: String) {}
            fn streams(&self, _: OpId, _: u64, _: String) {}
            fn replace_confirm(&self, _: OpId, _: ReplaceAsk) {}
            fn done(&self, _: OpId, _: Outcome) {}
            fn bin_check(&self, _: u64, _: Vec<PathBuf>) {}
            fn dest_check(&self, _: u64, _: Option<DestRefused>) {}
            fn rename_check(&self, tab: TabId, check: u64, existing: Option<String>) {
                let thread = std::thread::current().name().map(String::from);
                let _ = lock(&self.0).send((tab, check, existing, thread));
            }
        }
        let (tx, said) = mpsc::channel();
        let ops = Operations::new(Arc::new(Disk::default()), Arc::new(Said(Mutex::new(tx))));
        let job = |check| RenameCheckJob {
            tab: TabId(7),
            check,
            to: "x".into(),
        };
        let next = || said.recv_timeout(Duration::from_secs(20)).unwrap();
        let thread = Some("hold-rename-check".to_string());
        let limit = Duration::from_secs(20);
        ops.check_rename_with(job(1), limit, |_| panic!("on purpose"));
        assert_eq!(next(), (TabId(7), 1, None, thread.clone()));
        ops.check_rename_with(job(2), limit, |to| Some(to.display().to_string()));
        assert_eq!(next(), (TabId(7), 2, Some("x".into()), thread.clone()));
        // a look that does not answer in time: free, without waiting for it
        let started = Instant::now();
        ops.check_rename_with(job(3), Duration::from_millis(200), |_| {
            std::thread::sleep(Duration::from_secs(30));
            Some("jamais".into())
        });
        assert_eq!(next(), (TabId(7), 3, None, thread));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
