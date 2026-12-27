//! The sidebar's settings (its PR 2): changed from Paramètres, undone, reset, and Ctrl Maj B.

use serde_json::json;

use super::ops_tests::sample;
use super::*;
use crate::keymap::Action;
use crate::settings::{DriveSpace, FolderId, SectionId, Sidebar, SidebarSide};

fn set(core: &mut Core, change: SettingChange) -> Effects {
    core.apply_setting(change)
}

/// The known sections but Connexions, which these tests do not move (its own: remote_pane_tests).
fn known(core: &Core) -> Vec<(SectionId, bool, bool)> {
    (core.prefs().sidebar.known_sections().iter())
        .filter(|s| s.id != SectionId::Connections)
        .map(|s| (s.id, s.shown, s.folded))
        .collect()
}

fn order(core: &Core) -> Vec<SectionId> {
    known(core).into_iter().map(|(id, _, _)| id).collect()
}

#[test]
fn each_sidebar_setting_changes_and_undoes() {
    let mut core = sample();
    set(&mut core, SettingChange::SidebarVisible(false));
    assert!(!core.prefs().sidebar.visible);
    core.undo_setting();
    assert!(core.prefs().sidebar.visible);

    set(&mut core, SettingChange::SidebarSide(SidebarSide::Right));
    assert_eq!(core.prefs().sidebar.side, SidebarSide::Right);
    set(
        &mut core,
        SettingChange::SidebarDriveSpace(DriveSpace::None),
    );
    assert_eq!(core.prefs().sidebar.drive_space, DriveSpace::None);
    set(&mut core, SettingChange::SidebarRecents(15));
    assert_eq!(core.prefs().sidebar.recents, 15);
    // not 5, 10 or 15: nothing changes
    set(&mut core, SettingChange::SidebarRecents(7));
    assert_eq!(core.prefs().sidebar.recents, 15);

    set(
        &mut core,
        SettingChange::SidebarSectionShown(SectionSwitch {
            id: SectionId::Recents,
            on: true,
        }),
    );
    assert!(known(&core)[3].1);
    core.undo_setting();
    assert!(!known(&core)[3].1);

    set(
        &mut core,
        SettingChange::SidebarFolder(FolderSwitch {
            id: FolderId::Music,
            on: true,
        }),
    );
    assert!(core.prefs().sidebar.folders.music);
    core.undo_setting();
    assert!(!core.prefs().sidebar.folders.music);
}

/// A section moves past the known one beside it; one Hold does not know stays where it is;
/// at an end, nothing moves. Annuler puts the order back.
#[test]
fn a_section_moves_past_its_known_neighbour() {
    let mut core = sample();
    let mut s = core.settings();
    s = serde_json::from_value({
        let mut v = serde_json::to_value(&s).unwrap();
        v["sidebar"] = json!({ "sections": [
            { "id": "favorites", "shown": true, "folded": false },
            { "id": "nuage", "shown": true },
            { "id": "folders", "shown": true, "folded": false },
            { "id": "drives", "shown": true, "folded": false },
            { "id": "recents", "shown": false, "folded": false } ] });
        v
    })
    .unwrap();
    core.reload_settings(Some(core.settings()), s, Vec::new());
    let up = |id| SettingChange::SidebarMove(SectionMove { id, to: MoveTo::Up });
    set(&mut core, up(SectionId::Folders));
    assert_eq!(
        order(&core),
        [
            SectionId::Folders,
            SectionId::Favorites,
            SectionId::Drives,
            SectionId::Recents
        ]
    );
    let written = serde_json::to_value(&core.prefs().sidebar).unwrap();
    assert_eq!(written["sections"][0]["id"], "folders");
    assert_eq!(written["sections"][1]["id"], "nuage", "kept at its place");
    assert_eq!(written["sections"][2]["id"], "favorites");
    core.undo_setting();
    assert_eq!(order(&core)[0], SectionId::Favorites);
    // at the top already
    set(&mut core, up(SectionId::Favorites));
    assert_eq!(order(&core)[0], SectionId::Favorites);
    set(
        &mut core,
        SettingChange::SidebarMove(SectionMove {
            id: SectionId::Recents,
            to: MoveTo::Down,
        }),
    );
    assert_eq!(order(&core)[3], SectionId::Recents);
}

