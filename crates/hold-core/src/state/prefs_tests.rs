//! What the settings of lot 6's PR 4 change in Hold: where F8 sends and whether it asks,
//! Entrée on an archive, Alt F5's defaults, the archives' passwords, the viewer's encoding, the
//! drives and folders of the index, and the favourites edited from Paramètres.

use std::path::PathBuf;

use serde_json::json;

use super::archive_tests::{disk, on, submit};
use super::ops_tests::{looked, sample};
use super::tests::tab_view;
use super::*;
use crate::favorites::{FavoriteDoneKind, FavoriteEdit};
use crate::keymap::Action;
use crate::ops::view::DialogKind;
use crate::ops::{Done, OnConflict, Outcome, PackFormat, Work};
use crate::search::DriveIndex;
use crate::settings::{DeleteTo, EnterOpens, PackLevel, RememberPasswords, ViewerEncoding};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn set(core: &mut Core, change: SettingChange) -> Effects {
    core.apply_setting(change)
}

#[test]
fn f8_follows_delete_default() {
    let mut core = sample();
    act(&mut core, Action::Last);
    set(&mut core, SettingChange::DeleteDefault(DeleteTo::Permanent));
    let fx = act(&mut core, Action::Delete);
    assert!(fx.bin_checks.is_empty(), "for good: the bin is not asked");
    let d = core.dialog_view().unwrap();
    assert!(d.danger);
    let fx = core.dialog_submit("", OnConflict::Ask, false, d.shown);
    assert!(matches!(&fx.ops[0].work, Work::Delete { .. }));
}

#[test]
fn delete_without_confirm_goes_to_the_bin() {
    let mut core = sample();
    act(&mut core, Action::Last);
    set(&mut core, SettingChange::ConfirmRecycle(false));
    let fx = act(&mut core, Action::Delete);
    assert!(
        core.dialog_view().is_none(),
        "no window while the bin is asked"
    );
    let check = fx.bin_checks[0].check;
    let fx = core.on_bin_check(check, Vec::new());
    assert!(
        matches!(&fx.ops[..], [op] if matches!(op.work, Work::Recycle { .. })),
        "{:?}",
        fx.ops
    );
    assert!(core.dialog_view().is_none());
    // the bin refuses an item: the window shows, saying so
    act(&mut core, Action::MarkAll);
    let check = act(&mut core, Action::Delete).bin_checks[0].check;
    let fx = core.on_bin_check(check, vec![PathBuf::from(r"D:\x\docs")]);
    assert!(fx.ops.is_empty());
    let d = core.dialog_view().expect("the window");
    assert_eq!(d.kind, DialogKind::Recycle);
    assert_eq!(d.names, ["docs"]);
    // Maj Suppr still asks
    core.dialog_cancel(d.shown);
    act(&mut core, Action::DeletePermanent);
    assert!(core.dialog_view().is_some());
}

#[test]
fn enter_on_an_archive_opens_it_with_its_program() {
    let mut core = disk();
    on(&mut core, "a.zip");
    set(&mut core, SettingChange::EnterOpens(EnterOpens::Program));
    let fx = act(&mut core, Action::Open);
    assert_eq!(fx.open.len(), 1, "{fx:?}");
    assert!(fx.list.is_empty());
    set(&mut core, SettingChange::EnterOpens(EnterOpens::Folder));
    let fx = act(&mut core, Action::Open);
    assert!(fx.open.is_empty());
}

#[test]
fn compress_takes_the_settings_then_deletes() {
    let mut core = disk();
    on(&mut core, "z.txt");
    set(&mut core, SettingChange::ArchiveFormat(PackFormat::SevenZ));
    set(&mut core, SettingChange::ArchiveLevel(PackLevel::Strong));
    set(&mut core, SettingChange::DeleteAfter(true));
    act(&mut core, Action::Compress);
    let d = core.dialog_view().unwrap();
    assert_eq!(d.format, Some(PackFormat::SevenZ));
    assert_eq!(d.field.unwrap().value, r"E:\arch\z.7z");
    let fx = submit(&mut core, r"E:\arch\z.7z");
    let fx = looked(&mut core, fx);
    let job = fx.ops[0].clone();
    let Work::Compress {
        level,
        delete_after,
        ref sources,
        ..
    } = job.work
    else {
        panic!("{:?}", job.work);
    };
    assert_eq!((level, delete_after), (PackLevel::Strong, true));
    let made = Done::Created {
        path: r"E:\arch\z.7z".into(),
    };
    let fx = core.on_op_done(
        job.id,
        Outcome {
            done: vec![made.clone()],
            ..Outcome::default()
        },
    );
    let recycled: Vec<&Work> = fx.ops.iter().map(|o| &o.work).collect();
    assert!(
        matches!(recycled[..], [Work::Recycle { sources: s }] if s == sources),
        "{recycled:?}"
    );
}

