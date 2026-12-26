//! A drop onto Hold (lot 8, PR 14): where it lands, what it does, what it refuses.

use std::path::PathBuf;

use super::ops_tests::{ops, sample};
use super::tests::{tab_view, under_cursor};
use super::*;
use crate::dnd::{DropEffect, DropKeys, DropRefusal};
use crate::keymap::Action;
use crate::ops::{Done, Mode, OnConflict, Outcome, Work};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

const NONE: DropKeys = DropKeys {
    ctrl: false,
    shift: false,
    alt: false,
};
const CTRL: DropKeys = DropKeys {
    ctrl: true,
    shift: false,
    alt: false,
};
const ALT: DropKeys = DropKeys {
    ctrl: false,
    shift: false,
    alt: true,
};

fn file(at: &str) -> (PathBuf, bool) {
    (p(at), false)
}

fn transfer(fx: &Effects) -> (Mode, PathBuf, Vec<String>, OnConflict) {
    assert_eq!(fx.ops.len(), 1, "one operation: {:?}", fx.ops);
    let Work::Transfer {
        mode,
        sources,
        dest,
        on_conflict,
        folder,
        ..
    } = &fx.ops[0].work
    else {
        panic!("a copy or a move: {:?}", fx.ops[0].work);
    };
    assert!(*folder, "the place dropped on is a folder");
    let names = sources.iter().map(|s| s.name.clone()).collect();
    (*mode, dest.clone(), names, *on_conflict)
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

#[test]
fn files_from_another_drive_are_copied_into_the_tab_at_once() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let items = vec![file(r"E:\photos\un.jpg"), (p(r"E:\photos\album"), true)];
    let fx = core.on_drop(id, None, items, NONE);
    let (mode, dest, names, on_conflict) = transfer(&fx);
    assert_eq!(mode, Mode::Copy);
    assert_eq!(dest, p(r"D:\x"));
    assert_eq!(names, ["un.jpg", "album"]);
    assert_eq!(
        on_conflict,
        OnConflict::Ask,
        "« Si un fichier existe » asks"
    );
    assert!(!fx.ops[0].short, "through the copy queue");
    assert!(core.snapshot().dialog.is_none(), "without F5's window");
    assert_eq!(
        alert(&core).as_deref(),
        Some("Copie lancée : elle passe par la file des copies. Ctrl Z l'annule.")
    );
}

#[test]
fn the_same_drive_moves_and_ctrl_copies() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.on_drop(id, None, vec![file(r"D:\y\f.txt")], NONE);
    assert_eq!(transfer(&fx).0, Mode::Move);
    assert_eq!(
        alert(&core).as_deref(),
        Some("Déplacement lancé : il passe par la file des copies. Ctrl Z l'annule.")
    );
    let fx = core.on_drop(id, None, vec![file(r"d:\Y\g.txt")], CTRL);
    assert_eq!(transfer(&fx).0, Mode::Copy);
}

