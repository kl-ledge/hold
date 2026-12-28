//! The quick view (Ctrl Q), the viewer (F3) and the editor (F4) (lot 4, task 2).

use std::path::PathBuf;

use super::ops_tests::running_copy;
use super::tests::{Feed, dir, file, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::ctxmenu::HoldAction;
use crate::entry::EntryKind;
use crate::format::NBSP;
use crate::keymap::Action;
use crate::listing::{Changed, Changes, FolderSize, ListError};
use crate::ops::{Done, OnConflict, Outcome, Work};
use crate::snapshot::{PreviewView, ViewerView};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn quick(core: &Core) -> PreviewView {
    core.snapshot().preview.expect("the quick view is open")
}

fn viewer(core: &Core) -> ViewerView {
    core.snapshot().viewer.expect("the viewer is open")
}

/// The entry `fx` asks to read.
fn job(fx: &Effects) -> PreviewJob {
    fx.preview
        .clone()
        .expect("the preview changes")
        .expect("something to read")
}

fn text() -> Content {
    Content::Text { note: None }
}

fn change(
    core: &mut Core,
    changed: Vec<(&str, Option<Entry>)>,
    renamed: &[(&str, &str)],
) -> Effects {
    let id = tab_view(core).id;
    let w = core.watches().into_iter().find(|w| w.tab == id).unwrap();
    let changes = Changes::Names {
        changed: changed
            .into_iter()
            .map(|(name, entry)| Changed {
                name: name.into(),
                entry,
            })
            .collect(),
        renamed: renamed
            .iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect(),
    };
    core.on_changes(w.tab, w.epoch, changes)
}

/// `D:\x`: `..`, docs, a.txt, b.txt, c.txt.
fn one() -> Core {
    listed(
        r"D:\x",
        vec![
            dir("docs"),
            file("a.txt", 1),
            file("b.txt", 2),
            file("c.txt", 3),
        ],
    )
}

/// The same on the left, active, and `D:\y` on the right.
fn two() -> Core {
    let mut core = one();
    Feed::of(&act(&mut core, Action::TwoPanes)).batch(&mut core, vec![], true);
    let right = core.snapshot().panes[1].tab.id;
    Feed::of(&core.navigate(right, r"D:\y")).batch(&mut core, vec![file("y.txt", 1)], true);
    act(&mut core, Action::OtherPane);
    core
}

/// The cursor on row `row` of the active pane.
fn on(core: &mut Core, row: u32) -> Effects {
    let v = tab_view(core);
    core.cursor_to(v.id, v.generation, row)
}

// ---- the quick view ----------------------------------------------------------------------

#[test]
fn quick_view_replaces_the_inactive_pane_and_gives_it_back() {
    for mut core in [one(), two()] {
        on(&mut core, 2);
        let before = core.snapshot();
        assert_eq!(before.preview, None);
        let fx = act(&mut core, Action::QuickView);
        let j = job(&fx);
        assert_eq!(j.path, PathBuf::from(r"D:\x\a.txt"));
        assert_eq!(&*j.entry.name, "a.txt");
        let v = quick(&core);
        assert_eq!((v.token, v.name.as_str()), (j.token, "a.txt"));
        assert_eq!(v.folder, r"D:\x");
        // the panes themselves do not change
        let mut open = core.snapshot();
        assert_eq!(open.viewer, None);
        open.preview = None;
        open.panes[0].tab.free = before.panes[0].tab.free.clone();
        assert_eq!(open, before);
        let fx = act(&mut core, Action::QuickView);
        assert_eq!(fx.preview, Some(None), "the reading stops");
        assert_eq!(core.snapshot(), before);
    }
}

#[test]
fn moving_the_cursor_asks_with_a_new_token() {
    let mut core = one();
    assert!(on(&mut core, 2).preview.is_none(), "closed: nothing asked");
    let first = job(&act(&mut core, Action::QuickView));
    let second = job(&act(&mut core, Action::Down));
    assert_eq!(&*second.entry.name, "b.txt");
    assert!(second.token.0 > first.token.0);
    // a click, the quick jump, a folder
    assert_eq!(&*job(&on(&mut core, 1)).entry.name, "docs");
    let tab = tab_view(&core).id;
    let fx = core.quick_jump(tab, "c", crate::jump::JumpFrom::First);
    assert_eq!(&*job(&fx).entry.name, "c.txt");
    // the same entry, nothing asked again
    assert!(act(&mut core, Action::Mark).preview.is_none());
    assert!(act(&mut core, Action::Down).preview.is_none(), "last row");
}

#[test]
fn the_parent_row_and_an_empty_list_read_nothing() {
    let mut core = one();
    assert!(act(&mut core, Action::QuickView).preview.is_none());
    let v = quick(&core);
    let line = Some("Dossier parent".to_string());
    assert_eq!(
        (v.name.as_str(), &v.content),
        ("..", &Content::Info { line })
    );
    assert_eq!(quick(&core).token, v.token);
    act(&mut core, Action::Mark);
    assert_eq!(quick(&core).token, v.token, "no new token for nothing");
    let j = job(&act(&mut core, Action::Down));
    core.on_preview(j.token, text(), vec![]);
    assert_eq!(act(&mut core, Action::First).preview, Some(None));
    assert_eq!(quick(&core).name, "..");
    core.on_preview(j.token, text(), vec![]);
    assert_eq!(quick(&core).name, "..", "late");

    let mut core = listed(r"E:\", vec![]);
    assert!(act(&mut core, Action::QuickView).preview.is_none());
    let v = quick(&core);
    assert_eq!(
        (v.name.as_str(), v.content),
        (
            r"E:\",
            Content::Info {
                line: Some("Tout le lecteur".into())
            }
        ),
        "the root's row"
    );
}

#[test]
fn late_content_is_dropped() {
    let mut core = one();
    on(&mut core, 2);
    let old = job(&act(&mut core, Action::QuickView)).token;
    let new = job(&act(&mut core, Action::Down)).token;
    let before = quick(&core);
    core.on_preview(old, text(), vec![]);
    assert_eq!(quick(&core), before);
    core.on_preview(new, text(), vec![]);
    assert_eq!(
        (quick(&core).name.as_str(), quick(&core).content),
        ("b.txt", text())
    );
    act(&mut core, Action::QuickView);
    core.on_preview(new, text(), vec![]);
    assert_eq!(core.snapshot().preview, None, "closed since");
}

#[test]
fn old_content_stays_until_the_new_one() {
    let mut core = one();
    on(&mut core, 2);
    let a = job(&act(&mut core, Action::QuickView)).token;
    core.on_preview(a, text(), vec![["Pages".into(), "3".into()]]);
    let shown = quick(&core);
    let b = job(&act(&mut core, Action::Down)).token;
    assert_eq!(quick(&core), shown, "its own token, name and facts");
    core.on_preview(b, Content::Reading, vec![]);
    let v = quick(&core);
    assert_eq!(
        (v.token, v.name.as_str(), v.content),
        (b, "b.txt", Content::Reading)
    );
    core.on_preview(b, text(), vec![]);
    assert_eq!(quick(&core).content, text());
    // another folder: the old content stays while it is read, `..` included
    on(&mut core, 1);
    let docs = quick(&core);
    let fx = act(&mut core, Action::Open);
    assert!(fx.preview.is_none());
    assert_eq!(quick(&core), docs);
    let mut feed = Feed::of(&fx);
    feed.batch(&mut core, vec![file("d.txt", 1)], true);
    let tab = tab_view(&core).id;
    assert_eq!(core.on_listed(tab).preview, Some(None), "on `..` now");
    assert_eq!(quick(&core).name, "..");
}

#[test]
fn facts_are_the_entry_s_and_what_the_reading_gave() {
    let mut core = one();
    on(&mut core, 2);
    let j = job(&act(&mut core, Action::QuickView));
    core.on_preview(j.token, text(), vec![["Pages".into(), "3".into()]]);
    let facts =
        |core: &Core| -> Vec<String> { quick(core).facts.iter().map(|f| f.join("=")).collect() };
    assert_eq!(
        facts(&core),
        [
            "Type=Fichier TXT".to_string(),
            format!("Taille=1{NBSP}o"),
            "Pages=3".into(),
            "Modifié=20/12/2025 15:33".into()
        ]
    );
    assert_eq!(quick(&core).icon, "t:txt:72");
    // a folder's size, once the list knows it
    let j = job(&on(&mut core, 1));
    core.on_preview(j.token, Content::Info { line: None }, vec![]);
    assert_eq!(facts(&core), ["Type=Dossier"]);
    let fx = act(&mut core, Action::Mark);
    let s = &fx.sizes[0];
    let size = FolderSize {
        bytes: 2048,
        partial: true,
    };
    core.on_size(s.tab, s.epoch, s.walk, size);
    assert_eq!(
        facts(&core),
        ["Type=Dossier".to_string(), format!("Taille=2,0{NBSP}Ko+")]
    );
}

#[test]
fn a_program_s_icon_is_told_with_its_file() {
    let mut core = listed(r"D:\x", vec![file("setup.exe", 9), file("z.txt", 1)]);
    on(&mut core, 1);
    act(&mut core, Action::QuickView);
    let (key, path) = core.preview_icon().unwrap();
    assert_eq!(key, quick(&core).icon);
    assert_eq!(path, PathBuf::from(r"D:\x").join("setup.exe"));
    let j = job(&act(&mut core, Action::Down));
    core.on_preview(j.token, text(), vec![]);
    assert_eq!(core.preview_icon(), None, "a type's icon has no file");
}

#[test]
fn hidden_pane_is_still_the_destination() {
    let mut core = two();
    on(&mut core, 2);
    act(&mut core, Action::QuickView);
    for (key, value) in [
        (Action::CopyToOther, r"D:\y\"),
        (Action::MoveToOther, r"D:\y\"),
    ] {
        act(&mut core, key);
        let d = core.snapshot().dialog.unwrap();
        assert_eq!(d.field.unwrap().value, value);
        core.dialog_cancel(core.dialog_shown());
        assert!(core.snapshot().preview.is_some(), "{key:?} leaves it open");
    }
}

#[test]
fn command_for_the_hidden_pane_closes_the_preview() {
    // Ctrl →, with two panes and with one
    let mut core = two();
    on(&mut core, 1);
    act(&mut core, Action::QuickView);
    let fx = act(&mut core, Action::OpenRight);
    assert_eq!(fx.preview, Some(None));
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\x\docs"));
    let s = core.snapshot();
    assert!(s.preview.is_none() && s.split);
    let mut core = one();
    act(&mut core, Action::QuickView);
    act(&mut core, Action::OpenRight);
    let s = core.snapshot();
    assert!(s.preview.is_none() && s.split);
    // its drives popup
    let mut core = two();
    act(&mut core, Action::QuickView);
    act(&mut core, Action::DrivesLeft);
    assert!(core.snapshot().preview.is_some(), "the active pane's own");
    act(&mut core, Action::DrivesRight);
    assert!(core.snapshot().preview.is_none());
    // a drive opened there
    act(&mut core, Action::QuickView);
    let right = core.snapshot().panes[1].tab.id;
    core.drive_open(right, r"E:\");
    assert!(core.snapshot().preview.is_none());
    assert_eq!(core.snapshot().active_pane, 1);
    // from the right pane, the quick view hides the left one
    act(&mut core, Action::QuickView);
    act(&mut core, Action::OpenRight);
    assert!(core.snapshot().preview.is_some());
    act(&mut core, Action::OpenLeft);
    assert!(core.snapshot().preview.is_none());
    // the menu's « Ouvrir dans l'autre volet »
    let mut core = two();
    on(&mut core, 1);
    act(&mut core, Action::QuickView);
    let menu = act(&mut core, Action::ContextMenu).menus[0].menu;
    let fx = core.on_menu(menu, MenuChoice::Hold(HoldAction::OpenInOtherPane));
    assert_eq!(fx.preview, Some(None));
    assert!(core.snapshot().preview.is_none());
}

#[test]
fn tab_does_not_wake_the_hidden_pane() {
    let mut core = two();
    act(&mut core, Action::QuickView);
    act(&mut core, Action::OtherPane);
    let s = core.snapshot();
    assert_eq!(s.active_pane, 0);
    assert!(s.preview.is_some());
}

#[test]
fn ctrl_f11_leaves_two_panes() {
    for mut core in [one(), two()] {
        act(&mut core, Action::QuickView);
        act(&mut core, Action::TwoPanes);
        let s = core.snapshot();
        assert!(s.split && s.preview.is_none());
        act(&mut core, Action::TwoPanes);
        assert!(!core.snapshot().split);
    }
}

#[test]
fn ctrl_u_does_nothing() {
    for mut core in [one(), two()] {
        act(&mut core, Action::QuickView);
        let before = core.snapshot();
        assert!(act(&mut core, Action::SwapPanes).is_empty());
        assert_eq!(core.snapshot(), before);
    }
}

#[test]
fn quick_view_is_not_saved_in_the_session() {
    let mut core = one();
    let before = core.settings();
    act(&mut core, Action::QuickView);
    assert!(core.snapshot().preview.is_some());
    assert_eq!(core.settings(), before);
    let mut again = Core::new(core.settings(), PathBuf::from(r"C:\"), Env::plain());
    again.start();
    assert_eq!(again.snapshot().preview, None);
}

#[test]
fn changed_file_is_read_again() {
    let mut core = one();
    on(&mut core, 2);
    let a = job(&act(&mut core, Action::QuickView)).token;
    core.on_preview(a, text(), vec![]);
    let fx = change(&mut core, vec![("b.txt", Some(file("b.txt", 9)))], &[]);
    assert!(fx.preview.is_none(), "another file");
    let fx = change(&mut core, vec![("a.txt", Some(file("a.txt", 9)))], &[]);
    let j = job(&fx);
    assert!(j.token.0 > a.0);
    assert_eq!(j.entry.size, 9);
    // gone: the entry that takes its row
    let fx = change(&mut core, vec![("a.txt", None)], &[]);
    assert_eq!(&*job(&fx).entry.name, "b.txt");
}

#[test]
fn quick_view_follows_the_tab_shown_and_the_list_s_changes() {
    let mut core = one();
    on(&mut core, 2);
    act(&mut core, Action::QuickView);
    // a new tab on the same folder, the same entry: nothing to read again
    assert!(act(&mut core, Action::TabNew).preview.is_none());
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::TabPrev);
    assert_eq!(&*job(&fx).entry.name, "a.txt");
    let tab = core.snapshot().panes[0].tabs[1].id;
    assert_eq!(&*job(&core.tab_select(tab)).entry.name, "b.txt");
    assert_eq!(&*job(&core.tab_close(tab)).entry.name, "a.txt");
    // the quick filter puts the cursor on its first entry once sorted
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "c.");
    assert!(fx.preview.is_none());
    run_sorts(&mut core, &fx);
    assert_eq!(&*job(&core.on_listed(tab)).entry.name, "c.txt");
    // a listing that fails: back on the file
    let feed = Feed::of(&core.navigate(tab, r"D:\non"));
    assert!(
        feed.fail(&mut core, ListError::AccessDenied)
            .preview
            .is_none()
    );
    assert_eq!(under_cursor(&core), "c.txt");
}

#[test]
fn a_refresh_under_way_keeps_the_preview_on_its_entry() {
    // (while the cursor's own entry comes in, the row shown is the root's)
    let mut core = listed(r"D:\", vec![file("a.txt", 1), file("b.txt", 2)]);
    on(&mut core, 2);
    act(&mut core, Action::QuickView);
    let tab = tab_view(&core).id;
    let mut feed = Feed::of(&act(&mut core, Action::Refresh));
    feed.batch(&mut core, vec![file("a.txt", 1)], false);
    assert!(act(&mut core, Action::ToggleHidden).preview.is_none());
    feed.job.generation = core.panes[0].tabs[0].awaiting;
    feed.batch(&mut core, vec![file("b.txt", 2)], true);
    assert!(core.on_listed(tab).preview.is_none(), "the same entry");
    assert_eq!(under_cursor(&core), "b.txt");
}

#[test]
fn the_views_opened_while_the_folder_is_read() {
    // a drive's root: a first row that is not the cursor's yet
    let (mut core, mut feed) = super::tests::at(r"E:\");
    feed.batch(&mut core, vec![file("b.txt", 1)], false);
    assert!(act(&mut core, Action::View).is_empty());
    assert_eq!(core.snapshot().viewer, None);
    assert!(act(&mut core, Action::QuickView).preview.is_none());
    assert_eq!(quick(&core).content, Content::Info { line: None });
    feed.batch(&mut core, vec![file("a.txt", 1)], true);
    let fx = core.on_listed(feed.job.tab);
    assert_eq!(&*job(&fx).entry.name, "a.txt");
}

#[test]
fn refresh_reads_a_failed_preview_again() {
    let mut core = one();
    on(&mut core, 2);
    let first = job(&act(&mut core, Action::QuickView)).token;
    core.on_preview(first, text(), vec![]);
    let fx = act(&mut core, Action::Refresh);
    assert!(fx.preview.is_none(), "read already");
    Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1), file("b.txt", 2)], true);
    let tab = tab_view(&core).id;
    core.on_listed(tab);
    let b = job(&act(&mut core, Action::Down)).token;
    let message = "Impossible de lire ce fichier : occupé.".to_string();
    core.on_preview(b, Content::Failed { message }, vec![]);
    let again = job(&act(&mut core, Action::Refresh));
    assert_eq!(&*again.entry.name, "b.txt");
    assert!(again.token.0 > b.0);
    core.on_preview(again.token, text(), vec![]);
    assert_eq!(quick(&core).content, text());
}

#[test]
fn a_new_folder_from_the_hidden_pane_s_menu_stops_the_preview() {
    let mut core = two();
    act(&mut core, Action::OtherPane);
    let menu = act(&mut core, Action::ContextMenu).menus[0].menu;
    act(&mut core, Action::OtherPane);
    on(&mut core, 2);
    act(&mut core, Action::QuickView);
    let fx = core.on_menu(menu, MenuChoice::NewFolder);
    assert!(core.snapshot().preview.is_none());
    assert_eq!(fx.preview, Some(None));
}

// ---- the viewer --------------------------------------------------------------------------

#[test]
fn f3_shows_the_cursor_entry_not_the_marks() {
    let mut core = one();
    on(&mut core, 3);
    act(&mut core, Action::MarkNoSize);
    on(&mut core, 2);
    let j = job(&act(&mut core, Action::View));
    assert_eq!(&*j.entry.name, "a.txt");
    let v = viewer(&core);
    assert_eq!(
        (v.preview.token, v.preview.name.as_str()),
        (j.token, "a.txt")
    );
    assert_eq!(v.preview.folder, r"D:\x");
    assert_eq!(v.open_label, "Ouvrir");
    assert_eq!(core.snapshot().preview, None);
    assert_eq!(core.viewer_close().preview, Some(None));
    // a folder shows its details
    on(&mut core, 1);
    assert_eq!(&*job(&act(&mut core, Action::View)).entry.name, "docs");
    let v = viewer(&core);
    assert_eq!(
        (v.position, v.can_previous, v.can_next),
        (None, false, true)
    );
}

#[test]
fn f3_on_parent_row_does_nothing() {
    let mut core = one();
    assert!(act(&mut core, Action::View).is_empty());
    assert_eq!(core.snapshot().viewer, None);
    let mut core = listed(r"E:\", vec![]);
    assert!(act(&mut core, Action::View).is_empty());
    assert_eq!(core.snapshot().viewer, None);
}

#[test]
fn the_viewer_over_the_quick_view_uses_one_request() {
    let mut core = one();
    on(&mut core, 2);
    let q = job(&act(&mut core, Action::QuickView));
    core.on_preview(q.token, text(), vec![]);
    // opened then closed on the same entry: nothing is read again
    assert!(act(&mut core, Action::View).preview.is_none());
    let s = core.snapshot();
    let (under, over) = (s.preview.unwrap(), s.viewer.unwrap().preview);
    assert_eq!((under.token, &under.content), (q.token, &text()));
    assert_eq!(under, over);
    // Ctrl Q closes the viewer alone
    assert!(act(&mut core, Action::QuickView).preview.is_none());
    let s = core.snapshot();
    assert_eq!((s.viewer, s.preview), (None, Some(under)));
    // a reading under way goes on, and its content comes to both
    let n = job(&act(&mut core, Action::Down));
    assert!(act(&mut core, Action::View).preview.is_none());
    core.on_preview(n.token, text(), vec![]);
    assert_eq!(viewer(&core).preview.token, n.token);
    assert!(core.viewer_close().preview.is_none());
    assert_eq!(quick(&core).token, n.token);
}

#[test]
fn neighbours_skip_folders_and_follow_sort_and_filter() {
    let mut core = listed(
        r"D:\x",
        vec![
            dir("docs"),
            file("a1.txt", 5),
            file("b.txt", 9),
            file("a2.txt", 7),
        ],
    );
    on(&mut core, 2);
    act(&mut core, Action::View);
    assert_eq!(
        &*job(&act(&mut core, Action::ViewerNext)).entry.name,
        "a2.txt"
    );
    assert_eq!(&*job(&core.viewer_step(1)).entry.name, "b.txt");
    assert!(!viewer(&core).can_next);
    assert!(core.viewer_step(1).is_empty(), "the last file");
    assert_eq!(
        &*job(&core.viewer_step(-9)).entry.name,
        "a1.txt",
        "as far as it goes"
    );
    assert!(!viewer(&core).can_previous);
    assert!(
        act(&mut core, Action::ViewerPrevious).is_empty(),
        "docs is skipped"
    );
    act(&mut core, Action::ViewerClose);
    // biggest first
    let fx = act(&mut core, Action::SortSize);
    run_sorts(&mut core, &fx);
    act(&mut core, Action::View);
    assert_eq!(viewer(&core).position.as_deref(), Some("3 / 3"));
    assert_eq!(&*job(&core.viewer_step(-1)).entry.name, "a2.txt");
    core.viewer_close();
    // only the names shown
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "a");
    run_sorts(&mut core, &fx);
    act(&mut core, Action::View);
    assert_eq!(viewer(&core).preview.name, "a2.txt");
    assert!(!viewer(&core).can_previous, "b.txt is filtered out");
    assert_eq!(&*job(&core.viewer_step(1)).entry.name, "a1.txt");
}

#[test]
fn neighbours_skip_folders_between_files() {
    // whatever the order, only files count
    let mut core = listed(r"D:\x", vec![dir("d"), file("a", 1), file("b", 1)]);
    let order: Arc<[u32]> = vec![1, 0, 2].into();
    let tab = &mut core.panes[0].tabs[0];
    let (id, generation, entries) = (tab.id, tab.awaiting, tab.list.entries.clone());
    core.on_progress(id, generation, entries, order, true);
    assert_eq!(names(&core), ["..", "a", "d", "b"]);
    on(&mut core, 1);
    act(&mut core, Action::View);
    assert_eq!(&*job(&core.viewer_step(1)).entry.name, "b");
    assert_eq!(viewer(&core).position.as_deref(), Some("2 / 2"));
    assert_eq!(&*job(&core.viewer_step(-1)).entry.name, "a");
}

#[test]
fn position_counts_files_only() {
    let mut core = one();
    on(&mut core, 3);
    act(&mut core, Action::View);
    let v = viewer(&core);
    assert_eq!(v.position.as_deref(), Some("2 / 3"));
    assert!(v.can_previous && v.can_next);
}

#[test]
fn cursor_stays_after_close() {
    let mut core = one();
    on(&mut core, 2);
    for close in [Action::ViewerClose, Action::View, Action::QuickView] {
        act(&mut core, Action::View);
        let row = tab_view(&core).cursor;
        core.viewer_step(if row == 2 { 1 } else { -1 });
        let under = under_cursor(&core);
        assert_eq!(act(&mut core, close).preview, Some(None), "{close:?}");
        let s = core.snapshot();
        assert!(s.viewer.is_none() && s.preview.is_none(), "{close:?}");
        assert_eq!(under_cursor(&core), under);
        assert_ne!(tab_view(&core).cursor, row);
    }
}

#[test]
fn no_pane_action_while_open() {
    let mut core = two();
    on(&mut core, 2);
    act(&mut core, Action::View);
    let before = core.snapshot();
    let saved = core.settings();
    let own = [
        Action::QuickView,
        Action::Edit,
        Action::Quit,
        Action::ViewerClose,
        Action::ViewerNext,
        Action::ViewerOpen,
        Action::ViewerPrevious,
        Action::View,
        Action::SearchEverywhere,
    ];
    let mut tried = 0;
    for b in crate::keymap::default_keymap(crate::keymap::KeyScheme::Hold) {
        if own.contains(&b.action) {
            continue;
        }
        tried += 1;
        assert!(act(&mut core, b.action).is_empty(), "{:?}", b.action);
        assert_eq!(core.snapshot(), before, "{:?}", b.action);
    }
    assert!(tried > 90, "{tried}");
    assert_eq!(core.settings(), saved);
    // Alt F4 still quits, the window's close too
    assert!(act(&mut core, Action::Quit).quit);
}

#[test]
fn enter_opens_the_file_or_enters_the_folder() {
    let mut core = one();
    assert!(core.viewer_open_file().is_empty(), "closed");
    on(&mut core, 2);
    act(&mut core, Action::View);
    let fx = act(&mut core, Action::ViewerOpen);
    assert_eq!(fx.open[0].path, PathBuf::from(r"D:\x\a.txt"));
    assert!(fx.preview.is_none());
    assert!(core.snapshot().viewer.is_some(), "it stays");
    core.viewer_close();
    on(&mut core, 1);
    act(&mut core, Action::View);
    let fx = core.viewer_open_file();
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\x\docs"));
    assert_eq!(fx.preview, Some(None));
    assert!(core.snapshot().viewer.is_none());
}

#[test]
fn the_viewer_s_file_renamed_changed_or_deleted() {
    let mut core = one();
    on(&mut core, 2);
    act(&mut core, Action::View);
    // renamed by another program: still that file, at its new place
    let fx = change(
        &mut core,
        vec![("a.txt", None), ("z.txt", Some(file("z.txt", 1)))],
        &[("a.txt", "z.txt")],
    );
    assert_eq!(&*job(&fx).entry.name, "z.txt");
    assert_eq!(viewer(&core).position.as_deref(), Some("3 / 3"));
    let fx = change(&mut core, vec![("z.txt", Some(file("z.txt", 8)))], &[]);
    assert_eq!(job(&fx).entry.size, 8);
    // deleted, the last one: the one before
    let fx = change(&mut core, vec![("z.txt", None)], &[]);
    assert_eq!(&*job(&fx).entry.name, "c.txt");
    // nothing left but `..`: the viewer closes
    let gone = ["docs", "b.txt", "c.txt"].map(|n| (n, None));
    let fx = change(&mut core, gone.into(), &[]);
    assert_eq!(fx.preview, Some(None));
    assert_eq!(core.snapshot().viewer, None);
}

#[test]
fn a_list_read_again_keeps_the_viewer_on_its_file() {
    // below `..`, and below a drive's root row
    for folder in [r"D:\x", r"D:\"] {
        let all = vec![dir("docs"), file("a.txt", 1), file("b.txt", 2)];
        let mut core = listed(folder, all);
        on(&mut core, 3);
        act(&mut core, Action::View);
        let w = core.watches().remove(0);
        let fx = core.on_changes(w.tab, w.epoch, Changes::Rescan);
        assert!(fx.preview.is_none());
        let mut feed = Feed::of(&fx);
        feed.batch(&mut core, vec![file("a.txt", 1)], false);
        // the cursor's row is another entry's meanwhile
        assert!(core.viewer_step(1).is_empty(), "from where?");
        assert!(act(&mut core, Action::ViewerOpen).is_empty(), "{folder}");
        assert!(act(&mut core, Action::Edit).is_empty(), "{folder}");
        assert_eq!(viewer(&core).position, None, "its row is not in yet");
        assert_eq!(viewer(&core).preview.name, "b.txt");
        feed.batch(&mut core, vec![dir("docs"), file("b.txt", 2)], true);
        assert!(core.on_listed(w.tab).preview.is_none());
        let v = viewer(&core);
        assert_eq!(
            (v.preview.name.as_str(), v.position.as_deref()),
            ("b.txt", Some("2 / 2"))
        );
        let fx = act(&mut core, Action::ViewerOpen);
        assert_eq!(fx.open[0].name, "b.txt");
    }
}

#[test]
fn f4_in_the_list_waits_for_the_cursor_s_entry() {
    let mut core = listed(r"D:\", vec![file("a.txt", 1), file("b.txt", 2)]);
    on(&mut core, 2);
    let mut feed = Feed::of(&act(&mut core, Action::Refresh));
    feed.batch(&mut core, vec![file("a.txt", 1)], false);
    assert!(act(&mut core, Action::Edit).is_empty(), "not a.txt");
    feed.batch(&mut core, vec![file("b.txt", 2)], true);
    let fx = act(&mut core, Action::Edit);
    assert_eq!(fx.edit[0].path, PathBuf::from(r"D:\b.txt"));
}

#[test]
fn the_viewer_closes_when_its_folder_goes() {
    for quick_too in [false, true] {
        let mut core = one();
        on(&mut core, 2);
        if quick_too {
            act(&mut core, Action::QuickView);
        }
        act(&mut core, Action::View);
        let w = core.watches().remove(0);
        let fx = core.on_changes(w.tab, w.epoch, Changes::Rescan);
        let fx = Feed::of(&fx).fail(&mut core, ListError::NotFound);
        assert_eq!(core.snapshot().viewer, None, "the tab climbs");
        assert_eq!(core.snapshot().preview.is_some(), quick_too);
        let mut feed = Feed::of(&fx);
        assert_eq!(feed.job.dir, PathBuf::from(r"D:\"));
        feed.batch(&mut core, vec![file("autre.txt", 1)], true);
        core.on_listed(w.tab);
        assert_eq!(core.snapshot().viewer, None);
    }
}

#[test]
fn the_viewer_opens_on_a_folder_just_entered() {
    // the quick view still shows the folder left, the cursor's entry already in
    let mut core = listed(r"D:\x\y", vec![file("a.txt", 1)]);
    on(&mut core, 1);
    act(&mut core, Action::QuickView);
    let mut feed = Feed::of(&act(&mut core, Action::Parent));
    feed.batch(&mut core, vec![dir("y")], false);
    assert_eq!(&*job(&act(&mut core, Action::View)).entry.name, "y");
    assert!(core.snapshot().viewer.is_some());
}

/// Operation of `fx` over, having done `done`.
fn over(core: &mut Core, fx: &Effects, done: Done) -> Effects {
    let done = vec![done];
    core.on_op_done(
        fx.ops[0].id,
        Outcome {
            done,
            ..Outcome::default()
        },
    )
}

#[test]
fn an_operation_over_leaves_the_viewer_on_its_file() {
    let ask = |core: &mut Core| {
        act(core, Action::NewFile);
        core.dialog_submit("notes.txt", OnConflict::Ask, false, core.dialog_shown())
    };
    let arrives =
        |core: &mut Core| change(core, vec![("notes.txt", Some(file("notes.txt", 0)))], &[]);
    // over while the viewer is open: the list has the file already, or not yet
    for listed_first in [true, false] {
        let mut core = one();
        let fx = ask(&mut core);
        on(&mut core, 2);
        act(&mut core, Action::View);
        if listed_first {
            arrives(&mut core);
        }
        assert!(created(&mut core, &fx, "notes.txt").preview.is_none());
        if !listed_first {
            assert!(arrives(&mut core).preview.is_none());
        }
        assert_eq!(under_cursor(&core), "a.txt");
        assert_eq!(viewer(&core).position.as_deref(), Some("1 / 4"));
    }
    // over before the viewer opens, its file listed after
    let mut core = one();
    let fx = ask(&mut core);
    created(&mut core, &fx, "notes.txt");
    on(&mut core, 2);
    act(&mut core, Action::View);
    assert!(arrives(&mut core).preview.is_none());
    assert_eq!(under_cursor(&core), "a.txt");
}

#[test]
fn the_viewer_s_file_renamed_by_hold_is_followed() {
    let mut core = one();
    on(&mut core, 2);
    act(&mut core, Action::RenameInPlace);
    let tab = tab_view(&core).id;
    let fx = core.rename_commit(tab, "z.txt", false);
    act(&mut core, Action::View);
    let renamed = Done::Renamed {
        from: PathBuf::from(r"D:\x\a.txt"),
        to: PathBuf::from(r"D:\x\z.txt"),
    };
    over(&mut core, &fx, renamed);
    // told as a file gone and another come
    let changed = vec![("a.txt", None), ("z.txt", Some(file("z.txt", 1)))];
    let fx = change(&mut core, changed, &[]);
    assert_eq!(&*job(&fx).entry.name, "z.txt");
    assert!(core.snapshot().viewer.is_some());
}

// ---- the editor --------------------------------------------------------------------------

#[test]
fn f4_asks_to_edit_files_only() {
    let mut core = one();
    assert!(act(&mut core, Action::Edit).is_empty(), "..");
    on(&mut core, 1);
    assert!(act(&mut core, Action::Edit).is_empty(), "a folder");
    on(&mut core, 2);
    let tab = tab_view(&core).id;
    let edit = |tab, path: &str, editor: Option<&str>| EditJob {
        tab,
        path: path.into(),
        editor: editor.map(str::to_string),
    };
    let fx = act(&mut core, Action::Edit);
    assert_eq!(fx.edit, [edit(tab, r"D:\x\a.txt", None)]);
    assert!(!fx.is_empty());
    // the settings' editor, kept when they are saved
    let settings = Settings {
        editor: Some(r"C:\Outils\ed.exe".into()),
        ..core.settings()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\x"), Env::plain());
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![file("a.txt", 1), file("b.txt", 1)], true);
    assert_eq!(core.settings().editor.as_deref(), Some(r"C:\Outils\ed.exe"));
    on(&mut core, 1);
    // in the viewer, its file
    act(&mut core, Action::View);
    core.viewer_step(1);
    let tab = tab_view(&core).id;
    let fx = act(&mut core, Action::Edit);
    assert_eq!(
        fx.edit,
        [edit(tab, r"D:\x\b.txt", Some(r"C:\Outils\ed.exe"))]
    );
    assert!(core.snapshot().viewer.is_some());
}

/// Makes `key`'s item named `name`, as the engine reports it done.
fn made(core: &mut Core, key: Action, name: &str) -> Effects {
    act(core, key);
    let fx = core.dialog_submit(name, OnConflict::Ask, false, core.dialog_shown());
    assert!(fx.edit.is_empty(), "not before it exists");
    created(core, &fx, name)
}

fn created(core: &mut Core, fx: &Effects, name: &str) -> Effects {
    let done = Done::Created {
        path: crate::path::join(&PathBuf::from(r"D:\x"), name),
    };
    core.on_op_done(
        fx.ops[0].id,
        Outcome {
            done: vec![done],
            ..Outcome::default()
        },
    )
}

#[test]
fn new_file_opens_in_the_editor() {
    let mut core = one();
    let tab = tab_view(&core).id;
    let fx = made(&mut core, Action::NewFile, "notes.txt");
    assert_eq!(fx.edit.len(), 1);
    assert_eq!(fx.edit[0].path, PathBuf::from(r"D:\x\notes.txt"));
    assert_eq!((fx.edit[0].tab, &fx.edit[0].editor), (tab, &None));
    assert!(made(&mut core, Action::NewFolder, "neuf").edit.is_empty());
    // refused by Windows: nothing to edit
    act(&mut core, Action::NewFile);
    let fx = core.dialog_submit("n.txt", OnConflict::Ask, false, core.dialog_shown());
    let failed = Outcome {
        fatal: Some("Accès refusé.".into()),
        ..Outcome::default()
    };
    assert!(core.on_op_done(fx.ops[0].id, failed).edit.is_empty());
}

#[test]
fn a_new_file_made_again_does_not_open_the_editor() {
    let mut core = one();
    made(&mut core, Action::NewFile, "notes.txt");
    let undo = act(&mut core, Action::Undo);
    let binned = Done::Binned {
        from: PathBuf::from(r"D:\x\notes.txt"),
        bin: PathBuf::from(r"D:\$Recycle.Bin\1"),
    };
    core.on_op_done(
        undo.ops[0].id,
        Outcome {
            done: vec![binned],
            ..Outcome::default()
        },
    );
    let redo = act(&mut core, Action::Redo);
    assert!(matches!(redo.ops[0].work, Work::NewFile { .. }));
    assert!(created(&mut core, &redo, "notes.txt").edit.is_empty());
}

#[test]
fn the_file_made_takes_the_cursor_and_the_preview() {
    let mut core = one();
    act(&mut core, Action::QuickView);
    made(&mut core, Action::NewFile, "notes.txt");
    let new = Entry::new("notes.txt", EntryKind::File, 0, 0, 0);
    let fx = change(&mut core, vec![("notes.txt", Some(new))], &[]);
    assert_eq!(&*job(&fx).entry.name, "notes.txt");
}

#[test]
fn copies_go_on_under_the_viewer_and_quitting_asks() {
    let mut core = one();
    on(&mut core, 2);
    let id = running_copy(&mut core, r"E:\", 1);
    act(&mut core, Action::View);
    assert!(
        !act(&mut core, Action::Quit).quit,
        "« Des copies sont en cours »"
    );
    assert!(core.snapshot().dialog.is_some());
    core.dialog_cancel(core.dialog_shown());
    assert!(core.on_op_done(id, Outcome::default()).preview.is_none());
    assert!(core.snapshot().viewer.is_some());
}
