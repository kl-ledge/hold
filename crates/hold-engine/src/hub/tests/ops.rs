//! The operations service with a fake engine (lot 3, task 6): lanes, the queue's go,
//! progress, questions, controls, undo, and what the results do to the lists.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hold_core::keymap::Action;
use hold_core::ops::queue::Lanes;
use hold_core::ops::view::CutId;
use hold_core::ops::view::{CardState, DialogKind, OpsWindow, QuestionView};
use hold_core::ops::{
    CutCopy, Done, Mode, OnConflict, OpId, Outcome, Progress, Resolve, Source, Stamp, Step, Work,
};
use hold_core::settings::Copies;
use hold_core::snapshot::{ListingState, Snapshot};
use hold_core::state::{AgentOpState, Conflict, ConflictChoice, Core, Effects, Facts, OpJob};
use hold_core::update::UpdateView;

use super::{Rig, rig, rig_ops};
use crate::hub::FRAME;
use crate::ops::{OpCtl, OpSource};
use crate::watcher::WatchEvent;

/// The file there, of a conflict.
const THERE: Stamp = Stamp {
    dir: false,
    size: 10,
    modified_ms: 0,
    id: Some(7),
};

type Behave = dyn Fn(&Work, &OpCtl) -> Outcome + Send + Sync;

/// What a question got: `None` until answered, then the answer (`None`: cancelled).
type Answered = Mutex<Option<Option<Vec<(PathBuf, Resolve)>>>>;

/// The engine, played by each test: what a run does (`behave`), and the lanes of a path
/// (its drive letter's disk, the network for `\\`).
pub(in crate::hub) struct FakeOps {
    behave: Mutex<Arc<Behave>>,
    /// The works run, with their thread's name, in the order they started.
    pub(in crate::hub) runs: Mutex<Vec<(Work, Option<String>)>>,
    /// The paths whose lanes were asked.
    laned: Mutex<Vec<Vec<PathBuf>>>,
    /// The works running now.
    running: Mutex<Vec<Work>>,
    /// The destinations a gated run may finish for.
    released: Mutex<HashSet<PathBuf>>,
    /// Lanes from the destination only (the last path), for the lanes test.
    dest_lanes: std::sync::atomic::AtomicBool,
    /// The paths whose bin check was asked, with the thread's name.
    bin_asked: Mutex<Vec<(Vec<PathBuf>, Option<String>)>>,
    /// The paths whose name was looked for, with the thread's name. Taken: `pris.xyz`, in any
    /// case, found as `Pris.xyz`.
    pub(in crate::hub) names_asked: Mutex<Vec<(PathBuf, Option<String>)>>,
    /// The copies an earlier Hold left cut off, as the journals give them.
    cut: Mutex<Vec<CutCopy>>,
    /// The threads the cut copies were asked on.
    cut_asked: Mutex<Vec<Option<String>>>,
    /// The journals discarded, with the thread's name.
    discarded: Mutex<Vec<(PathBuf, Option<String>)>>,
    /// Hold is closing, as the engine was told.
    exiting: AtomicBool,
    /// What the engine was told of the closing, in order, with whether a run it holds was already
    /// cancelled then.
    exiting_said: Mutex<Vec<(bool, bool)>>,
    /// The cancel flags of the runs that gave theirs.
    flags: Mutex<Vec<Arc<AtomicBool>>>,
}

impl Default for FakeOps {
    fn default() -> Self {
        Self {
            behave: Mutex::new(Arc::new(|_, _| Outcome::default())),
            runs: Mutex::default(),
            laned: Mutex::default(),
            running: Mutex::default(),
            released: Mutex::default(),
            dest_lanes: std::sync::atomic::AtomicBool::new(false),
            bin_asked: Mutex::default(),
            names_asked: Mutex::default(),
            cut: Mutex::default(),
            cut_asked: Mutex::default(),
            discarded: Mutex::default(),
            exiting: AtomicBool::new(false),
            exiting_said: Mutex::default(),
            flags: Mutex::default(),
        }
    }
}

fn disk_of(p: &Path) -> Option<u32> {
    let s = p.to_string_lossy();
    let c = s.chars().next()?;
    (s.chars().nth(1) == Some(':')).then(|| u32::from(c.to_ascii_uppercase()))
}

impl OpSource for FakeOps {
    fn lanes(&self, paths: &[PathBuf]) -> Lanes {
        self.laned.lock().unwrap().push(paths.to_vec());
        let work_paths: Vec<PathBuf> = if self.dest_lanes.load(Ordering::SeqCst) {
            paths.last().cloned().into_iter().collect()
        } else {
            paths.to_vec()
        };
        let mut disks: Vec<u32> = work_paths.iter().filter_map(|p| disk_of(p)).collect();
        disks.sort_unstable();
        disks.dedup();
        Lanes {
            disks,
            network: work_paths
                .iter()
                .any(|p| p.to_string_lossy().starts_with(r"\\")),
            connections: Vec::new(),
        }
    }

    fn run(&self, work: &Work, ctl: &OpCtl) -> Outcome {
        let thread = std::thread::current().name().map(String::from);
        self.runs.lock().unwrap().push((work.clone(), thread));
        self.running.lock().unwrap().push(work.clone());
        let behave = self.behave.lock().unwrap().clone();
        let outcome = behave(work, ctl);
        self.running.lock().unwrap().retain(|w| w != work);
        outcome
    }

    fn bin_refused(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let thread = std::thread::current().name().map(String::from);
        self.bin_asked
            .lock()
            .unwrap()
            .push((paths.to_vec(), thread));
        paths
            .iter()
            .filter(|p| p.to_string_lossy().ends_with("b.txt"))
            .cloned()
            .collect()
    }
    fn name_taken(&self, path: &Path) -> Option<String> {
        let thread = std::thread::current().name().map(String::from);
        self.names_asked
            .lock()
            .unwrap()
            .push((path.to_path_buf(), thread));
        let taken = hold_core::path::file_name(path)?.to_lowercase() == "pris.xyz";
        taken.then(|| "Pris.xyz".to_string())
    }

    fn exiting(&self, yes: bool) {
        self.exiting.store(yes, Ordering::SeqCst);
        let flags = self.flags.lock().unwrap();
        let cancelled = flags.iter().any(|f| f.load(Ordering::SeqCst));
        self.exiting_said.lock().unwrap().push((yes, cancelled));
    }

    fn interrupted(&self) -> Vec<CutCopy> {
        let thread = std::thread::current().name().map(String::from);
        self.cut_asked.lock().unwrap().push(thread);
        self.cut.lock().unwrap().clone()
    }

    fn discard(&self, journal: &Path) {
        let thread = std::thread::current().name().map(String::from);
        (self.discarded.lock().unwrap()).push((journal.to_path_buf(), thread));
    }
}

impl FakeOps {
    pub(in crate::hub) fn behave(
        &self,
        f: impl Fn(&Work, &OpCtl) -> Outcome + Send + Sync + 'static,
    ) {
        *self.behave.lock().unwrap() = Arc::new(f);
    }

    fn laned_count(&self) -> usize {
        self.laned.lock().unwrap().len()
    }
}