#[test]
fn a_drop_on_a_folder_of_the_list_goes_into_it() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.on_drop(id, Some(p(r"D:\x\docs")), vec![file(r"E:\a.txt")], NONE);
    assert_eq!(transfer(&fx).1, p(r"D:\x\docs"));
    // a drive or a favorite of the sidebar: the same, the tab only says it started
    let fx = core.on_drop(id, Some(p(r"F:\")), vec![file(r"E:\a.txt")], NONE);
    assert_eq!(transfer(&fx).1, p(r"F:\"));
}

#[test]
fn a_drop_is_undone_by_ctrl_z_as_any_copy() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.on_drop(id, None, vec![file(r"E:\un.jpg")], NONE);
    let op = fx.ops[0].id;
    core.on_op_done(
        op,
        Outcome {
            done: vec![Done::Copied {
                from: p(r"E:\un.jpg"),
                to: p(r"D:\x\un.jpg"),
            }],
            ..Outcome::default()
        },
    );
    assert!(ops(&core).can_undo);
    let undo = core.act(Action::Undo, 10, 1);
    assert_eq!(undo.ops.len(), 1, "Ctrl Z starts the undo");
    assert!(!ops(&core).can_undo);
}

#[test]
fn a_refused_drop_does_nothing_and_the_picture_says_why() {
    let mut core = sample();
    let id = tab_view(&core).id;
    // a folder into its own folder
    let items = vec![(p(r"D:\x"), true)];
    let into = Some(p(r"D:\x\docs"));
    assert!(
        core.on_drop(id, into.clone(), items.clone(), NONE)
            .ops
            .is_empty()
    );
    assert!(core.on_drop(id, into.clone(), items, CTRL).ops.is_empty());
    let hint = core.drop_hint(id, into, &[p(r"D:\x")], NONE);
    assert_eq!(
        hint,
        DropHint::Refused {
            refusal: DropRefusal::IntoItself,
            text: Some("Un dossier ne va pas dans lui-même".into()),
        }
    );
    // moved into the folder it is in: nothing, and no words
    let fx = core.on_drop(id, None, vec![file(r"D:\x\a.txt")], NONE);
    assert!(fx.ops.is_empty());
    assert_eq!(alert(&core), None, "no alert: the picture said it");
    let hint = core.drop_hint(id, None, &[p(r"D:\x\a.txt")], NONE);
    assert!(matches!(hint, DropHint::Refused { text: None, .. }));
    // a server's shares
    let fx = core.on_drop(id, Some(p(r"\\nas")), vec![file(r"E:\a.txt")], NONE);
    assert!(fx.ops.is_empty());
    let hint = core.drop_hint(id, Some(p(r"\\wsl.localhost")), &[p(r"E:\a.txt")], NONE);
    assert!(matches!(
        hint,
        DropHint::Refused {
            refusal: DropRefusal::Distributions,
            ..
        }
    ));
    // nothing dragged, or a tab that is gone
    assert!(core.on_drop(id, None, Vec::new(), NONE).ops.is_empty());
    let gone = crate::listing::TabId(9999);
    assert!(
        core.on_drop(gone, None, vec![file(r"E:\a.txt")], NONE)
            .ops
            .is_empty()
    );
}

#[test]
fn ctrl_in_their_own_folder_makes_copies_beside_them() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let items = vec![file(r"D:\x\a.txt"), file(r"E:\b.txt")];
    let fx = core.on_drop(id, None, items, CTRL);
    let works: Vec<&Work> = fx.ops.iter().map(|j| &j.work).collect();
    assert_eq!(works.len(), 2, "{works:?}");
    assert!(
        matches!(works[0], Work::Duplicate { sources, name: None } if sources[0].name == "a.txt")
    );
    assert!(matches!(works[1], Work::Transfer { sources, .. } if sources[0].name == "b.txt"));
}

#[test]
fn alt_says_shortcuts_but_makes_none_yet() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let hint = core.drop_hint(id, None, &[p(r"E:\a.txt")], ALT);
    assert_eq!(
        hint,
        DropHint::Will {
            effect: DropEffect::Link,
            label: "Créer des raccourcis dans x".into(),
        }
    );
    assert!(
        core.on_drop(id, None, vec![file(r"E:\a.txt")], ALT)
            .ops
            .is_empty()
    );
}

#[test]
fn the_picture_names_the_folder_and_what_the_drop_does() {
    let core = sample();
    let id = tab_view(&core).id;
    let will = |into: Option<PathBuf>, from: &str, keys| match core.drop_hint(
        id,
        into,
        &[p(from)],
        keys,
    ) {
        DropHint::Will { label, .. } => label,
        other => panic!("refused: {other:?}"),
    };
    assert_eq!(will(None, r"E:\a.txt", NONE), "Copier dans x");
    assert_eq!(will(None, r"D:\y\a.txt", NONE), "Déplacer dans x");
    assert_eq!(
        will(Some(p(r"D:\x\docs")), r"D:\x\a.txt", NONE),
        "Déplacer dans docs"
    );
}

#[test]
fn the_marks_of_what_was_dropped_go_as_with_f6() {
    let mut core = sample();
    let id = tab_view(&core).id;
    for name in ["a.txt", "b.txt"] {
        core.act(Action::First, 10, 1);
        while under_cursor(&core) != name {
            core.act(Action::Down, 10, 1);
        }
        core.act(Action::MarkNoSize, 10, 1);
    }
    assert_eq!(tab_view(&core).marked, 2);
    let fx = core.on_drop(id, Some(p(r"D:\x\docs")), vec![file(r"D:\x\a.txt")], NONE);
    assert_eq!(transfer(&fx).0, Mode::Move);
    assert_eq!(tab_view(&core).marked, 1, "b.txt stays marked");
}