#[test]
fn an_archive_made_inside_what_it_packs_keeps_its_sources() {
    let mut core = disk();
    on(&mut core, "docs");
    set(&mut core, SettingChange::DeleteAfter(true));
    act(&mut core, Action::Compress);
    let fx = submit(&mut core, r"E:\arch\docs\docs.zip");
    let fx = looked(&mut core, fx);
    let Work::Compress { delete_after, .. } = fx.ops[0].work else {
        panic!("{:?}", fx.ops[0].work);
    };
    assert!(
        !delete_after,
        "the bin would take the archive with its folder"
    );
}

#[test]
fn a_window_waiting_for_the_bin_holds_back_no_other() {
    let mut core = sample();
    act(&mut core, Action::Last);
    set(&mut core, SettingChange::ConfirmRecycle(false));
    let check = act(&mut core, Action::Delete).bin_checks[0].check;
    assert_eq!(core.dialog_shown(), 0, "nothing shown");
    core.dialog_cancel(0);
    let fx = core.on_bin_check(check, Vec::new());
    assert!(matches!(&fx.ops[..], [op] if matches!(op.work, Work::Recycle { .. })));
}

#[test]
fn compress_with_a_failure_deletes_nothing() {
    let mut core = disk();
    on(&mut core, "z.txt");
    set(&mut core, SettingChange::DeleteAfter(true));
    act(&mut core, Action::Compress);
    let fx = submit(&mut core, r"E:\arch\z.zip");
    let fx = looked(&mut core, fx);
    let id = fx.ops[0].id;
    let fx = core.on_op_done(
        id,
        Outcome {
            fatal: Some("disque plein".into()),
            ..Outcome::default()
        },
    );
    assert!(fx.ops.is_empty(), "{:?}", fx.ops);
}

#[test]
fn passwords_are_forgotten_once_no_archive_is_in_use() {
    let mut core = disk();
    assert!(!core.forgets_passwords(), "kept for the session by default");
    set(
        &mut core,
        SettingChange::RememberPasswords(RememberPasswords::Never),
    );
    assert!(core.forgets_passwords());
    // a tab inside an archive uses it
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    super::archive_tests::answer(&mut core, &fx, "", vec![super::tests::file("in.txt", 1)]);
    assert!(core.in_archives());
    assert!(!core.forgets_passwords());
}

#[test]
fn the_viewer_reads_again_in_the_encoding_chosen() {
    let mut core = disk();
    on(&mut core, "z.txt");
    let fx = act(&mut core, Action::QuickView);
    let job = fx.preview.flatten().expect("a preview asked");
    assert_eq!(job.encoding, None, "« Automatique »");
    let fx = set(
        &mut core,
        SettingChange::ViewerEncoding(ViewerEncoding::Windows1252),
    );
    let job = fx.preview.flatten().expect("asked again");
    assert_eq!(job.encoding, Some(crate::preview::Encoding::Windows1252));
}

fn facts(letter: char, by_default: bool) -> DriveIndex {
    DriveIndex {
        letter,
        fs: "NTFS".into(),
        by_default,
        removable: !by_default,
        media: None,
        names: None,
    }
}

#[test]
fn a_drive_checked_or_unchecked_is_added_or_skipped() {
    let mut core = sample();
    core.on_index_drives(vec![facts('C', true), facts('E', false)]);
    let fx = set(
        &mut core,
        SettingChange::IndexDrive(DriveChoice {
            letter: 'c',
            on: false,
        }),
    );
    let roots = fx.index_roots.expect("the index told");
    assert_eq!((roots.added, roots.skipped), (vec![], vec!['C']));
    let fx = set(
        &mut core,
        SettingChange::IndexDrive(DriveChoice {
            letter: 'E',
            on: true,
        }),
    );
    let roots = fx.index_roots.unwrap();
    assert_eq!((roots.added, roots.skipped), (vec!['E'], vec!['C']));
    // one step for Annuler; the line says the box, and the view is still sent
    let fx = core.undo_setting();
    let roots = fx.index_roots.unwrap();
    assert_eq!((roots.added, roots.skipped), (vec![], vec!['C']));
    let last = core.settings_view().last.unwrap();
    assert!(matches!(
        last.change,
        SettingChange::IndexDrive(DriveChoice {
            letter: 'E',
            on: true
        })
    ));
    serde_json::to_value(core.settings_view()).expect("the view serializes");
    // checked again: the default needs nothing written
    set(
        &mut core,
        SettingChange::IndexDrive(DriveChoice {
            letter: 'C',
            on: true,
        }),
    );
    let s = core.settings();
    assert!(s.prefs.index_skipped.is_empty() && s.index_drives.is_empty());
    // « Indexer E: » takes it out of those skipped
    set(&mut core, SettingChange::IndexSkipped(vec!['E']));
    let roots = core.index_add_drive('E').index_roots.unwrap();
    assert_eq!((roots.added, roots.skipped), (vec!['E'], vec![]));
}

