//! The operations agents ask for: they share the person's queue, and leave the person's screen,
//! marks, windows and undo history alone.

use std::path::{Path, PathBuf};

use super::ops_tests::{THERE, advance, clocked, copy_to, ops, running_copy, sample};
use super::tests::{tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::ops::queue::Lanes;
use crate::ops::view::{DialogKind, OpsWindow, QuestionView};
use crate::ops::{Done, Failure, Mode, OnConflict, OpId, Outcome, Progress, Source, Stamp, Step};
use crate::ops::{Resolve, Work};
use crate::path;
use crate::snapshot::Snapshot;

pub(super) fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

pub(super) fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// The copy of `D:\y\<name>` to `dest`.
pub(super) fn copy(name: &str, dest: &str) -> Work {
    Work::Transfer {
        mode: Mode::Copy,
        sources: vec![Source::new(Path::new(r"D:\y"), name, false)],
        dest: p(dest),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    }
}

/// What the copy of `D:\y\<name>` to `dest` did.
pub(super) fn copied(name: &str, dest: &str) -> Done {
    Done::Copied {
        from: path::join(Path::new(r"D:\y"), name),
        to: path::join(Path::new(dest), name),
        made: None,
    }
}

pub(super) fn rename(from: &str, to: &str) -> Work {
    Work::Rename {
        from: p(from),
        to: p(to),
    }
}

fn renamed(from: &str, to: &str) -> Done {
    Done::Renamed {
        from: p(from),
        to: p(to),
    }
}

pub(super) fn did(done: Vec<Done>) -> Outcome {
    Outcome {
        done,
        ..Outcome::default()
    }
}

pub(super) fn disk(n: u32) -> Lanes {
    Lanes {
        disks: vec![n],
        network: false,
        connections: Vec::new(),
    }
}

pub(super) fn conflict(name: &str) -> Conflict {
    let facts = Facts {
        size: 1,
        modified_ms: 0,
    };
    Conflict {
        source: path::join(Path::new(r"D:\"), name),
        name: name.into(),
        folder: p(r"E:\S"),
        new: facts,
        existing: facts,
        there: THERE,
        mismatched: false,
        free_name: format!("{name} (2)"),
        limit: None,
    }
}

pub(super) fn op(core: &Core, id: OpId) -> AgentOp {
    core.agent_op(id).expect("the operation is kept")
}

/// A rename of the agent, done.
fn rename_done(core: &mut Core, agent: AgentId, from: &str, to: &str) -> OpId {
    let (id, _) = core.agent_start(agent, rename(from, to), true);
    core.on_op_done(id, did(vec![renamed(from, to)]));
    id
}

/// The names of the entries marked in the active tab.
fn marked(core: &Core) -> Vec<String> {
    core.agent_status().panes[0].marked.clone()
}

// ---- the queue ------------------------------------------------------------------------------

#[test]
fn an_agent_s_copy_takes_the_same_queue() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let agent = core.agent_joined("claude-code");
    let mine = running_copy(&mut core, r"E:\S", 1);
    let (id, fx) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    assert_ne!(id, mine);
    assert_eq!(
        fx.ops,
        [OpJob {
            id,
            work: copy("a.txt", r"E:\S"),
            short: false,
            quiet: true,
        }]
    );
    assert!(core.on_op_lanes(id, disk(1)).op_run.is_empty());
    assert_eq!(op(&core, id).state, AgentOpState::Waiting);
    // another disk: beside it
    let (other, _) = core.agent_start(agent, copy("b.txt", r"F:\S"), true);
    assert_eq!(core.on_op_lanes(other, disk(2)).op_run, [other]);
    let fx = core.on_op_done(mine, Outcome::default());
    assert_eq!(fx.op_run, [id], "the person's is over");
    core.on_op_progress(
        id,
        Progress {
            bytes: 30,
            total_bytes: 100,
            ..Progress::default()
        },
    );
    let now = op(&core, id);
    assert_eq!((now.state, now.percent), (AgentOpState::Running, 30));
    assert_eq!((now.agent, now.title.as_str()), (agent, r"a.txt → E:\S"));
    // and the person's waits for the agent's
    let next = copy_to(&mut core, r"E:\S");
    assert!(!next.quiet);
    assert!(core.on_op_lanes(next.id, disk(1)).op_run.is_empty());
    let fx = core.on_op_done(id, did(vec![copied("a.txt", r"E:\S")]));
    assert_eq!(fx.op_run, [next.id]);
    let now = op(&core, id);
    assert_eq!((now.state, now.percent), (AgentOpState::Done, 100));
    assert_eq!(now.results, [p(r"E:\S\a.txt")]);
    assert_eq!(now.place, Some(p(r"E:\S")));
    assert!(now.undoable && !now.undone && now.errors.is_empty());
}

/// The same work asked by both: each has its own.
#[test]
fn the_person_s_same_work_still_starts() {
    let mut core = super::tests::listed(r"D:\x", vec![super::tests::file("a.zip", 1)]);
    let agent = core.agent_joined("claude-code");
    let archives = vec![p(r"D:\x\a.zip")];
    core.agent_start(agent, Work::Check { archives }, false);
    act(&mut core, Action::Last);
    assert_eq!(act(&mut core, Action::CheckArchive).ops.len(), 1);
}

// ---- the person's screen ----------------------------------------------------------------------

#[test]
fn the_copies_window_stays_closed() {
    let mut core = sample();
    let clock = clocked(&mut core);
    let agent = core.agent_joined("claude-code");
    let before = ops(&core);
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    let (waits, _) = core.agent_start(agent, copy("b.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    core.on_op_lanes(waits, disk(1));
    advance(&clock, 5_000);
    core.tick_ops();
    assert_eq!(ops(&core), before, "neither a card, nor a line waiting");
    act(&mut core, Action::ShowQueue);
    assert_eq!(ops(&core).window, OpsWindow::Closed);
    // a question: nothing on screen
    core.on_op_conflicts(id, vec![conflict("a.txt")]);
    assert_eq!(ops(&core), before);
    assert_eq!(op(&core, id).state, AgentOpState::Asking);
    assert!(core.snapshot().dialog.is_none());
    // an error: neither
    let failed = vec![Failure {
        name: "a.txt".into(),
        message: "Accès refusé.".into(),
        check: None,
    }];
    core.on_op_done(
        id,
        Outcome {
            failed: failed.clone(),
            ..Outcome::default()
        },
    );
    advance(&clock, 1_000);
    core.tick_ops();
    assert_eq!(ops(&core), before);
    let now = op(&core, id);
    assert_eq!((now.state, now.errors), (AgentOpState::Failed, failed));
    assert!(!now.undoable, "it did nothing");
}

/// With both under way, the window, the header and the indicator tell of the person's only.
#[test]
fn the_copies_window_shows_the_person_s_only() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let clock = clocked(&mut core);
    let agent = core.agent_joined("claude-code");
    let (theirs, _) = core.agent_start(agent, copy("a.txt", r"F:\S"), true);
    core.on_op_lanes(theirs, disk(2));
    let (waits, _) = core.agent_start(agent, copy("b.txt", r"F:\S"), true);
    core.on_op_lanes(waits, disk(2));
    let mine = running_copy(&mut core, r"E:\S", 1);
    advance(&clock, 700);
    core.tick_ops();
    let view = ops(&core);
    assert_eq!(view.cards.iter().map(|c| c.id).collect::<Vec<_>>(), [mine]);
    assert_eq!(view.header, "Copies · 1 sur 1");
    assert!(view.waiting.is_empty() && view.waiting_button.is_none());
    core.ops_window(OpsWindow::Minimized);
    assert_eq!(ops(&core).indicator.unwrap().more, None);
    // the person's over, the window goes though the agent's goes on
    core.on_op_done(mine, Outcome::default());
    advance(&clock, 10_000);
    core.tick_ops();
    assert_eq!(ops(&core).window, OpsWindow::Closed);
    assert!(core.has_ops(), "its progress still comes");
    core.on_op_done(theirs, Outcome::default());
    core.on_op_done(waits, Outcome::default());
    assert!(!core.has_ops());
}

/// An agent's question asked first hides neither the person's nor its answer.
#[test]
fn the_person_s_question_shows_behind_an_agent_s() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let agent = core.agent_joined("claude-code");
    let (theirs, _) = core.agent_start(agent, copy("a.txt", r"F:\S"), true);
    core.on_op_lanes(theirs, disk(2));
    core.on_op_room(theirs, 10, 1, "F:");
    assert!(!core.has_question());
    let mine = running_copy(&mut core, r"E:\S", 1);
    core.on_op_conflicts(mine, vec![conflict("c.txt")]);
    assert!(matches!(
        ops(&core).question,
        Some(QuestionView::Conflict { op, .. }) if op == mine
    ));
    // (the agent's is not on screen: a press for it is not of the person)
    assert!(
        core.answer_room(theirs, Some(RoomChoice::Anyway))
            .is_empty()
    );
    let fx = core.answer_conflict(mine, 0, ConflictChoice::Skip, false);
    let given = vec![(p(r"E:\S\c.txt"), Resolve::Skip)];
    assert_eq!(fx.op_answers, [(mine, OpAnswer::Conflicts(given))]);
    assert_eq!(op(&core, theirs).state, AgentOpState::Asking);
    core.on_op_room(mine, 10, 1, "E:");
    let fx = core.answer_room(mine, Some(RoomChoice::Retry));
    assert_eq!(fx.op_answers.len(), 1);
}

#[test]
fn the_cursor_and_the_marks_stay() {
    let mut core = sample();
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::First);
    let agent = core.agent_joined("claude-code");
    let (cursor, marks) = (under_cursor(&core), marked(&core));
    // (all but the panel and its indicator, which are for it)
    let but_agents = |core: &Core| Snapshot {
        agents: None,
        ..core.snapshot()
    };
    let shown = but_agents(&core);
    let same = |core: &Core, what: &str| {
        assert_eq!(but_agents(core), shown, "{what}");
    };
    rename_done(&mut core, agent, r"D:\x\b.txt", r"D:\x\z.txt");
    same(&core, "a rename");
    let path = p(r"D:\x\neuf");
    let (id, _) = core.agent_start(agent, Work::NewFolder { path: path.clone() }, true);
    core.on_op_done(id, did(vec![Done::Created { path }]));
    same(&core, "a new folder");
    // a file it makes does not open in the editor; what it cannot do is not in the alert line
    let path = p(r"D:\x\n.txt");
    let (id, _) = core.agent_start(agent, Work::NewFile { path: path.clone() }, true);
    let fx = core.on_op_done(id, did(vec![Done::Created { path }]));
    assert!(fx.edit.is_empty());
    let (id, _) = core.agent_start(agent, rename(r"D:\x\a.txt", r"D:\x\b.txt"), true);
    core.on_op_done(
        id,
        Outcome {
            fatal: Some("Accès refusé.".into()),
            ..Outcome::default()
        },
    );
    same(&core, "a file, and a rename refused");
    assert_eq!((under_cursor(&core), marked(&core)), (cursor, marks));
    let (pane, tab) = core.active();
    assert!(core.tab(pane, tab).expect.is_none(), "nor later");
    // the sources of a compression stay, whatever the person's setting
    let work = Work::Compress {
        sources: vec![Source::new(Path::new(r"D:\y"), "a.txt", false)],
        dest: p(r"D:\y\a.zip"),
        format: crate::ops::pack::PackFormat::Zip,
        level: crate::settings::PackLevel::default(),
        delete_after: true,
    };
    let (id, _) = core.agent_start(agent, work, true);
    core.on_op_lanes(id, disk(1));
    let path = p(r"D:\y\a.zip");
    assert!(
        core.on_op_done(id, did(vec![Done::Created { path }]))
            .ops
            .is_empty()
    );
}

/// The keys and buttons of the copies window leave an agent's operation alone.
#[test]
fn the_window_s_commands_leave_the_agents_work() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    let (waits, _) = core.agent_start(agent, copy("b.txt", r"E:\S"), true);
    core.on_op_lanes(waits, disk(1));
    for action in [Action::PauseAll, Action::CancelCurrent] {
        assert!(act(&mut core, action).op_control.is_empty(), "{action:?}");
    }
    for id in [id, waits] {
        assert!(core.op_pause(id).is_empty());
        assert!(core.op_resume(id).is_empty());
        assert!(core.op_cancel(id).is_empty());
        core.op_dismiss(id);
    }
    assert_eq!(op(&core, id).state, AgentOpState::Running);
    assert_eq!(op(&core, waits).state, AgentOpState::Waiting);
    // with the person's beside: theirs alone
    act(&mut core, Action::Last);
    let mine = running_copy(&mut core, r"F:\S", 2);
    let fx = act(&mut core, Action::PauseAll);
    assert_eq!(fx.op_control, [(mine, OpControl::Pause)]);
    let fx = act(&mut core, Action::PauseAll);
    assert_eq!(fx.op_control, [(mine, OpControl::Resume)]);
    let fx = act(&mut core, Action::CancelCurrent);
    assert_eq!(fx.op_control, [(mine, OpControl::Cancel)]);
}

