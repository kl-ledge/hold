//! Ctrl Z and Ctrl Y in the state (lot 3, task 5): an undo is an operation of its own, built
//! on what the operation undone did; a redo does that operation again as it was asked.

use std::path::{Path, PathBuf};

use super::ops_tests::{THERE, asked_of, copy_to, looked, ops, sample};
use super::tests::{dir, file, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::listing::{Changed, Changes};
use crate::ops::{Done, OnConflict, OpId, Outcome, Resolve, Stamp, Step, Work};
use crate::path;

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn done(core: &mut Core, id: OpId, done: Vec<Done>) -> Effects {
    core.on_op_done(
        id,
        Outcome {
            done,
            ..Outcome::default()
        },
    )
}

/// Ctrl Z: the job of the undo.
fn undo(core: &mut Core) -> OpJob {
    act(core, Action::Undo)
        .ops
        .into_iter()
        .next()
        .expect("an undo started")
}

#[test]
fn undo_redo_each_kind() {
    let mut core = sample();
    act(&mut core, Action::Last);
    // a copy that replaced a file, its conflict answered
    let job = copy_to(&mut core, r"E:\S");
    core.on_op_conflicts(
        job.id,
        vec![Conflict {
            source: p(r"D:\c.txt"),
            name: "c.txt".into(),
            folder: p(r"E:\S"),
            new: Facts {
                size: 3,
                modified_ms: 0,
            },
            existing: Facts {
                size: 1,
                modified_ms: 0,
            },
            there: THERE,
            mismatched: false,
            free_name: "c (2).txt".into(),
            limit: None,
        }],
    );
    core.answer_conflict(job.id, 0, ConflictChoice::Replace, false);
    done(
        &mut core,
        job.id,
        vec![
            Done::Binned {
                from: p(r"E:\S\c.txt"),
                bin: p(r"E:\$R1.txt"),
            },
            Done::Copied {
                from: p(r"D:\x\c.txt"),
                to: p(r"E:\S\c.txt"),
                made: None,
            },
        ],
    );
    assert!(ops(&core).can_undo);
    let u = undo(&mut core);
    assert_eq!(
        u.work,
        Work::Steps(vec![
            Step::Recycle(p(r"E:\S\c.txt"), None),
            Step::Restore {
                bin: p(r"E:\$R1.txt"),
                to: p(r"E:\S\c.txt")
            },
        ])
    );
    assert!(!u.short, "an undo that writes goes through the queue");
    assert!(!ops(&core).can_undo);
    done(
        &mut core,
        u.id,
        vec![
            Done::Binned {
                from: p(r"E:\S\c.txt"),
                bin: p(r"E:\$R2.txt"),
            },
            Done::Restored {
                bin: p(r"E:\$R1.txt"),
                to: p(r"E:\S\c.txt"),
            },
        ],
    );
    assert!(ops(&core).can_redo);
    // Ctrl Y: the copy again, its answers given again
    let r = act(&mut core, Action::Redo).ops.remove(0);
    match &r.work {
        Work::Transfer {
            dest,
            on_conflict,
            answers,
            asked,
            ..
        } => {
            assert_eq!(dest, &p(r"E:\S"));
            assert_eq!(*on_conflict, OnConflict::Ask);
            assert_eq!(answers, &[(p(r"E:\S\c.txt"), Resolve::Replace)]);
            // with the file it was given for
            assert_eq!(asked_of(asked), [p(r"D:\c.txt")]);
        }
        other => panic!("{other:?}"),
    }
    assert!(!ops(&core).can_redo);
    done(
        &mut core,
        r.id,
        vec![Done::Copied {
            from: p(r"D:\x\c.txt"),
            to: p(r"E:\S\c.txt"),
            made: None,
        }],
    );
    assert!(ops(&core).can_undo, "a redo can be undone");

    // a rename: short both ways
    act(&mut core, Action::RenameInPlace);
    let tab = tab_view(&core).id;
    let job = core.rename_commit(tab, "z.txt", false).ops.remove(0);
    done(
        &mut core,
        job.id,
        vec![Done::Renamed {
            from: p(r"D:\x\c.txt"),
            to: p(r"D:\x\z.txt"),
        }],
    );
    let u = undo(&mut core);
    assert!(u.short);
    assert_eq!(
        u.work,
        Work::Steps(vec![Step::Rename {
            from: p(r"D:\x\z.txt"),
            to: p(r"D:\x\c.txt"),
            seen: None
        }])
    );
    done(
        &mut core,
        u.id,
        vec![Done::Renamed {
            from: p(r"D:\x\z.txt"),
            to: p(r"D:\x\c.txt"),
        }],
    );
    let r = act(&mut core, Action::Redo).ops.remove(0);
    assert_eq!(
        r.work,
        Work::Rename {
            from: p(r"D:\x\c.txt"),
            to: p(r"D:\x\z.txt")
        },
        "renamed again"
    );

    // the bin: brought back
    act(&mut core, Action::Delete);
    let job = core
        .dialog_submit("", OnConflict::Ask, false, core.dialog_shown())
        .ops
        .remove(0);
    done(
        &mut core,
        job.id,
        vec![Done::Binned {
            from: p(r"D:\x\c.txt"),
            bin: p(r"D:\$R9.txt"),
        }],
    );
    assert_eq!(
        undo(&mut core).work,
        Work::Steps(vec![Step::Restore {
            bin: p(r"D:\$R9.txt"),
            to: p(r"D:\x\c.txt")
        }])
    );
}

#[test]
fn undo_never_permanent() {
    let mut core = sample();
    act(&mut core, Action::Last);
    act(&mut core, Action::DeletePermanent);
    let job = core
        .dialog_submit("", OnConflict::Ask, false, core.dialog_shown())
        .ops
        .remove(0);
    done(&mut core, job.id, vec![Done::Created { path: p("unused") }]);
    assert!(
        !ops(&core).can_undo,
        "a permanent deletion is not in the history: the window said so"
    );
    // a new folder's undo sends it to the bin, never deletes it
    act(&mut core, Action::NewFolder);
    let shown = core.dialog_shown();
    let job = core
        .dialog_submit("neuf", OnConflict::Ask, false, shown)
        .ops
        .remove(0);
    done(
        &mut core,
        job.id,
        vec![Done::Created {
            path: p(r"D:\x\neuf"),
        }],
    );
    let u = undo(&mut core);
    assert_eq!(
        u.work,
        Work::Steps(vec![Step::Recycle(p(r"D:\x\neuf"), None)])
    );
}

#[test]
fn undo_skips_changed_items_and_says_so() {
    let mut core = sample();
    act(&mut core, Action::NewFolder);
    let shown = core.dialog_shown();
    let job = core
        .dialog_submit("neuf", OnConflict::Ask, false, shown)
        .ops
        .remove(0);
    done(
        &mut core,
        job.id,
        vec![Done::Created {
            path: p(r"D:\x\neuf"),
        }],
    );
    let u = undo(&mut core);
    core.on_op_done(
        u.id,
        Outcome {
            changed: 2,
            ..Outcome::default()
        },
    );
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Annulation incomplète : 2 éléments ont changé depuis."
    );
    assert!(!ops(&core).can_redo, "nothing was undone: nothing to redo");
}

