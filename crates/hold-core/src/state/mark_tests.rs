//! Marking: Space, Insert, Shift ↑ ↓, the collective marks, masks, Ctrl and Shift clicks,
//! and the summary of the marks (lot 2, task 2).

use super::tests::{Feed, at, dir, file, hidden, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::rows::MARKED;

/// The names of the rows marked, in the list's order.
fn marked(core: &Core) -> Vec<String> {
    let v = tab_view(core);
    let rows = core.rows(v.id, v.generation, 0, 10_000).unwrap().rows;
    names(core)
        .into_iter()
        .zip(rows)
        .filter(|(_, r)| r.6 & MARKED != 0)
        .map(|(n, _)| n)
        .collect()
}

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

/// `D:\x` with `..`, two folders and four files.
fn sample() -> Core {
    listed(
        r"D:\x",
        vec![
            dir("docs"),
            dir("src"),
            file("a.rs", 100),
            file("b.rs", 200),
            file("c.toml", 300),
            file("README", 400),
        ],
    )
}

/// Space then ↓: what Space did before it stopped moving the cursor (2026-12-21).
fn space_down(core: &mut Core) -> Effects {
    let fx = act(core, Action::Mark);
    act(core, Action::Down);
    fx
}

#[test]
fn space_marks_and_stays() {
    let mut core = sample();
    // on `..`: nothing marked, the cursor stays
    act(&mut core, Action::Mark);
    assert!(marked(&core).is_empty());
    assert_eq!(under_cursor(&core), "..");
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::Mark);
    assert_eq!(marked(&core), ["docs"]);
    assert_eq!(under_cursor(&core), "docs");
    // (the folder's size is task 3's: no listing, no sort)
    assert!(fx.list.is_empty() && fx.sort.is_empty());
    act(&mut core, Action::Mark);
    assert!(marked(&core).is_empty(), "Space again unmarks");
    assert_eq!(tab_view(&core).marked, 0);
    assert_eq!(under_cursor(&core), "docs");
}

#[test]
fn insert_marks_and_moves_down_without_size() {
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkNoSize);
    act(&mut core, Action::MarkNoSize);
    assert_eq!(marked(&core), ["docs", "src"]);
    assert_eq!(under_cursor(&core), "a.rs");
    assert_eq!(tab_view(&core).marked, 2);
}

#[test]
fn marking_changes_the_rows_generation() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let before = tab_view(&core);
    act(&mut core, Action::Mark);
    let after = tab_view(&core);
    assert_ne!(
        before.generation, after.generation,
        "the view asks for the rows again"
    );
    assert!(core.rows(before.id, before.generation, 0, 10).is_err());
}

#[test]
fn shift_down_marks_then_unmarks_from_marked_start() {
    let mut core = sample();
    act(&mut core, Action::MarkDown);
    act(&mut core, Action::MarkDown);
    act(&mut core, Action::MarkDown);
    assert_eq!(marked(&core), ["docs", "src"], "`..` is never marked");
    assert_eq!(under_cursor(&core), "a.rs");
    core.end_mark_run();
    // from a marked entry: Shift ↑ unmarks, as long as Shift is held
    act(&mut core, Action::Up);
    act(&mut core, Action::MarkUp);
    assert_eq!(marked(&core), ["docs"]);
    // on an unmarked entry within the same run: it stays unmarked
    act(&mut core, Action::MarkUp);
    assert!(marked(&core).is_empty());
    assert_eq!(under_cursor(&core), "..");
    // Shift let go: a run from an unmarked entry marks again
    core.end_mark_run();
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkDown);
    assert_eq!(marked(&core), ["docs"]);
    // any other key ends the run as well
    act(&mut core, Action::First);
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkDown);
    assert!(marked(&core).is_empty(), "docs was marked: the run unmarks");
}

#[test]
fn ctrl_a_marks_all_but_parent_row() {
    let mut core = sample();
    act(&mut core, Action::MarkAll);
    assert_eq!(
        marked(&core),
        ["docs", "src", "a.rs", "b.rs", "c.toml", "README"]
    );
    assert_eq!(tab_view(&core).marked, 6);
    act(&mut core, Action::UnmarkAll);
    assert!(marked(&core).is_empty());
}

#[test]
fn invert_takes_folders_and_files() {
    let mut core = sample();
    act(&mut core, Action::Down);
    space_down(&mut core);
    act(&mut core, Action::Down);
    space_down(&mut core);
    assert_eq!(marked(&core), ["docs", "a.rs"]);
    act(&mut core, Action::InvertMarks);
    assert_eq!(marked(&core), ["src", "b.rs", "c.toml", "README"]);
}