/// The lists stay true: a folder's size an agent made wrong is walked again.
#[test]
fn the_sizes_it_made_wrong_are_walked_again() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::FolderSizes);
    let walks: Vec<_> = fx.sizes.iter().map(|j| j.path.clone()).collect();
    assert_eq!(walks, [p(r"D:\x\docs")]);
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"D:\x\docs"), true);
    core.on_op_lanes(id, disk(1));
    let fx = core.on_op_done(id, did(vec![copied("a.txt", r"D:\x\docs")]));
    let walks: Vec<_> = fx.sizes.iter().map(|j| j.path.clone()).collect();
    assert_eq!(walks, [p(r"D:\x\docs")]);
}

// ---- undo -------------------------------------------------------------------------------------

#[test]
fn ctrl_z_skips_the_agents_work() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let id = rename_done(&mut core, agent, r"D:\y\a", r"D:\y\b");
    assert!(!ops(&core).can_undo);
    assert!(act(&mut core, Action::Undo).ops.is_empty());
    // the person's before it is the one undone
    let mine = core.run_command("md neuf").ops.remove(0);
    let path = p(r"D:\x\neuf");
    core.on_op_done(mine.id, did(vec![Done::Created { path: path.clone() }]));
    rename_done(&mut core, agent, r"D:\y\c", r"D:\y\d");
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    assert_eq!(undo.work, Work::Steps(vec![Step::Recycle(path, None)]));
    // an agent's undone does not enter it either
    let (undo, _) = core.agent_undo(None, id).unwrap();
    core.on_op_done(undo, did(vec![renamed(r"D:\y\b", r"D:\y\a")]));
    assert!(!ops(&core).can_undo && !ops(&core).can_redo);
}