#[test]
fn new_op_clears_redo() {
    let mut core = sample();
    act(&mut core, Action::NewFolder);
    let shown = core.dialog_shown();
    let job = core
        .dialog_submit("neuf", OnConflict::Ask, false, shown)
        .ops
        .remove(0);
    done(
        &mut core,
        job.id,
        vec![Done::Created {
            path: p(r"D:\x\neuf"),
        }],
    );
    let u = undo(&mut core);
    done(
        &mut core,
        u.id,
        vec![Done::Binned {
            from: p(r"D:\x\neuf"),
            bin: p(r"D:\$R"),
        }],
    );
    assert!(ops(&core).can_redo);
    act(&mut core, Action::NewFolder);
    core.dialog_submit("autre", OnConflict::Ask, false, core.dialog_shown());
    assert!(
        !ops(&core).can_redo,
        "a new operation forgets what could be redone"
    );
}

#[test]
fn undo_keeps_100() {
    let mut core = sample();
    for i in 0..120 {
        let job = core.run_command(&format!("md d{i}")).ops.remove(0);
        done(
            &mut core,
            job.id,
            vec![Done::Created {
                path: p(&format!(r"D:\x\d{i}")),
            }],
        );
    }
    let mut undone = 0;
    while let Some(job) = act(&mut core, Action::Undo).ops.into_iter().next() {
        undone += 1;
        core.on_op_done(job.id, Outcome::default());
    }
    assert_eq!(undone, 100);
}

#[test]
fn nothing_to_undo_does_nothing() {
    let mut core = sample();
    let fx = act(&mut core, Action::Undo);
    assert!(fx.is_empty());
    assert!(act(&mut core, Action::Redo).is_empty());
    assert!(tab_view(&core).alert.is_none(), "no message either");
}

#[test]
fn cancelled_copy_undoes_what_it_did() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"E:\S");
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Copied {
                from: p(r"D:\x\c.txt"),
                to: p(r"E:\S\c.txt"),
                made: None,
            }],
            cancelled: true,
            ..Outcome::default()
        },
    );
    assert_eq!(
        undo(&mut core).work,
        Work::Steps(vec![Step::Recycle(p(r"E:\S\c.txt"), None)])
    );
}