/// A move undone says the move, not the order put back (which the views never get): the
/// snapshot still goes out.
#[test]
fn a_move_undone_says_the_move() {
    let mut core = sample();
    let down = SettingChange::SidebarMove(SectionMove {
        id: SectionId::Favorites,
        to: MoveTo::Down,
    });
    set(&mut core, down.clone());
    core.undo_setting();
    assert_eq!(order(&core)[0], SectionId::Favorites);
    let last = core.settings_view().last.unwrap();
    assert!(last.undone);
    assert_eq!(last.change, down);
    let sent = serde_json::to_value(core.snapshot()).expect("the snapshot goes out");
    assert_eq!(sent["settings"]["last"]["change"]["key"], "sidebarMove");
}

/// The edge pulled and a title folded are kept, but are no « last change »: the bottom line
/// of Paramètres stays as it was, and Annuler still undoes the change before.
#[test]
fn width_and_fold_are_no_last_change() {
    let mut core = sample();
    set(&mut core, SettingChange::SidebarSide(SidebarSide::Right));
    let seq = core.settings_view().last.unwrap().seq;
    set(&mut core, SettingChange::SidebarWidth(300));
    assert_eq!(core.prefs().sidebar.width, 300);
    set(&mut core, SettingChange::SidebarWidth(20));
    assert_eq!(core.prefs().sidebar.width, 160, "brought into 160 to 360");
    set(
        &mut core,
        SettingChange::SidebarSectionFolded(SectionSwitch {
            id: SectionId::Drives,
            on: true,
        }),
    );
    assert!(known(&core)[2].2);
    let last = core.settings_view().last.unwrap();
    assert_eq!(last.seq, seq);
    assert_eq!(last.change, SettingChange::SidebarSide(SidebarSide::Right));
    core.undo_setting();
    assert_eq!(core.prefs().sidebar.side, SidebarSide::Left);
    assert_eq!(core.prefs().sidebar.width, 160);
    assert!(known(&core)[2].2);
}

#[test]
fn ctrl_shift_b_shows_and_hides_the_sidebar() {
    let mut core = sample();
    core.act(Action::ToggleSidebar, 10, 1);
    assert!(!core.prefs().sidebar.visible);
    core.act(Action::ToggleSidebar, 10, 1);
    assert!(core.prefs().sidebar.visible);
}

/// Ctrl Maj B is no change of Paramètres, as Ctrl H is not: the bottom line stays as it was,
/// and Annuler undoes what was changed there.
#[test]
fn ctrl_shift_b_is_no_last_change() {
    let mut core = sample();
    core.act(Action::ToggleSidebar, 10, 1);
    assert_eq!(core.settings_view().last, None);
    set(&mut core, SettingChange::SidebarSide(SidebarSide::Right));
    core.act(Action::ToggleSidebar, 10, 1);
    let last = core.settings_view().last.unwrap();
    assert_eq!(last.change, SettingChange::SidebarSide(SidebarSide::Right));
    core.undo_setting();
    assert_eq!(core.prefs().sidebar.side, SidebarSide::Left);
    assert!(core.prefs().sidebar.visible, "Ctrl Maj B's own stays");
}

/// Annuler a move puts back the order alone: a title folded since stays folded, a box
/// checked since stays checked.
#[test]
fn a_move_undone_keeps_the_folds_made_since() {
    let mut core = sample();
    set(
        &mut core,
        SettingChange::SidebarMove(SectionMove {
            id: SectionId::Favorites,
            to: MoveTo::Down,
        }),
    );
    set(
        &mut core,
        SettingChange::SidebarSectionFolded(SectionSwitch {
            id: SectionId::Drives,
            on: true,
        }),
    );
    core.undo_setting();
    assert_eq!(
        known(&core),
        [
            (SectionId::Favorites, true, false),
            (SectionId::Folders, true, false),
            (SectionId::Drives, true, true),
            (SectionId::Recents, false, false),
        ]
    );
}

