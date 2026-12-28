//! Two panes: Ctrl F11, Tab, Ctrl U, Ctrl ← and Ctrl → (lot 2, task 1).

use std::path::PathBuf;

use super::tests::{Feed, dir, file, listed, tab_view};
use super::*;
use crate::keymap::Action;
use crate::settings::{PaneSession, Session, Settings, TabSession};
use crate::sort::SortSpec;

fn paths(core: &Core) -> Vec<String> {
    core.snapshot()
        .panes
        .iter()
        .map(|p| p.tab.path.clone())
        .collect()
}

fn active_pane(core: &Core) -> usize {
    core.snapshot().active_pane
}

/// `D:\a` on the left, `D:\b` on the right, both listed, the left one active.
fn two(left: Vec<crate::entry::Entry>) -> Core {
    let mut core = listed(r"D:\a", left);
    let mut feed = Feed::of(&core.act(Action::TwoPanes, 10, 1));
    feed.batch(&mut core, vec![], true);
    let right = core.snapshot().panes[1].tab.id;
    let mut feed = Feed::of(&core.navigate(right, r"D:\b"));
    feed.batch(&mut core, vec![dir("sous")], true);
    core.act(Action::OtherPane, 10, 1);
    assert_eq!(active_pane(&core), 0);
    core
}

#[test]
fn ctrl_f11_shows_second_pane_on_left_folder_first_time() {
    let mut core = listed(r"D:\Projets", vec![dir("sous")]);
    let s = core.snapshot();
    assert!(!s.split);
    assert_eq!(s.panes.len(), 1);
    let fx = core.act(Action::TwoPanes, 10, 1);
    assert_eq!(fx.list.len(), 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\Projets"));
    let s = core.snapshot();
    assert!(s.split);
    assert_eq!(s.panes.len(), 2);
    assert_ne!(s.panes[1].tab.id, s.panes[0].tab.id);
    assert_eq!(fx.list[0].tab, s.panes[1].tab.id);
    assert_eq!(s.active_pane, 0, "the keyboard stays on the left");
    let saved = core.settings().session;
    assert!(saved.split);
    assert_eq!(saved.panes.len(), 2);
}

#[test]
fn hiding_second_pane_cancels_its_listings_and_gives_keys_left() {
    let mut core = listed(r"D:\Projets", vec![dir("sous")]);
    let mut feed = Feed::of(&core.act(Action::TwoPanes, 10, 1));
    core.act(Action::OtherPane, 10, 1);
    assert_eq!(active_pane(&core), 1);
    let right = core.snapshot().panes[1].tab.id;
    let fx = core.act(Action::TwoPanes, 10, 1);
    assert_eq!(fx.cancel, [right]);
    let s = core.snapshot();
    assert!(!s.split);
    assert_eq!(s.panes.len(), 1);
    assert_eq!(s.active_pane, 0);
    // a late batch of the listing given up changes nothing
    assert!(!feed.batch(&mut core, vec![file("tard.txt", 1)], true));
    // its tabs are kept
    let saved = core.settings().session;
    assert!(!saved.split);
    assert_eq!(saved.panes.len(), 2);
    assert_eq!(saved.active_pane, 0);
}

#[test]
fn showing_again_restores_its_tabs() {
    let mut core = two(vec![dir("sous")]);
    // a second tab on the right, its listing still under way when the pane hides
    core.act(Action::OtherPane, 10, 1);
    let first_right = tab_view(&core).id;
    let fx = core.act(Action::TabNew, 10, 1);
    let new_right = tab_view(&core).id;
    let mut late = Feed::of(&core.navigate(new_right, r"D:\c"));
    let _ = fx;
    let fx = core.act(Action::TwoPanes, 10, 1);
    assert_eq!(fx.cancel, [new_right]);
    assert!(!late.batch(&mut core, vec![file("tard.txt", 1)], true));
    // shown again: its tabs as they were; the listing it stopped starts again, and the tab
    // listed, not watched while hidden, reads its folder again (lot 3)
    let fx = core.act(Action::TwoPanes, 10, 1);
    let jobs: Vec<_> = fx.list.iter().map(|j| (j.tab, j.dir.clone())).collect();
    assert_eq!(
        jobs,
        [
            (first_right, PathBuf::from(r"D:\b")),
            (new_right, PathBuf::from(r"D:\c"))
        ]
    );
    let s = core.snapshot();
    let titles: Vec<_> = s.panes[1].tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["b", "c"]);
    assert_eq!(s.panes[1].active_tab, 1);
    assert_eq!(s.active_pane, 0);
    // the tab listed before hiding keeps its list
    let fx = core.tab_select(first_right);
    assert!(fx.list.is_empty());
    assert_eq!(tab_view(&core).row_count, 2);
}

