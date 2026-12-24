//! How a tab's list behaves while a listing or a sort is under way, and when it fails.

use std::path::PathBuf;

use super::tests::{Feed, at, dir, file, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::listing::ListError;
use crate::snapshot::ListingState;

fn files(n: usize) -> Vec<Entry> {
    (0..n)
        .map(|i| file(&format!("f{i:03}.txt"), i as u64))
        .collect()
}

fn titles(core: &Core) -> usize {
    core.snapshot().panes[0].tabs.len()
}

// ---- F4: a refresh keeps the list until the first batch ---------------------------------

#[test]
fn refresh_keeps_the_list_and_cursor_until_the_first_batch() {
    let mut core = listed(r"D:\x", files(50));
    let v = tab_view(&core);
    core.cursor_to(v.id, v.generation, 40);
    let before = names(&core);
    let fx = core.act(Action::Refresh, 10, 1);
    let mut feed = Feed::of(&fx);
    let v = tab_view(&core);
    assert_eq!(v.cursor, 40, "the cursor stays");
    assert_eq!(v.listing, ListingState::Ready);
    assert_eq!(v.row_count, 51);
    assert_eq!(names(&core), before, "the rows stay");
    // the first batch of the new listing replaces them
    feed.batch(&mut core, files(10), false);
    assert_eq!(names(&core).len(), 11);
    feed.batch(&mut core, files(50)[10..].to_vec(), true);
    assert_eq!(under_cursor(&core), "f039.txt");
}

// ---- F5: a sort or Ctrl H while reading does not read the disk again ---------------------

#[test]
fn sorting_while_reading_sorts_the_listing_under_way() {
    let (mut core, mut feed) = at(r"D:\x");
    feed.batch(&mut core, files(300), false);
    let fx = core.act(Action::SortSize, 10, 1);
    assert!(fx.list.is_empty(), "no new listing");
    assert!(fx.cancel.is_empty());
    assert_eq!(fx.resort.len(), 1);
    let job = fx.resort[0].clone();
    assert_eq!(job.from, feed.job.generation);
    assert_eq!(job.sort.key, crate::sort::SortKey::Size);
    // a batch the listing sent before it took the new sort is dropped
    assert!(!feed.batch(&mut core, vec![], false));
    feed.job.generation = job.generation;
    feed.job.sort = job.sort;
    feed.batch(&mut core, files(400)[300..].to_vec(), false);
    let v = tab_view(&core);
    assert_eq!(v.received, 400, "the count goes on");
    assert_eq!(v.listing, ListingState::Reading);
    feed.batch(&mut core, vec![], true);
    assert_eq!(names(&core)[1], "f399.txt", "biggest first");
}

#[test]
fn hiding_files_while_reading_sorts_the_listing_under_way() {
    let (mut core, mut feed) = at(r"D:\x");
    feed.batch(&mut core, files(3), false);
    let fx = core.act(Action::ToggleHidden, 10, 1);
    assert!(fx.list.is_empty());
    assert_eq!(fx.resort.len(), 1);
    assert!(fx.resort[0].filter.show_hidden);
}

#[test]
fn sorting_while_refreshing_sorts_the_listing_under_way() {
    let mut core = listed(r"D:\x", files(5));
    let feed = Feed::of(&core.act(Action::Refresh, 10, 1));
    let fx = core.act(Action::SortSize, 10, 1);
    assert!(fx.sort.is_empty(), "the old list is not sorted");
    assert!(fx.list.is_empty());
    assert_eq!(fx.resort.len(), 1);
    assert_eq!(fx.resort[0].from, feed.job.generation);
}

// ---- F10: Ctrl T copies only a list that is settled ---------------------------------------

#[test]
fn ctrl_t_during_a_sort_lists_the_folder() {
    let mut core = listed(r"D:\x", files(5));
    let sorting = core.act(Action::SortSize, 10, 1);
    let fx = core.act(Action::TabNew, 10, 1);
    assert_eq!(
        fx.list.len(),
        1,
        "the sort is not done: the folder is listed"
    );
    run_sorts(&mut core, &sorting);
    core.act(Action::TabGo(1), 10, 1);
    let fx = core.act(Action::TabNew, 10, 1);
    assert!(fx.list.is_empty(), "sorted: the list is copied");
}

#[test]
fn ctrl_t_during_a_refresh_lists_the_folder() {
    let mut core = listed(r"D:\x", files(5));
    core.act(Action::Refresh, 10, 1);
    let fx = core.act(Action::TabNew, 10, 1);
    assert_eq!(fx.list.len(), 1);
}

// ---- F6: a new tab whose origin cannot take it back stays ---------------------------------

/// Tab `a` locked, a navigation opens `B` right of it, then `a` is closed.
fn orphan(others: &[&str]) -> (Core, Feed) {
    let mut core = listed(r"D:\a", vec![dir("sous")]);
    for name in others {
        core.act(Action::TabNew, 10, 1);
        let id = tab_view(&core).id;
        let mut f = Feed::of(&core.navigate(id, &format!(r"D:\{name}")));
        f.batch(&mut core, vec![], true);
    }
    core.act(Action::TabGo(1), 10, 1);
    let a = tab_view(&core).id;
    core.act(Action::TabLock, 10, 1);
    let feed = Feed::of(&core.navigate(a, r"D:\Interdit"));
    core.tab_lock(a);
    core.tab_close(a);
    (core, feed)
}

#[test]
fn a_new_tab_whose_origin_is_closed_stays_with_the_alert() {
    let (mut core, feed) = orphan(&["x"]);
    assert_eq!(titles(&core), 2);
    feed.fail(&mut core, ListError::AccessDenied);
    assert_eq!(titles(&core), 2, "the tab stays");
    let v = tab_view(&core);
    assert_eq!(v.id, feed.job.tab);
    assert_eq!(v.alert.unwrap().text(), r"Accès refusé : D:\Interdit");
    assert_eq!(v.listing, ListingState::Failed);
}

#[test]
fn a_new_tab_left_alone_stays_with_the_alert() {
    let (mut core, feed) = orphan(&[]);
    assert_eq!(titles(&core), 1);
    feed.fail(&mut core, ListError::AccessDenied);
    let v = tab_view(&core);
    assert_eq!(v.id, feed.job.tab);
    assert_eq!(v.listing, ListingState::Failed, "never left reading");
    assert!(v.alert.is_some());
}

// ---- F7: a list that could not be read --------------------------------------------------

#[test]
fn a_folder_that_cannot_be_read_with_nothing_to_go_back_to_is_failed() {
    let (mut core, feed) = at(r"D:\Interdit");
    feed.fail(&mut core, ListError::AccessDenied);
    let v = tab_view(&core);
    assert_eq!(v.listing, ListingState::Failed);
    assert!(!v.empty, "not « Ce dossier est vide. »");
    assert_eq!(v.summary, "", "no summary");
    assert_eq!(v.row_count, 1, "the parent row only");
    assert_eq!(v.alert.unwrap().text(), r"Accès refusé : D:\Interdit");
}

#[test]
fn a_drive_root_gone_is_failed() {
    let (mut core, feed) = at(r"Q:\");
    let fx = core.act(Action::Refresh, 10, 1);
    drop(feed);
    Feed::of(&fx).fail(&mut core, ListError::NotFound);
    assert_eq!(tab_view(&core).listing, ListingState::Failed);
}

#[test]
fn a_folder_passed_in_that_does_not_exist_opens_its_parent_with_the_alert() {
    let mut core = Core::new(
        Settings::default(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    let fx = core.open_request(OpenRequest::Folder(r"D:\a\parti".into()));
    core.start();
    let up = Feed::of(&Feed::of(&fx).fail(&mut core, ListError::NotFound));
    assert_eq!(up.job.dir, PathBuf::from(r"D:\a"));
    let v = tab_view(&core);
    assert_eq!(
        v.alert.unwrap().text(),
        r"Ce dossier n'existe plus : D:\a\parti"
    );
}