#[test]
fn invert_three_folders_of_ten_gives_the_seven_others() {
    let names = ["d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7", "d8", "d9"];
    let mut core = listed(r"D:\x", names.iter().map(|n| dir(n)).collect());
    act(&mut core, Action::Down);
    for _ in 0..3 {
        space_down(&mut core);
    }
    assert_eq!(marked(&core), names[..3]);
    act(&mut core, Action::InvertMarks);
    assert_eq!(marked(&core), names[3..], "`..` is never marked");
}

#[test]
fn same_ext_marks_files_of_cursor_ext() {
    let mut core = listed(
        r"D:\x",
        vec![
            dir("x.rs"),
            file("a.rs", 1),
            file("B.RS", 1),
            file("c.toml", 1),
            file("d", 1),
        ],
    );
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkSameExt);
    assert!(marked(&core).is_empty(), "on a folder: nothing");
    act(&mut core, Action::Last);
    act(&mut core, Action::Up);
    act(&mut core, Action::Mark);
    assert_eq!(marked(&core), ["c.toml"]);
    act(&mut core, Action::First);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    assert_eq!(under_cursor(&core), "a.rs");
    act(&mut core, Action::MarkSameExt);
    assert_eq!(
        marked(&core),
        ["a.rs", "B.RS", "c.toml"],
        "added to the marks"
    );
    act(&mut core, Action::Last);
    act(&mut core, Action::UnmarkAll);
    act(&mut core, Action::MarkSameExt);
    assert_eq!(marked(&core), ["d"], "no extension: the files without one");
}

#[test]
fn masks_mark_and_unmark() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    core.mark_mask(tab, "*.rs;*.toml", true);
    assert_eq!(marked(&core), ["a.rs", "b.rs", "c.toml"]);
    core.mark_mask(tab, r"src\", true);
    assert_eq!(marked(&core), ["src", "a.rs", "b.rs", "c.toml"]);
    core.mark_mask(tab, "*.*", false);
    assert_eq!(marked(&core), ["src"], "files only: the folder stays");
    core.mark_mask(tab, "*.*", true);
    assert_eq!(marked(&core), ["src", "a.rs", "b.rs", "c.toml", "README"]);
}

#[test]
fn restore_gives_marks_before_last_collective_change() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    act(&mut core, Action::Down);
    space_down(&mut core);
    space_down(&mut core);
    assert_eq!(marked(&core), ["docs", "src"]);
    act(&mut core, Action::UnmarkAll);
    assert!(marked(&core).is_empty());
    act(&mut core, Action::RestoreMarks);
    assert_eq!(marked(&core), ["docs", "src"]);
    act(&mut core, Action::InvertMarks);
    assert_eq!(marked(&core), ["a.rs", "b.rs", "c.toml", "README"]);
    act(&mut core, Action::RestoreMarks);
    assert_eq!(marked(&core), ["docs", "src"]);
    core.mark_mask(tab, "*.rs", true);
    act(&mut core, Action::Down);
    space_down(&mut core);
    act(&mut core, Action::RestoreMarks);
    assert_eq!(
        marked(&core),
        ["docs", "src"],
        "Space is not a collective change"
    );
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::RestoreMarks);
    assert_eq!(marked(&core), ["docs", "src"]);
}

#[test]
fn marks_follow_entries_across_batches_and_resort() {
    let (mut core, mut feed) = at(r"D:\x");
    feed.batch(&mut core, vec![file("m.txt", 1), file("z.txt", 1)], false);
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    assert_eq!(marked(&core), ["m.txt"]);
    // a batch puts entries before it
    feed.batch(&mut core, vec![file("a.txt", 1), file("b.txt", 1)], false);
    assert_eq!(marked(&core), ["m.txt"]);
    // the sort changes while the listing runs
    let fx = act(&mut core, Action::SortReverse);
    feed.resort(&fx);
    feed.batch(&mut core, vec![file("n.txt", 1)], true);
    assert_eq!(
        names(&core),
        ["..", "z.txt", "n.txt", "m.txt", "b.txt", "a.txt"]
    );
    assert_eq!(marked(&core), ["m.txt"]);
    // a sort of the listed folder, off the lock
    let fx = act(&mut core, Action::SortReverse);
    run_sorts(&mut core, &fx);
    assert_eq!(marked(&core), ["m.txt"]);
    assert_eq!(names(&core)[3], "m.txt");
    // marks made while a sort runs stay on their entries
    let fx = act(&mut core, Action::SortReverse);
    act(&mut core, Action::First);
    act(&mut core, Action::Down);
    assert_eq!(under_cursor(&core), "a.txt");
    act(&mut core, Action::Mark);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core)[5], "a.txt");
    assert_eq!(marked(&core), ["m.txt", "a.txt"]);
}

