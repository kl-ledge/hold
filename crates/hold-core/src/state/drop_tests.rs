//! A drop onto Hold (lot 8, PR 14): where it lands, what it does, what it refuses.

use std::path::PathBuf;

use super::ops_tests::{ops, sample};
use super::tests::{file as file_entry, listed, run_sorts, tab_view, under_cursor};
use super::*;
use crate::dnd::{DropEffect, DropKeys, DropRefusal};
use crate::keymap::Action;
use crate::links::LinkKind;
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
                made: None,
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

fn links_of(fx: &Effects) -> (LinkKind, PathBuf, Vec<(String, String)>) {
    assert_eq!(fx.ops.len(), 1, "one operation: {:?}", fx.ops);
    let Work::CreateLinks { kind, dest, links } = &fx.ops[0].work else {
        panic!("shortcuts: {:?}", fx.ops[0].work);
    };
    let names = (links.iter())
        .map(|(s, name)| (s.path.to_string_lossy().into_owned(), name.clone()))
        .collect();
    (*kind, dest.clone(), names)
}

#[test]
fn alt_makes_a_shortcut_of_each_in_one_operation() {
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
    let items = vec![file(r"E:\photos\un.jpg"), (p(r"E:\photos\album"), true)];
    let fx = core.on_drop(id, Some(p(r"D:\x\docs")), items, ALT);
    let (kind, dest, links) = links_of(&fx);
    assert_eq!(kind, LinkKind::Shortcut);
    assert_eq!(dest, p(r"D:\x\docs"));
    assert_eq!(
        links,
        [
            (
                r"E:\photos\un.jpg".to_string(),
                "un - Raccourci.lnk".to_string()
            ),
            (
                r"E:\photos\album".to_string(),
                "album - Raccourci.lnk".to_string()
            ),
        ]
    );
    assert!(fx.ops[0].short, "at once, as « Créer » of Ctrl Maj F5");
    assert!(
        core.snapshot().link.is_none(),
        "without Ctrl Maj F5's window"
    );
}

