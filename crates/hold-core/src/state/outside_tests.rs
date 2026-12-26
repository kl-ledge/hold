//! What a launch of `hold.exe` asks, before the state starts and once Hold is open.

use std::path::PathBuf;

use super::tests::{Feed, dir, file, hidden, listed, run_sorts, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::listing::ListError;
use crate::open_request::OpenRequest;

fn folder(core: &mut Core, path: &str) -> Effects {
    core.open_request(OpenRequest::Folder(path.into()))
}

fn select(core: &mut Core, path: &str) -> Effects {
    core.open_request(OpenRequest::Select(path.into()))
}

fn tabs(core: &Core) -> Vec<String> {
    core.panes[core.active_pane]
        .tabs
        .iter()
        .map(|t| t.path().to_string_lossy().into_owned())
        .collect()
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

/// `D:\Projets`, listed.
fn open() -> Core {
    listed(r"D:\Projets", vec![dir("berth"), file("a.txt", 1)])
}

#[test]
fn a_folder_asked_while_open_gets_a_tab() {
    let mut core = open();
    let fx = folder(&mut core, r"E:\photos");
    assert_eq!(fx.list.len(), 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"E:\photos"));
    assert_eq!(tabs(&core), [r"D:\Projets", r"E:\photos"]);
    assert_eq!(tab_view(&core).path, r"E:\photos");
}

#[test]
fn a_folder_already_shown_takes_its_tab() {
    let mut core = open();
    folder(&mut core, r"E:\photos");
    let fx = folder(&mut core, r"d:\projets\");
    assert!(fx.list.is_empty(), "listed already");
    assert_eq!(tabs(&core).len(), 2);
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    // in the other pane, which becomes the active one
    core.act(Action::TwoPanes, 10, 1);
    let left = core.active_pane;
    core.act(Action::OtherPane, 10, 1);
    folder(&mut core, r"F:\seul");
    let right = core.active_pane;
    assert_ne!(left, right);
    folder(&mut core, r"E:\photos");
    folder(&mut core, r"F:\seul");
    assert_eq!(core.active_pane, right);
    assert_eq!(tab_view(&core).path, r"F:\seul");
}

#[test]
fn a_tab_of_the_session_never_read_is_read_when_asked() {
    let tab = |path: &str| TabSession {
        path: path.into(),
        sort: SortSpec::default(),
        view: View::Details,
        locked: false,
        group_by: Default::default(),
    };
    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![tab(r"D:\Projets"), tab(r"E:\photos")],
                active: 0,
            }],
            active_pane: 0,
            split: false,
        },
        ..Default::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    core.start();
    let fx = folder(&mut core, r"E:\photos");
    assert_eq!(fx.list[0].dir, PathBuf::from(r"E:\photos"));
    assert_eq!(tabs(&core).len(), 2);
    // it is gone: its first parent, and the alert, as for a new tab
    Feed::of(&fx).fail(&mut core, ListError::NotFound);
    assert_eq!(
        alert(&core).as_deref(),
        Some(r"Ce dossier n'existe plus : E:\photos")
    );
}

#[test]
fn select_puts_the_cursor_on_the_file_without_marking_it() {
    let mut core = open();
    let mut feed = Feed::of(&select(&mut core, r"D:\a\f.txt"));
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\a"));
    feed.batch(&mut core, vec![file("a.txt", 1)], false);
    feed.batch(&mut core, vec![file("f.txt", 1), dir("z")], true);
    assert_eq!(under_cursor(&core), "f.txt");
    assert_eq!(alert(&core), None);
    let (p, t) = (core.active_pane, core.panes[core.active_pane].active);
    assert!((0..3).all(|i| !core.tab(p, t).marks.is(i)));
}

#[test]
fn select_works_before_the_start() {
    let mut core = Core::new(
        Settings::default(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    let mut fx = select(&mut core, r"C:\Users\moi\f.txt");
    assert!(fx.list.is_empty(), "the start lists it");
    fx.merge(core.start());
    assert_eq!(fx.list.len(), 1);
    Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1), file("f.txt", 1)], true);
    assert_eq!(under_cursor(&core), "f.txt");
}

#[test]
fn select_ignores_case() {
    let mut core = open();
    let mut feed = Feed::of(&select(&mut core, r"D:\a\ÉTÉ.TXT"));
    feed.batch(&mut core, vec![file("a.txt", 1), file("été.txt", 1)], true);
    assert_eq!(under_cursor(&core), "été.txt");
    assert_eq!(alert(&core), None);
}

#[test]
fn select_reads_a_shown_folder_again() {
    let mut core = open();
    let fx = select(&mut core, r"D:\Projets\neuf.txt");
    assert_eq!(fx.list.len(), 1, "a file just made may not be in the list");
    assert_eq!(tabs(&core).len(), 1);
    let entries = vec![dir("berth"), file("a.txt", 1), file("neuf.txt", 1)];
    Feed::of(&fx).batch(&mut core, entries, true);
    assert_eq!(under_cursor(&core), "neuf.txt");
    assert_eq!(alert(&core), None);
}