/// The destination of a transfer.
fn dest(work: &Work) -> PathBuf {
    match work {
        Work::Transfer { dest, .. } => dest.clone(),
        _ => PathBuf::new(),
    }
}

/// Waits until `ok`, 10 s at most.
fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "{what} in time");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Rig {
    /// Runs `f` on the state, waits until it is applied, and gives the operations it started.
    fn start(
        &self,
        f: impl FnOnce(&mut hold_core::state::Core) -> Effects + Send + 'static,
    ) -> Vec<OpId> {
        let ids = Arc::new(Mutex::new(Vec::new()));
        let out = ids.clone();
        self.hub.intent_wait(move |core| {
            let fx = f(core);
            out.lock()
                .unwrap()
                .extend(fx.ops.iter().map(|j: &OpJob| j.id));
            fx
        });
        ids.lock().unwrap().clone()
    }

    /// The cursor on `name` of the left list, then F5 with `dest` typed: the copy's id.
    fn copy(&self, name: &str, dest: &str) -> OpId {
        let (name, dest) = (name.to_string(), dest.to_string());
        let ids = self.start(move |core| {
            let mut fx = Effects::default();
            for _ in 0..10 {
                if core.snapshot().panes[0].tab.cursor_name.as_deref() == Some(name.as_str()) {
                    break;
                }
                fx.merge(core.act(Action::Down, 10, 1));
            }
            fx.merge(core.act(Action::CopyToOther, 10, 1));
            fx.merge(core.dialog_submit(&dest, OnConflict::Ask, false, core.dialog_shown()));
            // (its destination will do: `archives.rs` has the look at it)
            for job in std::mem::take(&mut fx.dest_checks) {
                fx.merge(core.on_dest_check(job.check, None));
            }
            fx
        });
        ids[0]
    }

    fn snap(&self) -> Snapshot {
        self.hub.snapshot()
    }

    fn card_state(&self, id: OpId) -> Option<CardState> {
        let ops = self.snap().ops;
        ops.cards
            .iter()
            .chain(ops.waiting.iter())
            .find(|c| c.id == id)
            .map(|c| c.state)
    }
}

/// A run that waits until its destination is released, then copies `name` there.
fn gated(fake: &Arc<FakeOps>) {
    let me = Arc::downgrade(fake);
    fake.behave(move |work, ctl| {
        let to = dest(work);
        loop {
            let Some(fake) = me.upgrade() else {
                break;
            };
            if ctl.cancelled() || fake.released.lock().unwrap().contains(&to) {
                break;
            }
            drop(fake);
            std::thread::sleep(Duration::from_millis(5));
        }
        Outcome {
            cancelled: ctl.cancelled(),
            ..Outcome::default()
        }
    });
}

