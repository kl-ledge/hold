//! The sidebar's sources (its PR 3): Windows' folders, the recent folders, the row lit.

use std::path::{Path, PathBuf};

use super::archive_tests::{act, inside};
use super::tests::{Feed, at};
use super::*;
use crate::archive::Place;
use crate::drive::{Drive, DriveKind, KnownFolder};
use crate::keymap::Action;
use crate::settings::{FolderId, SectionId};

/// The tab of the active pane.
fn tab(core: &Core) -> TabId {
    super::tests::tab_view(core).id
}

/// Tab `tab` goes to `to`, and its listing says it is a folder of the disk. Returns whether
/// the state changed when told so.
fn reach(core: &mut Core, tab: TabId, to: &str) -> bool {
    let fx = core.navigate(tab, to);
    let generation = Feed::of(&fx).job.generation;
    core.on_place(tab, generation, Place::Disk)
}

fn recents(core: &Core) -> Vec<String> {
    core.settings().recent_folders
}

/// A state on `D:\x`, told it is a folder of the disk.
fn on_x() -> Core {
    let (mut core, feed) = at(r"D:\x");
    let t = tab(&core);
    core.on_place(t, feed.job.generation, Place::Disk);
    core
}

fn drive(letter: char) -> Drive {
    Drive {
        root: PathBuf::from(format!(r"{letter}:\")),
        letter,
        label: String::new(),
        kind: DriveKind::Fixed,
        total: 0,
        free: 0,
        no_media: false,
        share: None,
    }
}

fn known(id: FolderId, path: &str) -> KnownFolder {
    KnownFolder {
        id,
        path: PathBuf::from(path),
    }
}

fn lit(core: &Core) -> Option<String> {
    core.snapshot().sidebar.lit
}

fn set(core: &mut Core, change: SettingChange) {
    core.apply_setting(change);
}

fn shown(id: SectionId, on: bool) -> SettingChange {
    SettingChange::SidebarSectionShown(SectionSwitch { id, on })
}

fn folded(id: SectionId, on: bool) -> SettingChange {
    SettingChange::SidebarSectionFolded(SectionSwitch { id, on })
}

/// The folders the tabs open at launch are no recent folders: nobody opened them, and a Hold
/// launched and closed leaves `settings.json` as it was.
#[test]
fn the_folders_opened_at_launch_are_not_recent_folders() {
    let mut core = on_x();
    assert!(recents(&core).is_empty(), "{:?}", recents(&core));
    let fx = act(&mut core, Action::Refresh);
    let generation = Feed::of(&fx).job.generation;
    assert!(!core.on_place(tab(&core), generation, Place::Disk));
    assert!(recents(&core).is_empty());
}

/// Each folder of the disk a tab arrives in goes first, once: the same folder written
/// otherwise moves up, it is not added twice.
#[test]
fn a_folder_reached_goes_first_in_the_recent_folders() {
    let mut core = on_x();
    assert!(recents(&core).is_empty());
    let t = tab(&core);
    assert!(reach(&mut core, t, r"E:\y"));
    assert!(reach(&mut core, t, r"d:\X"));
    let r = recents(&core);
    assert_eq!(r.len(), 2, "{r:?}");
    assert!(
        crate::path::same(Path::new(&r[0]), Path::new(r"D:\x")),
        "{r:?}"
    );
    assert_eq!(r[1], r"E:\y");
}

/// 15 at most, whatever the setting shows: the oldest goes.
#[test]
fn the_recent_folders_keep_15() {
    let mut core = on_x();
    let t = tab(&core);
    for i in 0..16 {
        reach(&mut core, t, &format!(r"E:\f{i}"));
    }
    let r = recents(&core);
    assert_eq!(r.len(), 15);
    assert_eq!(r[0], r"E:\f15");
    assert_eq!(r[14], r"E:\f1");
}

/// The inside of an archive is no recent folder.
#[test]
fn the_inside_of_an_archive_is_not_a_recent_folder() {
    let mut core = on_x();
    let t = tab(&core);
    reach(&mut core, t, r"E:\y");
    let fx = core.navigate(t, r"D:\x\a.zip");
    let generation = Feed::of(&fx).job.generation;
    core.on_place(t, generation, inside(r"D:\x\a.zip", ""));
    assert_eq!(recents(&core), [r"E:\y"]);
}

/// A folder read again (F5, a change seen on the disk) does not move up: only arriving does.
#[test]
fn a_folder_read_again_does_not_move_up() {
    let mut core = on_x();
    let first = tab(&core);
    reach(&mut core, first, r"E:\z");
    act(&mut core, Action::TabNew);
    let second = tab(&core);
    reach(&mut core, second, r"E:\y");
    act(&mut core, Action::TabPrev);
    assert_eq!(tab(&core), first);
    assert_ne!(first, second);
    let fx = act(&mut core, Action::Refresh);
    let generation = Feed::of(&fx).job.generation;
    assert!(!core.on_place(first, generation, Place::Disk));
    assert_eq!(recents(&core), [r"E:\y", r"E:\z"]);
}

/// The bar shows as many recents as its setting, by their last part (`D:` for a root).
#[test]
fn the_bar_shows_as_many_recents_as_set() {
    let mut core = on_x();
    let t = tab(&core);
    for to in [r"E:\", r"E:\a", r"E:\b", r"E:\c", r"E:\d", r"E:\e"] {
        reach(&mut core, t, to);
    }
    let rows = core.snapshot().sidebar.recents;
    assert_eq!(rows.len(), 5);
    assert_eq!(
        (rows[0].name.as_str(), rows[0].path.as_str()),
        ("e", r"E:\e")
    );
    set(&mut core, SettingChange::SidebarRecents(10));
    let rows = core.snapshot().sidebar.recents;
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[5].path, r"E:\");
    assert_eq!(rows[5].name, "E:");
}

/// Windows' folders found and checked, in the spec's order, by their French name: one Windows
/// did not give has no row.
#[test]
fn windows_folders_found_and_checked_have_a_row() {
    let mut core = on_x();
    assert!(core.snapshot().sidebar.folders.is_empty(), "not read yet");
    assert!(core.set_known_folders(vec![
        known(FolderId::Music, r"C:\u\Music"),
        known(FolderId::Documents, r"C:\u\OneDrive\Documents"),
        known(FolderId::Desktop, r"C:\u\Desktop"),
    ]));
    assert!(!core.set_known_folders(vec![
        known(FolderId::Music, r"C:\u\Music"),
        known(FolderId::Documents, r"C:\u\OneDrive\Documents"),
        known(FolderId::Desktop, r"C:\u\Desktop"),
    ]));
    let rows = core.snapshot().sidebar.folders;
    let got: Vec<_> = rows
        .iter()
        .map(|r| (r.id, r.name.as_str(), r.path.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            (FolderId::Desktop, "Bureau", r"C:\u\Desktop"),
            (FolderId::Documents, "Documents", r"C:\u\OneDrive\Documents"),
        ],
        "Téléchargements not given, Musique not checked"
    );
    set(
        &mut core,
        SettingChange::SidebarFolder(FolderSwitch {
            id: FolderId::Music,
            on: true,
        }),
    );
    let names: Vec<_> = (core.snapshot().sidebar.folders.iter())
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(names, ["Bureau", "Documents", "Musique"]);
}

/// One row lit: the first, in the order of the sections shown and unfolded, whose folder is
/// the active pane's; a favourite by its place in `favorites` (`0/1`).
#[test]
fn the_first_row_of_the_active_folder_is_lit() {
    let mut core = on_x();
    // (away and back: D:\x is a recent folder)
    let t = tab(&core);
    reach(&mut core, t, r"E:\y");
    reach(&mut core, t, r"D:\x");
    core.set_drives(vec![drive('C'), drive('D')]);
    core.set_known_folders(vec![known(FolderId::Documents, r"D:\X")]);
    assert_eq!(lit(&core).as_deref(), Some("folder:documents"));
    let mut s = core.settings();
    s.favorites = serde_json::json!([
        { "name": "C", "path": r"C:\" },
        { "name": "Projets", "items": [ { "name": "e", "path": r"E:\" }, { "name": "x", "path": r"D:\x" } ] }
    ]);
    core.reload_settings(Some(core.settings()), s, Vec::new());
    assert_eq!(
        lit(&core).as_deref(),
        Some("favorite:1/1"),
        "a favourite first"
    );
    set(&mut core, folded(SectionId::Favorites, true));
    assert_eq!(
        lit(&core).as_deref(),
        Some("folder:documents"),
        "a folded section skipped"
    );
    set(&mut core, shown(SectionId::Folders, false));
    assert_eq!(lit(&core).as_deref(), Some(r"drive:D:\"), "else its drive");
    set(&mut core, shown(SectionId::Recents, true));
    assert_eq!(
        lit(&core).as_deref(),
        Some("recent:0"),
        "a recent before the drive"
    );
    set(&mut core, shown(SectionId::Recents, false));
    set(&mut core, shown(SectionId::Drives, false));
    assert_eq!(lit(&core), None, "no row of it shown");
}

/// The first row lit is the first in the order the sections were put in, not a fixed one.
#[test]
fn the_row_lit_follows_the_order_of_the_sections() {
    let mut core = on_x();
    let t = tab(&core);
    reach(&mut core, t, r"E:\y");
    reach(&mut core, t, r"D:\x");
    core.set_known_folders(vec![known(FolderId::Documents, r"D:\X")]);
    let mut s = core.settings();
    s.favorites = serde_json::json!([{ "name": "x", "path": r"D:\x" }]);
    core.reload_settings(Some(core.settings()), s, Vec::new());
    set(&mut core, shown(SectionId::Recents, true));
    assert_eq!(lit(&core).as_deref(), Some("favorite:0"));
    let move_to = |id, to| SettingChange::SidebarMove(SectionMove { id, to });
    set(
        &mut core,
        move_to(SectionId::Recents, MoveTo::Before(SectionId::Favorites)),
    );
    assert_eq!(lit(&core).as_deref(), Some("recent:0"), "Récents first");
    set(
        &mut core,
        move_to(SectionId::Folders, MoveTo::Before(SectionId::Recents)),
    );
    assert_eq!(
        lit(&core).as_deref(),
        Some("folder:documents"),
        "then Dossiers first"
    );
}

/// Inside an archive, no recent and no folder: the drive is lit.
#[test]
fn inside_an_archive_the_drive_is_lit() {
    let mut core = on_x();
    core.set_drives(vec![drive('D')]);
    set(&mut core, shown(SectionId::Recents, true));
    let t = tab(&core);
    let fx = core.navigate(t, r"D:\x\a.zip");
    let generation = Feed::of(&fx).job.generation;
    core.on_place(t, generation, inside(r"D:\x\a.zip", ""));
    assert_eq!(lit(&core).as_deref(), Some(r"drive:D:\"));
}