#[test]
fn select_leaves_a_cursor_moved_meanwhile() {
    let mut core = open();
    let mut feed = Feed::of(&select(&mut core, r"D:\a\z.txt"));
    feed.batch(&mut core, vec![file("a.txt", 1), file("b.txt", 1)], false);
    core.act(Action::Down, 10, 1);
    assert_eq!(under_cursor(&core), "a.txt");
    feed.batch(&mut core, vec![file("z.txt", 1)], true);
    assert_eq!(under_cursor(&core), "a.txt");
}

#[test]
fn select_drops_the_quick_filter() {
    let mut core = open();
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "berth");
    run_sorts(&mut core, &fx);
    let fx = select(&mut core, r"D:\Projets\a.txt");
    run_sorts(&mut core, &fx);
    Feed::of(&fx).batch(&mut core, vec![dir("berth"), file("a.txt", 1)], true);
    assert_eq!(tab_view(&core).filter, None);
    assert_eq!(under_cursor(&core), "a.txt");
    assert_eq!(alert(&core), None);
}

#[test]
fn select_a_missing_file_says_so() {
    let mut core = open();
    let mut feed = Feed::of(&select(&mut core, r"D:\a\f.txt"));
    feed.batch(&mut core, vec![file("a.txt", 1)], false);
    assert_eq!(alert(&core), None, "it may still come");
    feed.batch(&mut core, vec![], true);
    assert_eq!(
        alert(&core).as_deref(),
        Some(r"Ce fichier n'existe plus : D:\a\f.txt")
    );
    // once only
    let fx = core.act(Action::Refresh, 10, 1);
    Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1)], true);
    assert_eq!(alert(&core), None);
}

#[test]
fn select_a_hidden_file_says_so() {
    let mut core = open();
    let mut feed = Feed::of(&select(&mut core, r"D:\a\f.txt"));
    feed.batch(&mut core, vec![file("a.txt", 1), hidden("f.txt")], true);
    assert_eq!(
        alert(&core).as_deref(),
        Some("f.txt est caché : affichez les fichiers cachés pour le voir.")
    );
    assert!(!core.snapshot().show_hidden);
}

#[test]
fn select_in_a_missing_folder_climbs() {
    let mut core = open();
    let feed = Feed::of(&select(&mut core, r"D:\b\a\f.txt"));
    let mut up = Feed::of(&feed.fail(&mut core, ListError::NotFound));
    assert_eq!(up.job.dir, PathBuf::from(r"D:\b"));
    up.batch(&mut core, vec![file("x", 1)], true);
    assert_eq!(
        alert(&core).as_deref(),
        Some(r"Ce dossier n'existe plus : D:\b\a")
    );
}