#[test]
fn runs_by_lanes_from_core_rule() {
    let r = rig(None);
    r.ready();
    r.ops.dest_lanes.store(true, Ordering::SeqCst);
    gated(&r.ops);
    let e1 = r.copy("a.txt", r"E:\un");
    let e2 = r.copy("b.txt", r"E:\deux");
    let f = r.copy("rapport.xyz", r"F:\trois");
    let running = |dest: &str| {
        r.ops
            .running
            .lock()
            .unwrap()
            .iter()
            .any(|w| self::dest(w) == Path::new(dest))
    };
    let end = Instant::now() + Duration::from_secs(10);
    while !(running(r"E:\un") && running(r"F:\trois")) {
        assert!(
            Instant::now() < end,
            "the copies to E: and F: under way: {:?} {:?} {:?}",
            r.ops.running.lock().unwrap(),
            r.snap().ops,
            r.ops.laned.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(!running(r"E:\deux"), "the same disk waits");
    assert_eq!(r.card_state(e2), Some(CardState::Waiting));
    r.ops
        .released
        .lock()
        .unwrap()
        .insert(PathBuf::from(r"E:\un"));
    until("the second copy to E: starts once the first ends", || {
        running(r"E:\deux")
    });
    r.ops
        .released
        .lock()
        .unwrap()
        .extend([PathBuf::from(r"E:\deux"), PathBuf::from(r"F:\trois")]);
    until("all done", || r.ops.running.lock().unwrap().is_empty());
    let _ = (e1, f);
}

/// An agent's copy goes through the service as the person's: its progress and its end come back,
/// the check and the speed limit of the settings hold for it, and the copies window stays closed.
#[test]
fn an_agent_s_copy_runs_out_of_sight() {
    let r = rig(None);
    r.ready();
    let seen = Arc::new(Mutex::new(None));
    let (told, fake) = (seen.clone(), Arc::downgrade(&r.ops));
    r.ops.behave(move |work, ctl| {
        *told.lock().unwrap() = Some((ctl.verify(), ctl.limit_flag().load(Ordering::SeqCst)));
        ctl.progress(Progress {
            bytes: 40,
            total_bytes: 100,
            ..Progress::default()
        });
        let to = dest(work);
        while (fake.upgrade()).is_some_and(|f| !f.released.lock().unwrap().contains(&to)) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Outcome {
            done: vec![Done::Copied {
                from: PathBuf::from(r"D:\y\a.txt"),
                to: hold_core::path::join(&to, "a.txt"),
                made: None,
            }],
            ..Outcome::default()
        }
    });
    r.start(|_| Effects {
        copies: Some(Copies {
            speed_limit: Some(20),
            verify: true,
        }),
        ..Effects::default()
    });
    let ids = r.start(|core| {
        let agent = core.agent_joined("claude-code");
        let work = Work::Transfer {
            mode: Mode::Copy,
            sources: vec![Source::new(Path::new(r"D:\y"), "a.txt", false)],
            dest: PathBuf::from(r"E:\un"),
            folder: true,
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        };
        core.agent_start(agent, work, true).1
    });
    let hub = r.hub.handle();
    let now = || hub.read(|core| core.agent_op(ids[0])).flatten().unwrap();
    until("its progress", || now().percent == 40);
    assert_eq!(*seen.lock().unwrap(), Some((true, 20 << 20)));
    // (past the time a card takes to show)
    std::thread::sleep(Duration::from_millis(800));
    let shown = r.snap().ops;
    assert_eq!(shown.window, OpsWindow::Closed);
    assert!(shown.cards.is_empty());
    r.ops
        .released
        .lock()
        .unwrap()
        .insert(PathBuf::from(r"E:\un"));
    until("its end", || now().state == AgentOpState::Done);
    assert!(now().undoable && !r.snap().ops.can_undo);
}

/// The copy an agent asks of `D:\y\a.txt` to `E:\agent`.
fn agent_copy(r: &Rig) -> OpId {
    let ids = r.start(|core| {
        let agent = core.agent_joined("claude-code");
        let work = Work::Transfer {
            mode: Mode::Copy,
            sources: vec![Source::new(Path::new(r"D:\y"), "a.txt", false)],
            dest: PathBuf::from(r"E:\agent"),
            folder: true,
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        };
        core.agent_start(agent, work, true).1
    });
    ids[0]
}

fn agent_state(r: &Rig, id: OpId) -> AgentOpState {
    let now = r.hub.handle().read(move |core| core.agent_op(id));
    now.flatten().expect("the operation is kept").state
}

/// The agent's copy asks about a name; the person's go on until their destination is released.
/// Gives what the agent's copy got.
fn agent_asks(fake: &Arc<FakeOps>) -> Arc<Answered> {
    let answered = Arc::new(Mutex::new(None));
    let (got, me) = (answered.clone(), Arc::downgrade(fake));
    fake.behave(move |work, ctl| {
        let to = dest(work);
        if to == Path::new(r"E:\agent") {
            let facts = Facts {
                size: 10,
                modified_ms: 0,
            };
            let answer = ctl.ask(vec![Conflict {
                source: PathBuf::from(r"D:\a.txt"),
                name: "a.txt".into(),
                folder: to,
                new: facts,
                existing: facts,
                there: THERE,
                mismatched: false,
                free_name: "a (2).txt".into(),
                limit: None,
            }]);
            let cancelled = answer.is_none();
            *got.lock().unwrap() = Some(answer);
            return Outcome {
                cancelled,
                ..Outcome::default()
            };
        }
        let released = |f: Arc<FakeOps>| f.released.lock().unwrap().contains(&to);
        while !ctl.cancelled() && me.upgrade().is_some_and(|f| !released(f)) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Outcome {
            cancelled: ctl.cancelled(),
            ..Outcome::default()
        }
    });
    answered
}

/// An agent's conflict holds nobody back: the person's copy to the same disk runs while it waits,
/// then ends before the answer reaches the agent's thread, which ends too.
#[test]
fn an_agent_s_conflict_waits_beside_the_person_s_copy() {
    let r = rig(None);
    r.ready();
    let answered = agent_asks(&r.ops);
    let id = agent_copy(&r);
    let state = || agent_state(&r, id);
    until("its question", || state() == AgentOpState::Asking);
    assert!(r.snap().ops.question.is_none());
    let mine = r.copy("a.txt", r"E:\un");
    let runs = || {
        let running = r.ops.running.lock().unwrap();
        running.iter().any(|w| dest(w) == Path::new(r"E:\un"))
    };
    until("the person's copy under way", runs);
    r.hub.intent_wait(move |core| {
        core.agent_question_open(id);
        core.answer_conflict(id, 0, ConflictChoice::Replace, false)
    });
    assert_eq!(state(), AgentOpState::Waiting);
    std::thread::sleep(Duration::from_millis(100));
    assert!(answered.lock().unwrap().is_none(), "the disk is taken");
    assert!(runs(), "and the person's copy goes on");
    let to = PathBuf::from(r"E:\un");
    r.ops.released.lock().unwrap().insert(to);
    until("its end", || state() == AgentOpState::Done);
    let given = vec![(PathBuf::from(r"E:\agent\a.txt"), Resolve::Replace)];
    assert_eq!(*answered.lock().unwrap(), Some(Some(given)));
    assert_ne!(mine, id);
}

/// Stopped, or Hold closing, no thread is left waiting: neither for the answer, nor, answered, for
/// the disk.
#[test]
fn an_agent_s_question_never_keeps_its_thread() {
    for (answer, quit) in [(false, false), (true, false), (false, true), (true, true)] {
        let r = rig(None);
        r.ready();
        let answered = agent_asks(&r.ops);
        let id = agent_copy(&r);
        let state = || agent_state(&r, id);
        until("its question", || state() == AgentOpState::Asking);
        r.copy("a.txt", r"E:\un");
        if answer {
            until("the person's copy under way", || {
                r.ops.running.lock().unwrap().len() == 2
            });
            r.hub.intent_wait(move |core| {
                core.agent_question_open(id);
                core.answer_conflict(id, 0, ConflictChoice::Skip, false)
            });
            assert_eq!(state(), AgentOpState::Waiting);
        }
        if quit {
            r.hub.intent_wait(|core| core.act(Action::Quit, 10, 1));
            r.hub.intent_wait(|core| {
                core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown())
            });
            assert!(r.hub.close_ops(Duration::from_secs(20)));
        } else {
            r.hub
                .intent_wait(move |core| core.agent_cancel(None, id).unwrap());
            until("its end", || state() == AgentOpState::Cancelled);
        }
        assert_eq!(*answered.lock().unwrap(), Some(None));
        let released = &r.ops.released;
        released.lock().unwrap().insert(PathBuf::from(r"E:\un"));
    }
}

#[test]
fn progress_throttled_to_10_per_second() {
    let r = rig(None);
    r.ready();
    r.ops.behave(|_, ctl| {
        let start = Instant::now();
        let mut n = 0u64;
        while start.elapsed() < Duration::from_secs(1) {
            n += 1;
            ctl.progress(Progress {
                bytes: n,
                total_bytes: 1_000_000,
                ..Progress::default()
            });
            std::thread::sleep(Duration::from_micros(200));
        }
        Outcome::default()
    });
    r.settle(Duration::from_millis(100));
    let before = r.app.published.load(Ordering::SeqCst);
    let started = Instant::now();
    let id = r.copy("a.txt", r"E:\un");
    until("the copy under way", || {
        !r.ops.running.lock().unwrap().is_empty()
    });
    until("the copy over", || r.ops.running.lock().unwrap().is_empty());
    let published = r.app.published.load(Ordering::SeqCst) - before;
    let secs = started.elapsed().as_secs_f64();
    // ten ticks a second, the intents of its start and end, and the window that opens
    assert!(
        (published as f64) <= secs * 10.0 + 6.0,
        "{published} snapshots in {secs:.2} s"
    );
    let _ = id;
}

/// Each change is looked at: a window of the person that covers an agent's question sends it back to
/// the indicator, though nobody drew it in between.
#[test]
fn a_window_of_the_person_sends_an_agent_s_question_back() {
    let r = rig(None);
    r.ready();
    let _answered = agent_asks(&r.ops);
    let id = agent_copy(&r);
    until("its question", || {
        agent_state(&r, id) == AgentOpState::Asking
    });
    let open = move |core: &mut Core| {
        core.agent_question_open(id);
        Effects::default()
    };
    r.hub.intent_wait(open);
    assert!(r.snap().ops.question.is_some());
    r.hub
        .intent_wait(|core| core.act(Action::AdvancedSearch, 10, 1));
    r.hub.intent_wait(|core| {
        core.advanced_cancel();
        Effects::default()
    });
    assert_eq!(r.snap().ops.question, None);
    assert_eq!(agent_state(&r, id), AgentOpState::Asking);
    r.hub.intent_wait(open);
    assert!(r.snap().ops.question.is_some());
}

#[test]
fn question_blocks_op_thread_not_hub() {
    let r = rig(None);
    r.ready();
    let answered = Arc::new(Mutex::new(None));
    let got = answered.clone();
    r.ops.behave(move |_, ctl| {
        let conflict = Conflict {
            source: PathBuf::from(r"D:\a.txt"),
            name: "a.txt".into(),
            folder: PathBuf::from(r"E:\un"),
            new: Facts {
                size: 10,
                modified_ms: 0,
            },
            existing: Facts {
                size: 12,
                modified_ms: 0,
            },
            there: THERE,
            mismatched: false,
            free_name: "a (2).txt".into(),
            limit: None,
        };
        let answer = ctl.ask(vec![conflict]);
        let cancelled = answer.is_none();
        *got.lock().unwrap() = Some(answer);
        Outcome {
            cancelled,
            ..Outcome::default()
        }
    });
    let id = r.copy("a.txt", r"E:\un");
    r.until(|s| matches!(s.ops.question, Some(QuestionView::Conflict { op, .. }) if op == id));
    // the hub goes on: an intent is applied while the operation waits
    let t = Instant::now();
    r.hub.intent_wait(|core| core.act(Action::Down, 10, 1));
    assert!(t.elapsed() < Duration::from_secs(10));
    assert!(answered.lock().unwrap().is_none(), "the thread still waits");
    assert_eq!(r.card_state(id), Some(CardState::Asking));
    answered_resumes(&r, id, &answered);
}

/// The answer reaches the waiting thread, which ends.
fn answered_resumes(r: &Rig, id: OpId, answered: &Answered) {
    r.hub
        .intent(move |core| core.answer_conflict(id, 0, ConflictChoice::Skip, false));
    until("the answer", || answered.lock().unwrap().is_some());
    assert_eq!(
        answered.lock().unwrap().clone().unwrap(),
        Some(vec![(PathBuf::from(r"E:\un\a.txt"), Resolve::Skip)])
    );
    r.until(|s| s.ops.question.is_none());
}

#[test]
fn answer_resumes_op() {
    // (in `question_blocks_op_thread_not_hub`, on the same operation)
    question_blocks_op_thread_not_hub();
}

#[test]
fn closing_during_question_cancels() {
    let r = rig(None);
    r.ready();
    let answered = Arc::new(Mutex::new(None));
    let got = answered.clone();
    r.ops.behave(move |_, ctl| {
        let answer = ctl.room(5_000, 10, "E:");
        *got.lock().unwrap() = Some(answer);
        Outcome {
            cancelled: answer.is_none(),
            ..Outcome::default()
        }
    });
    let id = r.copy("a.txt", r"E:\un");
    r.until(|s| matches!(s.ops.question, Some(QuestionView::Room { op, .. }) if op == id));
    // Alt F4: « Des copies sont en cours », then « Quitter quand même »
    r.hub.intent_wait(|core| core.act(Action::Quit, 10, 1));
    assert_eq!(r.snap().dialog.map(|d| d.kind), Some(DialogKind::Quit));
    assert!(!r.hub.quitting());
    r.hub
        .intent_wait(|core| core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown()));
    until("the question given up", || {
        answered.lock().unwrap().is_some()
    });
    assert_eq!(*answered.lock().unwrap(), Some(None));
    assert!(r.app.quit.load(Ordering::SeqCst));
    assert!(r.hub.quitting());
    assert!(
        r.hub.close_ops(Duration::from_secs(20)),
        "every thread ended"
    );
}

