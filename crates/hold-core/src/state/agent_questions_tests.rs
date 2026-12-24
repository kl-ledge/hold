//! What agents' operations ask the person: a permanent deletion to allow, a conflict, the room.
//! Nothing shows before the person opens it, and what waits holds nobody back.

use std::path::Path;

use super::agent_ops_tests::{act, conflict, copied, copy, did, disk, op, p, rename};
use super::ops_tests::{copy_to, ops, running_copy, sample};
use super::*;
use crate::keymap::Action;
use crate::ops::view::{DialogKind, QuestionView};
use crate::ops::{Done, OnConflict, OpId, Outcome, Resolve, Source, Stamp, Work};

const REFUSED: AgentOpState = AgentOpState::Refused;
const CANCELLED: AgentOpState = AgentOpState::Cancelled;

fn sources(names: &[&str]) -> Vec<Source> {
    let source = |n: &&str| Source::new(Path::new(r"D:\y"), n, false);
    names.iter().map(source).collect()
}

fn stamp(size: u64) -> Stamp {
    Stamp {
        dir: false,
        size,
        modified_ms: 0,
        id: None,
    }
}

/// The items of a deletion, each with what it is: no two alike.
fn seen(names: &[&str]) -> Vec<(Source, Stamp)> {
    sources(names).into_iter().zip((0..).map(stamp)).collect()
}

/// A state with an agent, the cursor on a file.
fn with_agent() -> (Core, AgentId) {
    let mut core = sample();
    act(&mut core, Action::Last);
    let agent = core.agent_joined("claude-code");
    (core, agent)
}

/// A copy of the agent to `E:\S`, on disk 1, which asks about `a.txt`; with what asking started.
fn asking(core: &mut Core, agent: AgentId) -> (OpId, Effects) {
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    assert_eq!(core.on_op_lanes(id, disk(1)).op_run, [id]);
    let fx = core.on_op_conflicts(id, vec![conflict("a.txt")]);
    (id, fx)
}

/// The operation whose question is on screen.
fn shown(core: &Core) -> Option<OpId> {
    ops(core).question.map(|q| match q {
        QuestionView::Conflict { op, .. }
        | QuestionView::Room { op, .. }
        | QuestionView::Delete { op, .. } => op,
    })
}

fn given(resolve: Resolve) -> OpAnswer {
    OpAnswer::Conflicts(vec![(p(r"E:\S\a.txt"), resolve)])
}

fn cancelled() -> Outcome {
    Outcome {
        cancelled: true,
        ..Outcome::default()
    }
}

// ---- a permanent deletion -----------------------------------------------------------------------

#[test]
fn nothing_is_deleted_before_the_answer() {
    let (mut core, agent) = with_agent();
    let before = ops(&core);
    let id = core.agent_ask_delete(agent, seen(&["a.txt", "b.txt"]));
    let now = op(&core, id);
    assert_eq!((now.state, now.percent), (AgentOpState::Approval, 0));
    assert_eq!((now.agent, now.place), (agent, Some(p(r"D:\y"))));
    assert_eq!(now.title, "Supprimer : 2 éléments");
    assert!(!now.undoable);
    assert_eq!(ops(&core), before, "nothing on screen");
    assert!(!core.has_question() && !core.has_ops());
    // the queue goes on without it, and no answer counts before the question is shown
    assert!(core.on_op_lanes(id, disk(1)).is_empty());
    assert!(core.agent_approve(id, true).is_empty());
    assert!(core.agent_approve(id, false).is_empty());
    core.agent_question_open(id);
    assert_eq!(
        ops(&core).question,
        Some(QuestionView::Delete {
            op: id,
            count: 2,
            paths: vec![r"D:\y\a.txt".into(), r"D:\y\b.txt".into()],
        })
    );
    assert_eq!(ops(&core).asked_by.as_deref(), Some("claude-code"));
    assert!(core.has_question());
    // the buttons of the other windows are not its own
    assert!(
        core.answer_conflict(id, ConflictChoice::Replace, true)
            .is_empty()
    );
    let anyway = Some(RoomChoice::Anyway);
    assert!(core.answer_room(id, anyway).is_empty());
    assert_eq!(op(&core, id).state, AgentOpState::Approval);
    // nothing runs: quitting asks nothing
    assert!(act(&mut core, Action::Quit).quit);
    assert!(core.agent_approve(id, true).is_empty(), "Hold goes");
}