#[test]
fn excluded_folders_go_to_the_index_trimmed_and_once() {
    let mut core = sample();
    let fx = set(
        &mut core,
        SettingChange::IndexExcluded(vec![
            " node_modules ".into(),
            "NODE_MODULES".into(),
            String::new(),
            r"D:\Projets\archives-2019".into(),
        ]),
    );
    assert_eq!(
        fx.index_excluded,
        Some(vec![
            "node_modules".to_string(),
            r"D:\Projets\archives-2019".to_string()
        ])
    );
    let fx = set(&mut core, SettingChange::Reset(SettingsSection::Search));
    assert_eq!(
        fx.index_excluded.map(|e| e.len()),
        Some(crate::settings::DEFAULT_EXCLUDED.len())
    );
}

#[test]
fn a_file_edited_by_hand_reaches_the_engine() {
    let mut core = sample();
    let mut read = core.settings();
    read.prefs.index_skipped = vec!['D'];
    read.prefs.index_excluded = vec!["build".into()];
    let fx = core.reload_settings(Some(core.settings()), read, Vec::new());
    assert_eq!(fx.index_excluded, Some(vec!["build".to_string()]));
    assert_eq!(fx.index_roots.unwrap().skipped, vec!['D']);
}

/// The Settings window open on `favorites`.
fn favorites(written: serde_json::Value) -> Core {
    let mut core = sample();
    let mut s = core.settings();
    s.favorites = written;
    core.reload_settings(Some(core.settings()), s, Vec::new());
    core.settings_window_open(true);
    core
}

#[test]
fn favourites_are_edited_saved_and_undone_whole() {
    let written = json!([
        "texte",
        {"name": "Projets", "items": [{"name": "hold", "path": "D:\\Projets\\hold"}]},
        {"name": "Documents", "path": "C:\\Users\\moi\\Documents"}
    ]);
    let mut core = favorites(written.clone());
    let fx = core.favorite_edit(FavoriteEdit::Move {
        at: vec![2],
        to: vec![1],
        index: 1,
    });
    assert!(fx.favorite_check.is_some(), "its folders looked at again");
    let saved = core.settings().favorites;
    assert_eq!(saved[0], "texte", "what Hold cannot read stays");
    assert_eq!(saved[1]["items"][1]["name"], "Documents");
    let view = core.settings_view();
    let last = view.last.unwrap();
    let SettingChange::Favorite(done) = &last.change else {
        panic!("{:?}", last.change);
    };
    assert_eq!(
        (done.kind, done.into.as_deref()),
        (FavoriteDoneKind::Moved, Some("Projets"))
    );
    assert!(last.undoable);
    assert_eq!(view.favorites[0].items.as_ref().unwrap()[1].at, [1, 1]);
    // Annuler: the whole list as it was; the line still says what was undone
    core.undo_setting();
    assert_eq!(core.settings().favorites, written);
    let last = core.settings_view().last.unwrap();
    assert!(last.undone && !last.undoable);
    assert!(matches!(last.change, SettingChange::Favorite(_)));
    // as the view writes it
    let json = serde_json::to_value(&last.change).unwrap();
    assert_eq!(json["key"], "favorite");
    assert_eq!(json["value"]["kind"], "moved");
}

#[test]
fn a_favourite_added_from_the_files_window_is_not_undone_by_settings() {
    let mut core = favorites(json!([{"name": "a", "path": "D:\\a"}]));
    core.favorite_edit(FavoriteEdit::Rename {
        at: vec![0],
        name: "b".into(),
    });
    let tab = tab_view(&core).id;
    let fx = core.favorite_add(tab);
    assert!(fx.favorite_check.is_some());
    assert!(!core.settings_view().last.unwrap().undoable);
    core.undo_setting();
    let saved = core.settings().favorites;
    assert_eq!(saved.as_array().unwrap().len(), 2, "{saved}");
    assert_eq!(saved[0]["name"], "b");
}