#[test]
fn ctrl_y_survives_an_agent_s_operation() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let mine = core.run_command("md neuf").ops.remove(0);
    let path = p(r"D:\x\neuf");
    core.on_op_done(mine.id, did(vec![Done::Created { path: path.clone() }]));
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    let bin = p(r"D:\$R");
    core.on_op_done(undo.id, did(vec![Done::Binned { from: path, bin }]));
    assert!(ops(&core).can_redo);
    let id = rename_done(&mut core, agent, r"D:\y\a", r"D:\y\b");
    let (undo, _) = core.agent_undo(Some(agent), id).unwrap();
    core.on_op_done(undo, did(vec![renamed(r"D:\y\b", r"D:\y\a")]));
    assert!(ops(&core).can_redo);
    assert_eq!(act(&mut core, Action::Redo).ops[0].work, mine.work);
}

#[test]
fn an_agent_undoes_its_own_only() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let other = core.agent_joined("codex");
    let id = rename_done(&mut core, agent, r"D:\y\a", r"D:\y\b");
    assert!(core.agent_undo(Some(other), id).is_err());
    assert!(core.agent_cancel(Some(other), id).is_err());
    let mine = copy_to_id(&mut core);
    assert!(core.agent_op(mine).is_none(), "the person's is not told");
    assert!(core.agent_undo(Some(agent), mine).is_err());
    assert!(core.agent_cancel(Some(agent), mine).is_err());
    assert!(core.agent_undo(Some(agent), OpId(999)).is_err());
    let (undo, fx) = core.agent_undo(Some(agent), id).unwrap();
    assert_eq!(
        fx.ops,
        [OpJob {
            id: undo,
            work: Work::Steps(vec![Step::Rename {
                from: p(r"D:\y\b"),
                to: p(r"D:\y\a"),
                seen: None,
            }]),
            short: true,
            quiet: true,
        }]
    );
    let now = op(&core, undo);
    assert_eq!(now.agent, agent);
    assert_eq!(now.title, "Annuler : Renommer a");
    assert!(!now.undoable, "an undo is not undone");
}

