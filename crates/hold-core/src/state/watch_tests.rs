//! The list follows the disk: what a watched folder's changes do to its tab (lot 3, task 3).

use std::path::PathBuf;

use super::tests::{Feed, dir, file, hidden, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::entry::Entry;
use crate::keymap::Action;
use crate::listing::{Changed, Changes, FolderSize, ListError};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

/// The watch of the active tab, as [`Core::watches`] gives it.
fn watch_of(core: &mut Core) -> WatchJob {
    let id = tab_view(core).id;
    core.watches()
        .into_iter()
        .find(|w| w.tab == id)
        .expect("the active tab is watched")
}

/// The names `changed` read again, each with the entry it is now (`None`: gone).
fn read(changed: Vec<(&str, Option<Entry>)>) -> Changes {
    Changes::Names {
        changed: changed
            .into_iter()
            .map(|(name, entry)| Changed {
                name: name.into(),
                entry,
            })
            .collect(),
        renamed: Vec::new(),
    }
}

/// Hands the active tab `changes`, as the watch service would.
fn change(core: &mut Core, changes: Changes) -> Effects {
    let w = watch_of(core);
    core.on_changes(w.tab, w.epoch, changes)
}

/// The names of the rows marked.
fn marked(core: &Core) -> Vec<String> {
    let v = tab_view(core);
    let rows = core.rows(v.id, v.generation, 0, 10_000).unwrap().rows;
    names(core)
        .into_iter()
        .zip(rows)
        .filter(|(_, r)| r.6 & crate::rows::MARKED != 0)
        .map(|(n, _)| n)
        .collect()
}

/// The Size column of the row named `name`.
fn size_of(core: &Core, name: &str) -> String {
    let v = tab_view(core);
    let rows = core.rows(v.id, v.generation, 0, 10_000).unwrap().rows;
    let at = names(core).iter().position(|n| n == name).expect("a row");
    rows[at].2.clone()
}

/// `D:\x` with `..`, a folder and three files.
fn sample() -> Core {
    listed(
        r"D:\x",
        vec![
            dir("docs"),
            file("a.txt", 1),
            file("c.txt", 3),
            file("e.txt", 5),
        ],
    )
}

/// Alt Shift Enter, each folder's size given: 2 048 bytes.
fn with_folder_sizes(core: &mut Core) {
    let fx = act(core, Action::FolderSizes);
    assert!(!fx.sizes.is_empty());
    for job in &fx.sizes {
        core.on_size(
            job.tab,
            job.epoch,
            job.walk,
            FolderSize {
                bytes: 2048,
                partial: false,
            },
        );
    }
}

#[test]
fn changes_add_update_remove_entries() {
    let mut core = sample();
    let fx = change(
        &mut core,
        read(vec![
            ("b.txt", Some(file("b.txt", 2))),
            ("c.txt", Some(file("c.txt", 30_000))),
            ("e.txt", None),
        ]),
    );
    assert!(fx.is_empty(), "nothing read again: {fx:?}");
    assert_eq!(names(&core), ["..", "docs", "a.txt", "b.txt", "c.txt"]);
    assert_eq!(size_of(&core, "c.txt"), "29,3\u{a0}Ko");
    let v = tab_view(&core);
    assert!(v.summary.contains("3 fichiers"), "{}", v.summary);
}

#[test]
fn cursor_stays_on_entry_or_takes_its_rank() {
    let mut core = sample();
    // on c.txt (row 3)
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    assert_eq!(under_cursor(&core), "c.txt");
    change(&mut core, read(vec![("b.txt", Some(file("b.txt", 2)))]));
    assert_eq!(under_cursor(&core), "c.txt", "it stays on its entry");
    assert_eq!(tab_view(&core).cursor, 4);
    change(&mut core, read(vec![("c.txt", None)]));
    assert_eq!(tab_view(&core).cursor, 4, "it keeps its rank");
    assert_eq!(
        under_cursor(&core),
        "e.txt",
        "on the entry that comes there"
    );
    change(&mut core, read(vec![("e.txt", None)]));
    assert_eq!(
        under_cursor(&core),
        "b.txt",
        "the last row when it was the last"
    );
    // a name changing case only: still on it
    change(&mut core, read(vec![("b.txt", Some(file("B.txt", 2)))]));
    assert_eq!(under_cursor(&core), "B.txt");
}

#[test]
fn marks_and_sizes_follow_entries_and_go_with_them() {
    let mut core = listed(
        r"D:\x",
        vec![
            dir("docs"),
            dir("vieux"),
            file("a.txt", 1),
            file("c.txt", 3),
            file("e.txt", 5),
        ],
    );
    // the sizes of both folders, and marks on docs, c.txt and e.txt
    with_folder_sizes(&mut core);
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkNoSize);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkNoSize);
    act(&mut core, Action::MarkNoSize);
    assert_eq!(marked(&core), ["docs", "c.txt", "e.txt"]);
    assert_eq!(size_of(&core, "vieux"), "2,0\u{a0}Ko");
    let modified = |e: Entry| Entry {
        modified_ms: 1_766_244_780_000,
        ..e
    };
    change(
        &mut core,
        Changes::Names {
            changed: vec![
                Changed {
                    name: "b.txt".into(),
                    entry: Some(file("b.txt", 2)),
                },
                Changed {
                    name: "c.txt".into(),
                    entry: None,
                },
                Changed {
                    name: "e.txt".into(),
                    entry: None,
                },
                Changed {
                    name: "f.txt".into(),
                    entry: Some(file("f.txt", 5)),
                },
                Changed {
                    name: "vieux".into(),
                    entry: Some(modified(dir("vieux"))),
                },
                Changed {
                    name: "docs".into(),
                    entry: Some(dir("docs")),
                },
            ],
            // e.txt renamed to f.txt by another program: it keeps its mark
            renamed: vec![("e.txt".into(), "f.txt".into())],
        },
    );
    assert_eq!(
        names(&core),
        ["..", "docs", "vieux", "a.txt", "b.txt", "f.txt"]
    );
    assert_eq!(
        marked(&core),
        ["docs", "f.txt"],
        "c.txt's mark went with it"
    );
    assert_eq!(size_of(&core, "docs"), "2,0\u{a0}Ko", "its size stays");
    assert_eq!(
        size_of(&core, "vieux"),
        "<DOSSIER>",
        "a folder whose date changed forgets its size"
    );
    let v = tab_view(&core);
    assert_eq!(v.marked, 2);
    // a folder gone takes its size with it: back, it has none
    change(&mut core, read(vec![("docs", None)]));
    change(&mut core, read(vec![("docs", Some(dir("docs")))]));
    assert_eq!(size_of(&core, "docs"), "<DOSSIER>");
    assert!(marked(&core) == ["f.txt"], "nor its mark");
}