#[test]
fn hidden_marked_entries_are_not_counted() {
    let mut core = listed(r"D:\x", vec![file("a", 1), hidden("h")]);
    let fx = act(&mut core, Action::ToggleHidden);
    run_sorts(&mut core, &fx);
    act(&mut core, Action::MarkAll);
    assert_eq!(tab_view(&core).marked, 2);
    let fx = act(&mut core, Action::ToggleHidden);
    run_sorts(&mut core, &fx);
    let v = tab_view(&core);
    assert_eq!(v.marked, 1, "a hidden entry is not counted");
    assert_eq!(
        v.summary,
        "1 marqué sur 1, 1\u{a0}o · 0 dossier · 1 fichier, 1\u{a0}o"
    );
}

#[test]
fn marks_cleared_on_folder_change() {
    let mut core = sample();
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::First);
    act(&mut core, Action::Down);
    let mut feed = Feed::of(&act(&mut core, Action::Open));
    assert_eq!(tab_view(&core).marked, 0);
    feed.batch(&mut core, vec![file("a.rs", 1)], true);
    assert!(marked(&core).is_empty());
    // back: the marks are gone, and Num/ has nothing to give
    let mut back = Feed::of(&act(&mut core, Action::Back));
    back.batch(
        &mut core,
        vec![dir("docs"), dir("src"), file("a.rs", 100)],
        true,
    );
    assert!(marked(&core).is_empty());
    act(&mut core, Action::RestoreMarks);
    assert!(marked(&core).is_empty());
}

#[test]
fn marks_kept_when_the_folder_could_not_be_opened() {
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    let tab = tab_view(&core).id;
    let feed = Feed::of(&core.navigate(tab, r"D:\interdit"));
    feed.fail(&mut core, crate::listing::ListError::AccessDenied);
    assert_eq!(tab_view(&core).path, r"D:\x");
    assert_eq!(marked(&core), ["docs"]);
}

#[test]
fn refresh_keeps_marks_by_name() {
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    act(&mut core, Action::Last);
    act(&mut core, Action::Mark);
    act(&mut core, Action::UnmarkAll);
    act(&mut core, Action::RestoreMarks);
    assert_eq!(marked(&core), ["docs", "README"]);
    let mut feed = Feed::of(&act(&mut core, Action::Refresh));
    // the list shown stays until the first batch, marks and all
    assert_eq!(marked(&core), ["docs", "README"]);
    feed.batch(&mut core, vec![file("README", 1), file("new", 1)], false);
    assert_eq!(marked(&core), ["README"]);
    feed.batch(&mut core, vec![dir("docs")], true);
    assert_eq!(marked(&core), ["docs", "README"]);
    // Num/ still knows the marks before the last collective change, by name
    act(&mut core, Action::UnmarkAll);
    act(&mut core, Action::RestoreMarks);
    assert_eq!(marked(&core), ["docs", "README"]);
}

#[test]
fn summary_with_marks() {
    // 6 folders and 8 files, 316,8 Ko
    let mut entries: Vec<_> = (0..6).map(|i| dir(&format!("d{i}"))).collect();
    entries.extend((0..7).map(|i| file(&format!("f{i}"), 100)));
    entries.push(file("gros", 324_403 - 700));
    let mut core = listed(r"D:\x", entries);
    let v = tab_view(&core);
    assert_eq!(v.summary, "6 dossiers · 8 fichiers, 316,8\u{a0}Ko");
    assert_eq!(v.marked, 0);
    act(&mut core, Action::Last);
    space_down(&mut core);
    assert_eq!(
        tab_view(&core).summary,
        "1 marqué sur 14, 316,1\u{a0}Ko · 6 dossiers · 8 fichiers, 316,8\u{a0}Ko"
    );
    let mut core = listed(
        r"D:\x",
        (0..14)
            .map(|i| file(&format!("f{i:02}"), 419_431))
            .collect(),
    );
    act(&mut core, Action::Down);
    space_down(&mut core);
    space_down(&mut core);
    space_down(&mut core);
    let v = tab_view(&core);
    assert_eq!(v.marked, 3);
    assert!(
        v.summary
            .starts_with("3 marqués sur 14, 1,2\u{a0}Mo · 0 dossier · 14 fichiers, "),
        "{}",
        v.summary
    );
}