#[test]
fn a_folder_already_a_favourite_is_not_added_and_not_undoable() {
    let mut core = favorites(json!([{"name": "hold", "path": "D:\\Projets\\hold"}]));
    core.favorite_edit(FavoriteEdit::Rename {
        at: vec![0],
        name: "Hold".into(),
    });
    core.favorite_edit(FavoriteEdit::Add {
        path: r"d:\projets\HOLD".into(),
        after: None,
    });
    let last = core.settings_view().last.unwrap();
    let SettingChange::Favorite(done) = &last.change else {
        panic!();
    };
    assert_eq!(
        (done.kind, done.name.as_str()),
        (FavoriteDoneKind::Already, "Hold")
    );
    assert!(!last.undoable);
    core.undo_setting();
    assert_eq!(
        core.settings().favorites[0]["name"],
        "Hold",
        "nothing undone"
    );
    // a view never sends what a change did
    assert!(
        serde_json::from_value::<SettingChange>(json!({"key": "favorite", "value": {}})).is_err()
    );
}

#[test]
fn missing_favourites_are_marked_by_the_last_check_only() {
    let mut core = sample();
    let mut s = core.settings();
    s.favorites = json!([{"name": "x", "path": "D:\\x"}, {"name": "y", "path": "Z:\\y"}]);
    core.reload_settings(Some(core.settings()), s, Vec::new());
    assert!(
        core.settings_view().favorites.is_empty(),
        "the window is closed"
    );
    let job = core.settings_window_open(true).favorite_check.unwrap();
    assert_eq!(job.paths.len(), 2);
    assert_eq!(
        job.paths[1].1.as_deref(),
        Some(std::path::Path::new(r"Z:\y"))
    );
    let newer = core.favorite_edit(FavoriteEdit::Rename {
        at: vec![0],
        name: "X".into(),
    });
    core.on_favorite_check(job.check, vec![r"Z:\y".into()]);
    assert!(
        core.settings_view().favorites.iter().all(|r| !r.missing),
        "a late answer"
    );
    core.on_favorite_check(newer.favorite_check.unwrap().check, vec![r"Z:\y".into()]);
    let rows = core.settings_view().favorites;
    assert_eq!((rows[0].missing, rows[1].missing), (false, true));
}