#[test]
fn new_entries_sorted_without_moving_view() {
    // sorted by size, biggest first
    let mut core = sample();
    let fx = act(&mut core, Action::SortSize);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "docs", "e.txt", "c.txt", "a.txt"]);
    act(&mut core, Action::Last);
    assert_eq!(under_cursor(&core), "a.txt");
    let row = tab_view(&core).cursor;
    let fx = change(
        &mut core,
        read(vec![
            ("d.txt", Some(file("d.txt", 4))),
            ("z.txt", Some(file("z.txt", 0))),
        ]),
    );
    assert!(fx.sort.is_empty(), "placed, not sorted again");
    assert_eq!(
        names(&core),
        ["..", "docs", "e.txt", "d.txt", "c.txt", "a.txt", "z.txt"]
    );
    // the cursor stays on its entry, one row down: the view keeps its first row and follows
    // the cursor only if it would leave the screen (`useFollowCursor`)
    assert_eq!(under_cursor(&core), "a.txt");
    assert_eq!(tab_view(&core).cursor, row + 1);
}

#[test]
fn rescan_keeps_cursor_marks_sizes_by_name() {
    let mut core = sample();
    with_folder_sizes(&mut core);
    act(&mut core, Action::Last);
    act(&mut core, Action::MarkNoSize);
    act(&mut core, Action::Up);
    assert_eq!(under_cursor(&core), "c.txt");
    let marked_before = marked(&core);
    let generation = tab_view(&core).generation;
    let fx = change(&mut core, Changes::Rescan);
    assert_eq!(fx.list.len(), 1, "the folder listed again");
    assert!(fx.cancel_sizes.is_empty(), "the sizes stay");
    // meanwhile the list shown stays, without « … » nor an empty row
    assert_eq!(tab_view(&core).generation, generation);
    assert_eq!(names(&core), ["..", "docs", "a.txt", "c.txt", "e.txt"]);
    assert_eq!(size_of(&core, "docs"), "2,0\u{a0}Ko");
    let mut feed = Feed::of(&fx);
    feed.batch(
        &mut core,
        vec![
            dir("docs"),
            file("a.txt", 1),
            file("b.txt", 2),
            file("c.txt", 3),
            file("e.txt", 5),
        ],
        true,
    );
    assert_eq!(
        names(&core),
        ["..", "docs", "a.txt", "b.txt", "c.txt", "e.txt"]
    );
    assert_eq!(under_cursor(&core), "c.txt");
    assert_eq!(marked(&core), marked_before);
    assert_eq!(size_of(&core, "docs"), "2,0\u{a0}Ko");
    assert!(tab_view(&core).alert.is_none());
}

