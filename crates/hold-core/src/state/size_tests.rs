//! Folder sizes: Space on a folder and Alt Shift Enter start them, the rows show « … » then
//! the size, the size sort and the marked weight count them, a folder change drops them
//! and Ctrl R walks them again (lot 2, task 3; lot 3, task 8).

use super::tests::{Feed, at, dir, file, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::listing::FolderSize;

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

/// `D:\x` with `..`, two folders and two files.
fn sample() -> Core {
    listed(
        r"D:\x",
        vec![
            dir("docs"),
            dir("src"),
            file("a.rs", 100),
            file("b.rs", 200),
        ],
    )
}

/// The Size column of the row named `name`.
fn size_of(core: &Core, name: &str) -> String {
    let v = tab_view(core);
    let rows = core.rows(v.id, v.generation, 0, 10_000).unwrap().rows;
    let at = names(core)
        .iter()
        .position(|n| n == name)
        .unwrap_or_else(|| panic!("no row {name}"));
    rows[at].2.clone()
}

/// Hands every walk of `fx` its size, as the size service would; returns what the results
/// ask for.
fn answer(core: &mut Core, fx: &Effects, size: impl Fn(&SizeJob) -> FolderSize) -> Effects {
    let mut out = Effects::default();
    for job in &fx.sizes {
        out.merge(core.on_size(job.tab, job.epoch, job.walk, size(job)));
    }
    out
}

/// Whether walk `j` is of the folder named `name` (by the path's text: `D:\x\gros` is one
/// component on Linux).
fn is(j: &SizeJob, name: &str) -> bool {
    j.path.to_string_lossy().ends_with(&format!(r"\{name}"))
}

fn bytes(bytes: u64) -> FolderSize {
    FolderSize {
        bytes,
        partial: false,
    }
}

/// Space then ↓: what Space did before it stopped moving the cursor (2026-12-21).
fn space_down(core: &mut Core) -> Effects {
    let fx = act(core, Action::Mark);
    act(core, Action::Down);
    fx
}

#[test]
fn space_on_a_folder_starts_its_size_and_the_row_shows_dots_then_the_size() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::Mark);
    assert_eq!(fx.sizes.len(), 1, "one walk");
    let job = &fx.sizes[0];
    assert_eq!(job.path, PathBuf::from(r"D:\x\docs"));
    assert_eq!(job.tab, tab_view(&core).id);
    assert_eq!(size_of(&core, "docs"), "…");
    assert_eq!(size_of(&core, "src"), "<DOSSIER>");
    let generation = tab_view(&core).generation;
    answer(&mut core, &fx, |_| bytes(1_258_291));
    assert_eq!(size_of(&core, "docs"), "1,2\u{a0}Mo");
    assert_ne!(
        tab_view(&core).generation,
        generation,
        "the view asks for the rows again"
    );
}

#[test]
fn a_partial_size_ends_with_plus() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::Mark);
    answer(&mut core, &fx, |_| FolderSize {
        bytes: 1_258_291,
        partial: true,
    });
    assert_eq!(size_of(&core, "docs"), "1,2\u{a0}Mo+");
}

#[test]
fn insert_and_space_on_a_file_start_no_size() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::MarkNoSize);
    assert!(fx.sizes.is_empty());
    assert_eq!(size_of(&core, "docs"), "<DOSSIER>");
    act(&mut core, Action::Last);
    let fx = act(&mut core, Action::Mark);
    assert!(fx.sizes.is_empty());
    // `..`
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::Mark);
    assert!(fx.sizes.is_empty());
}

#[test]
fn a_size_known_or_under_way_is_not_walked_again() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let first = act(&mut core, Action::Mark);
    act(&mut core, Action::Up);
    // unmarked, still being walked
    assert!(act(&mut core, Action::Mark).sizes.is_empty());
    answer(&mut core, &first, |_| bytes(10));
    act(&mut core, Action::Up);
    assert!(act(&mut core, Action::Mark).sizes.is_empty());
    assert_eq!(size_of(&core, "docs"), "10\u{a0}o");
}