#[test]
fn a_shortcut_dropped_where_its_name_is_taken_takes_the_next_free_one() {
    let mut core = listed(
        r"D:\x",
        vec![file_entry("a - Raccourci.lnk", 1), file_entry("a.txt", 2)],
    );
    let id = tab_view(&core).id;
    // into the tab's own folder, beside the original (decision 149): the names it lists count,
    // and two links of the drop never share one
    let items = vec![file(r"D:\x\a.txt"), file(r"E:\a.txt")];
    let fx = core.on_drop(id, None, items, ALT);
    let names: Vec<String> = links_of(&fx).2.into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["a - Raccourci (2).lnk", "a - Raccourci (3).lnk"]);
    // a folder Hold has not listed: the plain name, the engine replaces nothing
    let fx = core.on_drop(id, Some(p(r"F:\")), vec![file(r"E:\a.txt")], ALT);
    assert_eq!(links_of(&fx).2[0].1, "a - Raccourci.lnk");
    // two links of one drop whose names differ only by the case of an accented letter: one
    // name for NTFS
    let items = vec![file(r"E:\a\Été.txt"), file(r"E:\b\été.txt")];
    let fx = core.on_drop(id, Some(p(r"F:\")), items, ALT);
    let names: Vec<String> = links_of(&fx).2.into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["Été - Raccourci.lnk", "été - Raccourci (2).lnk"]);
}

#[test]
fn shortcuts_dropped_are_undone_by_ctrl_z() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.on_drop(id, None, vec![file(r"E:\un.jpg")], ALT);
    let op = fx.ops[0].id;
    core.on_op_done(
        op,
        Outcome {
            done: vec![Done::Created {
                path: p(r"D:\x\un - Raccourci.lnk"),
            }],
            ..Outcome::default()
        },
    );
    assert!(ops(&core).can_undo);
    let undo = core.act(Action::Undo, 10, 1);
    assert_eq!(undo.ops.len(), 1, "Ctrl Z starts the undo");
}

#[test]
fn a_drop_without_paths_is_refused_without_words() {
    // what a browser drops (text, a picture) comes without paths: nothing yet (decision 184)
    let mut core = sample();
    let id = tab_view(&core).id;
    for keys in [NONE, CTRL, ALT] {
        assert!(core.on_drop(id, None, Vec::new(), keys).ops.is_empty());
        assert!(matches!(
            core.drop_hint(id, None, &[], keys),
            DropHint::Refused { text: None, .. }
        ));
    }
    assert_eq!(alert(&core), None);
}

// ---- what the page asks for a drag (decisions 156, 157) ----

/// The cursor on `name`; the rows of `sample` are `..`, docs, a.txt, b.txt, c.txt.
fn go_to(core: &mut Core, name: &str) {
    core.act(Action::First, 10, 1);
    while under_cursor(core) != name {
        core.act(Action::Down, 10, 1);
    }
}

#[test]
fn a_drag_from_a_marked_row_takes_every_mark() {
    let mut core = sample();
    for name in ["a.txt", "c.txt"] {
        go_to(&mut core, name);
        core.act(Action::MarkNoSize, 10, 1);
    }
    let drawn = tab_view(&core);
    assert_eq!(
        core.drag_paths(drawn.id, drawn.generation, 2),
        [p(r"D:\x\a.txt"), p(r"D:\x\c.txt")]
    );
    // a row not marked, `..`, past the end: nothing is dragged
    assert!(core.drag_paths(drawn.id, drawn.generation, 3).is_empty());
    assert!(core.drag_paths(drawn.id, drawn.generation, 0).is_empty());
    assert!(core.drag_paths(drawn.id, drawn.generation, 99).is_empty());
}

#[test]
fn without_marks_a_drag_takes_the_row_under_the_cursor() {
    let mut core = sample();
    go_to(&mut core, "b.txt");
    let drawn = tab_view(&core);
    assert_eq!(
        core.drag_paths(drawn.id, drawn.generation, 3),
        [p(r"D:\x\b.txt")]
    );
    assert!(core.drag_paths(drawn.id, drawn.generation, 2).is_empty());
}

#[test]
fn rows_drawn_before_a_sort_give_nothing() {
    let mut core = sample();
    go_to(&mut core, "a.txt");
    core.act(Action::MarkNoSize, 10, 1);
    let drawn = tab_view(&core);
    let fx = core.act(Action::SortReverse, 10, 1);
    run_sorts(&mut core, &fx);
    assert!(core.drag_paths(drawn.id, drawn.generation, 2).is_empty());
    assert_eq!(core.row_folder(drawn.id, drawn.generation, 1), None);
    assert!(
        core.drag_paths(crate::listing::TabId(9999), 0, 2)
            .is_empty()
    );
}

#[test]
fn nothing_is_dragged_out_of_an_archive() {
    // (its files are not on the disk: Windows would be handed paths that are not there)
    let mut core = super::archive_tests::entered();
    super::archive_tests::on(&mut core, "lisez.txt");
    let drawn = tab_view(&core);
    let row = drawn.cursor;
    assert!(core.drag_paths(drawn.id, drawn.generation, row).is_empty());
    core.act(Action::MarkNoSize, 10, 1);
    let drawn = tab_view(&core);
    assert_eq!(drawn.marked, 1);
    assert!(core.drag_paths(drawn.id, drawn.generation, row).is_empty());
    // a folder inside it is still where a drag over it would drop
    assert_eq!(
        core.row_folder(drawn.id, drawn.generation, 1),
        Some(p(r"E:\arch\a.zip\photos"))
    );
}

#[test]
fn the_folder_of_a_row_is_where_a_drag_over_it_drops() {
    let core = sample();
    let drawn = tab_view(&core);
    let folder = |row| core.row_folder(drawn.id, drawn.generation, row);
    assert_eq!(folder(0), Some(p(r"D:\")), "`..`: the parent folder");
    assert_eq!(folder(1), Some(p(r"D:\x\docs")));
    assert_eq!(folder(2), None, "a file");
    assert_eq!(folder(99), None);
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