#[test]
fn refusing_deletes_nothing() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
    core.agent_question_open(id);
    assert!(core.agent_approve(id, false).is_empty());
    let now = op(&core, id);
    assert_eq!(now.state, REFUSED);
    assert!(now.errors.is_empty() && now.results.is_empty() && !now.undoable);
    assert!(!core.has_question());
    // for good
    core.agent_question_open(id);
    assert!(!core.has_question());
    assert!(core.agent_approve(id, true).is_empty());
    assert!(core.agent_cancel(Some(agent), id).is_err());
    assert_eq!(op(&core, id).state, REFUSED);
}

#[test]
fn allowing_starts_under_the_same_number() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, seen(&["a.txt", "b.txt"]));
    // another asked since changes nothing of it
    let other = core.agent_ask_delete(agent, seen(&["c.txt"]));
    assert_ne!(id, other);
    core.agent_question_open(id);
    assert!(core.agent_approve(other, true).is_empty(), "not shown");
    let fx = core.agent_approve(id, true);
    let work = Work::Delete {
        sources: sources(&["a.txt", "b.txt"]),
        // (what the engine compares each with before it goes)
        seen: vec![(p(r"D:\y\a.txt"), stamp(0)), (p(r"D:\y\b.txt"), stamp(1))],
    };
    assert_eq!(
        fx.ops,
        [OpJob {
            id,
            work,
            short: false,
            quiet: true,
        }]
    );
    assert_eq!(op(&core, id).state, AgentOpState::Waiting);
    assert_eq!(op(&core, other).state, AgentOpState::Approval);
    assert!(core.agent_approve(id, true).is_empty(), "once");
    assert!(core.agent_approve(id, false).is_empty());
    assert!(!core.has_question(), "the other one waits to be opened");
    assert_eq!(core.on_op_lanes(id, disk(1)).op_run, [id]);
    core.on_op_done(id, Outcome::default());
    let now = op(&core, id);
    assert_eq!((now.state, now.percent), (AgentOpState::Done, 100));
    assert!(!now.undoable && !ops(&core).can_undo);
}

#[test]
fn a_deletion_withdrawn_is_not_allowed_any_more() {
    let (mut core, agent) = with_agent();
    let other = core.agent_joined("codex");
    for by in [Some(agent), None] {
        let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
        core.agent_question_open(id);
        assert!(core.agent_cancel(Some(other), id).is_err());
        assert!(core.agent_cancel(by, id).unwrap().is_empty());
        assert!(!core.has_question(), "its window closes");
        assert!(core.agent_approve(id, true).is_empty());
        assert_eq!(op(&core, id).state, CANCELLED);
    }
}

/// Whatever the caller, only an answer of the person deletes for good or replaces.
#[test]
fn an_agent_starts_neither_a_deletion_nor_a_replacement() {
    let (mut core, agent) = with_agent();
    let answer = || vec![(p(r"E:\S\a.txt"), Resolve::Replace)];
    let transfer = |on_conflict, answers| Work::Transfer {
        mode: crate::ops::Mode::Copy,
        sources: sources(&["a.txt"]),
        dest: p(r"E:\S"),
        folder: true,
        on_conflict,
        answers,
        asked: Vec::new(),
    };
    let extract = |on_conflict, answers| Work::Extract {
        archive: p(r"D:\y\a.zip"),
        members: Vec::new(),
        base: String::new(),
        dest: p(r"E:\S"),
        folder: true,
        on_conflict,
        answers,
        asked: Vec::new(),
    };
    let unpack = |on_conflict, answers| Work::Unpack {
        archives: vec![p(r"D:\y\a.zip")],
        dest: p(r"E:\S"),
        on_conflict,
        answers,
        asked: Vec::new(),
    };
    let refused = [
        Work::Delete {
            sources: sources(&["a.txt"]),
            seen: Vec::new(),
        },
        // (with what tells each item from another, as after the person's yes)
        Work::Delete {
            sources: sources(&["a.txt"]),
            seen: vec![(p(r"D:\y\a.txt"), stamp(0))],
        },
        transfer(OnConflict::Replace, Vec::new()),
        transfer(OnConflict::Ask, answer()),
        extract(OnConflict::Replace, Vec::new()),
        extract(OnConflict::Ask, answer()),
        unpack(OnConflict::Replace, Vec::new()),
        unpack(OnConflict::Ask, answer()),
    ];
    for work in refused {
        let (id, fx) = core.agent_start(agent, work.clone(), true);
        assert!(fx.is_empty(), "{work:?}");
        let now = op(&core, id);
        assert_eq!(now.state, AgentOpState::Failed);
        assert!(!now.undoable && now.errors.len() == 1);
        core.agent_question_open(id);
        assert!(core.agent_approve(id, true).is_empty());
    }
    assert!(!core.has_ops());
    let keep = transfer(OnConflict::KeepBoth, Vec::new());
    assert_eq!(core.agent_start(agent, keep, true).1.ops.len(), 1);
}