#[test]
fn alt_shift_enter_computes_every_folder() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let one = space_down(&mut core);
    answer(&mut core, &one, |_| bytes(5));
    let fx = act(&mut core, Action::FolderSizes);
    let paths: Vec<_> = fx.sizes.iter().map(|j| j.path.clone()).collect();
    assert_eq!(paths, [PathBuf::from(r"D:\x\src")], "docs is known already");
    assert_eq!(size_of(&core, "src"), "…");
    assert_eq!(size_of(&core, "a.rs"), "100\u{a0}o");
    assert_eq!(under_cursor(&core), "src", "the cursor stays");
    assert_eq!(tab_view(&core).marked, 1, "the marks stay");
}

#[test]
fn size_sort_uses_the_computed_sizes() {
    let mut core = listed(
        r"D:\x",
        vec![
            dir("petit"),
            dir("gros"),
            dir("inconnu"),
            file("a", 50),
            file("b", 70),
        ],
    );
    let fx = act(&mut core, Action::FolderSizes);
    assert_eq!(fx.sizes.len(), 3);
    let fx = Effects {
        sizes: fx.sizes.into_iter().filter(|j| !is(j, "inconnu")).collect(),
        ..Effects::default()
    };
    answer(&mut core, &fx, |j| {
        bytes(if is(j, "gros") { 9_000 } else { 10 })
    });
    // Ctrl F6: biggest first; a folder without its size counts as 0
    let fx = act(&mut core, Action::SortSize);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "gros", "petit", "inconnu", "b", "a"]);
    // the other direction: smallest first, folders still first
    let fx = act(&mut core, Action::SortReverse);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "inconnu", "petit", "gros", "a", "b"]);
}

#[test]
fn a_size_coming_in_sorted_by_size_sorts_again() {
    let mut core = listed(r"D:\x", vec![dir("petit"), dir("gros"), file("a", 50)]);
    let fx = act(&mut core, Action::SortSize);
    run_sorts(&mut core, &fx);
    assert_eq!(
        names(&core),
        ["..", "petit", "gros", "a"],
        "both at 0: by name, reversed"
    );
    let walks = act(&mut core, Action::FolderSizes);
    let sorts = answer(&mut core, &walks, |j| {
        bytes(if is(j, "gros") { 9_000 } else { 10 })
    });
    assert!(!sorts.sort.is_empty(), "a sort off the lock");
    run_sorts(&mut core, &sorts);
    assert_eq!(names(&core), ["..", "gros", "petit", "a"]);
}

#[test]
fn a_listing_done_sorted_by_size_is_sorted_again_with_the_sizes() {
    let (mut core, mut feed) = at(r"D:\x");
    let fx = act(&mut core, Action::SortSize);
    feed.resort(&fx);
    feed.batch(&mut core, vec![dir("petit"), dir("gros")], false);
    let walks = act(&mut core, Action::FolderSizes);
    assert_eq!(walks.sizes.len(), 2);
    let during = answer(&mut core, &walks, |j| {
        bytes(if is(j, "gros") { 9_000 } else { 10 })
    });
    assert!(during.sort.is_empty(), "the listing under way goes on");
    let id = tab_view(&core).id;
    assert!(
        core.size_sort(id).is_none(),
        "not before the listing is done"
    );
    feed.batch(&mut core, vec![file("a", 1)], true);
    let job = core.size_sort(id).expect("sorted again with the sizes");
    assert!(core.size_sort(id).is_none(), "once");
    let fx = Effects {
        sort: vec![job],
        ..Effects::default()
    };
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "gros", "petit", "a"]);
    assert!(core.size_sort(id).is_none(), "a sort's result asks no sort");
}

#[test]
fn marked_weight_counts_the_sizes() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::Mark);
    answer(&mut core, &fx, |_| bytes(1_258_291 - 100));
    // and a.rs (100 o)
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    assert_eq!(
        tab_view(&core).summary,
        "2 marqués sur 4, 1,2\u{a0}Mo · 2 dossiers · 2 fichiers, 300\u{a0}o"
    );
}