/// The pill during a copy: the person is asked, then the copy is seen ended before anything is
/// installed, and nothing starts behind it.
#[test]
fn an_update_waits_for_what_is_being_written() {
    let r = rig(None);
    r.ready();
    let version = || "0.9.0".to_string();
    r.hub.intent_wait(move |core| {
        core.set_update(UpdateView::Ready { version: version() });
        Effects::default()
    });
    // (a slow share: it stops a while after it was told to)
    let stops = Arc::new(AtomicBool::new(false));
    let now = stops.clone();
    r.ops.behave(move |_, ctl| {
        while !(ctl.cancelled() && now.load(Ordering::SeqCst)) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Outcome {
            cancelled: true,
            ..Outcome::default()
        }
    });
    r.copy("a.txt", r"E:\un");
    until("the copy", || r.ops.runs.lock().unwrap().len() == 1);
    let installs = || r.app.installs.load(Ordering::SeqCst);

    r.hub.intent_wait(|core| core.install_update());
    assert_eq!(r.snap().dialog.map(|d| d.kind), Some(DialogKind::Quit));
    assert_eq!(installs(), 0);
    r.hub
        .intent_wait(|core| core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown()));
    assert_eq!(installs(), 1);
    assert!(!r.hub.quitting(), "its window does not close by itself");
    assert!(!r.hub.agents_may_connect());
    let short = Duration::from_millis(50);
    assert!(!r.hub.close_ops(short), "still writing");
    stops.store(true, Ordering::SeqCst);
    assert!(r.hub.close_ops(Duration::from_secs(20)));

    // what is asked from then on is not started
    r.ops.behave(|_, _| Outcome::default());
    r.copy("b.txt", r"E:\deux");
    assert!(r.hub.close_ops(Duration::from_secs(20)));
    assert_eq!(r.ops.runs.lock().unwrap().len(), 1);

    // not installed after all
    r.hub.reopen_ops();
    r.hub
        .intent_wait(move |core| core.update_put_off(version()));
    assert!(r.hub.agents_may_connect());
    r.copy("c.txt", r"E:\trois");
    until("the copy", || r.ops.runs.lock().unwrap().len() == 2);
}

#[test]
fn a_hub_dropped_during_a_question_lets_its_thread_go() {
    let r = rig(None);
    r.ready();
    let answered = Arc::new(Mutex::new(None));
    let got = answered.clone();
    r.ops.behave(move |_, ctl| {
        let answer = ctl.room(5_000, 10, "E:");
        *got.lock().unwrap() = Some(answer);
        Outcome::default()
    });
    let id = r.copy("a.txt", r"E:\un");
    r.until(|s| matches!(s.ops.question, Some(QuestionView::Room { op, .. }) if op == id));
    drop(r);
    until("the question given up", || {
        answered.lock().unwrap().is_some()
    });
    assert_eq!(*answered.lock().unwrap(), Some(None));
}

#[test]
fn pause_resume_cancel_reach_tracker() {
    let r = rig(None);
    r.ready();
    let seen = Arc::new(Mutex::new(Vec::<bool>::new()));
    let log = seen.clone();
    r.ops.behave(move |_, ctl| {
        let paused = ctl.pause_flag();
        let cancel = ctl.cancel_flag();
        while !cancel.load(Ordering::SeqCst) {
            let p = paused.load(Ordering::SeqCst);
            let mut log = log.lock().unwrap();
            if log.last() != Some(&p) {
                log.push(p);
            }
            drop(log);
            std::thread::sleep(Duration::from_millis(2));
        }
        Outcome {
            cancelled: true,
            ..Outcome::default()
        }
    });
    let id = r.copy("a.txt", r"E:\un");
    until("running", || seen.lock().unwrap().as_slice() == [false]);
    r.hub.intent(move |core| core.op_pause(id));
    until("paused", || {
        seen.lock().unwrap().as_slice() == [false, true]
    });
    r.hub.intent(move |core| core.op_resume(id));
    until("resumed", || {
        seen.lock().unwrap().as_slice() == [false, true, false]
    });
    r.hub.intent(move |core| core.op_cancel(id));
    until("cancelled", || r.ops.running.lock().unwrap().is_empty());
    r.until(|s| {
        s.ops
            .cards
            .iter()
            .all(|c| c.id != id || c.state == CardState::Cancelled)
    });
}

