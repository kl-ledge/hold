//! The folder history popup (Alt ↓) and the quick jump (Ctrl Alt lettre): the places the
//! snapshot lists, a place chosen moving the history as Alt ← would, and the cursor going
//! to the names that start with the text typed.

use std::path::PathBuf;

use super::tests::{Feed, dir, file, listed, tab_view, under_cursor};
use super::*;
use crate::jump::JumpFrom;
use crate::keymap::Action;

/// A tab that went `C:\` → `C:\A` → `C:\A\B` → `D:\`, then came back once: on `C:\A\B`.
fn walked() -> Core {
    let mut core = listed(r"C:\", vec![]);
    let tab = tab_view(&core).id;
    for to in [r"C:\A", r"C:\A\B", r"D:\"] {
        let fx = core.navigate(tab, to);
        Feed::of(&fx).batch(&mut core, vec![], true);
    }
    let fx = core.act(Action::Back, 20, 1);
    Feed::of(&fx).batch(&mut core, vec![], true);
    core
}

fn places(core: &Core) -> Vec<(String, String, i32)> {
    tab_view(core)
        .history
        .into_iter()
        .map(|h| (h.name, h.path, h.step))
        .collect()
}

#[test]
fn history_lists_distinct_folders_newest_first_the_open_one_at_zero() {
    let core = walked();
    assert_eq!(
        places(&core),
        [
            ("D:".to_string(), r"D:\".to_string(), 1),
            ("B".to_string(), r"C:\A\B".to_string(), 0),
            ("A".to_string(), r"C:\A".to_string(), -1),
            ("C:".to_string(), r"C:\".to_string(), -2),
        ]
    );
}

#[test]
fn history_keeps_twenty_folders() {
    let mut core = listed(r"C:\", vec![]);
    let tab = tab_view(&core).id;
    for i in 0..30 {
        let fx = core.navigate(tab, &format!(r"C:\{i}"));
        Feed::of(&fx).batch(&mut core, vec![], true);
    }
    // and one met twice
    let fx = core.navigate(tab, r"C:\28");
    Feed::of(&fx).batch(&mut core, vec![], true);
    let all = places(&core);
    assert_eq!(all.len(), 20);
    assert_eq!(all[0].1, r"C:\28");
    assert_eq!(all[1].1, r"C:\29");
    assert_eq!(
        all.iter().filter(|p| p.1 == r"C:\28").count(),
        1,
        "distinct folders"
    );
}

#[test]
fn a_place_chosen_moves_the_history_as_alt_left_would() {
    let mut core = walked();
    let tab = tab_view(&core).id;
    // one step back: C:\A, the cursor on the folder left, as Alt ← gives
    let fx = core.history_go(tab, -1);
    let mut feed = Feed::of(&fx);
    assert_eq!(feed.job.dir, PathBuf::from(r"C:\A"));
    feed.batch(&mut core, vec![dir("B"), dir("Z")], true);
    assert_eq!(under_cursor(&core), "B");
    // one more: C:\, nothing behind, two places ahead
    let fx = core.history_go(tab, -1);
    Feed::of(&fx).batch(&mut core, vec![dir("A")], true);
    let v = tab_view(&core);
    assert_eq!(v.path, r"C:\");
    assert!(!v.can_back);
    assert!(v.can_forward, "what was ahead stays ahead");
    let steps: Vec<i32> = v.history.iter().map(|h| h.step).collect();
    assert_eq!(steps, [3, 2, 1, 0]);
    // three steps forward: what Alt → three times would give
    let fx = core.history_go(tab, 3);
    Feed::of(&fx).batch(&mut core, vec![], true);
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\");
    assert!(!v.can_forward);
    assert!(v.can_back);
}

#[test]
fn a_place_out_of_the_history_or_here_does_nothing() {
    let mut core = walked();
    let tab = tab_view(&core).id;
    assert!(core.history_go(tab, 0).list.is_empty());
    assert!(core.history_go(tab, -3).list.is_empty());
    assert!(core.history_go(tab, 2).list.is_empty());
    assert_eq!(tab_view(&core).path, r"C:\A\B");
}

#[test]
fn a_place_chosen_in_a_locked_tab_opens_in_a_new_tab() {
    let mut core = walked();
    let tab = tab_view(&core).id;
    core.tab_lock(tab);
    let fx = core.history_go(tab, -1);
    assert_eq!(Feed::of(&fx).job.dir, PathBuf::from(r"C:\A"));
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 2);
    assert_ne!(s.panes[0].tab.id, tab);
}

fn jump_list() -> Core {
    listed(
        r"D:\x",
        vec![
            dir("Écoles"),
            dir("build"),
            file("Cargo.toml", 1),
            file("ecran.png", 1),
            file("echo.txt", 1),
            file("README.md", 1),
        ],
    )
}

#[test]
fn quick_jump_goes_to_the_first_name_with_the_text_without_case_or_accents() {
    let mut core = jump_list();
    let tab = tab_view(&core).id;
    core.act(Action::Last, 20, 1);
    core.quick_jump(tab, "E", JumpFrom::First);
    assert_eq!(under_cursor(&core), "Écoles");
    core.quick_jump(tab, "ech", JumpFrom::First);
    assert_eq!(under_cursor(&core), "echo.txt");
    core.quick_jump(tab, "C", JumpFrom::First);
    assert_eq!(under_cursor(&core), "Cargo.toml");
    // no name starts so: the cursor stays
    core.quick_jump(tab, "cz", JumpFrom::First);
    assert_eq!(under_cursor(&core), "Cargo.toml");
    // `..` is not a name
    core.quick_jump(tab, ".", JumpFrom::First);
    assert_eq!(under_cursor(&core), "Cargo.toml");
}

#[test]
fn quick_jump_down_and_up_go_to_the_next_and_previous_match() {
    let mut core = jump_list();
    let tab = tab_view(&core).id;
    core.quick_jump(tab, "é", JumpFrom::First);
    assert_eq!(under_cursor(&core), "Écoles");
    // the list: .., build, Écoles, Cargo.toml, echo.txt, ecran.png, README.md
    core.quick_jump(tab, "é", JumpFrom::Next);
    assert_eq!(under_cursor(&core), "echo.txt");
    core.quick_jump(tab, "é", JumpFrom::Next);
    assert_eq!(under_cursor(&core), "ecran.png");
    // the last one: ↓ stays
    core.quick_jump(tab, "é", JumpFrom::Next);
    assert_eq!(under_cursor(&core), "ecran.png");
    core.quick_jump(tab, "é", JumpFrom::Previous);
    assert_eq!(under_cursor(&core), "echo.txt");
    core.quick_jump(tab, "é", JumpFrom::Previous);
    core.quick_jump(tab, "é", JumpFrom::Previous);
    assert_eq!(under_cursor(&core), "Écoles", "the first one: ↑ stays");
}

#[test]
fn quick_jump_and_alt_down_are_the_views() {
    let mut core = jump_list();
    let before = tab_view(&core);
    assert!(core.act(Action::History, 20, 1).is_empty());
    assert!(core.act(Action::QuickJump('E'), 20, 1).is_empty());
    assert_eq!(tab_view(&core).cursor, before.cursor);
}