/// F5 of the person: its number.
fn copy_to_id(core: &mut Core) -> OpId {
    act(core, Action::Last);
    copy_to(core, r"E:\S").id
}

#[test]
fn the_person_undoes_any() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let other = core.agent_joined("codex");
    let ids = [
        rename_done(&mut core, agent, r"D:\y\a", r"D:\y\b"),
        rename_done(&mut core, other, r"D:\y\c", r"D:\y\d"),
    ];
    // gone since: the person still can
    core.agent_left(agent);
    for id in ids {
        let (undo, fx) = core.agent_undo(None, id).unwrap();
        assert_eq!(fx.ops.len(), 1);
        assert_eq!(op(&core, undo).agent, op(&core, id).agent);
    }
}

/// What it asked before it left, and comes after: nothing starts.
#[test]
fn an_agent_that_left_undoes_and_stops_nothing() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    core.on_op_done(id, did(vec![copied("a.txt", r"E:\S")]));
    let (goes_on, _) = core.agent_start(agent, copy("b.txt", r"E:\S"), true);
    core.agent_left(agent);
    assert!(core.agent_undo(Some(agent), id).is_err());
    assert!(core.agent_cancel(Some(agent), goes_on).is_err());
    assert!(core.agent_undo(None, id).is_ok(), "the person can");
}

