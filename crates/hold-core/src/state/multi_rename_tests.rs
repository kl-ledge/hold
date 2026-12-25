//! Ctrl M in the state (lot 8): the window, its lines by slices, the operation it starts and
//! its undo, in one piece.

use std::path::PathBuf;

use super::ops_tests::{ops, sample};
use super::tests::tab_view;
use super::*;

use crate::keymap::Action;
use crate::multi_rename::RenameMask;
use crate::ops::{Done, Failure, OpId, Outcome, Step, Work};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn view(core: &Core) -> MultiRenameView {
    core.snapshot().multi_rename.expect("the window is open")
}

fn names(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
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

/// `D:\x`'s three files marked, the window open on them.
fn open() -> Core {
    let mut core = sample();
    for _ in 0..2 {
        act(&mut core, Action::Down);
    }
    for _ in 0..3 {
        act(&mut core, Action::MarkNoSize);
    }
    act(&mut core, Action::MultiRename);
    core
}

#[test]
fn ctrl_m_is_coded() {
    assert!(Action::MultiRename.is_coded());
}

#[test]
fn the_window_shows_the_marked_entries() {
    let mut core = open();
    let v = view(&core);
    assert_eq!(v.title, "Renommer 3 fichiers");
    assert_eq!((v.count, v.refused), (3, 0));
    assert_eq!(v.summary, "Aucun nom ne change.");
    assert!(!v.can_rename);
    // a new mask: new lines, of another version
    let mask = RenameMask {
        name: "photo-[C]".into(),
        ..RenameMask::default()
    };
    core.multi_rename_set(v.id, mask.clone());
    let w = view(&core);
    assert_eq!(w.mask, mask);
    assert!(w.version > v.version);
    assert!(w.can_rename);
    assert_eq!(w.button, "Renommer 3 fichiers");
    let slice = core.multi_rename_lines(w.id, 1, 5).expect("lines");
    assert_eq!((slice.version, slice.start), (w.version, 1));
    let to: Vec<&str> = slice.lines.iter().map(|l| l.to.as_str()).collect();
    assert_eq!(to, ["photo-2.txt", "photo-3.txt"]);
    // another window's answers are not for it
    core.multi_rename_set(w.id + 1, RenameMask::default());
    assert_eq!(view(&core).version, w.version);
    assert!(core.multi_rename_lines(w.id + 1, 0, 5).is_none());
    // the panes take no key while it is open
    let cursor = tab_view(&core).cursor;
    act(&mut core, Action::Up);
    assert_eq!(tab_view(&core).cursor, cursor);
    core.multi_rename_cancel(w.id);
    assert!(core.snapshot().multi_rename.is_none());
}

#[test]
fn a_refused_name_renames_nothing() {
    let mut core = open();
    let id = view(&core).id;
    // two new names the same
    let mask = RenameMask {
        name: "x".into(),
        ..RenameMask::default()
    };
    core.multi_rename_set(id, mask);
    let v = view(&core);
    assert_eq!(v.refused, 3);
    assert!(!v.can_rename);
    let slice = core.multi_rename_lines(id, 0, 1).unwrap();
    assert_eq!(
        slice.lines[0].refusal.as_deref(),
        Some("Un autre fichier recevrait ce nom.")
    );
    assert!(core.multi_rename_confirm(id).ops.is_empty());
    assert!(core.snapshot().multi_rename.is_some(), "still open");
}

#[test]
fn rename_is_one_operation_undone_whole() {
    let mut core = open();
    let id = view(&core).id;
    let mask = RenameMask {
        name: "[N]".into(),
        ext: "md".into(),
        ..RenameMask::default()
    };
    core.multi_rename_set(id, mask);
    let job = core.multi_rename_confirm(id).ops.remove(0);
    assert!(core.snapshot().multi_rename.is_none(), "closed");
    assert!(job.short, "a rename runs at once");
    let renamed = names(&[("a.txt", "a.md"), ("b.txt", "b.md"), ("c.txt", "c.md")]);
    assert_eq!(
        job.work,
        Work::MultiRename {
            dir: p(r"D:\x"),
            names: renamed.clone()
        }
    );
    done(
        &mut core,
        job.id,
        vec![Done::RenamedAll {
            dir: p(r"D:\x"),
            names: renamed,
        }],
    );
    // Ctrl Z: one step, every old name back
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    let back = names(&[("a.md", "a.txt"), ("b.md", "b.txt"), ("c.md", "c.txt")]);
    assert!(undo.short);
    assert_eq!(
        undo.work,
        Work::Steps(vec![Step::RenameAll {
            dir: p(r"D:\x"),
            names: back.clone(),
            seen: vec![None, None, None],
        }])
    );
    done(
        &mut core,
        undo.id,
        vec![Done::RenamedAll {
            dir: p(r"D:\x"),
            names: back,
        }],
    );
    assert!(!ops(&core).can_undo, "wholly undone");
    assert!(ops(&core).can_redo);
}

#[test]
fn a_refusal_on_the_way_goes_to_the_alert_line() {
    let mut core = open();
    let id = view(&core).id;
    let mask = RenameMask {
        name: "z[C]".into(),
        ..RenameMask::default()
    };
    core.multi_rename_set(id, mask);
    let job = core.multi_rename_confirm(id).ops.remove(0);
    let said = "« b.txt » est ouvert dans un autre programme : rien n’est renommé.";
    core.on_op_done(
        job.id,
        Outcome {
            failed: vec![Failure {
                name: "b.txt".into(),
                message: said.into(),
                check: None,
            }],
            ..Outcome::default()
        },
    );
    assert_eq!(tab_view(&core).alert.unwrap().text(), said);
    assert!(!ops(&core).can_undo, "nothing to undo");
}

#[test]
fn ctrl_m_on_dotdot_alone_is_refused() {
    let mut core = sample();
    act(&mut core, Action::MultiRename);
    assert!(core.snapshot().multi_rename.is_none());
    assert_eq!(tab_view(&core).alert.unwrap().text(), NO_MULTI_RENAME);
}