#[test]
fn cursor_on_restored_item() {
    let mut core = sample();
    act(&mut core, Action::Last);
    act(&mut core, Action::Delete);
    let job = core
        .dialog_submit("", OnConflict::Ask, false, core.dialog_shown())
        .ops
        .remove(0);
    done(
        &mut core,
        job.id,
        vec![Done::Binned {
            from: p(r"D:\x\c.txt"),
            bin: p(r"D:\$R9.txt"),
        }],
    );
    let tab = tab_view(&core).id;
    let w = core.watches().into_iter().find(|w| w.tab == tab).unwrap();
    core.on_changes(
        w.tab,
        w.epoch,
        Changes::Names {
            changed: vec![Changed {
                name: "c.txt".into(),
                entry: None,
            }],
            renamed: Vec::new(),
        },
    );
    act(&mut core, Action::First);
    let u = undo(&mut core);
    done(
        &mut core,
        u.id,
        vec![Done::Restored {
            bin: p(r"D:\$R9.txt"),
            to: p(r"D:\x\c.txt"),
        }],
    );
    let w = core.watches().into_iter().find(|w| w.tab == tab).unwrap();
    core.on_changes(
        w.tab,
        w.epoch,
        Changes::Names {
            changed: vec![
                Changed {
                    name: "c.txt".into(),
                    entry: Some(file("c.txt", 3)),
                },
                Changed {
                    name: "e".into(),
                    entry: Some(dir("e")),
                },
            ],
            renamed: Vec::new(),
        },
    );
    assert_eq!(under_cursor(&core), "c.txt");
}

#[test]
fn an_undo_s_card_names_what_it_undoes() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"E:\S");
    done(
        &mut core,
        job.id,
        vec![Done::Copied {
            from: p(r"D:\x\c.txt"),
            to: p(r"E:\S\c.txt"),
            made: None,
        }],
    );
    let clock = super::ops_tests::clocked(&mut core);
    let u = undo(&mut core);
    core.on_op_lanes(u.id, crate::ops::queue::Lanes::default());
    super::ops_tests::advance(&clock, 700);
    core.tick_ops();
    assert_eq!(ops(&core).cards[0].title, r"Annuler : c.txt → E:\S");
}

/// A file asked about again, because it changed during the question, is given again its last answer;
/// two files of one name each have theirs.
#[test]
fn a_file_asked_twice_keeps_its_last_answer() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"E:\S");
    let from = |dir: &str| Conflict {
        source: path::join(Path::new(dir), "c.txt"),
        name: "c.txt".into(),
        folder: p(r"E:\S"),
        new: Facts {
            size: 3,
            modified_ms: 0,
        },
        existing: Facts {
            size: 1,
            modified_ms: 0,
        },
        there: THERE,
        mismatched: false,
        free_name: "c (2).txt".into(),
        limit: None,
    };
    let (un, deux) = (r"D:\un", r"D:\deux");
    core.on_op_conflicts(job.id, vec![from(un), from(deux)]);
    core.answer_conflict(job.id, 0, ConflictChoice::Replace, false);
    core.answer_conflict(job.id, 1, ConflictChoice::KeepBoth, false);
    // (the same file, written another way)
    core.on_op_conflicts(job.id, vec![from(r"d:\UN")]);
    core.answer_conflict(job.id, 2, ConflictChoice::Skip, false);
    let copied = |from: &str, to: &str| Done::Copied {
        from: p(from),
        to: p(to),
        made: None,
    };
    done(
        &mut core,
        job.id,
        vec![copied(r"D:\deux\c.txt", r"E:\S\c (2).txt")],
    );
    let u = undo(&mut core);
    let binned = Done::Binned {
        from: p(r"E:\S\c (2).txt"),
        bin: p(r"E:\$R1.txt"),
    };
    done(&mut core, u.id, vec![binned]);
    let work = act(&mut core, Action::Redo).ops.remove(0).work;
    let kept = |work: &Work| match work {
        Work::Transfer { answers, asked, .. } => {
            let answers: Vec<_> = answers.iter().map(|(_, r)| r.clone()).collect();
            (asked_of(asked), answers)
        }
        other => panic!("{other:?}"),
    };
    let (un, deux) = (p(r"d:\UN\c.txt"), p(r"D:\deux\c.txt"));
    let both = vec![deux.clone(), un.clone()];
    assert_eq!(kept(&work), (both, vec![Resolve::KeepBoth, Resolve::Skip]));
}