#[test]
fn tab_switches_pane_and_does_nothing_with_one() {
    let mut core = listed(r"D:\a", vec![]);
    let fx = core.act(Action::OtherPane, 10, 1);
    assert!(fx.is_empty());
    assert_eq!(active_pane(&core), 0);
    let mut core = two(vec![]);
    assert!(core.act(Action::OtherPane, 10, 1).is_empty());
    assert_eq!(active_pane(&core), 1);
    assert_eq!(tab_view(&core).path, r"D:\b");
    core.act(Action::OtherPane, 10, 1);
    assert_eq!(active_pane(&core), 0);
}

#[test]
fn ctrl_u_swaps_tabs_keyboard_keeps_side() {
    let mut core = two(vec![]);
    let fx = core.act(Action::SwapPanes, 10, 1);
    assert!(fx.is_empty());
    assert_eq!(paths(&core), [r"D:\b", r"D:\a"]);
    assert_eq!(active_pane(&core), 0, "the keyboard stays on the left side");
    assert_eq!(tab_view(&core).path, r"D:\b");
    core.act(Action::OtherPane, 10, 1);
    core.act(Action::SwapPanes, 10, 1);
    assert_eq!(paths(&core), [r"D:\a", r"D:\b"]);
    assert_eq!(active_pane(&core), 1);
    let saved = core.settings().session;
    assert_eq!(saved.panes[0].tabs[0].path, r"D:\a");
    assert_eq!(saved.active_pane, 1);
}

#[test]
fn ctrl_u_with_one_pane_splits_then_swaps() {
    let mut core = listed(r"D:\a", vec![]);
    core.act(Action::TabNew, 10, 1);
    let left_tabs = core.snapshot().panes[0].tabs.clone();
    let fx = core.act(Action::SwapPanes, 10, 1);
    assert_eq!(fx.list.len(), 1);
    let s = core.snapshot();
    assert!(s.split);
    assert_eq!(s.panes[1].tabs, left_tabs);
    assert_eq!(s.panes[0].tabs.len(), 1);
    assert_eq!(s.panes[0].tab.path, r"D:\a");
    assert_eq!(fx.list[0].tab, s.panes[0].tab.id);
    assert_eq!(s.active_pane, 0);
}