/// « Rétablir cette rubrique »: everything back, width, order, boxes and folds, but not the
/// recent folders, which are data; a section Hold does not know stays.
#[test]
fn reset_puts_back_all_but_the_recent_folders() {
    let mut core = sample();
    let mut s = core.settings();
    s.recent_folders = vec![r"C:\a".into(), r"D:\b".into()];
    let mut v = serde_json::to_value(&s).unwrap();
    v["sidebar"] = json!({ "visible": false, "side": "right", "width": 300,
        "sections": [
            { "id": "nuage", "shown": true },
            { "id": "drives", "shown": false, "folded": true },
            { "id": "favorites", "shown": true, "folded": false },
            { "id": "folders", "shown": true, "folded": false },
            { "id": "recents", "shown": true, "folded": false } ],
        "folders": { "music": true }, "driveSpace": "none", "recents": 10 });
    let s: Settings = serde_json::from_value(v).unwrap();
    core.reload_settings(Some(core.settings()), s, Vec::new());
    assert_eq!(core.settings_view().not_default.sidebar, 7);

    set(&mut core, SettingChange::Reset(SettingsSection::Sidebar));
    let bar = &core.prefs().sidebar;
    assert_eq!(bar.known_sections(), Sidebar::default().known_sections());
    let defaults = Sidebar {
        sections: bar.sections.clone(),
        ..Sidebar::default()
    };
    assert_eq!(*bar, defaults);
    assert_eq!(
        serde_json::to_value(&bar.sections).unwrap()[0],
        json!({ "id": "nuage", "shown": true }),
        "kept"
    );
    assert_eq!(core.settings_view().not_default.sidebar, 0);
    assert_eq!(core.settings().recent_folders, [r"C:\a", r"D:\b"]);

    core.undo_setting();
    assert!(!core.prefs().sidebar.visible);
    assert_eq!(core.prefs().sidebar.width, 300);
    assert_eq!(order(&core)[0], SectionId::Drives);
    assert_eq!(core.settings_view().not_default.sidebar, 7);
}

/// The recent folders read from the file are written back as they were.
#[test]
fn the_recent_folders_are_kept_through_a_save() {
    let mut core = sample();
    let mut s = core.settings();
    s.recent_folders = vec![r"C:\a".into()];
    core.reload_settings(Some(core.settings()), s, Vec::new());
    assert_eq!(core.settings().recent_folders, [r"C:\a"]);
}

fn drag(id: SectionId, to: MoveTo) -> SettingChange {
    SettingChange::SidebarMove(SectionMove { id, to })
}

/// A drag of several places, as the mockup drops it: one change, which one Annuler undoes at
/// once; a section Hold does not know stays where it is.
#[test]
fn a_drag_of_three_places_is_one_change_undone_at_once() {
    let mut core = sample();
    let mut v = serde_json::to_value(core.settings()).unwrap();
    v["sidebar"] = json!({ "sections": [
        { "id": "favorites", "shown": true, "folded": false },
        { "id": "nuage", "shown": true },
        { "id": "folders", "shown": true, "folded": false },
        { "id": "drives", "shown": true, "folded": false },
        { "id": "recents", "shown": false, "folded": false } ] });
    let s: Settings = serde_json::from_value(v).unwrap();
    core.reload_settings(Some(core.settings()), s, Vec::new());
    // (as a view sends it)
    let change: SettingChange = serde_json::from_value(json!({
        "key": "sidebarMove", "value": { "id": "recents", "to": { "before": "favorites" } }
    }))
    .unwrap();
    assert_eq!(
        change,
        drag(SectionId::Recents, MoveTo::Before(SectionId::Favorites))
    );
    set(&mut core, change.clone());
    use SectionId::{Drives, Favorites, Folders, Recents};
    assert_eq!(order(&core), [Recents, Favorites, Folders, Drives]);
    let written = serde_json::to_value(&core.prefs().sidebar).unwrap();
    assert_eq!(written["sections"][1]["id"], "nuage", "kept at its place");
    let last = core.settings_view().last.unwrap();
    assert_eq!(last.change, change);
    assert!(!last.undone);
    core.undo_setting();
    assert_eq!(order(&core), [Favorites, Folders, Drives, Recents]);
    let last = core.settings_view().last.unwrap();
    assert!(last.undone);
    assert_eq!(last.change, change, "a move undone says the move");
    let written = serde_json::to_value(&core.prefs().sidebar).unwrap();
    assert_eq!(written["sections"][1]["id"], "nuage");
    // a second Annuler does nothing
    core.undo_setting();
    assert_eq!(order(&core), [Favorites, Folders, Drives, Recents]);
}

