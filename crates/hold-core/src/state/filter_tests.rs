//! The quick filter (Ctrl S): the list shows `..` and the names that contain the text, the
//! cursor on the first of them; the order is made off the lock, as a sort is.

use super::tests::{Feed, dir, file, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::messages;

fn entries() -> Vec<Entry> {
    vec![
        dir("Rapports"),
        dir("src"),
        file("notes.md", 10),
        file("mon-rapport.pdf", 2_000),
        file("École.txt", 5),
        file("zz.txt", 1),
    ]
}

/// The quick filter's text `text` in the active tab, its order made as the worker would.
fn filter(core: &mut Core, text: &str) -> Effects {
    let tab = tab_view(core).id;
    let fx = core.quick_filter(tab, text);
    run_sorts(core, &fx);
    fx
}

#[test]
fn the_list_shows_only_the_names_that_contain_the_text_and_parent() {
    let mut core = listed(r"D:\Projets", entries());
    let fx = filter(&mut core, "RAP");
    assert!(fx.list.is_empty(), "the disk is not read again");
    assert_eq!(fx.sort.len(), 1, "made off the lock");
    assert_eq!(names(&core), ["..", "Rapports", "mon-rapport.pdf"]);
    assert_eq!(tab_view(&core).row_count, 3);
    assert_eq!(tab_view(&core).filter.as_deref(), Some("RAP"));
    filter(&mut core, "eco");
    assert_eq!(names(&core), ["..", "École.txt"], "without accents");
}

#[test]
fn the_cursor_goes_to_the_first_entry_shown_not_parent() {
    let mut core = listed(r"D:\Projets", entries());
    core.act(Action::Last, 20, 1);
    assert_eq!(under_cursor(&core), "zz.txt");
    filter(&mut core, "o");
    assert_eq!(under_cursor(&core), "Rapports");
    assert_eq!(tab_view(&core).cursor, 1);
}

#[test]
fn up_and_down_move_within_the_filtered_list() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "rap");
    core.act(Action::Down, 20, 1);
    assert_eq!(under_cursor(&core), "mon-rapport.pdf");
    core.act(Action::Down, 20, 1);
    assert_eq!(under_cursor(&core), "mon-rapport.pdf", "the last one shown");
    core.act(Action::Up, 20, 1);
    core.act(Action::Up, 20, 1);
    assert_eq!(tab_view(&core).cursor, 0, "`..`");
}

#[test]
fn an_empty_text_takes_the_filter_away_and_the_cursor_stays() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "rap");
    core.act(Action::Down, 20, 1);
    filter(&mut core, "");
    assert_eq!(names(&core).len(), 7);
    assert_eq!(under_cursor(&core), "mon-rapport.pdf");
    assert_eq!(tab_view(&core).filter, None);
    let s = tab_view(&core).summary;
    assert!(!s.contains("filtre"), "{s}");
}

#[test]
fn the_summary_counts_what_the_list_shows_then_the_filter() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "Rap");
    let v = tab_view(&core);
    assert_eq!(
        v.summary,
        format!("{} · filtre « Rap »", messages::summary(1, 1, 2_000))
    );
    // a filter that keeps nothing is not an empty folder
    filter(&mut core, "xyz");
    let v = tab_view(&core);
    assert_eq!(names(&core), [".."]);
    assert!(!v.empty);
    assert_eq!(v.cursor, 0);
    assert_eq!(
        v.summary,
        format!("{} · filtre « xyz »", messages::summary(0, 0, 0))
    );
}

#[test]
fn the_same_names_in_another_case_only_change_the_summary() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "rap");
    core.act(Action::Down, 20, 1);
    let fx = filter(&mut core, "RAP");
    assert!(fx.sort.is_empty() && fx.resort.is_empty());
    assert_eq!(under_cursor(&core), "mon-rapport.pdf", "the cursor stays");
    assert!(tab_view(&core).summary.ends_with("filtre « RAP »"));
}

#[test]
fn another_folder_takes_the_filter_away_refresh_keeps_it() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "rap");
    let fx = core.act(Action::Refresh, 20, 1);
    assert_eq!(fx.list[0].filter.name.as_deref(), Some("rap"), "Ctrl R");
    Feed::of(&fx).batch(&mut core, entries(), true);
    assert_eq!(names(&core), ["..", "Rapports", "mon-rapport.pdf"]);
    // Entrée on « Rapports »
    let fx = core.act(Action::Open, 20, 1);
    assert_eq!(fx.list[0].filter.name, None);
    assert_eq!(tab_view(&core).filter, None);
    Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1), file("b.txt", 1)], true);
    assert_eq!(names(&core), ["..", "a.txt", "b.txt"]);
}

#[test]
fn a_folder_that_fails_brings_its_filter_back_with_its_list() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "rap");
    let fx = core.act(Action::Open, 20, 1);
    Feed::of(&fx).fail(&mut core, crate::listing::ListError::AccessDenied);
    assert_eq!(names(&core), ["..", "Rapports", "mon-rapport.pdf"]);
    assert_eq!(tab_view(&core).filter.as_deref(), Some("rap"));
}

