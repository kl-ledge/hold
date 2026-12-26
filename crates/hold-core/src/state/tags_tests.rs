//! The colour tags in the state (lot 8): read once, written when their revision changes, and
//! following what Hold renames or moves, Ctrl Z included. Masked on main (decision 216).

use std::path::PathBuf;

use super::ops_tests::{copy_to, sample};
use super::tests::tab_view;
use super::*;
use crate::keymap::Action;
use crate::ops::{Done, OpId, Outcome};
use crate::tags::{TagColor, TagStore};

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

/// `D:\x\c.txt` red, `D:\x\docs\n.md` blue, as read from `tags.json` (revision 0).
fn tagged() -> TagStore {
    let mut t = TagStore::default();
    t.toggle(&[p(r"D:\x\c.txt")], TagColor::Red);
    t.toggle(&[p(r"D:\x\docs\n.md")], TagColor::Blue);
    TagStore::from_json(&t.to_json()).unwrap()
}

#[test]
fn tags_read_at_start_are_not_to_write() {
    let mut core = sample();
    assert_eq!(core.tags_revision(), 0);
    core.set_tags(tagged());
    assert_eq!(core.tags_revision(), 0, "as read: nothing to write");
    assert_eq!(core.tags().tags_of(&p(r"D:\x\c.txt")), [TagColor::Red]);
    assert_eq!(
        TagStore::from_json(&core.tags_json())
            .unwrap()
            .tags_of(&p(r"d:/X/C.TXT")),
        [TagColor::Red],
        "what is written reads back"
    );
}

#[test]
fn a_rename_and_its_undo_carry_the_tags() {
    let mut core = sample();
    core.set_tags(tagged());
    let before = core.tags_revision();
    act(&mut core, Action::Last);
    let tab = tab_view(&core).id;
    act(&mut core, Action::RenameInPlace);
    let job = core.rename_commit(tab, "z.txt", false).ops.remove(0);
    done(
        &mut core,
        job.id,
        vec![Done::Renamed {
            from: p(r"D:\x\c.txt"),
            to: p(r"D:\x\z.txt"),
        }],
    );
    assert_eq!(core.tags().tags_of(&p(r"D:\x\z.txt")), [TagColor::Red]);
    assert!(core.tags().tags_of(&p(r"D:\x\c.txt")).is_empty());
    assert!(core.tags_revision() > before, "to write");

    let undo = act(&mut core, Action::Undo).ops.remove(0);
    done(
        &mut core,
        undo.id,
        vec![Done::Renamed {
            from: p(r"D:\x\z.txt"),
            to: p(r"D:\x\c.txt"),
        }],
    );
    assert_eq!(core.tags().tags_of(&p(r"D:\x\c.txt")), [TagColor::Red]);
    assert!(core.tags().tags_of(&p(r"D:\x\z.txt")).is_empty());
}

#[test]
fn a_moved_folder_takes_what_is_inside_along() {
    let mut core = sample();
    core.set_tags(tagged());
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"E:\S");
    done(
        &mut core,
        job.id,
        vec![Done::Moved {
            from: p(r"D:\x\docs"),
            to: p(r"E:\S\docs"),
        }],
    );
    assert_eq!(core.tags().tags_of(&p(r"E:\S\docs\n.md")), [TagColor::Blue]);
    assert!(core.tags().tags_of(&p(r"D:\x\docs\n.md")).is_empty());
}

#[test]
fn a_multi_rename_carries_each_name() {
    let mut core = sample();
    core.set_tags(tagged());
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"E:\S");
    done(
        &mut core,
        job.id,
        vec![Done::RenamedAll {
            dir: p(r"D:\x"),
            names: vec![("c.txt".into(), "c-1.txt".into())],
        }],
    );
    assert_eq!(core.tags().tags_of(&p(r"D:\x\c-1.txt")), [TagColor::Red]);
}

#[test]
fn the_bin_and_copies_leave_the_tags_where_they_are() {
    let mut core = sample();
    core.set_tags(tagged());
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"E:\S");
    done(
        &mut core,
        job.id,
        vec![
            Done::Copied {
                from: p(r"D:\x\c.txt"),
                to: p(r"E:\S\c.txt"),
                made: None,
            },
            Done::Binned {
                from: p(r"D:\x\docs\n.md"),
                bin: p(r"D:\$R1.md"),
            },
        ],
    );
    assert_eq!(core.tags_revision(), 0, "nothing changed");
    assert!(
        core.tags().tags_of(&p(r"E:\S\c.txt")).is_empty(),
        "a copy has none"
    );
    assert_eq!(
        core.tags().tags_of(&p(r"D:\x\docs\n.md")),
        [TagColor::Blue],
        "an orphan until « Les retirer », found again if brought back"
    );
}