#[test]
fn changes_bump_generation() {
    let mut core = sample();
    let before = tab_view(&core).generation;
    change(&mut core, read(vec![("b.txt", Some(file("b.txt", 2)))]));
    let after = tab_view(&core).generation;
    assert_ne!(before, after, "the view asks for its rows again");
    let v = tab_view(&core);
    assert_eq!(
        core.rows(v.id, before, 0, 10),
        Err(Refusal::Stale),
        "rows of the order before are refused"
    );
    // news that change nothing leave the rows as they are
    change(&mut core, read(vec![("b.txt", Some(file("b.txt", 2)))]));
    assert_eq!(tab_view(&core).generation, after);
}

#[test]
fn filter_applies_to_new_entries() {
    let mut core = sample();
    change(
        &mut core,
        read(vec![
            ("cache", Some(hidden("cache"))),
            ("b.txt", Some(file("b.txt", 2))),
        ]),
    );
    assert_eq!(
        names(&core),
        ["..", "docs", "a.txt", "b.txt", "c.txt", "e.txt"]
    );
    let fx = act(&mut core, Action::ToggleHidden);
    run_sorts(&mut core, &fx);
    assert!(
        names(&core).contains(&"cache".to_string()),
        "kept, shown with Ctrl H"
    );
}

#[test]
fn open_folder_gone_goes_up_with_alert() {
    let mut core = listed(r"D:\a\parti", vec![file("x.txt", 1)]);
    let fx = change(&mut core, Changes::Rescan);
    let feed = Feed::of(&fx);
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\a\parti"));
    let fx = feed.fail(&mut core, ListError::NotFound);
    let up = Feed::of(&fx);
    assert_eq!(up.job.dir, PathBuf::from(r"D:\a"));
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\a");
    let alert = v.alert.expect("the alert");
    assert_eq!(
        format!("{}{}{}", alert.before, alert.subject, alert.after),
        r"Ce dossier n'existe plus : D:\a\parti"
    );
}

#[test]
fn hidden_pane_tabs_not_watched_and_relisted_when_shown() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    let mut feed = Feed::of(&act(&mut core, Action::TwoPanes));
    feed.batch(&mut core, vec![file("a.txt", 1)], true);
    let right = core.snapshot().panes[1].tab.id;
    let left = core.snapshot().panes[0].tab.id;
    let watched: Vec<TabId> = core.watches().iter().map(|w| w.tab).collect();
    assert_eq!(watched, [left, right], "each tab of the panes shown");
    let epoch = core.watches()[1].epoch;
    act(&mut core, Action::TwoPanes);
    let watched: Vec<TabId> = core.watches().iter().map(|w| w.tab).collect();
    assert_eq!(watched, [left], "the hidden pane's tabs are not");
    // a packet of the hidden tab's watch, late: nothing
    let fx = core.on_changes(right, epoch, read(vec![("b.txt", Some(file("b.txt", 2)))]));
    assert!(fx.is_empty());
    // shown again, it reads its folder again, its list kept meanwhile
    let fx = act(&mut core, Action::TwoPanes);
    let jobs: Vec<TabId> = fx.list.iter().map(|j| j.tab).collect();
    assert_eq!(jobs, [right]);
    assert_eq!(core.snapshot().panes[1].tab.row_count, 2);
    assert_eq!(core.watches().len(), 2);
}