#[test]
fn ctrl_left_right_open_folder_under_cursor_in_that_pane() {
    // one pane: Ctrl → shows the second one, on the folder under the cursor
    let mut core = listed(r"D:\a", vec![dir("sous"), file("f.txt", 1)]);
    core.act(Action::Down, 10, 1);
    let fx = core.act(Action::OpenRight, 10, 1);
    assert_eq!(fx.list.len(), 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\a\sous"));
    let s = core.snapshot();
    assert!(s.split);
    assert_eq!(fx.list[0].tab, s.panes[1].tab.id);
    assert_eq!(paths(&core), [r"D:\a", r"D:\a\sous"]);
    assert_eq!(active_pane(&core), 0, "the active pane does not change");

    // on a file: the active pane's folder
    let mut core = two(vec![dir("sous"), file("f.txt", 1)]);
    core.act(Action::Last, 10, 1);
    let fx = core.act(Action::OpenRight, 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\a"));
    assert_eq!(paths(&core), [r"D:\a", r"D:\a"]);
    // on `..`: the same
    let mut core = two(vec![dir("sous")]);
    core.act(Action::First, 10, 1);
    core.act(Action::OpenRight, 10, 1);
    assert_eq!(paths(&core), [r"D:\a", r"D:\a"]);

    // a locked tab on the right: a new tab there
    let mut core = two(vec![dir("sous")]);
    let right = core.snapshot().panes[1].tab.id;
    core.tab_lock(right);
    core.act(Action::Down, 10, 1);
    let fx = core.act(Action::OpenRight, 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\a\sous"));
    let s = core.snapshot();
    assert_eq!(s.panes[1].tabs.len(), 2);
    assert_eq!(s.panes[1].tabs[0].id, right);
    assert_eq!(s.panes[1].tab.path, r"D:\a\sous");
    assert_eq!(s.active_pane, 0);

    // Ctrl ← from the right pane opens in the left one
    let mut core = two(vec![]);
    core.act(Action::OtherPane, 10, 1);
    core.act(Action::Down, 10, 1);
    let fx = core.act(Action::OpenLeft, 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\b\sous"));
    assert_eq!(paths(&core), [r"D:\b\sous", r"D:\b"]);
    assert_eq!(active_pane(&core), 1);

    // Ctrl ← in the left pane enters the folder there; with one pane it stays one
    let mut core = listed(r"D:\a", vec![dir("sous")]);
    core.act(Action::Down, 10, 1);
    core.act(Action::OpenLeft, 10, 1);
    assert_eq!(paths(&core), [r"D:\a\sous"]);
    assert!(!core.snapshot().split);
}

#[test]
fn free_space_short_with_two_panes() {
    use crate::drive::{Drive, DriveKind};
    let mut core = listed(r"D:\Projets", vec![]);
    core.set_drives(vec![Drive {
        root: r"D:\".into(),
        letter: 'D',
        label: String::new(),
        kind: DriveKind::Fixed,
        total: 1_979_120_929_996,
        free: 657_129_996_288,
        no_media: false,
        share: None,
    }]);
    assert_eq!(
        tab_view(&core).free.as_deref(),
        Some("612,0\u{a0}Go libres sur 1,8\u{a0}To")
    );
    core.act(Action::TwoPanes, 10, 1);
    let s = core.snapshot();
    for pane in &s.panes {
        assert_eq!(pane.tab.free.as_deref(), Some("612,0\u{a0}Go libres"));
    }
    // the drives popup keeps the whole line
    assert_eq!(
        s.drives[0].free.as_deref(),
        Some("612,0\u{a0}Go libres sur 1,8\u{a0}To")
    );
}

fn two_pane_session(split: bool) -> Settings {
    let tab = |path: &str| TabSession {
        path: path.into(),
        sort: SortSpec::default(),
        view: View::Details,
        locked: false,
        group_by: Default::default(),
    };
    Settings {
        session: Session {
            panes: vec![
                PaneSession {
                    tabs: vec![tab(r"D:\a"), tab(r"D:\b")],
                    active: 1,
                },
                PaneSession {
                    tabs: vec![tab(r"E:\c")],
                    active: 0,
                },
            ],
            active_pane: usize::from(split),
            split,
        },
        ..Settings::default()
    }
}

#[test]
fn a_session_with_two_panes_reopens_them() {
    let settings = two_pane_session(true);
    let mut core = Core::new(settings.clone(), PathBuf::from(r"C:\moi"), Env::plain());
    assert_eq!(core.settings(), settings);
    let fx = core.start();
    let dirs: Vec<_> = fx.list.iter().map(|j| j.dir.clone()).collect();
    assert_eq!(dirs, [PathBuf::from(r"D:\b"), PathBuf::from(r"E:\c")]);
    let s = core.snapshot();
    assert!(s.split);
    assert_eq!(s.active_pane, 1);
    assert_eq!(paths(&core), [r"D:\b", r"E:\c"]);

    // one pane shown: the second one is kept, not listed
    let settings = two_pane_session(false);
    let mut core = Core::new(settings.clone(), PathBuf::from(r"C:\moi"), Env::plain());
    assert_eq!(core.settings(), settings);
    let fx = core.start();
    assert_eq!(fx.list.len(), 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\b"));
    assert_eq!(core.snapshot().panes.len(), 1);
    let fx = core.act(Action::TwoPanes, 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"E:\c"));

    // two panes asked for but one written: the second opens on the left folder
    let mut settings = two_pane_session(true);
    settings.session.panes.pop();
    settings.session.active_pane = 0;
    let mut core = Core::new(settings, PathBuf::from(r"C:\moi"), Env::plain());
    let fx = core.start();
    assert_eq!(fx.list.len(), 2);
    assert_eq!(paths(&core), [r"D:\b", r"D:\b"]);
}

#[test]
fn a_drive_picked_in_the_right_pane_s_popup_opens_there() {
    let mut core = two(vec![]);
    let right = core.snapshot().panes[1].tab.id;
    let fx = core.drive_open(right, r"C:\");
    assert_eq!(fx.list[0].dir, PathBuf::from(r"C:\"));
    assert_eq!(paths(&core), [r"D:\a", r"C:\"]);
    assert_eq!(active_pane(&core), 1);
}

#[test]
fn a_cd_answered_once_its_pane_is_hidden_does_not_make_it_active() {
    let mut core = two(vec![dir("sous")]);
    core.act(Action::OtherPane, 10, 1);
    assert_eq!(active_pane(&core), 1);
    let right = tab_view(&core).id;
    let fx = core.run_command("cd sous");
    assert_eq!(fx.commands.len(), 1);
    core.act(Action::TwoPanes, 10, 1);
    assert_eq!(active_pane(&core), 0);
    let fx = core.on_command_folder(right, PathBuf::from(r"D:\b\sous"));
    assert!(fx.list.is_empty(), "nothing listed for a hidden pane");
    let s = core.snapshot();
    assert!(!s.split);
    assert_eq!(s.active_pane, 0, "the keyboard stays on the pane shown");
    assert_eq!(core.settings().session.active_pane, 0);
}

#[test]
fn a_tab_hidden_while_it_navigates_keeps_its_alert_when_shown_again() {
    let mut core = two(vec![dir("sous")]);
    let right = core.snapshot().panes[1].tab.id;
    // the right tab goes to a folder, and the pane hides before the answer
    let _ = core.navigate(right, r"D:\b\parti");
    core.act(Action::TwoPanes, 10, 1);
    let fx = core.act(Action::TwoPanes, 10, 1);
    let feed = Feed::of(&fx);
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\b\parti"));
    feed.fail(&mut core, crate::listing::ListError::NotFound);
    let v = &core.snapshot().panes[1].tab;
    assert_eq!(v.path, r"D:\b", "back where it came from");
    assert_eq!(
        v.alert.as_ref().map(|a| a.text()).as_deref(),
        Some(r"Ce dossier n'existe plus : D:\b\parti")
    );
}

#[test]
fn ctrl_w_on_the_last_tab_closes_the_right_pane() {
    let mut core = two(vec![dir("sous")]);
    core.act(Action::OtherPane, 10, 1);
    core.act(Action::TabClose, 10, 1);
    let s = core.snapshot();
    assert!(!s.split);
    assert_eq!(paths(&core), [r"D:\a"]);
    assert_eq!(s.active_pane, 0);
}

#[test]
fn ctrl_w_on_the_last_tab_closes_the_left_pane() {
    let mut core = two(vec![dir("sous")]);
    // two tabs on the right: they are all kept
    core.act(Action::OtherPane, 10, 1);
    core.act(Action::TabNew, 10, 1);
    core.act(Action::OtherPane, 10, 1);
    core.act(Action::TabClose, 10, 1);
    let s = core.snapshot();
    assert!(!s.split);
    assert_eq!(paths(&core), [r"D:\b"]);
    assert_eq!(s.panes[0].tabs.len(), 2);
    assert_eq!(s.active_pane, 0);
}

#[test]
fn a_closed_pane_comes_back_with_its_tab_on_the_right() {
    let mut core = two(vec![dir("sous")]);
    core.act(Action::TabClose, 10, 1);
    let fx = core.act(Action::TwoPanes, 10, 1);
    assert_eq!(paths(&core), [r"D:\b", r"D:\a"]);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\a"), "read again");
}

#[test]
fn closing_a_pane_gives_up_its_listing() {
    let mut core = two(vec![dir("sous")]);
    let left = tab_view(&core).id;
    let mut late = Feed::of(&core.navigate(left, r"D:\c"));
    let fx = core.act(Action::TabClose, 10, 1);
    assert_eq!(fx.cancel, [left]);
    assert!(!late.batch(&mut core, vec![file("tard.txt", 1)], true));
    assert_eq!(paths(&core), [r"D:\b"]);
}

#[test]
fn ctrl_w_spares_a_locked_last_tab_with_two_panes() {
    let mut core = two(vec![dir("sous")]);
    core.act(Action::TabLock, 10, 1);
    core.act(Action::TabClose, 10, 1);
    assert_eq!(paths(&core), [r"D:\a", r"D:\b"]);
}

#[test]
fn closing_the_other_pane_s_last_tab_by_mouse_keeps_the_keyboard() {
    let mut core = two(vec![dir("sous")]);
    core.act(Action::OtherPane, 10, 1);
    let (left, right) = {
        let s = core.snapshot();
        (s.panes[0].tab.id, s.panes[1].tab.id)
    };
    core.tab_close(left);
    let s = core.snapshot();
    assert_eq!((s.panes.len(), s.active_pane), (1, 0));
    assert_eq!(tab_view(&core).id, right);
}

#[test]
fn ctrl_w_keeps_the_last_tab_under_the_quick_view() {
    let mut core = two(vec![dir("sous")]);
    core.act(Action::QuickView, 10, 1);
    core.act(Action::TabClose, 10, 1);
    assert_eq!(paths(&core)[0], r"D:\a");
    assert!(core.snapshot().preview.is_some());
    core.act(Action::QuickView, 10, 1);
    assert_eq!(paths(&core), [r"D:\a", r"D:\b"]);
}