#[test]
fn ctrl_click_toggles() {
    let mut core = sample();
    let v = tab_view(&core);
    core.mark_row(v.id, v.generation, 3);
    assert_eq!(marked(&core), ["a.rs"]);
    assert_eq!(under_cursor(&core), "a.rs");
    let v = tab_view(&core);
    core.mark_row(v.id, v.generation, 3);
    assert!(marked(&core).is_empty());
    // `..` is never marked; a click drawn before the order changed does nothing
    let v = tab_view(&core);
    core.mark_row(v.id, v.generation, 0);
    assert!(marked(&core).is_empty());
    let fx = act(&mut core, Action::SortReverse);
    run_sorts(&mut core, &fx);
    core.mark_row(v.id, v.generation, 2);
    assert!(marked(&core).is_empty());
}

#[test]
fn shift_click_marks_range() {
    let mut core = sample();
    let v = tab_view(&core);
    // from `..` to b.rs: `..` left out
    core.mark_range(v.id, v.generation, 4);
    assert_eq!(marked(&core), ["docs", "src", "a.rs", "b.rs"]);
    assert_eq!(under_cursor(&core), "b.rs");
    // upwards, over marked entries: they stay marked
    act(&mut core, Action::Last);
    let v = tab_view(&core);
    core.mark_range(v.id, v.generation, 3);
    assert_eq!(
        marked(&core),
        ["docs", "src", "a.rs", "b.rs", "c.toml", "README"]
    );
    assert_eq!(under_cursor(&core), "a.rs");
}

#[test]
fn a_click_on_another_pane_s_row_marks_there() {
    let mut core = sample();
    act(&mut core, Action::TwoPanes);
    let left = core.snapshot().panes[0].tab.clone();
    act(&mut core, Action::OtherPane);
    core.mark_row(left.id, left.generation, 1);
    assert_eq!(core.snapshot().active_pane, 0);
    assert_eq!(marked(&core), ["docs"]);
}

#[test]
fn num_slash_during_a_refresh_keeps_the_names_still_to_come() {
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    act(&mut core, Action::Last);
    act(&mut core, Action::Mark);
    assert_eq!(marked(&core), ["docs", "README"]);
    let mut feed = Feed::of(&act(&mut core, Action::Refresh));
    // README is in the first batch, docs still to come
    feed.batch(&mut core, vec![file("README", 1)], false);
    assert_eq!(marked(&core), ["README"]);
    act(&mut core, Action::UnmarkAll);
    assert!(marked(&core).is_empty());
    act(&mut core, Action::RestoreMarks);
    assert_eq!(marked(&core), ["README"]);
    feed.batch(&mut core, vec![dir("docs")], true);
    assert_eq!(marked(&core), ["docs", "README"], "docs came back too");
}

#[test]
fn a_click_on_rows_drawn_before_a_mark_still_lands() {
    let mut core = sample();
    let drawn = tab_view(&core);
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    assert_ne!(tab_view(&core).generation, drawn.generation);
    // the order did not change: the click is on the row it was drawn on
    core.cursor_to(drawn.id, drawn.generation, 4);
    assert_eq!(under_cursor(&core), "b.rs");
    core.mark_row(drawn.id, drawn.generation, 3);
    assert_eq!(marked(&core), ["docs", "a.rs"]);
    core.mark_range(drawn.id, drawn.generation, 5);
    assert_eq!(marked(&core), ["docs", "a.rs", "b.rs", "c.toml"]);
    // the rows themselves are still refused at the old generation (ADR 0005)
    assert!(core.rows(drawn.id, drawn.generation, 0, 10).is_err());
}

#[test]
fn a_click_on_rows_drawn_before_a_sort_is_dropped() {
    let mut core = sample();
    let drawn = tab_view(&core);
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    let fx = act(&mut core, Action::SortReverse);
    run_sorts(&mut core, &fx);
    let at = tab_view(&core).cursor;
    core.cursor_to(drawn.id, drawn.generation, 4);
    assert_eq!(tab_view(&core).cursor, at, "the order changed: dropped");
}

// ---- the drag that selects (decisions 144, 161) ----

