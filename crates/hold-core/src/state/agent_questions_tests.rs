//! What agents' operations ask the person: a permanent deletion to allow, a conflict, the room.
//! Nothing shows before the person opens it, and what waits holds nobody back.

use std::path::Path;

use super::agent_ops_tests::{act, conflict, copied, copy, did, disk, op, p, rename};
use super::ops_tests::{asked_of, copy_to, ops, running_copy, sample};
use super::*;
use crate::agents::protocol::{AsideWhy, SyncMode};
use crate::compare::{Facts as Seen, Line, Sign, Why};
use crate::keymap::Action;
use crate::ops::touched::Touched;
use crate::ops::view::{ApprovalItem, DialogKind, QuestionView, SyncAskView};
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
fn seen(names: &[&str]) -> Vec<ToDelete> {
    let all = sources(names).into_iter().zip((0..).map(stamp));
    let seen = |(source, seen): (Source, Stamp)| ToDelete {
        real: source.path.clone(),
        source,
        seen,
    };
    all.map(seen).collect()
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
    ops(core).question.and_then(|q| match q {
        QuestionView::Conflict { op, .. }
        | QuestionView::Room { op, .. }
        | QuestionView::SendBack { op, .. }
        | QuestionView::Streams { op, .. }
        | QuestionView::ReplaceConfirm { op, .. }
        | QuestionView::AgentSync(SyncAskView { op, .. })
        | QuestionView::Delete { op, .. } => Some(op),
        QuestionView::UnsentAbandon { .. } => None,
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
            items: [r"D:\y\a.txt", r"D:\y\b.txt"]
                .map(|path| ApprovalItem {
                    path: path.into(),
                    folder: false,
                })
                .into(),
        })
    );
    assert_eq!(ops(&core).asked_by.as_deref(), Some("claude-code"));
    assert!(core.has_question());
    // the buttons of the other windows are not its own
    assert!(
        core.answer_conflict(id, 0, ConflictChoice::Replace, true)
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
        flat: None,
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
    assert!(core.answer_conflict(first, 0, skip, false).is_empty());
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

/// A window of the person covers it: it goes back to the indicator, and « Répondre » opens it. One
/// that came back by itself would take the click or the key meant for that window.
#[test]
fn it_does_not_come_back_by_itself_after_the_person_s_window() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
    act(&mut core, Action::CopyToOther);
    let dialog = core.snapshot().dialog;
    assert_eq!(dialog.as_ref().unwrap().kind, DialogKind::Copy);
    // asked for behind that window: nothing, then nor later
    core.agent_question_open(id);
    assert_eq!(shown(&core), None);
    assert_eq!(core.snapshot().dialog, dialog, "as it was");
    assert!(core.agent_approve(id, true).is_empty(), "not on screen");
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(shown(&core), None);
    // open, then covered by the person's own question
    core.agent_question_open(id);
    assert_eq!(shown(&core), Some(id));
    let mine = running_copy(&mut core, r"E:\S", 1);
    core.on_op_conflicts(mine, vec![conflict("c.txt")]);
    core.agent_question_covered();
    assert_eq!(shown(&core), Some(mine));
    assert_eq!(ops(&core).asked_by, None);
    assert!(core.agent_approve(id, true).is_empty());
    let fx = core.answer_conflict(mine, 0, ConflictChoice::Skip, false);
    assert_eq!(fx.op_answers.len(), 1, "the person's at once");
    core.agent_question_covered();
    assert_eq!(shown(&core), None);
    assert_eq!(op(&core, id).state, AgentOpState::Approval, "it waits");
    core.agent_question_open(id);
    assert_eq!(shown(&core), Some(id));
}

/// Alt F7's window is the person's too.
#[test]
fn the_advanced_search_covers_it() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, seen(&["a.txt"]));
    core.agent_question_open(id);
    core.agent_question_covered();
    assert_eq!(shown(&core), Some(id), "nothing covers it");
    act(&mut core, Action::AdvancedSearch);
    assert!(core.snapshot().advanced.is_some());
    assert_eq!(shown(&core), None);
    core.agent_question_covered();
    core.advanced_cancel();
    assert_eq!(shown(&core), None);
}

