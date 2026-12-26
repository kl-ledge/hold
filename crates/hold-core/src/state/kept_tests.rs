//! The folder sizes kept from one launch to the next (lot 3, task 8, decision 20): shown at
//! once, checked in the background without « … », replaced when changed, forgotten by the
//! operations and the watch, walked again by Ctrl R.

use std::path::PathBuf;

use super::tests::{Feed, at, dir, file, listed, names, tab_view, under_cursor};
use super::*;
use crate::entry::{Entry, EntryKind};
use crate::keymap::Action;
use crate::listing::{Changed, Changes, FolderSize};
use crate::ops::{Done, Outcome};
use crate::sizes_cache::KeptSizes;

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn bytes(bytes: u64) -> FolderSize {
    FolderSize {
        bytes,
        partial: false,
    }
}

/// A table with these sizes.
fn table(sizes: &[(&str, u64)]) -> KeptSizes {
    let mut t = KeptSizes::default();
    for (path, b) in sizes {
        t.keep(&p(path), *b, false, 1);
    }
    t
}

/// `D:\x` with two folders and a file.
fn entries() -> Vec<Entry> {
    vec![dir("docs"), dir("src"), file("a.rs", 100)]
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

/// Hands every walk of `fx` its size; returns what the results ask for.
fn answer(core: &mut Core, fx: &Effects, size: impl Fn(&SizeJob) -> FolderSize) -> Effects {
    let mut out = Effects::default();
    for job in &fx.sizes {
        out.merge(core.on_size(job.tab, job.epoch, job.walk, size(job)));
    }
    out
}

fn kept(core: &Core, path: &str) -> Option<u64> {
    core.kept_entries()
        .into_iter()
        .find(|(k, _)| k == &p(path))
        .map(|(_, k)| k.bytes)
}

/// `D:\x` listed, with `docs` (10 o) and `src` (20 o) kept: the effects of its listing's end.
fn listed_with_kept() -> (Core, Effects) {
    let (mut core, mut feed) = at(r"D:\x");
    assert!(
        core.set_kept(table(&[(r"D:\x\docs", 10), (r"D:\x\src", 20)]))
            .sizes
            .is_empty(),
        "nothing listed yet"
    );
    feed.batch(&mut core, entries(), true);
    let id = tab_view(&core).id;
    let fx = core.on_listed(id);
    (core, fx)
}

#[test]
fn kept_size_shows_then_checked_without_dots() {
    let (mut core, fx) = listed_with_kept();
    assert_eq!(size_of(&core, "docs"), "10\u{a0}o", "shown at once");
    assert_eq!(size_of(&core, "src"), "20\u{a0}o");
    assert_eq!(fx.sizes.len(), 1, "one folder checked at a time");
    assert_eq!(fx.sizes[0].path, p(r"D:\x\docs"));
    assert_eq!(
        size_of(&core, "docs"),
        "10\u{a0}o",
        "no « … » while it is checked"
    );
    let generation = tab_view(&core).generation;
    let next = answer(&mut core, &fx, |_| bytes(10));
    assert_eq!(
        tab_view(&core).generation,
        generation,
        "the same size: nothing to draw again"
    );
    assert_eq!(next.sizes.len(), 1, "then the next one");
    assert_eq!(next.sizes[0].path, p(r"D:\x\src"));
    assert!(answer(&mut core, &next, |_| bytes(20)).sizes.is_empty());
}

#[test]
fn kept_sizes_read_after_the_listing_show_too() {
    let mut core = listed(r"D:\x", entries());
    let fx = core.set_kept(table(&[(r"D:\X\DOCS", 10)]));
    assert_eq!(size_of(&core, "docs"), "10\u{a0}o", "paths without case");
    assert_eq!(fx.sizes.len(), 1);
    assert_eq!(size_of(&core, "src"), "<DOSSIER>");
}

#[test]
fn checked_size_replaced_when_changed() {
    let (mut core, fx) = listed_with_kept();
    let generation = tab_view(&core).generation;
    answer(&mut core, &fx, |_| bytes(1_258_291));
    assert_eq!(size_of(&core, "docs"), "1,2\u{a0}Mo");
    assert_ne!(tab_view(&core).generation, generation);
    assert_eq!(kept(&core, r"D:\x\docs"), Some(1_258_291), "kept anew");
}

#[test]
fn checks_wait_for_the_walks_asked_for() {
    let (mut core, mut feed) = at(r"D:\x");
    core.set_kept(table(&[(r"D:\x\docs", 10)]));
    feed.batch(&mut core, vec![dir("docs"), dir("src")], true);
    // Space on src before the listing's end was told
    act(&mut core, Action::Last);
    assert_eq!(under_cursor(&core), "src");
    let space = act(&mut core, Action::Mark);
    assert_eq!(space.sizes.len(), 1);
    let id = tab_view(&core).id;
    let fx = core.on_listed(id);
    assert!(fx.sizes.is_empty(), "the walk asked for goes first");
    assert_eq!(size_of(&core, "docs"), "10\u{a0}o");
    let fx = answer(&mut core, &space, |_| bytes(5));
    assert_eq!(fx.sizes.len(), 1, "then the check");
    assert_eq!(fx.sizes[0].path, p(r"D:\x\docs"));
    assert_eq!(kept(&core, r"D:\x\src"), Some(5), "a size walked is kept");
}

#[test]
fn ops_forget_touched_and_parents() {
    let (mut core, fx) = listed_with_kept();
    answer(&mut core, &fx, |_| bytes(10));
    core.set_kept({
        let mut t = table(&[
            (r"D:\", 1),
            (r"D:\x", 1),
            (r"D:\x\docs", 10),
            (r"D:\x\src", 20),
            (r"E:\y", 1),
        ]);
        t.keep(&p(r"D:\x\docs\profond"), 1, false, 1);
        t
    });
    act(&mut core, Action::Last);
    let job = super::ops_tests::copy_to(&mut core, r"D:\x\docs\profond");
    let done = core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Copied {
                from: p(r"D:\x\a.rs"),
                to: p(r"D:\x\docs\profond\a.rs"),
                made: None,
            }],
            ..Outcome::default()
        },
    );
    let mut left: Vec<String> = core
        .kept_entries()
        .into_iter()
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, [r"D:\x\src", r"E:\y"], "the paths written and above");
    assert_eq!(size_of(&core, "docs"), "…", "walked again, being in a list");
    let paths: Vec<PathBuf> = done.sizes.iter().map(|j| j.path.clone()).collect();
    assert_eq!(paths, [p(r"D:\x\docs")]);
    answer(&mut core, &done, |_| bytes(30));
    assert_eq!(size_of(&core, "docs"), "30\u{a0}o");
    assert_eq!(kept(&core, r"D:\x\docs"), Some(30));
}