#[test]
fn with_ctrl_a_row_the_drag_left_is_as_it_was_before_it() {
    // the case f07 of the review: a row the page had not received (README here, unmarked
    // before): swept going, then left coming back, it ends unmarked, as before the drag
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    assert_eq!(marked(&core), ["src"]);
    let v = tab_view(&core);
    core.drag_mark(v.id, v.generation, 1, 6, true, true);
    assert_eq!(
        marked(&core),
        ["docs", "src", "a.rs", "b.rs", "c.toml", "README"]
    );
    core.drag_mark(v.id, v.generation, 1, 3, true, false);
    assert_eq!(marked(&core), ["docs", "src", "a.rs"]);
    assert_eq!(under_cursor(&core), "a.rs");
    // and back past `src`, marked before: still marked, though the drag no longer covers it
    core.drag_mark(v.id, v.generation, 1, 1, true, false);
    assert_eq!(marked(&core), ["docs", "src"]);
    core.drag_mark_end();
}

#[test]
fn with_ctrl_a_row_marked_before_stays_marked_when_the_drag_leaves_it() {
    let mut core = sample();
    act(&mut core, Action::Last);
    act(&mut core, Action::Mark);
    assert_eq!(marked(&core), ["README"]);
    let v = tab_view(&core);
    core.drag_mark(v.id, v.generation, 3, 6, true, true);
    assert_eq!(marked(&core), ["a.rs", "b.rs", "c.toml", "README"]);
    core.drag_mark(v.id, v.generation, 3, 2, true, false);
    assert_eq!(marked(&core), ["src", "a.rs", "README"]);
}

#[test]
fn without_ctrl_the_drag_marks_its_rows_alone_and_num_slash_gives_back_the_others() {
    let mut core = sample();
    act(&mut core, Action::Last);
    act(&mut core, Action::Mark);
    let v = tab_view(&core);
    core.drag_mark(v.id, v.generation, 2, 4, false, true);
    assert_eq!(marked(&core), ["src", "a.rs", "b.rs"]);
    core.drag_mark(v.id, v.generation, 2, 3, false, false);
    assert_eq!(marked(&core), ["src", "a.rs"]);
    // (`..` is never marked)
    core.drag_mark(v.id, v.generation, 2, 0, false, false);
    assert_eq!(marked(&core), ["docs", "src"]);
    core.drag_mark_end();
    act(&mut core, Action::RestoreMarks);
    assert_eq!(marked(&core), ["README"]);
}

#[test]
fn a_new_drag_starts_from_the_marks_the_last_one_left() {
    let mut core = sample();
    let v = tab_view(&core);
    core.drag_mark(v.id, v.generation, 1, 2, false, true);
    core.drag_mark_end();
    assert_eq!(marked(&core), ["docs", "src"]);
    let v = tab_view(&core);
    core.drag_mark(v.id, v.generation, 5, 6, true, true);
    core.drag_mark(v.id, v.generation, 5, 4, true, false);
    assert_eq!(marked(&core), ["docs", "src", "b.rs", "c.toml"]);
}

#[test]
fn a_drag_on_rows_drawn_before_a_sort_is_dropped_and_ended() {
    let mut core = sample();
    let drawn = tab_view(&core);
    core.drag_mark(drawn.id, drawn.generation, 1, 2, true, true);
    assert_eq!(marked(&core), ["docs", "src"]);
    let fx = act(&mut core, Action::SortReverse);
    run_sorts(&mut core, &fx);
    let before = marked(&core);
    core.drag_mark(drawn.id, drawn.generation, 1, 5, true, false);
    assert_eq!(marked(&core), before, "the order changed: dropped");
    assert!(core.drag.is_none(), "and the drag is over");
}

#[test]
fn a_drag_whose_end_was_lost_is_not_taken_up_by_the_next_from_the_same_row() {
    // (the page reloaded in the middle of a drag: `drag_mark_end` never came)
    let mut core = sample();
    let v = tab_view(&core);
    core.drag_mark(v.id, v.generation, 2, 3, true, true);
    assert_eq!(marked(&core), ["src", "a.rs"]);
    act(&mut core, Action::UnmarkAll);
    act(&mut core, Action::Last);
    act(&mut core, Action::Mark);
    assert_eq!(marked(&core), ["README"]);
    // a new drag from the same row, with Ctrl: it starts from the marks as they are now
    let v = tab_view(&core);
    core.drag_mark(v.id, v.generation, 2, 6, true, true);
    core.drag_mark(v.id, v.generation, 2, 2, true, false);
    assert_eq!(marked(&core), ["src", "README"]);
}