/// The undo the person asked for is not the agent's to stop.
#[test]
fn an_agent_does_not_stop_the_person_s_undo() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    core.on_op_done(id, did(vec![copied("a.txt", r"E:\S")]));
    let (undo, _) = core.agent_undo(None, id).unwrap();
    assert!(core.agent_cancel(Some(agent), undo).is_err());
    assert!(core.agent_cancel(None, undo).is_ok());
    // its own, it stops
    let (undo, _) = core.agent_undo(Some(agent), id).unwrap();
    assert!(core.agent_cancel(Some(agent), undo).is_ok());
}

#[test]
fn undone_once() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, rename(r"D:\y\a", r"D:\y\b"), true);
    assert!(op(&core, id).undoable, "said from the start");
    assert!(core.agent_undo(None, id).is_err(), "not over yet");
    core.on_op_done(id, did(vec![renamed(r"D:\y\a", r"D:\y\b")]));
    let (undo, _) = core.agent_undo(Some(agent), id).unwrap();
    assert!(core.agent_undo(None, id).is_err(), "being undone");
    let now = op(&core, id);
    assert!(!now.undone && !now.undoable);
    core.on_op_done(undo, did(vec![renamed(r"D:\y\b", r"D:\y\a")]));
    let now = op(&core, id);
    assert!(now.undone && !now.undoable);
    assert_eq!(now.state, AgentOpState::Done, "how it ended stays");
    assert!(now.results.is_empty(), "nothing of it is left");
    assert!(core.agent_undo(Some(agent), id).is_err());
    assert!(core.agent_undo(None, id).is_err());
    assert!(core.agent_undo(None, undo).is_err(), "nor its undo");
}

#[test]
fn what_cannot_be_undone_is_refused() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    // no bin there: the caller said so
    let (id, _) = core.agent_start(agent, copy("a.txt", r"\\nas\p"), false);
    core.on_op_done(id, did(vec![copied("a.txt", r"\\nas\p")]));
    assert!(!op(&core, id).undoable);
    assert!(core.agent_undo(None, id).is_err());
    // a deletion for good, whatever the caller said
    let sources = vec![Source::new(Path::new(r"D:\y"), "a.txt", false)];
    let seen = Vec::new();
    let (id, _) = core.agent_start(agent, Work::Delete { sources, seen }, true);
    assert!(!op(&core, id).undoable);
}

/// An undo that fails, or does a part, leaves the rest to undo, and only that.
#[test]
fn a_part_undone_leaves_the_rest_to_undo() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    let stamp = Stamp {
        dir: false,
        size: 1,
        modified_ms: 2,
        id: Some(3),
    };
    core.on_op_done(
        id,
        Outcome {
            seen: vec![(p(r"E:\S\a.txt"), stamp)],
            ..did(vec![copied("a.txt", r"E:\S"), copied("b.txt", r"E:\S")])
        },
    );
    // nothing done: all is left
    let (undo, _) = core.agent_undo(None, id).unwrap();
    core.on_op_done(
        undo,
        Outcome {
            fatal: Some("Accès refusé.".into()),
            ..Outcome::default()
        },
    );
    let now = op(&core, id);
    assert!(now.undoable && !now.undone);
    // one of the two, the other changed since
    let (undo, _) = core.agent_undo(None, id).unwrap();
    core.on_op_done(
        undo,
        Outcome {
            changed: 1,
            ..did(vec![Done::Binned {
                from: p(r"E:\S\b.txt"),
                bin: p(r"E:\$R1"),
            }])
        },
    );
    let now = op(&core, undo);
    assert_eq!(now.state, AgentOpState::Failed);
    assert_eq!(
        now.errors[0].message,
        "Annulation incomplète : 1 élément a changé depuis."
    );
    let now = op(&core, id);
    assert!(now.undoable && !now.undone);
    assert_eq!(now.results, [p(r"E:\S\a.txt")]);
    let (undo, fx) = core.agent_undo(None, id).unwrap();
    assert_eq!(
        fx.ops[0].work,
        Work::Steps(vec![Step::Recycle(p(r"E:\S\a.txt"), Some(stamp))]),
        "what is back already is not touched again"
    );
    // taken out of the queue before it began: to ask again
    core.agent_cancel(None, undo).unwrap();
    assert!(op(&core, id).undoable);
}

fn stamp(id: u128) -> Stamp {
    Stamp {
        dir: false,
        size: 1,
        modified_ms: 2,
        id: Some(id),
    }
}

fn binned(from: &str, bin: &str) -> Done {
    Done::Binned {
        from: p(from),
        bin: p(bin),
    }
}

fn restored(bin: &str, to: &str) -> Done {
    Done::Restored {
        bin: p(bin),
        to: p(to),
    }
}

fn moved(from: &str, to: &str) -> Done {
    Done::Moved {
        from: p(from),
        to: p(to),
    }
}