#[test]
fn every_tab_listed_of_a_pane_shown_is_watched() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    // (a new tab on a folder listed takes its list: no listing)
    act(&mut core, Action::TabNew);
    assert_eq!(core.watches().len(), 2, "the tab behind too");
    // a folder that could not be listed, with nothing to go back to, is not
    let id = tab_view(&core).id;
    let fx = act(&mut core, Action::Refresh);
    Feed::of(&fx).fail(&mut core, ListError::AccessDenied);
    let watched: Vec<TabId> = core.watches().iter().map(|w| w.tab).collect();
    assert!(
        watched.contains(&id),
        "a refresh refused keeps its list: {watched:?}"
    );
}

#[test]
fn late_changes_of_left_folder_dropped() {
    let mut core = listed(r"D:\x", vec![dir("sous"), file("a.txt", 1)]);
    let old = watch_of(&mut core);
    act(&mut core, Action::Down);
    let mut feed = Feed::of(&act(&mut core, Action::Open));
    feed.batch(&mut core, vec![file("dedans.txt", 1)], true);
    let new = watch_of(&mut core);
    assert_eq!(new.dir, PathBuf::from(r"D:\x\sous"));
    assert_ne!(new.epoch, old.epoch);
    let fx = core.on_changes(
        old.tab,
        old.epoch,
        read(vec![
            ("dedans.txt", None),
            ("b.txt", Some(file("b.txt", 1))),
        ]),
    );
    assert!(fx.is_empty());
    assert_eq!(names(&core), ["..", "dedans.txt"]);
    // even a rescan of the folder left
    assert!(
        core.on_changes(old.tab, old.epoch, Changes::Rescan)
            .is_empty()
    );
    // back in the first folder: a new watch, the old one's packets still dropped
    let mut feed = Feed::of(&act(&mut core, Action::Parent));
    feed.batch(&mut core, vec![dir("sous"), file("a.txt", 1)], true);
    let again = watch_of(&mut core);
    assert_ne!(again.epoch, old.epoch);
    core.on_changes(old.tab, old.epoch, read(vec![("a.txt", None)]));
    assert_eq!(names(&core), ["..", "sous", "a.txt"]);
}

#[test]
fn changes_during_a_listing_wait_for_its_end() {
    let mut core = sample();
    let fx = act(&mut core, Action::Refresh);
    let mut feed = Feed::of(&fx);
    // the folder changes while it is read again: kept for the end
    change(&mut core, read(vec![("z.txt", Some(file("z.txt", 1)))]));
    feed.batch(&mut core, vec![dir("docs"), file("a.txt", 1)], false);
    assert!(!names(&core).contains(&"z.txt".to_string()));
    feed.batch(&mut core, vec![file("c.txt", 3), file("e.txt", 5)], true);
    let id = tab_view(&core).id;
    let fx = core.settle_changes(id);
    assert!(fx.is_empty());
    assert_eq!(
        names(&core),
        ["..", "docs", "a.txt", "c.txt", "e.txt", "z.txt"]
    );
    // a rescan asked meanwhile lists again once it is done
    let fx = act(&mut core, Action::Refresh);
    let mut feed = Feed::of(&fx);
    change(&mut core, Changes::Rescan);
    feed.batch(&mut core, vec![file("a.txt", 1)], true);
    let fx = core.settle_changes(id);
    assert_eq!(fx.list.len(), 1);
    // nothing kept: nothing to do
    assert!(core.settle_changes(id).is_empty());
}

#[test]
fn changes_during_a_sort_wait_for_its_end() {
    let mut core = sample();
    let fx = act(&mut core, Action::SortSize);
    assert_eq!(fx.sort.len(), 1);
    change(&mut core, read(vec![("b.txt", Some(file("b.txt", 2)))]));
    run_sorts(&mut core, &fx);
    let id = tab_view(&core).id;
    core.settle_changes(id);
    assert_eq!(
        names(&core),
        ["..", "docs", "e.txt", "c.txt", "b.txt", "a.txt"]
    );
}