// ---- a conflict, the room -----------------------------------------------------------------------

#[test]
fn an_agent_s_conflict_does_not_open() {
    let (mut core, agent) = with_agent();
    let before = ops(&core);
    let (first, _) = asking(&mut core, agent);
    let (second, _) = asking(&mut core, agent);
    assert_eq!(ops(&core), before);
    assert!(!core.has_question());
    let skip = ConflictChoice::Skip;
    assert!(core.answer_conflict(first, skip, false).is_empty());
    // « Répondre »: the one asked for, not the oldest
    core.agent_question_open(second);
    assert_eq!(shown(&core), Some(second));
    assert_eq!(ops(&core).asked_by.as_deref(), Some("claude-code"));
    core.agent_question_open(first);
    assert_eq!(shown(&core), Some(first));
    assert_eq!(op(&core, second).state, AgentOpState::Asking);
    // nothing to open
    core.agent_question_close();
    core.agent_question_open(OpId(999));
    assert_eq!(shown(&core), None);
}

#[test]
fn it_opens_after_the_person_s_window() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
    act(&mut core, Action::CopyToOther);
    let dialog = core.snapshot().dialog;
    assert_eq!(dialog.as_ref().unwrap().kind, DialogKind::Copy);
    core.agent_question_open(id);
    assert_eq!(shown(&core), None);
    assert_eq!(core.snapshot().dialog, dialog, "as it was");
    assert!(core.agent_approve(id, true).is_empty(), "not on screen");
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(shown(&core), Some(id));
    // and gives way to the person's own question
    let mine = running_copy(&mut core, r"E:\S", 1);
    core.on_op_conflicts(mine, vec![conflict("c.txt")]);
    assert_eq!(shown(&core), Some(mine));
    assert_eq!(ops(&core).asked_by, None);
    assert!(core.agent_approve(id, true).is_empty());
    let fx = core.answer_conflict(mine, ConflictChoice::Skip, false);
    assert_eq!(fx.op_answers.len(), 1, "the person's at once");
    assert_eq!(shown(&core), Some(id));
}

/// Alt F7's window is the person's too.
#[test]
fn it_waits_for_the_advanced_search() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
    core.agent_question_open(id);
    assert_eq!(shown(&core), Some(id));
    act(&mut core, Action::AdvancedSearch);
    assert!(core.snapshot().advanced.is_some());
    assert_eq!(shown(&core), None);
}

#[test]
fn a_password_comes_before_an_agent_s_question() {
    let mut core = super::tests::listed(r"D:\x", vec![super::tests::file("a.zip", 1)]);
    let agent = core.agent_joined("claude-code");
    let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
    act(&mut core, Action::Last);
    let mine = act(&mut core, Action::CheckArchive).ops.remove(0).id;
    core.on_op_lanes(mine, disk(1));
    core.agent_question_open(id);
    core.on_op_done(
        mine,
        Outcome {
            locked: Some(false),
            archive: Some(p(r"D:\x\a.zip")),
            ..Outcome::default()
        },
    );
    assert_eq!(core.snapshot().dialog.unwrap().kind, DialogKind::Password);
    assert_eq!(shown(&core), None);
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(shown(&core), Some(id));
}