#[test]
fn a_password_covers_it() {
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
    core.agent_question_covered();
    assert_eq!(core.snapshot().dialog.unwrap().kind, DialogKind::Password);
    assert_eq!(shown(&core), None);
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(shown(&core), None);
}

/// Two clicks for one conflict: the second is not the answer to the next, whoever copies.
#[test]
fn an_answer_counts_for_the_conflict_it_was_given_for() {
    let (mut core, agent) = with_agent();
    let (its, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(its, disk(1));
    let mine = running_copy(&mut core, r"F:\S", 2);
    for id in [mine, its] {
        core.on_op_conflicts(id, vec![conflict("a.txt"), conflict("b.txt")]);
    }
    let at = |core: &Core| match ops(core).question {
        Some(QuestionView::Conflict { op, at, .. }) => Some((op, at)),
        _ => None,
    };
    for id in [mine, its] {
        core.agent_question_open(its);
        assert_eq!(at(&core), Some((id, 0)));
        let replace = |core: &mut Core, place| {
            core.answer_conflict(id, place, ConflictChoice::Replace, false)
        };
        assert!(replace(&mut core, 1).is_empty());
        assert_eq!(at(&core), Some((id, 0)), "not that one");
        assert!(replace(&mut core, 0).is_empty());
        assert!(replace(&mut core, 0).is_empty());
        assert_eq!(at(&core), Some((id, 1)), "the second is still asked");
        let cancel = core.answer_conflict(id, 0, ConflictChoice::Cancel, false);
        assert!(cancel.is_empty() && at(&core) == Some((id, 1)));
        assert_eq!(replace(&mut core, 1).op_answers.len(), 1);
    }
}

// ---- what waits to be deleted is left alone -----------------------------------------------------

/// Why the operation `id` was refused; `None` when it was not.
fn why(core: &Core, id: OpId) -> Option<String> {
    let op = op(core, id);
    (op.state == AgentOpState::Failed).then(|| op.errors[0].message.clone())
}

fn folder_to_delete(path: &str, real: &str) -> ToDelete {
    let at = p(path);
    let up = crate::path::parent(&at).unwrap();
    let name = crate::path::file_name(&at).unwrap();
    ToDelete {
        source: Source::new(&up, name, true),
        seen: Stamp {
            dir: true,
            ..stamp(1)
        },
        real: p(real),
    }
}

#[test]
fn no_agent_acts_on_what_waits_to_be_deleted() {
    let (mut core, agent) = with_agent();
    let other = core.agent_joined("codex");
    let kept = core.agent_ask_delete(agent, vec![folder_to_delete(r"E:\S", r"E:\S")]);
    for by in [agent, other] {
        let (id, fx) = core.agent_start(by, copy("a.txt", r"E:\S\sous"), true);
        assert!(fx.is_empty());
        let why = why(&core, id).expect("refused");
        assert!(why.contains(r"« E:\S »"), "{why}");
        assert!(why.contains("attend une suppression définitive"), "{why}");
    }
    let (rename, _) = core.agent_start(other, rename(r"E:\S", r"E:\T"), true);
    assert!(why(&core, rename).is_some());
    let (beside, _) = core.agent_start(other, copy("a.txt", r"E:\"), true);
    assert_eq!(why(&core, beside), None);
    // the answer given, it is over
    core.agent_question_open(kept);
    core.agent_approve(kept, false);
    let (id, _) = core.agent_start(other, copy("a.txt", r"E:\S"), true);
    assert_eq!(why(&core, id), None);
}

/// By a link, or another share: only the disk tells, whose caller gives what it found.
#[test]
fn what_waits_to_be_deleted_is_known_by_where_it_is() {
    let (mut core, agent) = with_agent();
    core.agent_ask_delete(agent, vec![folder_to_delete(r"L:\lien\S", r"E:\S")]);
    let work = copy("a.txt", r"M:\ici");
    let real = work.touched().elsewhere(|p, _| {
        let given = p.to_string_lossy();
        given.replace(r"M:\ici", r"E:\S").into()
    });
    let (id, _) = core.agent_start_at(agent, work.clone(), true, real);
    assert!(why(&core, id).is_some());
    let (id, _) = core.agent_start(agent, work, true);
    assert_eq!(why(&core, id), None, "elsewhere");
}

/// The other way round: what is still written cannot be shown as it will be.
#[test]
fn what_is_still_written_is_not_asked_about() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    let ask =
        |core: &mut Core| core.agent_ask_delete(agent, vec![folder_to_delete(r"E:\S", r"E:\S")]);
    let refused = ask(&mut core);
    assert!(why(&core, refused).is_some_and(|w| w.contains("pas encore finie")));
    assert_eq!(core.snapshot().agents.unwrap().asking, 0);
    core.on_op_lanes(id, disk(1));
    core.on_op_done(id, Outcome::default());
    let asked = ask(&mut core);
    assert_eq!(op(&core, asked).state, AgentOpState::Approval);
}

/// An undo writes and moves too.
#[test]
fn an_undo_leaves_what_waits_to_be_deleted() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, rename(r"E:\S\a", r"E:\S\b"), true);
    let done = Done::Renamed {
        from: p(r"E:\S\a"),
        to: p(r"E:\S\b"),
    };
    core.on_op_done(
        id,
        Outcome {
            done: vec![done],
            ..Outcome::default()
        },
    );
    let kept = core.agent_ask_delete(agent, vec![folder_to_delete(r"E:\S", r"E:\S")]);
    let why = |core: &mut Core, by| core.agent_undo(by, id).expect_err("refused");
    assert!(why(&mut core, Some(agent)).contains("avant la fin de cette demande"));
    let said = why(&mut core, None);
    assert!(
        said.contains("« E:\\S »") && said.contains("répondez d'abord"),
        "{said}"
    );
    // the person said yes: nothing is left to answer
    core.agent_question_open(kept);
    core.agent_approve(kept, true);
    assert!(why(&mut core, None).contains("avant la fin de cette demande"));
    core.agent_cancel(Some(agent), kept).unwrap();
    core.on_op_done(kept, cancelled());
    assert!(core.agent_undo(None, id).is_ok());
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
        assert!(core.answer_conflict(id, 0, skip, false).is_empty());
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
    let fx = core.answer_conflict(mine, 0, ConflictChoice::Skip, false);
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
    let fx = core.answer_conflict(id, 0, ConflictChoice::Replace, false);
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
    core.answer_conflict(id, 0, ConflictChoice::Replace, true);
    let other = Conflict {
        source: p(r"D:\autre\A.TXT"),
        ..conflict("A.TXT")
    };
    core.on_op_conflicts(id, vec![other]);
    core.answer_conflict(id, 2, ConflictChoice::Skip, false);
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
    let mut from = ["a.txt", "b.txt"].map(|n| conflict(n).source).to_vec();
    from.push(p(r"D:\autre\A.TXT"));
    assert_eq!(asked_of(&asked), from);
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
    let fx = core.answer_conflict(id, 0, ConflictChoice::Skip, false);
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
            core.answer_conflict(id, 0, ConflictChoice::Cancel, false)
        },
        // answered, not started again yet
        |core, id| {
            core.agent_question_open(id);
            core.answer_conflict(id, 0, ConflictChoice::Skip, false);
            assert_eq!(op(core, id).state, AgentOpState::Waiting);
            core.agent_cancel(None, id).unwrap()
        },
        // the room
        |core, id| {
            core.agent_question_open(id);
            core.answer_conflict(id, 0, ConflictChoice::Skip, false);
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
    core.answer_conflict(answered, 0, ConflictChoice::Skip, false);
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

/// What a Hold without its window looks at before it closes by itself.
#[test]
fn it_is_at_rest_once_nothing_runs_nor_asks() {
    let (mut core, agent) = with_agent();
    assert!(core.at_rest());
    let doomed = core.agent_ask_delete(agent, seen(&["a.txt"]));
    assert!(!core.at_rest(), "a deletion that waits for a yes");
    let _ = core.agent_cancel(Some(agent), doomed);
    assert!(core.at_rest());
    let (copy, _) = asking(&mut core, agent);
    assert!(!core.at_rest(), "a conflict");
    // (stopped, it is over once its thread says so)
    core.agent_left(agent);
    assert!(!core.at_rest());
    core.on_op_done(copy, Outcome::default());
    assert!(core.at_rest());
}

fn seen_as(name: &str, dir: bool, size: u64) -> Option<Seen> {
    Some(Seen {
        name: name.into(),
        dir,
        size,
        modified_ms: 1,
        link: false,
    })
}

fn line(left: Option<Seen>, right: Option<Seen>, base: Sign) -> Line {
    Line {
        folder: "sous".into(),
        left,
        right,
        base,
        why: None,
    }
}

/// `a` only on the left, `b` newer there, `c` newer on the right, `d` a folder only there.
fn plan(mode: SyncMode) -> AgentSync {
    let mut plan = AgentSync::new(r"D:\g".into(), r"E:\d".into(), mode);
    let file = |name| seen_as(name, false, 5);
    plan.add(&line(file("a"), None, Sign::Right));
    plan.add(&line(file("b"), file("B"), Sign::Right));
    plan.add(&line(file("c"), file("c"), Sign::Left));
    plan.add(&line(None, seen_as("d", true, 0), Sign::Left));
    plan
}

fn aside(plan: &AgentSync) -> Vec<(&str, AsideWhy)> {
    plan.aside.iter().map(|a| (&*a.path, a.why)).collect()
}

#[test]
fn what_a_synchronisation_does_is_its_mode_s() {
    let newer = (r"sous\c", AsideWhy::NewerRight);
    let update = plan(SyncMode::Update);
    assert_eq!((update.to_right.len(), update.to_left.len()), (2, 0));
    assert!(update.bin.is_empty());
    assert_eq!(aside(&update), [newer, (r"sous\d", AsideWhy::OnlyRight)]);
    let both = plan(SyncMode::Both);
    assert_eq!((both.to_right.len(), both.to_left.len()), (2, 2));
    assert!(both.aside.is_empty() && both.bin.is_empty());
    // the newer one stays: the left is not surely right
    let mirror = plan(SyncMode::Mirror);
    assert_eq!((mirror.to_right.len(), mirror.to_left.len()), (2, 0));
    assert_eq!(mirror.bin[0].path(), Path::new(r"E:\d\sous\d"));
    assert_eq!(aside(&mirror), [newer]);
}

#[test]
fn a_synchronisation_leaves_what_nothing_settles() {
    let mut plan = AgentSync::new(r"D:\g".into(), r"E:\d".into(), SyncMode::Mirror);
    let file = |name| seen_as(name, false, 5);
    let linked = |name| seen_as(name, true, 0).map(|f| Seen { link: true, ..f });
    let why = |why| Line {
        why: Some(why),
        ..line(file("x"), file("x"), Sign::Differs)
    };
    plan.add(&line(file("="), file("="), Sign::Equal));
    plan.add(&line(file("x"), file("x"), Sign::Differs));
    for w in [
        Why::ContentDiffers,
        Why::KindDiffers,
        Why::LinkDiffers,
        Why::Unreadable,
    ] {
        plan.add(&why(w));
    }
    // a link only one side has is neither copied nor thrown away
    plan.add(&line(linked("l"), None, Sign::Right));
    plan.add(&line(None, linked("m"), Sign::Left));
    assert!(plan.is_empty());
    let whys: Vec<_> = plan.aside.iter().map(|a| a.why).collect();
    let expected = [
        AsideWhy::Size,
        AsideWhy::Contents,
        AsideWhy::FileAndFolder,
        AsideWhy::Link,
        AsideWhy::Unreadable,
        AsideWhy::Link,
        AsideWhy::Link,
    ];
    assert_eq!(whys, expected);
}

/// However it is asked, a synchronisation starts by the person's yes alone.
#[test]
fn a_synchronisation_never_starts_by_itself() {
    let (mut core, agent) = with_agent();
    let sync = plan(SyncMode::Mirror);
    let (id, fx) = core.agent_start(agent, sync.work(), true);
    assert_eq!(op(&core, id).state, AgentOpState::Failed);
    assert!(fx.is_empty());

    let id = core.agent_ask_sync(agent, &sync, Touched::default());
    assert_eq!(op(&core, id).state, AgentOpState::Approval);
    // (out of sight until the person opens it)
    assert_eq!(shown(&core), None);
    assert!(core.agent_approve(id, true).is_empty());
    core.agent_question_open(id);
    assert_eq!(shown(&core), Some(id));
    let fx = core.agent_approve(id, true);
    assert!(!fx.is_empty());
    assert_ne!(op(&core, id).state, AgentOpState::Approval);
}

/// The person is shown everything replaced or thrown away, and the copies' true number.
#[test]
fn a_synchronisation_shows_all_that_goes() {
    let (mut core, agent) = with_agent();
    let mut sync = AgentSync::new(r"D:\g".into(), r"E:\d".into(), SyncMode::Mirror);
    for i in 0..150 {
        let name = |what: &str| seen_as(&format!("{what}{i}"), false, 1);
        sync.add(&line(name("neuf"), None, Sign::Right));
        sync.add(&line(name("vieux"), name("vieux"), Sign::Right));
        sync.add(&line(None, name("trop"), Sign::Left));
    }
    let id = core.agent_ask_sync(agent, &sync, Touched::default());
    core.agent_question_open(id);
    let Some(QuestionView::AgentSync(view)) = ops(&core).question else {
        panic!("the synchronisation");
    };
    let parts: Vec<_> = (view.parts.iter())
        .map(|p| (&*p.what, p.items.len(), p.more))
        .collect();
    let expected = [
        ("300 fichiers, 300\u{a0}o", 100, 50),
        ("150 fichiers", 150, 0),
        ("150 fichiers, 150\u{a0}o", 150, 0),
    ];
    assert_eq!(parts, expected);
    core.agent_approve(id, false);
    let op = op(&core, id);
    assert_eq!(op.state, REFUSED);
}

/// Asked again before the answer, it would be done twice.
#[test]
fn a_synchronisation_is_not_asked_twice() {
    let (mut core, agent) = with_agent();
    let sync = plan(SyncMode::Mirror);
    let first = core.agent_ask_sync(agent, &sync, Touched::default());
    let again = core.agent_ask_sync(agent, &plan(SyncMode::Update), Touched::default());
    let refused = op(&core, again);
    assert_eq!(refused.state, AgentOpState::Failed);
    assert!(refused.errors[0].message.contains("change déjà"));
    assert_eq!(op(&core, first).state, AgentOpState::Approval);
    // answered, it can be
    core.agent_question_open(first);
    core.agent_approve(first, false);
    let after = core.agent_ask_sync(agent, &sync, Touched::default());
    assert_eq!(op(&core, after).state, AgentOpState::Approval);
}

/// What the person allows is what they were shown: what is erased, what each folder holds.
#[test]
fn a_synchronisation_says_what_was_allowed() {
    let mut sync = plan(SyncMode::Mirror);
    sync.bin[0].measured(3, 40);
    sync.erased = sync.replaced().cloned().collect();
    let Work::Sync {
        allowed: Some(allowed),
        ..
    } = sync.work()
    else {
        panic!("a synchronisation allowed");
    };
    assert_eq!(allowed.erased, [PathBuf::from(r"E:\d\sous\B")]);
    assert_eq!(allowed.folders, [(r"E:\d\sous\d".into(), 3, 40)]);
}