#[test]
fn undo_runs_inverse_through_queue() {
    let r = rig(None);
    r.ready();
    r.ops.behave(|work, _| match work {
        Work::Transfer { sources, dest, .. } => Outcome {
            done: sources
                .iter()
                .map(|s| Done::Copied {
                    from: s.path.clone(),
                    to: dest.join(&s.name),
                    made: None,
                })
                .collect(),
            ..Outcome::default()
        },
        Work::Steps(steps) => Outcome {
            done: steps
                .iter()
                .filter_map(|s| match s {
                    Step::Recycle(p, _) => Some(Done::Binned {
                        from: p.clone(),
                        bin: PathBuf::from(r"E:\$Recycle.Bin\$R1.txt"),
                    }),
                    _ => None,
                })
                .collect(),
            ..Outcome::default()
        },
        _ => Outcome::default(),
    });
    r.copy("a.txt", r"E:\un");
    r.until(|s| s.ops.can_undo);
    let laned = r.ops.laned_count();
    let undo = r.start(|core| core.act(Action::Undo, 10, 1));
    assert_eq!(undo.len(), 1);
    until("the undo run", || r.ops.runs.lock().unwrap().len() == 2);
    let (work, _) = r.ops.runs.lock().unwrap()[1].clone();
    assert_eq!(
        work,
        Work::Steps(vec![Step::Recycle(
            PathBuf::from(r"E:\un").join("a.txt"),
            None
        )])
    );
    assert!(
        r.ops.laned_count() > laned,
        "the undo of a copy waits for its lanes"
    );
    r.until(|s| s.ops.can_redo);
}

#[test]
fn instant_ops_on_worker_not_queue() {
    let r = rig(None);
    r.ready();
    r.ops.behave(|work, _| match work {
        Work::NewFolder { path } => Outcome {
            done: vec![Done::Created { path: path.clone() }],
            ..Outcome::default()
        },
        _ => Outcome::default(),
    });
    let ids = r.start(|core| {
        let mut fx = core.act(Action::NewFolder, 10, 1);
        fx.merge(core.dialog_submit("neuf", OnConflict::Ask, false, core.dialog_shown()));
        fx
    });
    assert_eq!(ids.len(), 1);
    until("the folder made", || r.ops.runs.lock().unwrap().len() == 1);
    let (work, thread) = r.ops.runs.lock().unwrap()[0].clone();
    assert_eq!(
        work,
        Work::NewFolder {
            path: PathBuf::from(r"D:\x\neuf")
        }
    );
    assert_eq!(thread.as_deref(), Some("hold-op"));
    assert_eq!(r.ops.laned_count(), 0, "no lanes, no queue");
    made_feeds_undo_and_cursor(&r);
}

/// What the folder made did: it can be undone, and the cursor goes on it when the watch
/// brings it.
fn made_feeds_undo_and_cursor(r: &Rig) {
    r.until(|s| s.ops.can_undo);
    until("D:\\x watched", || {
        r.disk
            .notify(r"D:\x", WatchEvent::Names(vec!["neuf".into()]))
    });
    r.until(|s| s.panes[0].tab.cursor_name.as_deref() == Some("neuf"));
}

#[test]
fn results_feed_undo_and_cursor() {
    // (in `instant_ops_on_worker_not_queue`, on the folder it made)
    instant_ops_on_worker_not_queue();
}

#[test]
fn ops_forget_sizes_of_touched_folders() {
    let r = rig(None);
    let s = r.ready();
    let tab = s.panes[0].tab.id;
    // `sous` weighs 1,2 Mo once Space walked it
    r.hub.intent(|core| core.act(Action::Down, 10, 1));
    r.hub.intent(|core| core.act(Action::Mark, 10, 1));
    let size_of_sous = || {
        let v = r.hub.snapshot().panes[0].tab.clone();
        r.hub
            .rows(tab, v.generation, 1, 1)
            .ok()
            .map(|p| p.rows[0].2.clone())
    };
    until("the size of sous", || {
        size_of_sous().as_deref() == Some("1,2\u{a0}Mo")
    });
    r.ops.behave(|_, _| Outcome {
        done: vec![Done::Copied {
            from: PathBuf::from(r"E:\un\a.txt"),
            to: PathBuf::from(r"D:\x\sous\profond\a.txt"),
            made: None,
        }],
        ..Outcome::default()
    });
    r.hub.intent(|core| core.act(Action::UnmarkAll, 10, 1));
    let id = r.copy("a.txt", r"D:\x\sous\profond");
    r.until(|s| {
        s.ops
            .cards
            .iter()
            .all(|c| c.id != id || c.state == CardState::Done)
    });
    // (lot 3, task 8: forgotten, then walked again since it is in the list)
    until("sous walked again", || {
        r.disk.walks.load(Ordering::SeqCst) == 2
    });
    until("the size of sous back", || {
        size_of_sous().as_deref() == Some("1,2\u{a0}Mo")
    });
    assert_eq!(r.snap().panes[0].tab.listing, ListingState::Ready);
}

#[test]
fn the_bin_is_checked_off_the_intents_thread_and_the_window_says_what_it_refuses() {
    let r = rig(None);
    r.ready();
    r.hub.intent_wait(|core| {
        let mut fx = core.act(Action::Down, 10, 1);
        fx.merge(core.act(Action::Down, 10, 1));
        fx.merge(core.act(Action::MarkNoSize, 10, 1)); // a.txt
        fx.merge(core.act(Action::MarkNoSize, 10, 1)); // b.txt
        fx.merge(core.act(Action::Delete, 10, 1));
        fx
    });
    r.until(|s| s.dialog.as_ref().is_some_and(|d| d.names == ["b.txt"]));
    let asked = r.ops.bin_asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1.as_deref(), Some("hold-bin-check"));
}

/// The real engine, on folders of the test's own in the temp folder.
#[cfg(windows)]
mod on_disk {
    use std::sync::mpsc::{self, Receiver};

    use hold_core::settings::Settings;
    use hold_core::state::{Core, Env};

    use super::super::App;
    use super::*;
    use crate::hub::{FRAME, Hub, HubConfig};
    use crate::windows::{WinDirs, WinOps, WinSizes, WinWatch};

    /// The real engine, noting what it did: the test takes its own items back out of the
    /// recycle bin.
    struct Noted {
        on: WinOps,
        done: Mutex<Vec<Done>>,
    }

    impl Default for Noted {
        fn default() -> Self {
            let nowhere = std::env::temp_dir().join("hold-hub-nowhere");
            let temp = crate::temp::TempDir::new(nowhere, 0, 0);
            Self {
                on: WinOps::new(crate::archives::Tables::new(), temp),
                done: Mutex::default(),
            }
        }
    }

    impl OpSource for Noted {
        fn lanes(&self, paths: &[PathBuf]) -> Lanes {
            self.on.lanes(paths)
        }

        fn run(&self, work: &Work, ctl: &OpCtl) -> Outcome {
            let outcome = self.on.run(work, ctl);
            self.done
                .lock()
                .unwrap()
                .extend(outcome.done.iter().cloned());
            outcome
        }

        fn bin_refused(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
            self.on.bin_refused(paths)
        }

        fn name_taken(&self, path: &Path) -> Option<String> {
            self.on.name_taken(path)
        }
    }