#[test]
fn the_watch_epoch_changes_with_the_folder_only() {
    let mut core = sample();
    let first = watch_of(&mut core);
    assert_eq!(first.dir, PathBuf::from(r"D:\x"));
    assert_eq!(
        core.watches(),
        core.watches(),
        "asking again changes nothing"
    );
    let fx = act(&mut core, Action::Refresh);
    Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1)], true);
    assert_eq!(watch_of(&mut core), first, "Ctrl R: the same watch");
}

#[test]
fn changes_kept_for_a_folder_refused_do_not_land_on_the_one_gone_back_to() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.navigate(id, r"D:\y");
    // D:\y is watched while it is read, and changes meanwhile
    change(&mut core, read(vec![("z.txt", Some(file("z.txt", 1)))]));
    Feed::of(&fx).fail(&mut core, ListError::AccessDenied);
    assert_eq!(tab_view(&core).path, r"D:\x");
    assert_eq!(watch_of(&mut core).dir, PathBuf::from(r"D:\x"));
    assert!(core.settle_changes(id).is_empty());
    assert_eq!(names(&core), ["..", "docs", "a.txt", "c.txt", "e.txt"]);
}

// ---- rows drawn before a change ----

/// `a.txt` and `c.txt` marked, then `changes`: what a drag from the row of `a.txt` as drawn
/// before them takes.
fn dragged_after(changes: Changes) -> Vec<PathBuf> {
    let mut core = sample();
    for name in ["a.txt", "c.txt"] {
        while under_cursor(&core) != name {
            act(&mut core, Action::Down);
        }
        act(&mut core, Action::MarkNoSize);
        act(&mut core, Action::First);
    }
    let drawn = tab_view(&core);
    let row = names(&core).iter().position(|n| n == "a.txt").unwrap() as u32;
    change(&mut core, changes);
    assert_ne!(tab_view(&core).generation, drawn.generation, "read again");
    core.drag_paths(drawn.id, drawn.generation, row)
}

#[test]
fn rows_that_did_not_move_are_still_the_rows_drawn() {
    // (a file changed in a subfolder gives it another date: a drag pressed right then did nothing)
    let mut docs = dir("docs");
    docs.modified_ms = 99;
    let both = [PathBuf::from(r"D:\x\a.txt"), PathBuf::from(r"D:\x\c.txt")];
    assert_eq!(dragged_after(read(vec![("docs", Some(docs))])), both);
    assert_eq!(
        dragged_after(read(vec![("e.txt", Some(file("e.txt", 7)))])),
        both
    );
}

#[test]
fn rows_that_moved_are_not_the_rows_drawn() {
    for changes in [
        vec![("A0.txt", Some(file("A0.txt", 1)))],
        vec![("c.txt", None)],
        vec![("a.txt", None), ("a2.txt", Some(file("a2.txt", 1)))],
        vec![("e.txt", Some(dir("e.txt")))],
    ] {
        assert!(dragged_after(read(changes)).is_empty());
    }
}

#[test]
fn a_folder_listed_again_the_same_keeps_the_rows_drawn() {
    let again = |entries: Vec<Entry>| {
        let mut core = sample();
        while under_cursor(&core) != "a.txt" {
            act(&mut core, Action::Down);
        }
        let drawn = tab_view(&core);
        let fx = change(&mut core, Changes::Rescan);
        Feed::of(&fx).batch(&mut core, entries, true);
        assert_ne!(tab_view(&core).generation, drawn.generation, "listed again");
        core.drag_paths(drawn.id, drawn.generation, drawn.cursor)
    };
    let same = || {
        vec![
            dir("docs"),
            file("a.txt", 1),
            file("c.txt", 3),
            file("e.txt", 5),
        ]
    };
    assert_eq!(again(same()), [PathBuf::from(r"D:\x\a.txt")]);
    let mut more = same();
    more.push(file("A0.txt", 1));
    assert!(again(more).is_empty());
}