/// An agent's operation that did `first`, then its undo, which ended as `undo` says.
fn undone_as(first: Outcome, undo: Outcome) -> (Core, OpId) {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    core.on_op_done(id, first);
    let (back, _) = core.agent_undo(None, id).unwrap();
    core.on_op_done(back, undo);
    (core, id)
}

/// The steps of the next undo of `id`.
fn next_steps(core: &mut Core, id: OpId) -> Vec<Step> {
    match core.agent_undo(None, id).unwrap().1.ops.remove(0).work {
        Work::Steps(steps) => steps,
        other => panic!("{other:?}"),
    }
}

/// A move back that could neither land nor return is in the staging folder: it is not undone, and
/// the next undo takes it from there.
#[test]
fn an_undo_stuck_on_its_way_is_not_undone() {
    let staged = r"D:\y\.a.txt.1-1.holdstage\a.txt";
    let first = Outcome {
        seen: vec![(p(r"E:\S\a.txt"), stamp(1))],
        ..did(vec![moved(r"D:\y\a.txt", r"E:\S\a.txt")])
    };
    let stuck = |seen| Outcome {
        failed: vec![Failure {
            name: "a.txt".into(),
            message: "…".into(),
            check: None,
        }],
        seen,
        ..did(vec![moved(r"E:\S\a.txt", staged)])
    };
    let (mut core, id) = undone_as(first.clone(), stuck(vec![(p(staged), stamp(2))]));
    let now = op(&core, id);
    assert!(!now.undone && now.undoable);
    assert_eq!(now.results, [p(staged)], "where it really is");
    assert_eq!(
        next_steps(&mut core, id),
        [Step::Move {
            from: p(staged),
            to: p(r"D:\y\a.txt"),
            seen: Some(stamp(2)),
        }]
    );
    // nothing to know it by there: refused, never the place it left
    let (mut core, id) = undone_as(first, stuck(Vec::new()));
    let now = op(&core, id);
    assert!(!now.undone && !now.undoable);
    assert_eq!(
        core.agent_undo(None, id).unwrap_err(),
        "Ce qui reste de cette opération ne peut plus être annulé."
    );
}

/// What an undo brought back is never taken away by the next one, whether the operation knew what
/// it had left there or not.
#[test]
fn what_an_undo_brought_back_is_not_touched_again() {
    let b = r"E:\S\b.txt";
    let results = [
        copied("b.txt", r"E:\S"),
        moved(r"D:\y\b.txt", b),
        Done::Created { path: p(b) },
    ];
    for result in results {
        for seen in [Vec::new(), vec![(p(b), stamp(1))]] {
            let first = Outcome {
                seen,
                ..did(vec![binned(b, r"E:\$R1"), result.clone()])
            };
            // the new one gone, the old one back; Windows may give its name in another case
            let undo = Outcome {
                changed: 1,
                ..did(vec![restored(r"E:\$R1", r"E:\s\B.txt")])
            };
            let (mut core, id) = undone_as(first, undo);
            let now = op(&core, id);
            assert!(!now.undone && !now.undoable, "{result:?}");
            assert!(core.agent_undo(None, id).is_err());
        }
    }
}

/// The part given up is not forgotten: the rest undone does not make the whole undone.
#[test]
fn the_rest_undone_is_not_the_whole() {
    let (b, c) = (r"E:\S\b.txt", r"E:\S\c.txt");
    let first = Outcome {
        seen: vec![(p(c), stamp(3))],
        ..did(vec![
            binned(b, r"E:\$R1"),
            copied("b.txt", r"E:\S"),
            copied("c.txt", r"E:\S"),
        ])
    };
    let undo = Outcome {
        changed: 2,
        ..did(vec![restored(r"E:\$R1", b)])
    };
    let (mut core, id) = undone_as(first, undo);
    assert!(op(&core, id).undoable);
    let (undo, fx) = core.agent_undo(None, id).unwrap();
    let only_c = Work::Steps(vec![Step::Recycle(p(c), Some(stamp(3)))]);
    assert_eq!(fx.ops[0].work, only_c);
    core.on_op_done(undo, did(vec![binned(c, r"E:\$R2")]));
    let now = op(&core, id);
    assert!(!now.undone && !now.undoable);
}

// ---- stopping ---------------------------------------------------------------------------------