#[test]
fn sizes_dropped_on_folder_change_and_late_results_ignored() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let walk = space_down(&mut core);
    let id = tab_view(&core).id;
    // Enter on docs
    act(&mut core, Action::Up);
    let fx = act(&mut core, Action::Open);
    assert_eq!(fx.cancel_sizes, [id], "the walks of the tab are given up");
    let mut feed = Feed::of(&fx);
    feed.batch(&mut core, vec![dir("docs"), dir("autre")], true);
    let generation = tab_view(&core).generation;
    // the old folder's walk comes in late: dropped, even on an entry of the same index
    let late = answer(&mut core, &walk, |_| bytes(7));
    assert!(late.is_empty());
    assert_eq!(tab_view(&core).generation, generation);
    assert_eq!(size_of(&core, "docs"), "<DOSSIER>");
    // back: the sizes are gone
    let fx = act(&mut core, Action::Parent);
    Feed::of(&fx).batch(
        &mut core,
        vec![dir("docs"), dir("src"), file("a.rs", 100)],
        true,
    );
    assert_eq!(size_of(&core, "docs"), "<DOSSIER>");
}

#[test]
fn refresh_walks_the_sizes_again() {
    // lot 3: Ctrl R recomputes the sizes shown (lot 2 dropped them)
    let mut core = sample();
    act(&mut core, Action::Down);
    let walk = space_down(&mut core);
    answer(&mut core, &walk, |_| bytes(10));
    let pending = space_down(&mut core);
    let id = tab_view(&core).id;
    let fx = act(&mut core, Action::Refresh);
    assert_eq!(fx.cancel_sizes, [id]);
    assert_eq!(size_of(&core, "docs"), "…", "walked again at once");
    let mut paths: Vec<PathBuf> = fx.sizes.iter().map(|j| j.path.clone()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [PathBuf::from(r"D:\x\docs"), PathBuf::from(r"D:\x\src")]
    );
    let mut feed = Feed::of(&fx);
    feed.batch(
        &mut core,
        vec![
            dir("docs"),
            dir("src"),
            file("a.rs", 100),
            file("b.rs", 200),
        ],
        true,
    );
    assert!(answer(&mut core, &pending, |_| bytes(3)).is_empty(), "late");
    assert_eq!(size_of(&core, "src"), "…");
    answer(&mut core, &fx, |_| bytes(7));
    assert_eq!(size_of(&core, "src"), "7\u{a0}o");
    assert_eq!(size_of(&core, "docs"), "7\u{a0}o");
    assert_eq!(tab_view(&core).marked, 2, "the marks stay over Ctrl R");
}

#[test]
fn closing_a_tab_gives_up_its_walks() {
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    let id = tab_view(&core).id;
    act(&mut core, Action::TabNew);
    let fx = core.tab_close(id);
    assert_eq!(fx.cancel_sizes, [id]);
}

#[test]
fn a_new_tab_keeps_the_sizes_known() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let walk = act(&mut core, Action::Mark);
    answer(&mut core, &walk, |_| bytes(10));
    act(&mut core, Action::Mark);
    act(&mut core, Action::TabNew);
    assert_eq!(size_of(&core, "docs"), "10\u{a0}o");
    assert_eq!(
        size_of(&core, "src"),
        "<DOSSIER>",
        "a walk under way stays the other tab's"
    );
}

