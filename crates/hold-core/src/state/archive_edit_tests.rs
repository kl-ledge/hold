//! The gestures of folders in an archive Hold can change (lot 8, PR 23): F7, F2 and Shift F6, F8 and
//! Shift Delete, F5 into the archive the other pane is in. Each is one operation of the queue,
//! « Mise à jour de a.zip », never undone and never through the recycle bin.

use std::path::PathBuf;

use super::archive_tests::{act, disk, editable_inside, inside, on, said, submit};
use super::tests::{Feed, dir, file, tab_view};
use super::*;
use crate::keymap::Action;
use crate::ops::view::DialogKind;
use crate::ops::{ArchiveEdit, Source, Work};

const ZIP: &str = r"E:\arch\a.zip";
const NOT_HERE: &str = "Pas dans une archive.";

/// Answers the listing `fx` starts as from inside `E:\arch\a.zip`, which Hold can change.
fn answer(core: &mut Core, fx: &Effects, inner: &str, entries: Vec<Entry>) {
    let mut feed = Feed::of(fx);
    core.on_place(
        feed.job.tab,
        feed.job.generation,
        editable_inside(ZIP, inner),
    );
    assert!(feed.batch(core, entries, true));
    let _ = core.on_listed(feed.job.tab);
}

/// Inside `E:\arch\a.zip`, which Hold can change: `..`, `photos`, `lisez.txt`, `prog.exe`.
fn entered() -> Core {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    let root = vec![dir("photos"), file("lisez.txt", 3), file("prog.exe", 7)];
    answer(&mut core, &fx, "", root);
    core
}

/// Inside `photos` of it: `..`, `été`, `mer.jpg`.
fn deeper() -> Core {
    let mut core = entered();
    on(&mut core, "photos");
    let fx = act(&mut core, Action::Open);
    answer(
        &mut core,
        &fx,
        "photos",
        vec![dir("été"), file("mer.jpg", 4)],
    );
    core
}

/// The work of the one operation `fx` starts.
fn work(fx: &Effects) -> &Work {
    assert_eq!(fx.ops.len(), 1, "{fx:?}");
    &fx.ops[0].work
}

fn edit(edit: ArchiveEdit) -> Work {
    Work::EditArchive {
        archive: ZIP.into(),
        edit,
    }
}

#[test]
fn an_archive_hold_changes_says_its_kind_only() {
    let core = entered();
    assert_eq!(tab_view(&core).archive.as_deref(), Some("archive zip"));
    // (one it does not change still says so)
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    let mut feed = Feed::of(&fx);
    core.on_place(feed.job.tab, feed.job.generation, inside(ZIP, ""));
    feed.batch(&mut core, vec![file("lisez.txt", 3)], true);
    let _ = core.on_listed(feed.job.tab);
    assert_eq!(
        tab_view(&core).archive.as_deref(),
        Some("archive zip, lecture seule")
    );
}

#[test]
fn f7_makes_a_folder_in_the_archive() {
    for (mut core, inner) in [(entered(), ""), (deeper(), "photos")] {
        act(&mut core, Action::NewFolder);
        let d = core.snapshot().dialog.expect("the window");
        assert_eq!(d.kind, DialogKind::NewFolder);
        let fx = submit(&mut core, "neuf");
        let wanted = edit(ArchiveEdit::NewFolder {
            inner: inner.into(),
            name: "neuf".into(),
        });
        assert_eq!(work(&fx), &wanted);
        assert_eq!(core.snapshot().dialog, None);
    }
}

#[test]
fn f7_refuses_a_name_there_and_folders_between() {
    let mut core = entered();
    act(&mut core, Action::NewFolder);
    for name in ["photos", "PHOTOS", r"a\b", "a/b"] {
        let fx = submit(&mut core, name);
        assert!(fx.ops.is_empty(), "{name}");
        let d = core.snapshot().dialog.expect("still open");
        assert!(d.refusal.is_some(), "{name}");
    }
}

#[test]
fn f8_deletes_from_the_archive_without_the_bin() {
    for action in [Action::Delete, Action::DeletePermanent] {
        let mut core = entered();
        on(&mut core, "lisez.txt");
        let fx = act(&mut core, action);
        assert!(fx.bin_checks.is_empty(), "{action:?}: no bin in an archive");
        let d = core.snapshot().dialog.expect("always asked");
        assert_eq!(d.kind, DialogKind::Delete, "{action:?}");
        assert!(d.danger);
        assert_eq!(d.title, "Supprimer");
        assert_eq!(
            d.text,
            "Supprimer « lisez.txt » de a.zip ? Il ne va pas à la corbeille."
        );
        let fx = submit(&mut core, "");
        let wanted = edit(ArchiveEdit::Delete {
            members: vec!["lisez.txt".into()],
        });
        assert_eq!(work(&fx), &wanted, "{action:?}");
    }
}