#[test]
fn closing_keeps_it_waiting() {
    let (mut core, agent) = with_agent();
    let (id, _) = asking(&mut core, agent);
    let delete = core.agent_ask_delete(agent, seen(&["a.txt"]));
    for (id, state) in [(id, AgentOpState::Asking), (delete, AgentOpState::Approval)] {
        core.agent_question_open(id);
        assert_eq!(shown(&core), Some(id));
        core.agent_question_close();
        assert_eq!(shown(&core), None);
        assert_eq!(op(&core, id).state, state);
        assert!(core.agent_approve(id, true).is_empty());
        let skip = ConflictChoice::Skip;
        assert!(core.answer_conflict(id, skip, false).is_empty());
        core.agent_question_open(id);
        assert_eq!(shown(&core), Some(id));
    }
}

/// A folder asked from outside waits while the question is on screen, not while it waits.
#[test]
fn a_request_from_outside_waits_for_the_question_shown_only() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
    let request = || OpenRequest::Folder(r"E:\photos".into());
    core.agent_question_open(id);
    assert!(core.open_request(request()).list.is_empty());
    assert!(core.take_waiting_requests().list.is_empty());
    core.agent_question_close();
    assert_eq!(core.take_waiting_requests().list.len(), 1);
}

#[test]
fn the_person_s_copy_runs_meanwhile() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    // one on its disk, one behind everything (« File d'attente »)
    let mine = copy_to(&mut core, r"E:\S").id;
    assert!(core.on_op_lanes(mine, disk(1)).op_run.is_empty());
    act(&mut core, Action::CopyToOther);
    let fx = core.dialog_submit(r"F:\S", OnConflict::Ask, true, core.dialog_shown());
    let queued = super::ops_tests::looked(&mut core, fx).ops[0].id;
    assert!(core.on_op_lanes(queued, disk(2)).op_run.is_empty());
    let fx = core.on_op_conflicts(id, vec![conflict("a.txt")]);
    assert_eq!(fx.op_run, [mine]);
    assert!(fx.op_control.is_empty() && fx.op_answers.is_empty());
    let fx = core.on_op_done(mine, Outcome::default());
    assert_eq!(fx.op_run, [queued], "it does not wait for the question");
}

/// The person's own question keeps its disk, as ever.
#[test]
fn the_person_s_question_keeps_its_disk() {
    let (mut core, agent) = with_agent();
    let mine = running_copy(&mut core, r"E:\S", 1);
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    assert!(
        core.on_op_conflicts(mine, vec![conflict("c.txt")])
            .is_empty()
    );
    let fx = core.answer_conflict(mine, ConflictChoice::Skip, false);
    assert!(fx.op_run.is_empty() && fx.op_answers.len() == 1);
    assert!(core.on_op_room(mine, 10, 1, "E:").is_empty());
    assert_eq!(op(&core, id).state, AgentOpState::Waiting);
}

#[test]
fn an_answer_waits_for_the_disk() {
    let (mut core, agent) = with_agent();
    let (id, _) = asking(&mut core, agent);
    let mine = running_copy(&mut core, r"E:\S", 1);
    core.agent_question_open(id);
    // the person may replace: it is not the agent that decides
    let fx = core.answer_conflict(id, ConflictChoice::Replace, false);
    assert!(fx.is_empty(), "the person's copy is not interrupted");
    assert_eq!(op(&core, id).state, AgentOpState::Waiting);
    assert_eq!(shown(&core), None);
    // one that comes since is after it
    let next = copy_to(&mut core, r"E:\S").id;
    core.on_op_lanes(next, disk(1));
    let fx = core.on_op_done(mine, Outcome::default());
    assert_eq!(fx.op_answers, [(id, given(Resolve::Replace))]);
    assert!(fx.op_run.is_empty(), "its thread waits for an answer");
    assert_eq!(op(&core, id).state, AgentOpState::Running);
    // the room asked after it: another question, waiting as the first did
    let fx = core.on_op_room(id, 10, 1, "E:");
    assert_eq!(fx.op_run, [next]);
    assert_eq!(op(&core, id).state, AgentOpState::Asking);
    assert_eq!(shown(&core), None, "it does not open by itself");
    core.on_op_done(next, Outcome::default());
    core.agent_question_open(id);
    let fx = core.answer_room(id, Some(RoomChoice::Anyway));
    assert_eq!(fx.op_answers, [(id, OpAnswer::Room(RoomChoice::Anyway))]);
    let fx = core.on_op_done(id, did(vec![copied("a.txt", r"E:\S")]));
    assert!(fx.op_answers.is_empty());
    assert_eq!(op(&core, id).state, AgentOpState::Done);
}