/// « Remplacer » chosen beforehand, undone: Ctrl Y is for the file that came back, known as the undo
/// left it, and no longer for any file. Undone again, it is known once, as it is then.
#[test]
fn a_rule_that_replaces_is_done_again_for_what_it_replaced() {
    let mut core = sample();
    act(&mut core, Action::Last);
    act(&mut core, Action::CopyToOther);
    let shown = core.dialog_shown();
    let fx = core.dialog_submit(r"E:\S", OnConflict::Replace, false, shown);
    let mut fx = looked(&mut core, fx);
    let mut job = fx.ops.remove(0);
    let stamp = |id| Stamp {
        id: Some(id),
        ..THERE
    };
    let (at, bin) = (p(r"E:\S\c.txt"), p(r"E:\$R1.txt"));
    for round in 0..2 {
        let (copy, old) = (stamp(10 + round), stamp(20 + round));
        core.on_op_done(
            job.id,
            Outcome {
                done: vec![
                    Done::Binned {
                        from: at.clone(),
                        bin: bin.clone(),
                    },
                    Done::Copied {
                        from: p(r"D:\c.txt"),
                        to: at.clone(),
                        made: None,
                    },
                ],
                seen: vec![(at.clone(), copy)],
                ..Outcome::default()
            },
        );
        let u = undo(&mut core);
        core.on_op_done(
            u.id,
            Outcome {
                done: vec![
                    Done::Binned {
                        from: at.clone(),
                        bin: p(r"E:\$R2.txt"),
                    },
                    Done::Restored {
                        bin: bin.clone(),
                        to: at.clone(),
                    },
                ],
                seen: vec![(at.clone(), old)],
                ..Outcome::default()
            },
        );
        job = act(&mut core, Action::Redo).ops.remove(0);
        let Work::Transfer {
            on_conflict,
            answers,
            asked,
            ..
        } = &job.work
        else {
            panic!("{job:?}");
        };
        assert_eq!(*on_conflict, OnConflict::ReplaceSame);
        let there: Vec<Stamp> = asked.iter().map(|a| a.there).collect();
        assert_eq!(there, [old], "{round}");
        assert!(asked.iter().all(|a| a.source == at));
        assert_eq!(*answers, [(at.clone(), Resolve::Replace)]);
    }
}

/// « Remplacer », then the file changed and is asked about again, and that question is cancelled:
/// Ctrl Y has no answer for it, and asks. The other files keep theirs, the one of its name (moved
/// from another drive, asked about before) too.
#[test]
fn an_answer_asked_again_then_cancelled_is_not_given_again() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"E:\S");
    let facts = Facts {
        size: 1,
        modified_ms: 0,
    };
    let from = |source: &str, name: &str| Conflict {
        source: path::join(Path::new(source), name),
        name: name.into(),
        folder: p(r"E:\S"),
        new: facts,
        existing: facts,
        there: THERE,
        mismatched: false,
        free_name: format!("{name} (2)"),
        limit: None,
    };
    let (un, deux) = (r"E:\un", r"D:\deux");
    core.on_op_conflicts(job.id, vec![from(un, "a.txt"), from(un, "b.txt")]);
    core.answer_conflict(job.id, 0, ConflictChoice::KeepBoth, false);
    core.answer_conflict(job.id, 1, ConflictChoice::Replace, false);
    core.on_op_conflicts(job.id, vec![from(deux, "a.txt"), from(deux, "c.txt")]);
    core.answer_conflict(job.id, 2, ConflictChoice::Replace, true);
    core.on_op_conflicts(job.id, vec![from(deux, "a.txt")]);
    core.answer_conflict(job.id, 4, ConflictChoice::Cancel, false);
    let copy = p(r"E:\S\a (2).txt");
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Copied {
                from: p(r"E:\un\a.txt"),
                to: copy.clone(),
                made: None,
            }],
            cancelled: true,
            ..Outcome::default()
        },
    );
    let u = undo(&mut core);
    let binned = Done::Binned {
        from: copy,
        bin: p(r"E:\$R1.txt"),
    };
    done(&mut core, u.id, vec![binned]);
    let redo = act(&mut core, Action::Redo).ops.remove(0);
    let Work::Transfer { answers, asked, .. } = redo.work else {
        panic!("{redo:?}");
    };
    assert_eq!(
        asked_of(&asked),
        [p(r"E:\un\a.txt"), p(r"E:\un\b.txt"), p(r"D:\deux\c.txt")]
    );
    let want = [
        (p(r"E:\S\a.txt"), Resolve::KeepBoth),
        (p(r"E:\S\b.txt"), Resolve::Replace),
        (p(r"E:\S\c.txt"), Resolve::Replace),
    ];
    assert_eq!(answers, want);
}