    impl Noted {
        /// Removes for good what is still in the bin of what it sent there.
        fn take_out_of_bin(&self) {
            for d in self.done.lock().unwrap().iter() {
                if let Done::Binned { bin, .. } = d {
                    if bin.is_dir() {
                        let _ = std::fs::remove_dir_all(bin);
                    } else {
                        let _ = std::fs::remove_file(bin);
                    }
                    if let Some(info) = hold_win::ops::recycle::info_record_of(bin) {
                        let _ = std::fs::remove_file(info);
                    }
                }
            }
        }

        fn binned(&self, from: &Path) -> bool {
            self.done
                .lock()
                .unwrap()
                .iter()
                .any(|d| matches!(d, Done::Binned { from: f, .. } if f == from))
        }
    }

    struct Real {
        hub: Hub,
        noted: Arc<Noted>,
        snapshots: Receiver<Snapshot>,
    }

    impl Real {
        fn new(home: &Path) -> Self {
            let (tx, rx) = mpsc::channel();
            let app = Arc::new(App {
                snapshots: Mutex::new(tx),
                published: std::sync::atomic::AtomicUsize::new(0),
                opened: Mutex::new(Vec::new()),
                quit: AtomicBool::new(false),
                installs: std::sync::atomic::AtomicUsize::new(0),
                agents: std::sync::atomic::AtomicUsize::new(0),
                logs: Mutex::new(Vec::new()),
                launched: Mutex::new(Vec::new()),
                edited: Mutex::new(Vec::new()),
            });
            let noted = Arc::new(Noted::default());
            let core = Core::new(Settings::default(), home.to_path_buf(), Env::plain());
            let hub = Hub::new(
                core,
                Arc::new(WinDirs),
                app,
                HubConfig {
                    remote: None,
                    settings: None,
                    trace: false,
                    started: Instant::now(),
                    frame: FRAME,
                    icons: None,
                    archives: None,
                    sizes: Arc::new(WinSizes),
                    watch: Some(Arc::new(WinWatch)),
                    ops: Some(noted.clone()),
                    clipboard: None,
                    menus: None,
                    previews: None,
                    kept_sizes: None,
                    tags: None,
                    kept_olds: None,
                    berth: None,
                    search: None,
                    facts: None,
                    git: None,
                    finder: None,
                    measurer: None,
                },
            );
            hub.intent(Core::start);
            Self {
                hub,
                noted,
                snapshots: rx,
            }
        }

        fn until(&self, what: &str, secs: u64, ok: impl Fn(&Snapshot) -> bool) -> Snapshot {
            let end = Instant::now() + Duration::from_secs(secs);
            loop {
                let left = end.saturating_duration_since(Instant::now());
                let s = self
                    .snapshots
                    .recv_timeout(left)
                    .unwrap_or_else(|_| panic!("{what} in time ({secs} s at most)"));
                if ok(&s) {
                    return s;
                }
            }
        }
    }