/// Two answers for one name, of two sources asked about one after the other: a redo gives both, in
/// their order. (A file asked about again has its last one only:
/// `a_file_asked_twice_keeps_its_last_answer`.)
#[test]
fn every_answer_for_a_name_is_kept() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\S", 1);
    core.on_op_conflicts(id, vec![conflict("a.txt"), conflict("b.txt")]);
    core.answer_conflict(id, ConflictChoice::Replace, true);
    let other = Conflict {
        source: p(r"D:\autre\A.TXT"),
        ..conflict("A.TXT")
    };
    core.on_op_conflicts(id, vec![other]);
    core.answer_conflict(id, ConflictChoice::Skip, false);
    let done = did(vec![copied("b.txt", r"E:\S")]);
    core.on_op_done(id, done);
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    let gone = Done::Binned {
        from: p(r"E:\S\b.txt"),
        bin: p(r"E:\$R"),
    };
    core.on_op_done(undo.id, did(vec![gone]));
    let redo = act(&mut core, Action::Redo).ops.remove(0);
    let Work::Transfer { answers, asked, .. } = redo.work else {
        panic!("{redo:?}");
    };
    let mut sources = ["a.txt", "b.txt"].map(|n| conflict(n).source).to_vec();
    sources.push(p(r"D:\autre\A.TXT"));
    assert_eq!(asked, sources);
    let want = [
        (p(r"E:\S\a.txt"), Resolve::Replace),
        (p(r"E:\S\b.txt"), Resolve::Replace),
        (p(r"E:\S\A.TXT"), Resolve::Skip),
    ];
    assert_eq!(answers, want);
}

/// Outside the queue, nothing to wait for.
#[test]
fn a_short_operation_has_its_answer_at_once() {
    let (mut core, agent) = with_agent();
    let mine = running_copy(&mut core, r"D:\S", 1);
    let (id, _) = core.agent_start(agent, rename(r"D:\y\a", r"D:\y\b"), true);
    core.on_op_conflicts(id, vec![conflict("a.txt")]);
    core.agent_question_open(id);
    let fx = core.answer_conflict(id, ConflictChoice::Skip, false);
    assert_eq!(fx.op_answers, [(id, given(Resolve::Skip))]);
    assert_eq!(op(&core, id).state, AgentOpState::Running);
    core.on_op_done(mine, Outcome::default());
}

/// Stopped at any moment, its thread is told and its end is what that says it did.
#[test]
fn stopped_around_its_question_it_ends() {
    let ways: [fn(&mut Core, OpId) -> Effects; 4] = [
        |core, id| core.agent_cancel(None, id).unwrap(),
        |core, id| {
            core.agent_question_open(id);
            core.answer_conflict(id, ConflictChoice::Cancel, false)
        },
        // answered, not started again yet
        |core, id| {
            core.agent_question_open(id);
            core.answer_conflict(id, ConflictChoice::Skip, false);
            assert_eq!(op(core, id).state, AgentOpState::Waiting);
            core.agent_cancel(None, id).unwrap()
        },
        // the room
        |core, id| {
            core.agent_question_open(id);
            core.answer_conflict(id, ConflictChoice::Skip, false);
            core.on_op_room(id, 10, 1, "E:");
            core.agent_question_open(id);
            core.answer_room(id, None)
        },
    ];
    for (n, stop) in ways.into_iter().enumerate() {
        let (mut core, agent) = with_agent();
        let (id, _) = asking(&mut core, agent);
        let mine = running_copy(&mut core, r"E:\S", 1);
        let fx = stop(&mut core, id);
        assert_eq!(fx.op_control, [(id, OpControl::Cancel)], "{n}");
        assert!(fx.op_answers.is_empty() && fx.op_run.is_empty(), "{n}");
        assert!(!core.has_question());
        let fx = core.on_op_done(mine, Outcome::default());
        assert!(fx.op_answers.is_empty() && fx.op_run.is_empty(), "{n}");
        core.on_op_done(
            id,
            Outcome {
                done: vec![copied("a.txt", r"E:\S")],
                ..cancelled()
            },
        );
        let now = op(&core, id);
        assert_eq!(now.state, CANCELLED, "{n}");
        assert!(now.undoable, "{n}: what it did is known");
        assert!(!core.has_ops(), "{n}");
    }
}

