//! Ctrl Maj F5 in the state (lot 8): the window, what Windows allows learnt off its thread, the
//! operation it starts and its undo, in one piece.

use std::path::PathBuf;

use super::ops_tests::sample;
use super::tests::{Feed, file, tab_view};
use super::*;

use crate::keymap::Action;
use crate::links::{LinkFacts, LinkKind, TAKEN};
use crate::ops::{Done, Outcome, Step, Work};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn view(core: &Core) -> LinkView {
    core.snapshot().link.expect("the window is open")
}

/// `D:\x` on the left, active, `E:\S` on the right.
fn two() -> Core {
    let mut core = sample();
    Feed::of(&act(&mut core, Action::TwoPanes)).batch(&mut core, vec![], true);
    let right = core.snapshot().panes[1].tab.id;
    Feed::of(&core.navigate(right, r"E:\S")).batch(&mut core, vec![file("z.txt", 1)], true);
    act(&mut core, Action::OtherPane);
    core
}

/// `a.txt` and `b.txt` marked, the window open on them: its job.
fn open(core: &mut Core) -> LinkCheckJob {
    for _ in 0..2 {
        act(core, Action::Down);
    }
    for _ in 0..2 {
        act(core, Action::MarkNoSize);
    }
    act(core, Action::CreateLink).link_checks.remove(0)
}

fn ntfs() -> LinkFacts {
    LinkFacts {
        dest_ntfs: true,
        symlinks: true,
        dest_volume: r"E:\".into(),
        volumes: vec![r"D:\".into(), r"D:\".into()],
        taken: Vec::new(),
    }
}

#[test]
fn the_window_and_what_it_asks() {
    let mut core = two();
    let job = open(&mut core);
    assert_eq!(job.sources, [p(r"D:\x\a.txt"), p(r"D:\x\b.txt")]);
    assert_eq!(job.dest, p(r"E:\S"));
    assert!(job.names.contains(&"a - raccourci.lnk".to_string()));
    assert!(job.names.contains(&"a.txt".to_string()));
    let v = view(&core);
    assert_eq!(v.title, "Créer un lien vers 2 éléments");
    assert_eq!(v.dest, r"E:\S");
    assert_eq!(v.kind, LinkKind::Shortcut);
    assert_eq!(v.button, "Créer 2 raccourcis");
    let names: Vec<&str> = v.lines.iter().map(|l| l.to.as_str()).collect();
    assert_eq!(names, ["a - Raccourci.lnk", "b - Raccourci.lnk"]);
    // until Windows has told, only the shortcut, and nothing can be made
    assert_eq!(v.kinds[0].refusal, None);
    assert_eq!(v.kinds[1].refusal.as_deref(), Some(""));
    assert!(!v.can_create);
    // the keys of the panes do nothing while it is open
    let before = tab_view(&core).cursor;
    act(&mut core, Action::Down);
    assert_eq!(tab_view(&core).cursor, before);
    core.on_link_check(job.id, ntfs());
    let v = view(&core);
    assert!(v.can_create);
    assert_eq!(v.summary, r"2 raccourcis dans E:\S. Ctrl Z les retire.");
    assert_eq!(v.kinds[1].refusal, None);
    assert_eq!(
        v.kinds[3].refusal.as_deref(),
        Some("Le lien irait sur E: alors que l’original est sur D:.")
    );
}

#[test]
fn a_greyed_kind_is_not_taken_and_one_refused_later_goes_back() {
    let mut core = two();
    let job = open(&mut core);
    // not known yet: not taken
    core.link_set_kind(job.id, LinkKind::Symbolic);
    assert_eq!(view(&core).kind, LinkKind::Shortcut);
    core.on_link_check(job.id, ntfs());
    core.link_set_kind(job.id, LinkKind::Hard);
    assert_eq!(view(&core).kind, LinkKind::Shortcut, "another drive");
    core.link_set_kind(job.id, LinkKind::Symbolic);
    assert_eq!(view(&core).kind, LinkKind::Symbolic);
    assert_eq!(view(&core).button, "Créer 2 liens symboliques");
    // an answer for another window changes nothing
    core.on_link_check(job.id + 1, LinkFacts::default());
    assert_eq!(view(&core).kind, LinkKind::Symbolic);
    // what Windows says later refuses it: back to the shortcut
    let no = LinkFacts {
        symlinks: false,
        ..ntfs()
    };
    core.on_link_check(job.id, no);
    assert_eq!(view(&core).kind, LinkKind::Shortcut);
}

#[test]
fn a_name_taken_refuses_its_line_and_the_button() {
    let mut core = two();
    let job = open(&mut core);
    let taken = LinkFacts {
        taken: vec!["b - raccourci.lnk".into()],
        ..ntfs()
    };
    core.on_link_check(job.id, taken);
    let v = view(&core);
    assert_eq!(v.lines[1].refusal, TAKEN);
    assert!(!v.can_create);
    assert_eq!(
        v.summary,
        "1 nom déjà pris : rien ne sera créé tant qu’il en reste."
    );
    assert!(core.link_confirm(job.id).ops.is_empty());
    assert!(core.snapshot().link.is_some(), "still open");
}

#[test]
fn create_is_one_operation_undone_whole() {
    let mut core = two();
    let job = open(&mut core);
    core.on_link_check(job.id, ntfs());
    let made = core.link_confirm(job.id).ops.remove(0);
    assert!(core.snapshot().link.is_none(), "closed");
    assert!(made.short, "links are made at once");
    let Work::CreateLinks { kind, dest, links } = &made.work else {
        panic!("{:?}", made.work);
    };
    assert_eq!((*kind, dest), (LinkKind::Shortcut, &p(r"E:\S")));
    let names: Vec<(&str, &str)> = (links.iter())
        .map(|(s, n)| (s.name.as_str(), n.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("a.txt", "a - Raccourci.lnk"),
            ("b.txt", "b - Raccourci.lnk")
        ]
    );
    let them = [p(r"E:\S\a - Raccourci.lnk"), p(r"E:\S\b - Raccourci.lnk")];
    core.on_op_done(
        made.id,
        Outcome {
            done: them
                .iter()
                .map(|path| Done::Created { path: path.clone() })
                .collect(),
            ..Outcome::default()
        },
    );
    // Ctrl Z: the links to the recycle bin, in one undo
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    let Work::Steps(steps) = &undo.work else {
        panic!("{:?}", undo.work);
    };
    let recycled: Vec<&PathBuf> = (steps.iter())
        .map(|s| match s {
            Step::Recycle(path, _) => path,
            other => panic!("{other:?}"),
        })
        .collect();
    // (an undo goes backward)
    assert_eq!(recycled, [&them[1], &them[0]]);
}

#[test]
fn cancel_closes_and_makes_nothing() {
    let mut core = two();
    let job = open(&mut core);
    core.link_cancel(job.id + 1);
    assert!(core.snapshot().link.is_some());
    core.link_cancel(job.id);
    assert!(core.snapshot().link.is_none());
    assert!(core.link_confirm(job.id).ops.is_empty());
}

#[test]
fn nothing_to_link_or_nowhere_is_refused() {
    // `..` alone
    let mut core = two();
    let fx = act(&mut core, Action::CreateLink);
    assert!(fx.link_checks.is_empty());
    assert!(core.snapshot().link.is_none());
    assert_eq!(tab_view(&core).alert.unwrap().text(), NO_LINK_HERE);
}