/// Stopped midway is not undone: what was done stays, and can be.
#[test]
fn a_stopped_copy_keeps_what_it_did() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    let (waits, _) = core.agent_start(agent, copy("b.txt", r"E:\S"), true);
    core.on_op_lanes(waits, disk(1));
    let (last, _) = core.agent_start(agent, copy("c.txt", r"E:\S"), true);
    // waiting: at once, its thread told
    let fx = core.agent_cancel(Some(agent), waits).unwrap();
    assert_eq!(fx.op_control, [(waits, OpControl::Cancel)]);
    let now = op(&core, waits);
    assert_eq!((now.state, now.undoable), (AgentOpState::Cancelled, false));
    core.on_op_done(
        waits,
        Outcome {
            cancelled: true,
            ..Outcome::default()
        },
    );
    assert_eq!(op(&core, waits).state, AgentOpState::Cancelled);
    // under way, on a question: when its thread says so
    core.on_op_conflicts(id, vec![conflict("a.txt")]);
    let fx = core.agent_cancel(None, id).unwrap();
    assert_eq!(fx.op_control, [(id, OpControl::Cancel)]);
    assert_eq!(op(&core, id).state, AgentOpState::Running);
    // (its thread not over yet, it has its disk again, which its question had given back)
    core.on_op_lanes(last, disk(1));
    let fx = core.on_op_done(
        id,
        Outcome {
            cancelled: true,
            ..did(vec![copied("a.txt", r"E:\S")])
        },
    );
    assert_eq!(fx.op_run, [last]);
    let now = op(&core, id);
    assert_eq!((now.state, now.undone), (AgentOpState::Cancelled, false));
    assert!(now.undoable);
    assert!(core.agent_cancel(None, id).is_err(), "over");
}

// ---- the operations kept ------------------------------------------------------------------------

#[test]
fn the_hundred_and_first_forgets_the_oldest() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    // the oldest three: running, asking, and waiting
    let start = |core: &mut Core, dest: &str, lane: u32| {
        let (id, _) = core.agent_start(agent, copy("a.txt", dest), true);
        core.on_op_lanes(id, disk(lane));
        id
    };
    let live = [
        start(&mut core, r"E:\S", 1),
        start(&mut core, r"F:\S", 2),
        start(&mut core, r"E:\T", 1),
    ];
    core.on_op_conflicts(live[1], vec![conflict("a.txt")]);
    let ended: Vec<OpId> = (0..97)
        .map(|i| rename_done(&mut core, agent, &format!(r"D:\y\{i}"), r"D:\y\z"))
        .collect();
    assert!(core.agent_op(ended[0]).is_some(), "a hundred");
    // the oldest ended is being undone: the undo's end needs it
    let (undo, _) = core.agent_undo(None, ended[0]).unwrap();
    assert!(core.agent_op(ended[0]).is_some());
    assert!(core.agent_op(ended[1]).is_none(), "the next goes");
    core.on_op_done(undo, did(vec![renamed(r"D:\y\z", r"D:\y\0")]));
    assert!(op(&core, ended[0]).undone);
    rename_done(&mut core, agent, r"D:\y\a", r"D:\y\b");
    assert!(core.agent_op(ended[0]).is_none());
    assert!(core.agent_op(ended[2]).is_some());
    for i in 0..120 {
        rename_done(&mut core, agent, &format!(r"D:\y\{i}"), r"D:\y\z");
    }
    let states = live.map(|id| op(&core, id).state);
    use AgentOpState::{Asking, Running, Waiting};
    assert_eq!(states, [Running, Asking, Waiting]);
    let kept = (1..1000).filter(|&n| core.agent_op(OpId(n)).is_some());
    assert_eq!(kept.count(), 100);
}

// ---- archives, quitting -------------------------------------------------------------------------

#[test]
fn a_locked_archive_fails_without_a_window() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let work = Work::Unpack {
        archives: vec![p(r"D:\y\a.zip"), p(r"D:\y\secret.zip")],
        dest: p(r"E:\S"),
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    for wrong in [false, true] {
        let (id, _) = core.agent_start(agent, work.clone(), true);
        core.on_op_lanes(id, disk(1));
        core.on_op_done(
            id,
            Outcome {
                locked: Some(wrong),
                archive: Some(p(r"D:\y\secret.zip")),
                ..Outcome::default()
            },
        );
        assert!(core.snapshot().dialog.is_none());
        let now = op(&core, id);
        assert_eq!(now.state, AgentOpState::Failed);
        assert_eq!(
            now.errors,
            [Failure {
                name: "secret.zip".into(),
                message: "Archive protégée par un mot de passe".into(),
                check: None,
            }]
        );
        assert!(!core.has_ops(), "nothing waits for the password");
    }
    // (stopped as it looked)
    let (id, _) = core.agent_start(agent, work, true);
    core.on_op_done(
        id,
        Outcome {
            locked: Some(false),
            cancelled: true,
            ..Outcome::default()
        },
    );
    assert_eq!(op(&core, id).state, AgentOpState::Cancelled);
    assert!(tab_view(&core).alert.is_none());
}