#[test]
fn the_drives_of_the_settings_window() {
    let mut core = disk();
    core.settings_window_open(true);
    core.on_index_drives(vec![DriveIndex {
        letter: 'E',
        fs: "NTFS".into(),
        by_default: true,
        removable: false,
        media: Some(crate::search::Media::Ssd),
        names: Some(1200),
    }]);
    core.on_index_state(vec![(
        PathBuf::from(r"E:\"),
        crate::search::RootState::Ready,
    )]);
    let drives = core.settings_view().drives;
    assert_eq!(drives.len(), 1);
    let e = &drives[0];
    assert_eq!(
        (e.letter, e.fs.as_str(), e.indexed, e.names, e.by_default),
        ('E', "NTFS", true, Some(1200), true)
    );
    assert_eq!(
        (e.media, e.building),
        (Some(crate::search::Media::Ssd), None)
    );
    core.on_index_state(vec![(
        PathBuf::from(r"E:\"),
        crate::search::RootState::Building { percent: Some(62) },
    )]);
    assert_eq!(core.settings_view().drives[0].building, Some(62));
    core.settings_window_open(false);
    assert!(core.settings_view().drives.is_empty());
    let _ = tab_view(&core);
}

#[test]
fn the_copies_settings_go_to_the_engine_and_reset() {
    let mut core = sample();
    let fx = set(&mut core, SettingChange::SpeedLimit(Some(20)));
    assert_eq!(fx.copies.unwrap().speed_limit, Some(20));
    // out of 1 to 10 000: nothing changes
    for wrong in [0, 10_001] {
        set(&mut core, SettingChange::SpeedLimit(Some(wrong)));
        assert_eq!(core.prefs().copies.speed_limit, Some(20));
    }
    let fx = set(&mut core, SettingChange::Verify(true));
    assert!(fx.copies.unwrap().verify);
    assert_eq!(core.settings_view().not_default.copies, 2);
    let fx = core.undo_setting();
    assert!(!fx.copies.unwrap().verify);
    let fx = set(&mut core, SettingChange::Reset(SettingsSection::Copies));
    assert_eq!(fx.copies.unwrap(), crate::settings::Copies::default());
    // edited by hand: read again and sent
    let mut s = core.settings();
    s.prefs.copies.speed_limit = Some(5);
    let fx = core.reload_settings(Some(core.settings()), s, Vec::new());
    assert_eq!(fx.copies.unwrap().speed_limit, Some(5));
}

fn columns(ids: &[crate::settings::ColumnId]) -> Vec<crate::settings::Column> {
    ids.iter()
        .map(|&id| crate::settings::Column { id, width: None })
        .collect()
}

#[test]
fn the_columns_are_kept_with_the_name_and_once_each() {
    use crate::settings::ColumnId::{Attributes, Ext, Modified, Name, Size};
    let mut core = sample();
    set(
        &mut core,
        SettingChange::Columns(columns(&[Size, Attributes, Size])),
    );
    assert_eq!(
        core.prefs().display.columns,
        columns(&[Name, Size, Attributes])
    );
    assert_eq!(core.settings_view().not_default.display, 1);
    // a width pulled in the pane: kept within bounds, not undoable, nothing said
    let last = core.settings_view().last.clone();
    core.column_width(Size, 5);
    core.column_width(Ext, 80);
    let shown = &core.prefs().display.columns;
    assert_eq!(shown[1].width, Some(24));
    assert!(
        shown.iter().all(|c| c.id != Ext),
        "a column not shown stays so"
    );
    assert_eq!(core.settings_view().last, last);
    // reset: Hold's four
    set(
        &mut core,
        SettingChange::Reset(crate::state::SettingsSection::Display),
    );
    assert_eq!(
        core.prefs().display.columns,
        columns(&[Name, Ext, Size, Modified])
    );
}

#[test]
fn the_rows_follow_the_columns() {
    use crate::entry::{Entry, EntryKind, attrs};
    use crate::settings::ColumnId::{Attributes, Name, Size};
    let mut core = super::tests::listed(
        r"D:\x",
        vec![Entry::new(
            "rapport.pdf",
            EntryKind::File,
            1,
            0,
            attrs::READONLY | attrs::ARCHIVE,
        )],
    );
    let rows = |core: &Core| {
        let v = tab_view(core);
        core.rows(v.id, v.generation, 0, 10).unwrap().rows
    };
    let r = &rows(&core)[1];
    assert_eq!(
        (r.0.as_str(), r.1.as_str(), &r.7),
        ("rapport", "pdf", &None)
    );
    let before = tab_view(&core).generation;
    set(
        &mut core,
        SettingChange::Columns(columns(&[Name, Size, Attributes])),
    );
    // (the rows changed: a new generation, so that the view drops the rows it kept)
    assert!(tab_view(&core).generation > before);
    let all = rows(&core);
    assert_eq!(all[0].7.as_deref(), Some(""), "..: no attribute");
    let r = &all[1];
    assert_eq!(
        (r.0.as_str(), r.1.as_str(), r.7.as_deref()),
        ("rapport.pdf", "", Some("LA"))
    );
    assert_eq!(crate::rows::attributes(0x27), "LCSA");
}

#[test]
fn a_width_alone_leaves_the_rows_as_they_were() {
    use crate::settings::ColumnId::{Ext, Modified, Name, Size};
    let mut core = super::tests::listed(r"D:\x", vec![super::tests::file("a.txt", 1)]);
    let before = tab_view(&core).generation;
    core.column_width(Size, 120);
    assert_eq!(tab_view(&core).generation, before, "a width changes no row");
    // the same columns, set again or with other widths: no row changes either
    let mut same = columns(&[Name, Ext, Size, Modified]);
    same[0].width = Some(300);
    set(&mut core, SettingChange::Columns(same));
    assert_eq!(tab_view(&core).generation, before);
    // the order changes the rows; so does a file edited by hand that changes the columns
    set(
        &mut core,
        SettingChange::Columns(columns(&[Name, Size, Ext, Modified])),
    );
    let moved = tab_view(&core).generation;
    assert!(moved > before);
    let mut s = core.settings();
    s.prefs.display.columns = columns(&[Name, Size]);
    core.reload_settings(Some(core.settings()), s, Vec::new());
    assert!(tab_view(&core).generation > moved);
}