#[test]
fn quitting_stops_what_asks() {
    let (mut core, agent) = with_agent();
    let (asks, _) = asking(&mut core, agent);
    let mine = running_copy(&mut core, r"E:\S", 1);
    let delete = core.agent_ask_delete(agent, seen(&["a.txt"]));
    core.agent_question_open(delete);
    act(&mut core, Action::Quit);
    let dialog = core.snapshot().dialog.unwrap();
    assert!(dialog.text.contains("2 opérations."), "{}", dialog.text);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    let cancel = OpControl::Cancel;
    assert!(fx.quit);
    assert_eq!(fx.op_control, [(asks, cancel), (mine, cancel)]);
    assert_eq!(shown(&core), None, "no question while Hold goes");
    assert!(core.agent_approve(delete, true).is_empty());
}

// ---- the agent leaves ---------------------------------------------------------------------------

#[test]
fn an_agent_gone_takes_its_questions() {
    let (mut core, agent) = with_agent();
    let other = core.agent_joined("codex");
    let (asks, _) = asking(&mut core, agent);
    let delete = core.agent_ask_delete(agent, seen(&["a.txt"]));
    let kept = core.agent_ask_delete(other, seen(&["b.txt"]));
    core.agent_question_open(delete);
    let fx = core.agent_left(agent);
    assert_eq!(fx.op_control, [(asks, OpControl::Cancel)]);
    assert!(fx.ops.is_empty());
    assert_eq!(shown(&core), None, "its window closes");
    assert!(core.agent_approve(delete, true).is_empty());
    assert_eq!(op(&core, delete).state, CANCELLED);
    core.on_op_done(asks, cancelled());
    assert_eq!(op(&core, asks).state, CANCELLED);
    assert_eq!(op(&core, kept).state, AgentOpState::Approval);
    // a request of its last moments, read after it left
    let late = core.agent_ask_delete(agent, seen(&["a.txt"]));
    assert_eq!(op(&core, late).state, CANCELLED);
    core.agent_question_open(late);
    assert!(core.agent_approve(late, true).is_empty());
    let (late, fx) = core.agent_start(agent, copy("a.txt", r"F:\S"), true);
    assert!(fx.is_empty());
    let now = op(&core, late);
    assert_eq!((now.state, now.undoable), (CANCELLED, false));
}

#[test]
fn an_agent_gone_leaves_its_running_copy() {
    let (mut core, agent) = with_agent();
    let (runs, _) = core.agent_start(agent, copy("a.txt", r"F:\S"), true);
    core.on_op_lanes(runs, disk(2));
    let (waits, _) = core.agent_start(agent, copy("b.txt", r"F:\S"), true);
    core.on_op_lanes(waits, disk(2));
    // answered, waiting for its disk; and a deletion allowed
    let (answered, _) = asking(&mut core, agent);
    let mine = running_copy(&mut core, r"E:\S", 1);
    core.agent_question_open(answered);
    core.answer_conflict(answered, ConflictChoice::Skip, false);
    let delete = core.agent_ask_delete(agent, seen(&["a.txt"]));
    core.agent_question_open(delete);
    core.agent_approve(delete, true);
    assert!(core.agent_left(agent).is_empty());
    assert_eq!(op(&core, runs).state, AgentOpState::Running);
    for id in [waits, answered, delete] {
        assert_eq!(op(&core, id).state, AgentOpState::Waiting);
    }
    let fx = core.on_op_done(mine, Outcome::default());
    assert_eq!(fx.op_answers, [(answered, given(Resolve::Skip))]);
}

/// The undo the person asked for is the person's: the agent gone, its question stays.
#[test]
fn an_agent_gone_leaves_the_person_s_undo() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, rename(r"D:\y\a", r"D:\y\b"), true);
    let done = Done::Renamed {
        from: p(r"D:\y\a"),
        to: p(r"D:\y\b"),
    };
    core.on_op_done(id, did(vec![done]));
    let (undo, _) = core.agent_undo(None, id).unwrap();
    core.on_op_conflicts(undo, vec![conflict("a.txt")]);
    assert!(core.agent_left(agent).is_empty());
    core.agent_question_open(undo);
    assert_eq!(shown(&core), Some(undo));
}