#[test]
fn marks_act_on_the_entries_shown_and_hidden_ones_keep_theirs() {
    let mut core = listed(r"D:\Projets", entries());
    // notes.md marked before the filter
    for _ in 0..5 {
        core.act(Action::Down, 20, 1);
    }
    assert_eq!(under_cursor(&core), "notes.md");
    core.act(Action::MarkNoSize, 20, 1);
    filter(&mut core, "rap");
    assert_eq!(
        tab_view(&core).marked,
        0,
        "the summary counts the entries shown"
    );
    core.act(Action::MarkAll, 20, 1);
    assert_eq!(tab_view(&core).marked, 2);
    filter(&mut core, "");
    assert_eq!(tab_view(&core).marked, 3, "notes.md kept its mark");
    let v = tab_view(&core);
    let marked: Vec<String> = core
        .rows(v.id, v.generation, 0, 100)
        .unwrap()
        .rows
        .into_iter()
        .filter(|r| r.6 & crate::rows::MARKED != 0)
        .map(|r| r.0)
        .collect();
    assert_eq!(marked, ["Rapports", "mon-rapport", "notes"]);
}

#[test]
fn a_text_that_grows_filters_the_order_shown_without_sorting_again() {
    let mut core = listed(r"D:\Projets", entries());
    let tab = tab_view(&core).id;
    let fx = filter(&mut core, "r");
    assert_eq!(
        fx.sort[0].within.as_ref().map(|w| w.len()),
        Some(6),
        "every name's order"
    );
    let fx = filter(&mut core, "ra");
    let within = fx.sort[0].within.as_ref().expect("the order shown");
    assert_eq!(within.len(), 3, "Rapports, src, mon-rapport.pdf");
    // a shorter text, no text: the order from before the filter, filtered
    let fx = filter(&mut core, "r");
    assert_eq!(fx.sort[0].within.as_ref().map(|w| w.len()), Some(6));
    assert_eq!(names(&core), ["..", "Rapports", "src", "mon-rapport.pdf"]);
    // a sort still under way: the order shown is not the filter's yet
    let fx = core.quick_filter(tab, "ra");
    let late = core.quick_filter(tab, "rap");
    assert_eq!(late.sort[0].within.as_ref().map(|w| w.len()), Some(6));
    run_sorts(&mut core, &fx);
    run_sorts(&mut core, &late);
    assert_eq!(names(&core), ["..", "Rapports", "mon-rapport.pdf"]);
    let fx = filter(&mut core, "");
    assert_eq!(fx.sort[0].within.as_ref().map(|w| w.len()), Some(6));
    assert_eq!(names(&core).len(), 7);
}

#[test]
fn another_sort_is_sorted_again_with_the_filter() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "r");
    let fx = core.act(Action::SortReverse, 20, 1);
    assert!(fx.sort[0].within.is_none());
    assert_eq!(fx.sort[0].filter.name.as_deref(), Some("r"));
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "src", "Rapports", "mon-rapport.pdf"]);
    // the order from before the filter was sorted the other way: not used
    let fx = filter(&mut core, "");
    assert!(fx.sort[0].within.is_none());
    assert_eq!(names(&core)[1..3], ["src", "Rapports"]);
    let fx = core.act(Action::ToggleHidden, 20, 1);
    run_sorts(&mut core, &fx);
    let fx = filter(&mut core, "r");
    assert_eq!(fx.sort[0].within.as_ref().map(|w| w.len()), Some(6));
}

#[test]
fn a_listing_under_way_takes_the_filter() {
    let (mut core, mut feed) = super::tests::at(r"D:\Projets");
    feed.batch(&mut core, vec![dir("Rapports"), file("notes.md", 1)], false);
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "rap");
    assert!(fx.sort.is_empty() && fx.list.is_empty());
    assert_eq!(fx.resort[0].filter.name.as_deref(), Some("rap"));
    feed.resort(&fx);
    feed.batch(&mut core, vec![file("rapide.txt", 1)], true);
    assert_eq!(names(&core), ["..", "Rapports", "rapide.txt"]);
    assert_eq!(under_cursor(&core), "Rapports");
}

#[test]
fn each_tab_has_its_own_filter() {
    let mut core = listed(r"D:\Projets", entries());
    filter(&mut core, "rap");
    // Ctrl T: the same list, filtered the same way
    let fx = core.act(Action::TabNew, 20, 1);
    assert!(fx.list.is_empty());
    assert_eq!(names(&core), ["..", "Rapports", "mon-rapport.pdf"]);
    assert_eq!(tab_view(&core).filter.as_deref(), Some("rap"));
    filter(&mut core, "");
    assert_eq!(names(&core).len(), 7);
    core.act(Action::TabPrev, 20, 1);
    assert_eq!(names(&core), ["..", "Rapports", "mon-rapport.pdf"]);
    assert_eq!(tab_view(&core).filter.as_deref(), Some("rap"));
}