#[test]
fn watch_forgets_changed_subfolder() {
    let (mut core, _) = listed_with_kept();
    let id = tab_view(&core).id;
    let w = core
        .watches()
        .into_iter()
        .find(|w| w.tab == id)
        .expect("watched");
    let changes = Changes::Names {
        changed: vec![Changed {
            name: "docs".into(),
            entry: Some(Entry::new("docs", EntryKind::Dir, 0, 5_000, 0)),
        }],
        renamed: Vec::new(),
    };
    core.on_changes(w.tab, w.epoch, changes);
    assert_eq!(size_of(&core, "docs"), "<DOSSIER>");
    assert_eq!(kept(&core, r"D:\x\docs"), None, "the kept one too");
    assert_eq!(kept(&core, r"D:\x\src"), Some(20));
}

#[test]
fn ctrl_r_recomputes_kept() {
    let (mut core, check) = listed_with_kept();
    let fx = act(&mut core, Action::Refresh);
    let mut paths: Vec<PathBuf> = fx.sizes.iter().map(|j| j.path.clone()).collect();
    paths.sort();
    assert_eq!(paths, [p(r"D:\x\docs"), p(r"D:\x\src")], "walked again");
    assert_eq!(fx.cancel_sizes, [tab_view(&core).id], "the check given up");
    assert!(
        answer(&mut core, &check, |_| bytes(1)).is_empty(),
        "the old check is late"
    );
    Feed::of(&fx).batch(&mut core, entries(), true);
    assert_eq!(size_of(&core, "docs"), "…");
    answer(&mut core, &fx, |j| {
        bytes(
            if j.path.ends_with("docs") || j.path.to_string_lossy().ends_with("docs") {
                11
            } else {
                21
            },
        )
    });
    assert_eq!(size_of(&core, "docs"), "11\u{a0}o");
    assert_eq!(size_of(&core, "src"), "21\u{a0}o");
    assert_eq!(kept(&core, r"D:\x\src"), Some(21));
}