#[test]
fn select_a_root_opens_it() {
    let mut core = open();
    let mut feed = Feed::of(&select(&mut core, r"D:\"));
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\"));
    feed.batch(&mut core, vec![dir("a")], true);
    assert_eq!(alert(&core), None);
}

#[test]
fn a_path_that_cannot_be_alerts_once_open() {
    let mut core = open();
    assert!(select(&mut core, "D:x").list.is_empty());
    assert_eq!(
        alert(&core).as_deref(),
        Some("Ce chemin n'est pas valide : D:x")
    );
}

#[test]
fn front_changes_nothing() {
    let mut core = open();
    let before = core.snapshot();
    assert!(core.open_request(OpenRequest::Front).is_empty());
    assert_eq!(core.snapshot(), before);
}

#[test]
fn requests_wait_for_the_window_that_asks() {
    let mut core = open();
    core.act(Action::NewFolder, 10, 1);
    assert!(folder(&mut core, r"E:\un").is_empty());
    assert!(folder(&mut core, r"E:\deux").is_empty());
    assert!(core.take_waiting_requests().is_empty());
    assert_eq!(tabs(&core).len(), 1);
    assert!(core.snapshot().dialog.is_some());
    core.dialog_cancel(core.dialog_shown());
    let fx = core.take_waiting_requests();
    let read: Vec<_> = fx.list.iter().map(|l| l.dir.clone()).collect();
    assert_eq!(read, [PathBuf::from(r"E:\un"), PathBuf::from(r"E:\deux")]);
    assert_eq!(tabs(&core), [r"D:\Projets", r"E:\un", r"E:\deux"]);
    assert!(core.take_waiting_requests().is_empty());
}

#[test]
fn a_request_waits_for_the_advanced_search() {
    let mut core = open();
    core.act(Action::AdvancedSearch, 10, 1);
    assert!(core.snapshot().advanced.is_some());
    assert!(folder(&mut core, r"E:\un").is_empty());
    assert!(core.snapshot().advanced.is_some());
}

#[test]
fn a_request_closes_the_viewer() {
    let mut core = open();
    core.act(Action::Last, 10, 1);
    core.act(Action::View, 10, 1);
    assert!(core.snapshot().viewer.is_some());
    folder(&mut core, r"E:\photos");
    assert!(core.snapshot().viewer.is_none());
    assert_eq!(tab_view(&core).path, r"E:\photos");
}

#[test]
fn a_request_closes_the_search_list() {
    let mut core = open();
    core.act(Action::SearchEverywhere, 10, 1);
    assert!(core.snapshot().search.is_some());
    let fx = folder(&mut core, r"E:\photos");
    assert!(fx.here_stop, "a search of the folder under way stops");
    assert!(core.snapshot().search.is_none());
    assert_eq!(tab_view(&core).path, r"E:\photos");
}

#[test]
fn select_in_a_filtered_folder_still_read_starts_one_listing() {
    let (mut core, _) = super::tests::at(r"D:\Projets");
    let tab = tab_view(&core).id;
    core.quick_filter(tab, "berth");
    let fx = select(&mut core, r"D:\Projets\a.txt");
    // (a listing sorted again would start one of its own, which gives this one up)
    assert!(fx.resort.is_empty() && fx.sort.is_empty());
    assert_eq!(fx.list.len(), 1);
    Feed::of(&fx).batch(&mut core, vec![dir("berth"), file("a.txt", 1)], true);
    assert_eq!(under_cursor(&core), "a.txt");
}

#[test]
fn a_folder_that_failed_is_read_again_when_asked() {
    let (mut core, feed) = super::tests::at(r"E:\photos");
    feed.fail(&mut core, ListError::NotReady);
    assert!(alert(&core).is_some());
    let fx = folder(&mut core, r"E:\photos");
    assert_eq!(fx.list.len(), 1);
    assert_eq!(tabs(&core).len(), 1);
}

#[test]
fn a_folder_of_the_session_gone_is_said_when_asked_at_the_start() {
    for ask in [
        OpenRequest::Folder(r"E:\photos".into()),
        OpenRequest::Select(r"E:\photos\f.txt".into()),
    ] {
        let mut core = Core::new(
            Settings::default(),
            PathBuf::from(r"E:\photos"),
            Env::plain(),
        );
        core.open_request(ask);
        let fx = core.start();
        let mut up = Feed::of(&Feed::of(&fx).fail(&mut core, ListError::NotFound));
        up.batch(&mut core, vec![dir("a")], true);
        assert_eq!(
            alert(&core).as_deref(),
            Some(r"Ce dossier n'existe plus : E:\photos")
        );
    }
}

#[test]
fn a_file_only_filtered_out_is_not_said_hidden() {
    let mut core = open();
    let mut feed = Feed::of(&select(&mut core, r"D:\a\f.txt"));
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "zz");
    feed.resort(&fx);
    feed.batch(&mut core, vec![file("f.txt", 1), file("zz", 1)], true);
    assert_eq!(alert(&core), None);
}

#[test]
fn a_folder_in_both_panes_stays_in_the_active_one() {
    let mut core = open();
    core.act(Action::TwoPanes, 10, 1);
    let first = core.active_pane;
    folder(&mut core, r"E:\photos");
    core.act(Action::OtherPane, 10, 1);
    let other = core.active_pane;
    assert_ne!(first, other);
    let tab = tab_view(&core).id;
    core.navigate(tab, r"E:\photos");
    folder(&mut core, r"E:\photos");
    assert_eq!(core.active_pane, other);
    core.act(Action::OtherPane, 10, 1);
    folder(&mut core, r"E:\photos");
    assert_eq!(core.active_pane, first);
}

#[test]
fn background_on_an_open_hold_does_nothing() {
    let mut core = open();
    folder(&mut core, r"E:\photos");
    let before = (tabs(&core), core.active_pane, core.settings());
    let fx = core.open_request(OpenRequest::Background);
    assert!(fx.list.is_empty() && fx.cancel.is_empty() && !fx.quit);
    assert_eq!((tabs(&core), core.active_pane, core.settings()), before);
}

/// The window comes late, asked for with a folder or not: the session is as it was left until
/// then, and is listed once.
#[test]
fn a_hold_without_its_window_leaves_the_session_alone_until_it_comes() {
    let settings = Settings::default();
    let mut core = Core::new(settings, PathBuf::from(r"E:\debranche"), Env::plain());
    let kept = core.settings();
    assert!(core.open_request(OpenRequest::Background).list.is_empty());
    let agent = core.agent_joined("claude-code");
    let _ = core.agent_status();
    core.agent_left(agent);
    assert_eq!(core.settings(), kept);

    // (the tab left aside is listed when it shows, as after any start)
    let mut fx = folder(&mut core, r"E:\photos");
    fx.merge(core.start());
    assert_eq!(fx.list.len(), 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"E:\photos"));
    assert!(core.start().list.is_empty(), "once");
}