    /// How long a step that writes and sends to the Recycle Bin may take, in seconds. Hold sets no
    /// limit there: on a loaded machine the shell's bin alone was seen to take over 60 s for three
    /// files, while the same suite ended in 105 s.
    const DISK: u64 = 180;

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_real_copy_of_200_files_with_a_conflict_answered_then_undone() {
        let root = std::env::temp_dir().join(format!("hold-ops-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _swept = crate::windows::bin_sweep::BinSweep::new(&root);
        let (src, dst) = (root.join("src"), root.join("dst"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        for i in 0..200 {
            std::fs::write(src.join(format!("f{i:03}.txt")), format!("neuf {i}")).unwrap();
        }
        std::fs::write(dst.join("f000.txt"), "ancien").unwrap();
        let real = Real::new(&src);
        real.until("the listing", 30, |s| {
            s.panes[0].tab.listing == ListingState::Ready && s.panes[0].tab.row_count == 201
        });
        let to = dst.to_string_lossy().into_owned();
        real.hub.intent(move |core| {
            let mut fx = core.act(Action::MarkAll, 10, 1);
            fx.merge(core.act(Action::CopyToOther, 10, 1));
            fx.merge(core.dialog_submit(&to, OnConflict::Ask, false, core.dialog_shown()));
            fx
        });
        let s = real.until("the conflict", 60, |s| s.ops.question.is_some());
        let Some(QuestionView::Conflict { op, text, .. }) = s.ops.question else {
            panic!("a conflict");
        };
        assert!(text.starts_with("« f000.txt » existe déjà dans "), "{text}");
        real.hub
            .intent(move |core| core.answer_conflict(op, 0, ConflictChoice::Replace, false));
        real.until("the copy done", 120, |s| s.ops.can_undo);
        let mut expected: Vec<String> = (0..200).map(|i| format!("f{i:03}.txt")).collect();
        expected.sort();
        assert_eq!(names_in(&dst), expected);
        assert_eq!(
            std::fs::read_to_string(dst.join("f000.txt")).unwrap(),
            "neuf 0"
        );
        if !real.noted.binned(&dst.join("f000.txt")) {
            eprintln!(
                "NOT RUN: the undo part needs this user's Recycle Bin on the drive of {} (the replaced file was not kept there)",
                root.display()
            );
            real.noted.take_out_of_bin();
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        real.hub.intent(|core| core.act(Action::Undo, 10, 1));
        real.until("the undo done", 120, |s| s.ops.can_redo);
        let left = names_in(&dst);
        let old = std::fs::read_to_string(dst.join("f000.txt")).ok();
        real.noted.take_out_of_bin();
        drop(real);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(left, ["f000.txt"], "the copies went to the bin");
        assert_eq!(old.as_deref(), Some("ancien"), "the old file came back");
    }

    /// Ctrl Y gives « Remplacer » again to the files the question showed, and to them only: one that
    /// changed since is asked about, alone, though « Faire de même » had answered for it.
    #[test]
    fn a_redo_asks_about_a_file_that_changed_since_the_answer() {
        const FILES: [&str; 3] = ["a.txt", "b.txt", "c.txt"];
        for (action, changed) in [
            (Action::CopyToOther, true),
            (Action::CopyToOther, false),
            (Action::MoveToOther, true),
            (Action::MoveToOther, false),
        ] {
            let what = format!("{action:?} {changed}");
            let root = std::env::temp_dir().join(format!("hold-ops-redo-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let _swept = crate::windows::bin_sweep::BinSweep::new(&root);
            let (src, dst) = (root.join("src"), root.join("dst"));
            for (dir, text) in [(&src, "neuf"), (&dst, "ancien")] {
                std::fs::create_dir_all(dir).unwrap();
                for name in FILES {
                    std::fs::write(dir.join(name), text).unwrap();
                }
            }
            let there = || FILES.map(|n| std::fs::read_to_string(dst.join(n)).unwrap_or_default());
            let real = Real::new(&src);
            real.until("the listing", 30, |s| {
                s.panes[0].tab.listing == ListingState::Ready && s.panes[0].tab.row_count == 4
            });
            let to = dst.to_string_lossy().into_owned();
            real.hub.intent(move |core| {
                let mut fx = core.act(Action::MarkAll, 10, 1);
                fx.merge(core.act(action, 10, 1));
                fx.merge(core.dialog_submit(&to, OnConflict::Ask, false, core.dialog_shown()));
                fx
            });
            let s = real.until("the conflict", 60, |s| s.ops.question.is_some());
            let Some(QuestionView::Conflict { op, .. }) = s.ops.question else {
                panic!("{what}: a conflict");
            };
            real.hub
                .intent(move |core| core.answer_conflict(op, 0, ConflictChoice::Replace, true));
            real.until("the operation done", DISK, |s| s.ops.can_undo);
            assert_eq!(there(), ["neuf"; 3], "{what}");
            if !real.noted.binned(&dst.join("b.txt")) {
                eprintln!("NOT RUN: a_redo_asks_about_a_file_that_changed..., no recycle bin");
                real.noted.take_out_of_bin();
                let _ = std::fs::remove_dir_all(&root);
                return;
            }
            real.hub.intent(|core| core.act(Action::Undo, 10, 1));
            real.until("the undo done", DISK, |s| s.ops.can_redo);
            assert_eq!(there(), ["ancien"; 3], "{what}");
            if changed {
                std::fs::write(dst.join("b.txt"), "de la personne").unwrap();
            }
            real.hub.intent(|core| core.act(Action::Redo, 10, 1));
            let s = real.until("the redo asks, or ends", DISK, |s| {
                s.ops.question.is_some() || s.ops.can_undo
            });
            let asked = match s.ops.question {
                Some(QuestionView::Conflict {
                    op,
                    at,
                    text,
                    for_rest,
                    ..
                }) => {
                    assert_eq!(for_rest, None, "{what}: one file");
                    real.hub.intent(move |core| {
                        core.answer_conflict(op, at, ConflictChoice::Skip, false)
                    });
                    real.until("the redo done", DISK, |s| s.ops.can_undo);
                    Some(text)
                }
                _ => None,
            };
            let there = there();
            real.noted.take_out_of_bin();
            drop(real);
            let _ = std::fs::remove_dir_all(&root);
            let b = if changed { "de la personne" } else { "neuf" };
            assert_eq!(there, ["neuf", b, "neuf"], "{what}");
            assert_eq!(asked.is_some(), changed, "{what}");
            assert!(asked.is_none_or(|t| t.starts_with("« b.txt » existe déjà dans ")));
        }
    }

    /// « Remplacer » chosen beforehand: a redo replaces again what the first time replaced, without a
    /// question, and asks about a file changed since, or that came where there was none.
    #[test]
    fn a_redo_of_a_replace_chosen_beforehand_asks_about_what_changed() {
        for (action, changed) in [
            (Action::CopyToOther, true),
            (Action::CopyToOther, false),
            (Action::MoveToOther, true),
            (Action::MoveToOther, false),
        ] {
            let what = format!("{action:?} {changed}");
            let root = std::env::temp_dir().join(format!("hold-ops-rule-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let _swept = crate::windows::bin_sweep::BinSweep::new(&root);
            let (src, dst) = (root.join("src"), root.join("dst"));
            // (a file against a folder is kept beside it, without a question)
            std::fs::create_dir_all(&src).unwrap();
            std::fs::create_dir_all(dst.join("mixte")).unwrap();
            for name in ["a.txt", "b.txt", "c.txt", "mixte"] {
                std::fs::write(src.join(name), "neuf").unwrap();
            }
            for name in ["a.txt", "b.txt"] {
                std::fs::write(dst.join(name), "ancien").unwrap();
            }
            let read = |n: &str| std::fs::read_to_string(dst.join(n)).unwrap_or_default();
            let there = || ["a.txt", "b.txt", "c.txt", "mixte (2)"].map(read);
            let real = Real::new(&src);
            real.until("the listing", 30, |s| {
                s.panes[0].tab.listing == ListingState::Ready && s.panes[0].tab.row_count == 5
            });
            let to = format!("{}\\", dst.to_string_lossy());
            real.hub.intent(move |core| {
                let mut fx = core.act(Action::MarkAll, 10, 1);
                fx.merge(core.act(action, 10, 1));
                fx.merge(core.dialog_submit(&to, OnConflict::Replace, false, core.dialog_shown()));
                fx
            });
            real.until("the operation done", DISK, |s| s.ops.can_undo);
            assert_eq!(there(), ["neuf"; 4], "{what}");
            if !real.noted.binned(&dst.join("b.txt")) {
                eprintln!("NOT RUN: a_redo_of_a_replace_chosen..., no recycle bin");
                real.noted.take_out_of_bin();
                let _ = std::fs::remove_dir_all(&root);
                return;
            }
            let mut asked = Vec::new();
            // (twice: the second undo and redo know what the first ones did)
            for round in 0..2 {
                real.hub.intent(|core| core.act(Action::Undo, 10, 1));
                real.until("the undo done", DISK, |s| s.ops.can_redo);
                let kept = if changed && round == 1 {
                    ["ancien", "de la personne", "aussi", ""]
                } else {
                    ["ancien", "ancien", "", ""]
                };
                assert_eq!(there(), kept, "{what} {round}");
                if changed && round == 0 {
                    std::fs::write(dst.join("b.txt"), "de la personne").unwrap();
                    std::fs::write(dst.join("c.txt"), "aussi").unwrap();
                }
                real.hub.intent(|core| core.act(Action::Redo, 10, 1));
                let mut seen = None;
                loop {
                    let s = real.until("the redo asks, or ends", DISK, |s| {
                        s.ops.can_undo
                            || matches!(&s.ops.question, Some(QuestionView::Conflict { at, .. })
                                if Some(*at) != seen)
                    });
                    let Some(QuestionView::Conflict { op, at, text, .. }) = s.ops.question else {
                        break;
                    };
                    seen = Some(at);
                    asked.push(text.split(" existe").next().unwrap().to_string());
                    real.hub.intent(move |core| {
                        core.answer_conflict(op, at, ConflictChoice::Skip, false)
                    });
                }
                let kept = match changed {
                    true => ["neuf", "de la personne", "aussi", "neuf"],
                    false => ["neuf"; 4],
                };
                assert_eq!(there(), kept, "{what} {round}, redone");
            }
            real.noted.take_out_of_bin();
            drop(real);
            let _ = std::fs::remove_dir_all(&root);
            // (once: the answer « Ignorer » is given again the second time)
            let want: &[&str] = if changed {
                &["« b.txt »", "« c.txt »"]
            } else {
                &[]
            };
            assert_eq!(asked, want, "{what}");
        }
    }

    /// What is taken for the file of its name at the destination is left: the person's card says so,
    /// and stays.
    #[test]
    fn a_file_that_looks_like_itself_is_told_to_the_person() {
        for (action, detail) in [
            (Action::CopyToOther, "1 élément non copié"),
            (Action::MoveToOther, "1 élément non déplacé"),
        ] {
            let root = std::env::temp_dir().join(format!("hold-ops-same-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let _swept = crate::windows::bin_sweep::BinSweep::new(&root);
            let (src, dst) = (root.join("src"), root.join("dst"));
            std::fs::create_dir_all(&src).unwrap();
            std::fs::create_dir_all(&dst).unwrap();
            std::fs::write(src.join("a.txt"), "un").unwrap();
            std::fs::write(src.join("b.txt"), "deux").unwrap();
            std::fs::hard_link(src.join("a.txt"), dst.join("a.txt")).unwrap();
            let real = Real::new(&src);
            real.until("the listing", 30, |s| {
                s.panes[0].tab.listing == ListingState::Ready && s.panes[0].tab.row_count == 3
            });
            let to = format!("{}\\", dst.to_string_lossy());
            real.hub.intent(move |core| {
                let mut fx = core.act(Action::MarkAll, 10, 1);
                fx.merge(core.act(action, 10, 1));
                fx.merge(core.dialog_submit(&to, OnConflict::Ask, false, core.dialog_shown()));
                fx
            });
            let s = real.until("the end", 60, |s| s.ops.can_undo);
            let left = (names_in(&src), names_in(&dst));
            drop(real);
            let _ = std::fs::remove_dir_all(&root);
            let [card] = &s.ops.cards[..] else {
                panic!("one card: {:?}", s.ops.cards);
            };
            assert_eq!(
                (card.state, card.detail.as_str()),
                (CardState::Errors, detail)
            );
            assert!(card.close, "it stays until « Fermer »");
            let [one] = &card.errors[..] else {
                panic!("one error: {card:?}");
            };
            assert_eq!(one.name, "a.txt");
            assert_eq!(one.message, crate::ops::words::LOOKS_THE_SAME);
            assert!(left.0.contains(&"a.txt".to_string()), "{left:?}");
            assert_eq!(left.1, ["a.txt", "b.txt"]);
        }
    }

    /// By hand: Windows' window for the rights opens; say no, and the copy ends in error
    /// with « Accès refusé. ».
    #[test]
    #[ignore = "opens Windows' window for administrator rights: run by hand"]
    fn a_copy_into_program_files_declined_ends_in_access_denied() {
        let root = std::env::temp_dir().join(format!("hold-ops-elevate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _swept = crate::windows::bin_sweep::BinSweep::new(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("hold-essai.txt"), "x").unwrap();
        let real = Real::new(&root);
        real.until("the listing", 30, |s| {
            s.panes[0].tab.listing == ListingState::Ready && s.panes[0].tab.row_count == 2
        });
        real.hub.intent(|core| {
            let mut fx = core.act(Action::Down, 10, 1);
            fx.merge(core.act(Action::CopyToOther, 10, 1));
            fx.merge(core.dialog_submit(
                r"C:\Program Files",
                OnConflict::Ask,
                false,
                core.dialog_shown(),
            ));
            fx
        });
        let s = real.until("the copy in error", 300, |s| {
            s.ops.cards.iter().any(|c| c.state == CardState::Errors)
        });
        let _ = std::fs::remove_dir_all(&root);
        let card = s
            .ops
            .cards
            .iter()
            .find(|c| c.state == CardState::Errors)
            .unwrap();
        assert_eq!(card.errors[0].message, "Accès refusé.", "{card:?}");
    }
}

#[test]
fn a_request_kept_opens_once_the_dialog_closes() {
    use hold_core::open_request::OpenRequest;
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.act(Action::NewFolder, 10, 1));
    r.until(|s| s.dialog.is_some());
    r.hub
        .intent(|core| core.open_request(OpenRequest::Select(r"D:\x\sous".into())));
    r.hub
        .intent_wait(|core| core.open_request(OpenRequest::Folder(r"D:\x\sous".into())));
    let s = r.hub.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 1, "they wait");
    assert!(s.dialog.is_some());
    r.hub.intent(|core| core.dialog_cancel(core.dialog_shown()));
    let s = r.until(|s| {
        let pane = &s.panes[0];
        pane.tabs.len() == 2 && pane.tab.listing == ListingState::Ready
    });
    assert_eq!(s.panes[0].tab.path, r"D:\x\sous");
}

#[test]
fn a_file_asked_in_a_filtered_folder_still_read_is_found() {
    use hold_core::open_request::OpenRequest;
    let r = rig(None);
    r.ready();
    let (open, gate) = std::sync::mpsc::channel();
    *r.disk.gate.lock().unwrap() = Some(gate);
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\grand"));
    r.until(|s| s.panes[0].tab.row_count > 1);
    r.hub.intent(move |core| core.quick_filter(tab, "f1"));
    r.hub
        .intent_wait(|core| core.open_request(OpenRequest::Select(r"D:\grand\f450".into())));
    // (every reading goes on)
    drop(open);
    r.until(|s| {
        let tab = &s.panes[0].tab;
        tab.listing == ListingState::Ready && tab.cursor_name.as_deref() == Some("f450")
    });
}

/// A copy an earlier Hold left cut off (lot 8): its journal is looked for at the start, off the
/// intents' thread, and reaches the state; « Abandonner » takes it back to the engine.
#[test]
fn a_copy_cut_by_an_earlier_hold_reaches_the_state_and_its_discard_the_engine() {
    let journal = PathBuf::from(r"C:\réglages\journal\1234-1700000000000-1.jrn");
    let fake = FakeOps::default();
    fake.cut.lock().unwrap().push(CutCopy {
        journal: journal.clone(),
        mode: Mode::Copy,
        sources: vec![PathBuf::from(r"D:\x\photos")],
        dest: PathBuf::from(r"E:\sauvegarde"),
        files: 1248,
        done: 812,
        cut_ms: 1_766_656_680_000,
        verify: false,
    });
    let r = rig_ops(Default::default(), None, FRAME, None, fake);
    r.ready();
    // (the state has it once its « Abandonner » sends the journal back)
    until("the cut copy in the state, then discarded", || {
        r.hub.intent_wait(|core| core.cut_discard(CutId(1)));
        !r.ops.discarded.lock().unwrap().is_empty()
    });
    let asked = r.ops.cut_asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        vec![Some("hold-cut".to_string())],
        "asked once, on its thread"
    );
    let discarded = r.ops.discarded.lock().unwrap().clone();
    assert_eq!(discarded, vec![(journal, Some("hold-cut".to_string()))]);
    // forgotten: a second « Abandonner » sends nothing
    r.hub.intent_wait(|core| core.cut_discard(CutId(1)));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(r.ops.discarded.lock().unwrap().len(), 1);
}

/// Closing Hold tells the engine before it cancels, so that the copies it stops keep their journal
/// (decision 129); Hold that stays after all takes it back.
#[test]
fn closing_hold_tells_the_engine_before_it_cancels_the_copies() {
    let r = rig(None);
    r.ready();
    let me = Arc::downgrade(&r.ops);
    r.ops.behave(move |_, ctl| {
        if let Some(fake) = me.upgrade() {
            fake.flags.lock().unwrap().push(ctl.cancel_flag());
        }
        while !ctl.cancelled() {
            std::thread::sleep(Duration::from_millis(2));
        }
        Outcome {
            cancelled: true,
            ..Outcome::default()
        }
    });
    let id = r.copy("a.txt", r"E:\un");
    until("the copy running", || {
        r.card_state(id) == Some(CardState::Running) && !r.ops.flags.lock().unwrap().is_empty()
    });
    assert!(
        r.hub.close_ops(Duration::from_secs(20)),
        "every thread ended"
    );
    // told while the copy was not cancelled yet
    assert_eq!(*r.ops.exiting_said.lock().unwrap(), vec![(true, false)]);
    r.hub.reopen_ops();
    let said = r.ops.exiting_said.lock().unwrap().clone();
    assert_eq!(
        said.iter().map(|s| s.0).collect::<Vec<_>>(),
        vec![true, false]
    );
}