#[test]
fn f8_on_marks_in_a_folder_of_the_archive() {
    let mut core = deeper();
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::Delete);
    let d = core.snapshot().dialog.expect("asked");
    assert_eq!(
        d.text,
        "Supprimer 2 éléments de a.zip ? Ils ne vont pas à la corbeille."
    );
    let fx = submit(&mut core, "");
    let Work::EditArchive {
        edit: ArchiveEdit::Delete { members },
        ..
    } = work(&fx)
    else {
        panic!("{fx:?}");
    };
    let mut members = members.clone();
    members.sort();
    assert_eq!(members, ["photos/mer.jpg", "photos/été"]);
}

#[test]
fn f2_renames_in_the_archive() {
    // (F2 and Shift F6 are the same action, RenameInPlace)
    let mut core = deeper();
    on(&mut core, "mer.jpg");
    act(&mut core, Action::RenameInPlace);
    let tab = tab_view(&core);
    assert!(tab.rename.is_some(), "the field opens");
    let fx = core.rename_commit(tab.id, "plage.jpg", false);
    let wanted = edit(ArchiveEdit::Rename {
        from: "photos/mer.jpg".into(),
        name: "plage.jpg".into(),
    });
    assert_eq!(work(&fx), &wanted);
}

#[test]
fn a_rename_refused_keeps_the_field() {
    let mut core = entered();
    on(&mut core, "lisez.txt");
    act(&mut core, Action::RenameInPlace);
    let tab = tab_view(&core).id;
    let fx = core.rename_commit(tab, "prog.exe", false);
    assert!(fx.ops.is_empty());
    assert!(tab_view(&core).rename.is_some());
    // the same name closes it, doing nothing
    let fx = core.rename_commit(tab, "lisez.txt", false);
    assert!(fx.ops.is_empty());
    assert!(tab_view(&core).rename.is_none());
}

/// What the archive's gestures do not cover is refused there, and says so truly.
#[test]
fn the_rest_is_refused_in_an_archive_hold_changes() {
    for action in [
        Action::Edit,
        Action::NewFile,
        Action::Duplicate,
        Action::MoveToOther,
        Action::ClipCut,
        Action::Compress,
    ] {
        let mut core = entered();
        on(&mut core, "lisez.txt");
        let fx = act(&mut core, action);
        assert!(fx.ops.is_empty(), "{action:?}");
        assert_eq!(core.snapshot().dialog, None, "{action:?}");
        assert_eq!(said(&core).as_deref(), Some(NOT_HERE), "{action:?}");
    }
}

/// Two panes: `E:\arch` on the left, active, and `photos` of the archive Hold changes on the right.
fn the_archive_in_the_other_pane() -> Core {
    let mut core = disk();
    act(&mut core, Action::TwoPanes);
    let right = core.snapshot().panes[1].tab.id;
    let fx = core.navigate(right, r"E:\arch\a.zip\photos");
    answer(&mut core, &fx, "photos", vec![file("mer.jpg", 4)]);
    let left = core.snapshot().panes[0].tab.id;
    core.tab_select(left);
    core
}

#[test]
fn f5_copies_into_the_archive_of_the_other_pane() {
    let mut core = the_archive_in_the_other_pane();
    on(&mut core, "z.txt");
    act(&mut core, Action::CopyToOther);
    let field = core.snapshot().dialog.unwrap().field.unwrap();
    assert_eq!(field.value, r"E:\arch\a.zip\photos\");
    let fx = submit(&mut core, &field.value);
    let wanted = edit(ArchiveEdit::Add {
        sources: vec![Source::new(&PathBuf::from(r"E:\arch"), "z.txt", false)],
        inner: "photos".into(),
    });
    assert_eq!(work(&fx), &wanted);
}

/// F6 keeps the archive's folder: a move into an archive is refused (copy, then delete).
#[test]
fn f6_does_not_move_into_the_archive() {
    let mut core = the_archive_in_the_other_pane();
    on(&mut core, "z.txt");
    act(&mut core, Action::MoveToOther);
    let field = core.snapshot().dialog.unwrap().field.unwrap();
    assert_eq!(field.value, r"E:\arch\");
}

/// A drop always copies into the archive, even with Shift; what comes from the archive itself
/// does nothing.
#[test]
fn a_drop_copies_into_the_archive() {
    use crate::dnd::DropKeys;
    let shift = DropKeys {
        ctrl: false,
        shift: true,
        alt: false,
    };
    let mut core = deeper();
    let tab = tab_view(&core).id;
    let items = vec![(PathBuf::from(r"D:\x\un.txt"), false)];
    let fx = core.on_drop(tab, None, items, shift);
    let wanted = edit(ArchiveEdit::Add {
        sources: vec![Source::new(&PathBuf::from(r"D:\x"), "un.txt", false)],
        inner: "photos".into(),
    });
    assert_eq!(work(&fx), &wanted);
    assert_eq!(
        said(&core).as_deref(),
        Some("Copie lancée : elle passe par la file des copies.")
    );
    let ours = vec![(PathBuf::from(r"E:\arch\a.zip\lisez.txt"), false)];
    assert!(core.on_drop(tab, None, ours, shift).ops.is_empty());
}

#[test]
fn an_archive_change_is_titled_as_the_spec_says() {
    let work = edit(ArchiveEdit::Delete {
        members: vec!["a".into()],
    });
    assert_eq!(crate::ops::messages::title(&work), "Mise à jour de a.zip");
}