#[test]
fn a_size_asked_during_a_refresh_lands_on_its_folder() {
    let mut core = listed(r"D:\x", vec![dir("a"), dir("c"), file("z", 1)]);
    let mut feed = Feed::of(&act(&mut core, Action::Refresh));
    // the old list still shown: Space on c, at its old index
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    assert_eq!(under_cursor(&core), "c");
    let walk = act(&mut core, Action::Mark);
    assert_eq!(walk.sizes.len(), 1);
    // the fresh listing puts b where c was
    feed.batch(&mut core, vec![dir("a"), dir("b")], false);
    assert_eq!(size_of(&core, "b"), "<DOSSIER>");
    feed.batch(&mut core, vec![dir("c"), file("z", 1)], true);
    assert_eq!(size_of(&core, "c"), "…");
    assert_eq!(size_of(&core, "b"), "<DOSSIER>");
    answer(&mut core, &walk, |_| bytes(10));
    assert_eq!(size_of(&core, "c"), "10\u{a0}o");
    assert_eq!(size_of(&core, "b"), "<DOSSIER>");
    assert_eq!(size_of(&core, "a"), "<DOSSIER>");
}

#[test]
fn a_size_asked_during_a_refresh_lands_on_its_folder_after_a_walk_of_the_new_list() {
    let mut core = listed(r"D:\x", vec![dir("a"), dir("c")]);
    let mut feed = Feed::of(&act(&mut core, Action::Refresh));
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    let old = act(&mut core, Action::Mark);
    feed.batch(&mut core, vec![dir("a"), dir("b"), dir("c")], true);
    // Space on b, which is where c was
    act(&mut core, Action::First);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    assert_eq!(under_cursor(&core), "b");
    let new = act(&mut core, Action::Mark);
    answer(&mut core, &new, |_| bytes(20));
    answer(&mut core, &old, |_| bytes(10));
    assert_eq!(size_of(&core, "b"), "20\u{a0}o");
    assert_eq!(size_of(&core, "c"), "10\u{a0}o");
}

#[test]
fn links_are_marked_but_not_walked() {
    let mut link = dir("lien");
    link.link = true;
    let mut core = listed(r"D:\x", vec![dir("docs"), link]);
    act(&mut core, Action::Last);
    assert_eq!(under_cursor(&core), "lien");
    let fx = act(&mut core, Action::Mark);
    assert!(fx.sizes.is_empty(), "a link is not walked");
    assert_eq!(tab_view(&core).marked, 1, "but it is marked");
    assert_eq!(size_of(&core, "lien"), "<DOSSIER>");
    let fx = act(&mut core, Action::FolderSizes);
    let paths: Vec<_> = fx.sizes.iter().map(|j| j.path.clone()).collect();
    assert_eq!(paths, [PathBuf::from(r"D:\x\docs")]);
}

#[test]
fn sorted_by_size_the_list_is_sorted_again_once_the_walks_are_done() {
    let mut core = listed(r"D:\x", vec![dir("petit"), dir("gros"), file("a", 50)]);
    let fx = act(&mut core, Action::SortSize);
    run_sorts(&mut core, &fx);
    let walks = act(&mut core, Action::FolderSizes);
    assert_eq!(walks.sizes.len(), 2);
    let first = Effects {
        sizes: vec![walks.sizes[0].clone()],
        ..Effects::default()
    };
    let rest = Effects {
        sizes: vec![walks.sizes[1].clone()],
        ..Effects::default()
    };
    let size = |j: &SizeJob| bytes(if is(j, "gros") { 9_000 } else { 10 });
    assert!(
        answer(&mut core, &first, size).sort.is_empty(),
        "a walk is still under way: no sort yet"
    );
    let sorts = answer(&mut core, &rest, size);
    assert_eq!(sorts.sort.len(), 1, "one sort when the last walk is in");
    run_sorts(&mut core, &sorts);
    assert_eq!(names(&core), ["..", "gros", "petit", "a"]);
}

#[test]
fn a_failed_navigation_brings_the_sizes_back() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let walk = space_down(&mut core);
    answer(&mut core, &walk, |_| bytes(10));
    // Enter on src, which cannot be opened
    let fx = act(&mut core, Action::Open);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\x\src"));
    Feed::of(&fx).fail(&mut core, crate::listing::ListError::AccessDenied);
    assert_eq!(tab_view(&core).path, r"D:\x");
    assert_eq!(size_of(&core, "docs"), "10\u{a0}o");
}
