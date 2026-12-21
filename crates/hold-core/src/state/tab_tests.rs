//! The tabs' intents (plan, task 9's state part).

use std::path::PathBuf;

use super::tests::{Feed, dir, file, listed, names, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::listing::ListError;
use crate::sort::SortKey;

fn titles(core: &Core) -> Vec<String> {
    core.snapshot().panes[0]
        .tabs
        .iter()
        .map(|t| format!("{}{}", if t.locked { "🔒" } else { "" }, t.title))
        .collect()
}

fn active(core: &Core) -> usize {
    core.snapshot().panes[0].active_tab
}

/// Tabs on `D:\a`, `D:\b`… each listed, the first one active.
fn tabs(names: &[&str]) -> Core {
    let mut core = listed(
        &format!(r"D:\{}", names[0]),
        vec![dir("sous"), file("f.txt", 1)],
    );
    for name in &names[1..] {
        let tab = tab_view(&core).id;
        core.act(Action::TabNew, 10, 1);
        let new = tab_view(&core).id;
        let mut feed = Feed::of(&core.navigate(new, &format!(r"D:\{name}")));
        feed.batch(&mut core, vec![dir("sous")], true);
        let _ = tab;
    }
    core.act(Action::TabGo(1), 10, 1);
    core
}

#[test]
fn ctrl_t_copies_folder_sort_view_and_cursor() {
    let mut core = listed(r"D:\a", vec![dir("sous"), file("f.txt", 1)]);
    core.act(Action::ViewIcons, 10, 1);
    let fx = core.act(Action::SortExt, 10, 1);
    super::tests::run_sorts(&mut core, &fx);
    core.act(Action::Down, 10, 1);
    let fx = core.act(Action::TabNew, 10, 1);
    assert!(fx.list.is_empty(), "a folder listed is not listed again");
    assert_eq!(titles(&core), ["a", "a"]);
    assert_eq!(active(&core), 1);
    let v = tab_view(&core);
    assert_eq!((v.view, v.sort.key), (View::Icons, SortKey::Ext));
    assert_eq!(under_cursor(&core), "sous");
    assert_eq!(names(&core), ["..", "sous", "f.txt"]);
}

#[test]
fn ctrl_up_opens_the_folder_under_the_cursor_in_a_new_tab() {
    let mut core = listed(r"D:\a", vec![dir("sous"), file("f.txt", 1)]);
    core.act(Action::Last, 10, 1);
    assert!(
        core.act(Action::TabOpenUnderCursor, 10, 1).list.is_empty(),
        "a file: nothing"
    );
    assert_eq!(titles(&core), ["a"]);
    core.act(Action::First, 10, 1);
    let mut up = Feed::of(&core.act(Action::TabOpenUnderCursor, 10, 1));
    assert_eq!(up.job.dir, PathBuf::from(r"D:\"));
    up.batch(&mut core, vec![dir("a"), dir("b")], true);
    assert_eq!(under_cursor(&core), "a");
    core.act(Action::TabGo(1), 10, 1);
    core.act(Action::Down, 10, 1);
    let sub = Feed::of(&core.act(Action::TabOpenUnderCursor, 10, 1));
    assert_eq!(sub.job.dir, PathBuf::from(r"D:\a\sous"));
    assert_eq!(titles(&core), ["a", "sous", "D:"]);
    assert_eq!(active(&core), 1);
}

#[test]
fn ctrl_w_spares_the_last_tab_and_locked_ones() {
    let mut core = tabs(&["a"]);
    core.act(Action::TabClose, 10, 1);
    assert_eq!(titles(&core), ["a"]);
    let mut core = tabs(&["a", "b"]);
    core.act(Action::TabLock, 10, 1);
    core.act(Action::TabClose, 10, 1);
    assert_eq!(titles(&core), ["🔒a", "b"]);
    core.act(Action::TabNext, 10, 1);
    let b = tab_view(&core).id;
    let fx = core.act(Action::TabClose, 10, 1);
    assert_eq!(fx.cancel, [b], "closing a tab gives up its listing");
    assert_eq!(titles(&core), ["🔒a"]);
}

#[test]
fn closing_the_active_tab_shows_its_right_neighbour() {
    let mut core = tabs(&["a", "b", "c"]);
    core.act(Action::TabGo(2), 10, 1);
    core.act(Action::TabClose, 10, 1);
    assert_eq!(
        (titles(&core), active(&core)),
        (vec!["a".into(), "c".into()], 1)
    );
    core.act(Action::TabClose, 10, 1);
    assert_eq!((titles(&core), active(&core)), (vec!["a".into()], 0));
    let mut core = tabs(&["a", "b", "c"]);
    let c = core.snapshot().panes[0].tabs[2].id;
    core.tab_close(c);
    assert_eq!(
        (titles(&core), active(&core)),
        (vec!["a".into(), "b".into()], 0)
    );
}

#[test]
fn ctrl_shift_w_keeps_the_active_tab_and_locked_ones() {
    let mut core = tabs(&["a", "b", "c", "d"]);
    core.act(Action::TabGo(2), 10, 1);
    core.act(Action::TabLock, 10, 1);
    core.act(Action::TabGo(3), 10, 1);
    let fx = core.act(Action::TabCloseOthers, 10, 1);
    assert_eq!(fx.cancel.len(), 2);
    assert_eq!(titles(&core), ["🔒b", "c"]);
    assert_eq!(tab_view(&core).path, r"D:\c");
}

#[test]
fn ctrl_shift_t_reopens_where_it_was_ten_at_most() {
    let mut core = tabs(&["a", "b", "c"]);
    core.act(Action::TabGo(2), 10, 1);
    core.act(Action::SortSize, 10, 1);
    core.act(Action::TabClose, 10, 1);
    let fx = core.act(Action::TabReopen, 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\b"));
    assert_eq!(fx.list[0].sort.key, SortKey::Size);
    assert_eq!(titles(&core), ["a", "b", "c"]);
    assert_eq!(active(&core), 1);
    assert!(
        core.act(Action::TabReopen, 10, 1).list.is_empty(),
        "nothing more to reopen"
    );

    let mut core = tabs(&["a"]);
    for i in 0..12 {
        let tab = tab_view(&core).id;
        core.act(Action::TabNew, 10, 1);
        let new = tab_view(&core).id;
        core.navigate(new, &format!(r"D:\t{i}"));
        let _ = tab;
        core.act(Action::TabClose, 10, 1);
    }
    let mut back = 0;
    while !core.act(Action::TabReopen, 10, 1).list.is_empty() {
        back += 1;
    }
    assert_eq!(back, MAX_CLOSED);
}

#[test]
fn alt_n_goes_to_tab_n_and_alt_9_to_the_last() {
    let mut core = tabs(&["a", "b", "c"]);
    core.act(Action::TabGo(9), 10, 1);
    assert_eq!(active(&core), 2);
    core.act(Action::TabGo(2), 10, 1);
    assert_eq!(active(&core), 1);
    core.act(Action::TabGo(5), 10, 1);
    assert_eq!(active(&core), 1, "no fifth tab");
    core.act(Action::TabNext, 10, 1);
    core.act(Action::TabNext, 10, 1);
    assert_eq!(active(&core), 0, "Ctrl Tab goes round");
    core.act(Action::TabPrev, 10, 1);
    assert_eq!(active(&core), 2);
}

#[test]
fn navigating_in_a_locked_tab_opens_a_new_tab_right_of_it() {
    let mut core = tabs(&["a", "b"]);
    core.act(Action::TabLock, 10, 1);
    core.act(Action::Down, 10, 1);
    let fx = core.act(Action::Open, 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\a\sous"));
    assert_eq!(titles(&core), ["🔒a", "sous", "b"]);
    assert_eq!(active(&core), 1);
    core.act(Action::TabGo(1), 10, 1);
    let fx = core.act(Action::Parent, 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\"));
    assert_eq!(titles(&core), ["🔒a", "D:", "sous", "b"]);
    core.act(Action::TabGo(1), 10, 1);
    let fx = core.act(Action::Refresh, 10, 1);
    assert_eq!(
        fx.list[0].dir,
        PathBuf::from(r"D:\a"),
        "a refresh stays in the tab"
    );
    assert_eq!(titles(&core).len(), 4);
}

#[test]
fn a_tab_opened_for_an_unreadable_folder_closes_and_alerts_where_it_came_from() {
    let mut core = tabs(&["a"]);
    core.act(Action::TabLock, 10, 1);
    let tab = tab_view(&core).id;
    let feed = Feed::of(&core.navigate(tab, r"D:\Interdit"));
    assert_eq!(titles(&core).len(), 2);
    feed.fail(&mut core, ListError::AccessDenied);
    assert_eq!(titles(&core), ["🔒a"]);
    let v = tab_view(&core);
    assert_eq!(v.id, tab);
    assert_eq!(v.alert.unwrap().text(), r"Accès refusé : D:\Interdit");
    assert!(
        core.act(Action::TabReopen, 10, 1).list.is_empty(),
        "it is not a tab to reopen"
    );
}

#[test]
fn locking_from_the_tab_menu() {
    let mut core = tabs(&["a", "b"]);
    let b = core.snapshot().panes[0].tabs[1].id;
    core.tab_lock(b);
    assert_eq!(titles(&core), ["a", "🔒b"]);
    assert_eq!(active(&core), 0, "the menu does not switch tabs");
    core.tab_lock(b);
    assert_eq!(titles(&core), ["a", "b"]);
    core.tab_select(b);
    assert_eq!(active(&core), 1);
}