/// Dropped after a section, then undone: the order comes back, and a title folded or a box
/// checked since stays as it is.
#[test]
fn a_drag_undone_keeps_the_folds_and_boxes_made_since() {
    let mut core = sample();
    use SectionId::{Drives, Favorites, Folders, Recents};
    set(&mut core, drag(Favorites, MoveTo::After(Drives)));
    assert_eq!(order(&core), [Folders, Drives, Favorites, Recents]);
    set(
        &mut core,
        SettingChange::SidebarSectionFolded(SectionSwitch {
            id: Folders,
            on: true,
        }),
    );
    core.undo_setting();
    assert_eq!(
        known(&core),
        [
            (Favorites, true, false),
            (Folders, true, true),
            (Drives, true, false),
            (Recents, false, false),
        ]
    );
    // a box checked since the drag stays checked too
    set(&mut core, drag(Recents, MoveTo::Before(Folders)));
    // (checked another way than Paramètres' last change, which Annuler would undo instead)
    core.prefs.sidebar.section_mut(Recents).unwrap().shown = true;
    core.undo_setting();
    assert_eq!(order(&core), [Favorites, Folders, Drives, Recents]);
    assert!(known(&core)[3].1, "the box checked since stays");
}

/// A section dropped on itself, or where it already is, or moved past an end, changes nothing:
/// the bottom line and Annuler stay as they were.
#[test]
fn a_move_that_leaves_the_order_is_no_change() {
    let mut core = sample();
    use SectionId::{Drives, Favorites, Folders, Recents};
    set(&mut core, SettingChange::SidebarSide(SidebarSide::Right));
    let seq = core.settings_view().last.unwrap().seq;
    for (id, to) in [
        (Folders, MoveTo::Before(Folders)),
        (Folders, MoveTo::After(Folders)),
        (Favorites, MoveTo::Before(Folders)),
        (Folders, MoveTo::After(Favorites)),
        (Drives, MoveTo::Before(Recents)),
        (Favorites, MoveTo::Up),
        (SectionId::Connections, MoveTo::Down),
    ] {
        let fx = set(&mut core, drag(id, to));
        let none = format!("{:?}", Effects::default());
        assert_eq!(format!("{fx:?}"), none, "{id:?} {to:?}");
        assert_eq!(order(&core), [Favorites, Folders, Drives, Recents]);
        let last = core.settings_view().last.unwrap();
        assert_eq!(last.seq, seq, "{id:?} {to:?}");
        assert_eq!(last.change, SettingChange::SidebarSide(SidebarSide::Right));
    }
    core.undo_setting();
    assert_eq!(core.prefs().sidebar.side, SidebarSide::Left);
}

/// Connexions offered in a file written before it (review PR 6): it is in the order a move works
/// on, as the sidebar shows it, and the move writes it there; a move that changes nothing still
/// writes nothing.
#[test]
fn a_move_sees_connexions_before_it_is_written() {
    use SectionId::{Connections, Drives, Favorites, Folders, Recents};
    let all = |core: &Core| -> Vec<SectionId> {
        (core.prefs().sidebar.known_sections().iter())
            .map(|s| s.id)
            .collect()
    };
    let fresh = || {
        let mut core = sample();
        (core.prefs.sidebar.sections).retain(|e| e.known().is_none_or(|k| k.id != Connections));
        assert!(!core.env.offered.is_empty());
        core
    };
    let mut core = fresh();
    set(&mut core, drag(Recents, MoveTo::Down));
    assert_eq!(
        all(&core),
        [Favorites, Folders, Drives, Connections, Recents]
    );
    core.undo_setting();
    assert_eq!(
        all(&core),
        [Favorites, Folders, Drives, Recents, Connections]
    );
    let mut core = fresh();
    set(&mut core, drag(Favorites, MoveTo::After(Connections)));
    assert_eq!(
        all(&core),
        [Folders, Drives, Recents, Connections, Favorites]
    );
    let mut core = fresh();
    set(&mut core, drag(Favorites, MoveTo::Before(Connections)));
    assert_eq!(
        all(&core),
        [Folders, Drives, Recents, Favorites, Connections]
    );
    let mut core = fresh();
    set(&mut core, drag(Connections, MoveTo::Up));
    assert_eq!(
        all(&core),
        [Favorites, Folders, Drives, Connections, Recents]
    );
    // (where it is already: nothing written, nothing to undo)
    let mut core = fresh();
    let fx = set(&mut core, drag(Connections, MoveTo::Down));
    assert_eq!(format!("{fx:?}"), format!("{:?}", Effects::default()));
    assert_eq!(all(&core), [Favorites, Folders, Drives, Recents]);
}