#[test]
fn quitting_asks_for_agents_work_too() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let agent = core.agent_joined("claude-code");
    let (theirs, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    assert!(!act(&mut core, Action::Quit).quit);
    let dialog = core.snapshot().dialog.unwrap();
    assert_eq!(dialog.kind, DialogKind::Quit);
    assert!(dialog.text.contains("1 opération."), "{}", dialog.text);
    core.dialog_cancel(core.dialog_shown());
    let mine = running_copy(&mut core, r"F:\S", 2);
    act(&mut core, Action::Quit);
    let dialog = core.snapshot().dialog.unwrap();
    assert!(dialog.text.contains("2 opérations."), "{}", dialog.text);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    assert!(fx.quit);
    let cancel = OpControl::Cancel;
    assert_eq!(fx.op_control, [(theirs, cancel), (mine, cancel)]);
    // over, it asks no more
    core.on_op_done(theirs, Outcome::default());
    core.on_op_done(mine, Outcome::default());
    assert!(act(&mut core, Action::Quit).quit);
}

/// What an operation gives as results, as it is on the disk.
#[test]
fn the_results_are_what_it_made() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let stamp = Stamp {
        dir: true,
        size: 0,
        modified_ms: 0,
        id: None,
    };
    let unpacked = |top: &str, made: &[&str]| Done::Unpacked {
        path: p(top),
        made: made
            .iter()
            .map(|m| (p(m), stamp))
            .collect::<Vec<_>>()
            .into(),
    };
    let mut results = |work: Work, done: Vec<Done>| {
        let (id, _) = core.agent_start(agent, work, true);
        core.on_op_done(id, did(done));
        op(&core, id).results
    };
    let path = p(r"D:\y\a\b");
    assert_eq!(
        results(
            Work::NewFolder { path: path.clone() },
            vec![unpacked(r"D:\y\a", &["b"])]
        ),
        [path]
    );
    let work = Work::Compress {
        sources: vec![Source::new(Path::new(r"D:\y"), "a.txt", false)],
        dest: p(r"D:\neuf\a.zip"),
        format: crate::ops::pack::PackFormat::Zip,
        level: crate::settings::PackLevel::default(),
        delete_after: false,
    };
    assert_eq!(
        results(work, vec![unpacked(r"D:\neuf", &["a.zip"])]),
        [p(r"D:\neuf\a.zip")]
    );
    let sources = vec![Source::new(Path::new(r"D:\y"), "a.txt", false)];
    let binned = Done::Binned {
        from: p(r"D:\y\a.txt"),
        bin: p(r"D:\$R1"),
    };
    assert!(results(Work::Recycle { sources }, vec![binned]).is_empty());
}

/// An operation of many items is told by its first ones, with their number.
#[test]
fn what_an_operation_did_is_cut_and_counted() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    let mut done: Vec<Done> = (0..AGENT_TOLD + 5)
        .map(|i| Done::Created {
            path: path::join(Path::new(r"E:\S"), &i.to_string()),
        })
        .collect();
    // (what is in the bin is no result)
    done.push(Done::Binned {
        from: p(r"E:\S\vieux"),
        bin: p(r"E:\bin"),
    });
    let failed = Failure {
        name: "a".into(),
        message: "non".into(),
        check: None,
    };
    let outcome = Outcome {
        failed: vec![failed; AGENT_TOLD + 7],
        ..did(done)
    };
    core.on_op_done(id, outcome);
    let op = op(&core, id);
    assert_eq!((op.results.len(), op.results_total), (1000, 1005));
    assert_eq!((op.errors.len(), op.errors_total), (1000, 1007));
    assert_eq!(op.results[0], p(r"E:\S\0"));
}

/// Its undos count among the operations an agent may have unfinished; the person's of its
/// operations do not, nor are they refused.
#[test]
fn an_undo_counts_among_the_unfinished() {
    let mut core = sample();
    let agent = core.agent_joined("claude-code");
    let one = rename_done(&mut core, agent, r"D:\x\a.txt", r"D:\x\b.txt");
    let two = rename_done(&mut core, agent, r"D:\x\c.txt", r"D:\x\d.txt");
    for _ in 1..AGENT_OPS {
        assert_eq!(core.agent_room(agent), Ok(()));
        core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    }
    assert!(core.agent_undo(None, one).is_ok());
    assert_eq!(core.agent_room(agent), Ok(()));
    core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    let full = core.agent_room(agent).unwrap_err();
    assert!(full.contains("32"), "{full}");
    assert_eq!(core.agent_undo(Some(agent), two).unwrap_err(), full);
    assert!(op(&core, two).undoable);
    let other = core.agent_joined("codex");
    assert_eq!(core.agent_room(other), Ok(()));
    assert!(core.agent_undo(None, two).is_ok());
}