#[test]
fn an_agents_rename_carries_the_tags_too() {
    let mut core = sample();
    core.set_tags(tagged());
    let agent = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(
        agent,
        super::agent_ops_tests::rename(r"D:\x\c.txt", r"D:\x\y.txt"),
        true,
    );
    done(
        &mut core,
        id,
        vec![Done::Renamed {
            from: p(r"D:\x\c.txt"),
            to: p(r"D:\x\y.txt"),
        }],
    );
    assert_eq!(core.tags().tags_of(&p(r"D:\x\y.txt")), [TagColor::Red]);
}

#[test]
fn a_colour_goes_on_the_marked_entries_else_the_cursor_and_comes_off_when_all_have_it() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    // `..`, docs, a.txt, b.txt, c.txt: the cursor on c.txt
    act(&mut core, Action::Last);
    core.tag_toggle(tab, TagColor::Yellow);
    assert_eq!(core.tags().tags_of(&p(r"D:\x\c.txt")), [TagColor::Yellow]);
    // a.txt and b.txt marked: they get it, c.txt is left as it is
    act(&mut core, Action::First);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkNoSize);
    act(&mut core, Action::MarkNoSize);
    core.tag_toggle(tab, TagColor::Yellow);
    for name in ["a.txt", "b.txt", "c.txt"] {
        assert_eq!(
            core.tags().tags_of(&p(&format!(r"D:\x\{name}"))),
            [TagColor::Yellow],
            "{name}"
        );
    }
    // all of the marked have it: it comes off them
    core.tag_toggle(tab, TagColor::Yellow);
    assert!(core.tags().tags_of(&p(r"D:\x\a.txt")).is_empty());
    assert_eq!(core.tags().tags_of(&p(r"D:\x\c.txt")), [TagColor::Yellow]);
    core.tag_toggle(tab, TagColor::Red);
    core.tag_clear(tab);
    assert!(
        core.tags().tags_of(&p(r"D:\x\b.txt")).is_empty(),
        "« Sans étiquette »"
    );
    assert!(core.tags_revision() > 0, "to write");
}

#[test]
fn a_colour_renamed_and_orphans_forgotten() {
    let mut core = sample();
    core.set_tags(tagged());
    core.tag_rename(TagColor::Red, "À relire");
    assert_eq!(core.tags().name(TagColor::Red), "À relire");
    core.tag_rename(TagColor::Red, "");
    assert_eq!(core.tags().name(TagColor::Red), "Rouge");
    core.tags_forget(&[p(r"D:\x\docs")]);
    assert!(core.tags().tags_of(&p(r"D:\x\docs\n.md")).is_empty());
    assert_eq!(core.tags().len(), 1);
}

/// Decision 216: masked on main until PR 32. Tags, a rename of a colour, a tag put on the
/// cursor's entry: neither the snapshot nor the rows change, nothing is shown.
#[test]
fn tags_reach_neither_the_snapshot_nor_the_rows() {
    let shown = |core: &Core| {
        let v = tab_view(core);
        let rows = core.rows(v.id, v.generation, 0, 100).expect("rows");
        (core.snapshot(), rows)
    };
    let mut core = sample();
    act(&mut core, Action::Last);
    let before = shown(&core);
    core.set_tags(tagged());
    core.tag_rename(TagColor::Red, "À relire");
    let tab = tab_view(&core).id;
    core.tag_toggle(tab, TagColor::Green);
    assert!(core.tags_revision() > 0, "the tags did change");
    assert_eq!(shown(&core), before);
}

/// Once the view asks (PR 32), the rows carry their colours, and a change asks the list again.
#[test]
fn once_shown_the_rows_carry_the_tags_and_a_change_asks_for_them_again() {
    let mut core = sample();
    core.set_tags(tagged());
    let tags_of_rows = |core: &Core| {
        let v = tab_view(core);
        core.rows(v.id, v.generation, 0, 100).expect("rows").tags
    };
    assert_eq!(tags_of_rows(&core), None, "not asked: absent");
    let before = tab_view(&core).generation;
    core.tags_show();
    assert_ne!(tab_view(&core).generation, before, "asked again");
    // `..`, docs, a.txt, b.txt, c.txt
    let none = Vec::new();
    assert_eq!(
        tags_of_rows(&core),
        Some(vec![
            none.clone(),
            none.clone(),
            none.clone(),
            none.clone(),
            vec![TagColor::Red]
        ])
    );
    let before = tab_view(&core).generation;
    act(&mut core, Action::Last);
    let tab = tab_view(&core).id;
    core.tag_toggle(tab, TagColor::Blue);
    assert_ne!(tab_view(&core).generation, before, "asked again");
    assert_eq!(
        tags_of_rows(&core).unwrap()[4],
        [TagColor::Red, TagColor::Blue]
    );
    // a name changed: the rows do not
    let before = tab_view(&core).generation;
    core.tag_rename(TagColor::Blue, "Urgent");
    assert_eq!(tab_view(&core).generation, before);
}
