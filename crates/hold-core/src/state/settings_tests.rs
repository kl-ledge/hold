//! The Settings window's part of the state (lot 6): a setting changed and undone, the
//! settings file read again while Hold runs, and what the snapshot says of the file.

use serde_json::json;

use super::tests::{file, hidden, listed};
use super::*;
use crate::keymap::Action;
use crate::settings::{Letters, Settings};

#[test]
fn apply_changes_the_setting_and_the_saved_settings() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1), hidden("h.txt")]);
    core.apply_setting(SettingChange::Letters(Letters::QuickJump));
    core.apply_setting(SettingChange::FunctionBar(false));
    core.apply_setting(SettingChange::Editor(Some(r"C:\vim.exe".into())));
    let fx = core.apply_setting(SettingChange::ShowHidden(true));
    let s = core.settings();
    assert_eq!(s.letters, Letters::QuickJump);
    assert!(!s.function_bar);
    assert_eq!(s.editor.as_deref(), Some(r"C:\vim.exe"));
    assert!(s.show_hidden);
    // (the hidden file shows: the listing is sorted again, as with Ctrl H)
    assert!(!fx.sort.is_empty() || !fx.resort.is_empty() || !fx.list.is_empty());
    let view = core.snapshot().settings;
    assert_eq!(view.values.letters, Letters::QuickJump);
    let last = view.last.unwrap();
    assert_eq!(last.change, SettingChange::ShowHidden(true));
    assert!(last.undoable);
}

#[test]
fn an_empty_editor_is_windows_own() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::Editor(Some("  ".into())));
    assert_eq!(core.settings().editor, None);
    let last = core.snapshot().settings.last.unwrap();
    assert_eq!(
        last.change,
        SettingChange::Editor(None),
        "the bottom line says it as kept"
    );
}

#[test]
fn undo_reverts_only_the_last_change() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    core.apply_setting(SettingChange::FunctionBar(false));
    core.apply_setting(SettingChange::Letters(Letters::QuickJump));
    // Ctrl H in the files window, after the change
    core.act(Action::ToggleHidden, 10, 1);
    core.undo_setting();
    let s = core.settings();
    assert_eq!(s.letters, Letters::QuickFilter, "the last change undone");
    assert!(!s.function_bar, "the change before stays");
    assert!(s.show_hidden, "Ctrl H is not undone");
    assert!(!core.snapshot().settings.last.unwrap().undoable);
}

#[test]
fn undo_twice_does_nothing() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::FunctionBar(false));
    core.undo_setting();
    core.apply_setting(SettingChange::Letters(Letters::QuickJump));
    core.undo_setting();
    core.undo_setting();
    let s = core.settings();
    assert!(s.function_bar);
    assert_eq!(s.letters, Letters::QuickFilter);
}

#[test]
fn a_file_read_again_applies_but_keeps_the_tabs() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    core.act(Action::TabNew, 10, 1);
    let tabs = core.settings().session;
    let before = core.settings();
    let mut read = Settings {
        letters: Letters::QuickJump,
        keymap: json!([{ "action": "tabNew", "keys": ["Ctrl+N"] }, { "action": "nope", "keys": [] }]),
        editor: Some(r"C:\ed.exe".into()),
        function_bar: false,
        ..Settings::default()
    };
    read.session.split = true;
    core.apply_setting(SettingChange::FunctionBar(true));
    core.reload_settings(
        Some(before),
        read,
        vec!["functionBar: not a boolean".into()],
    );
    let s = core.settings();
    assert_eq!(s.letters, Letters::QuickJump);
    assert_eq!(s.editor.as_deref(), Some(r"C:\ed.exe"));
    assert!(!s.function_bar, "the file changed it too: the file's value");
    assert_eq!(s.session, tabs, "the tabs of the window open prevail");
    assert!(
        core.keymap
            .iter()
            .any(|b| b.action == Action::TabNew && b.keys == "Ctrl+N"),
        "the new key acts at once"
    );
    let view = core.snapshot().settings;
    assert!(matches!(view.file, SettingsFile::Reloaded { .. }));
    assert!(
        !view.last.unwrap().undoable,
        "the file replaced the last change: nothing left to undo"
    );
    assert!(view.notes.iter().any(|n| n.topic == NoteTopic::Keymap));
    assert!(view.notes.iter().any(|n| n.topic == NoteTopic::General));
}

/// Plan, point 3: the file prevails for the keys it changed, and only for them.
#[test]
fn a_reload_keeps_window_changes_on_keys_the_file_did_not_change() {
    let mut core = listed(r"D:\x", vec![]);
    let before = core.settings();
    // the window's change, not yet written
    core.apply_setting(SettingChange::FunctionBar(false));
    // the hand edit, of another key
    let read = Settings {
        letters: Letters::QuickJump,
        ..before.clone()
    };
    core.reload_settings(Some(before), read, Vec::new());
    let s = core.settings();
    assert_eq!(s.letters, Letters::QuickJump, "the file's change");
    assert!(!s.function_bar, "the window's change stays");
    let last = core.snapshot().settings.last.unwrap();
    assert!(
        last.undoable,
        "the file did not touch it: Annuler still undoes it"
    );
    core.undo_setting();
    assert!(core.settings().function_bar);
}

/// Changes made while the file did not read stay when it is repaired, but for the keys the
/// repair changed.
#[test]
fn changes_made_while_broken_survive_the_repair() {
    let mut core = listed(r"D:\x", vec![]);
    let good = core.settings();
    core.settings_file_changed(SettingsFile::Broken {
        reason: "expected value".into(),
    });
    core.apply_setting(SettingChange::FunctionBar(false));
    core.apply_setting(SettingChange::Letters(Letters::QuickJump));
    // the repair writes `letters` as it was before, and an editor
    let repaired = Settings {
        letters: Letters::QuickFilter,
        editor: Some("ed.exe".into()),
        ..good.clone()
    };
    core.reload_settings(Some(good), repaired, Vec::new());
    let s = core.settings();
    assert!(!s.function_bar, "kept");
    assert_eq!(
        s.letters,
        Letters::QuickJump,
        "the repair did not change it: kept"
    );
    assert_eq!(s.editor.as_deref(), Some("ed.exe"), "the repair's");
}

/// `agents` turned off by hand is told to the service, kept, and shown; read again as it was, it
/// tells nothing.
#[test]
fn agents_turned_off_in_the_file_are_told() {
    let mut core = listed(r"D:\x", vec![]);
    let on = core.settings();
    assert!(on.agents && core.snapshot().settings.values.agents);
    let off = Settings {
        agents: false,
        ..on.clone()
    };
    assert!(
        core.reload_settings(Some(on.clone()), off.clone(), Vec::new())
            .agents
    );
    assert!(!core.settings().agents && !core.snapshot().settings.values.agents);
    let same = core.reload_settings(Some(off.clone()), off.clone(), Vec::new());
    assert!(!same.agents);
    assert!(
        core.reload_settings(Some(off), on, Vec::new()).agents,
        "back on"
    );
    assert!(core.settings().agents);
}

/// Held, `agents` stays as it is for the file and for the window; any file read lets go.
#[test]
fn agents_held_at_launch_wait_for_a_file() {
    for said in [true, false] {
        let mut core = listed(r"D:\x", vec![]);
        assert!(core.agents_may_connect());
        core.hold_agents();
        assert!(!core.agents_may_connect());
        assert!(core.settings().agents, "nothing else is written");
        core.apply_setting(SettingChange::FunctionBar(false));
        assert!(!core.agents_may_connect());

        let written = core.settings();
        let read = Settings {
            agents: said,
            ..written.clone()
        };
        let fx = core.reload_settings(Some(written), read, Vec::new());
        assert!(fx.agents, "told, though the setting may be the same");
        assert_eq!(core.agents_may_connect(), said);
        assert_eq!(core.settings().agents, said);
    }
}

/// Paramètres › Général's switch: written, told at once, and Annuler puts it back.
#[test]
fn the_switch_of_the_agents_applies_at_once() {
    let mut core = listed(r"D:\x", vec![]);
    let shown = |core: &Core| core.snapshot().settings.values.agents;
    assert!(shown(&core));
    let fx = core.apply_setting(SettingChange::Agents(false));
    assert!(fx.agents, "the pipe follows");
    assert!(!core.agents_may_connect() && !shown(&core));
    assert!(!core.settings().agents, "written");
    let last = core.snapshot().settings.last.expect("said");
    assert_eq!(last.change, SettingChange::Agents(false));
    assert!(core.undo_setting().agents);
    assert!(core.agents_may_connect() && core.settings().agents);
}

/// « Rétablir cette rubrique » gives agents no access that the person took away.
#[test]
fn a_reset_leaves_the_agents_as_they_are() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::Agents(false));
    assert_eq!(core.snapshot().settings.not_default.general, 0);
    let fx = core.apply_setting(SettingChange::Reset(SettingsSection::General));
    assert!(!fx.agents && !core.agents_may_connect() && !core.settings().agents);
}

/// Held for want of a file read at launch, the switch is off, as what it says; turned on, agents
/// come back without the file.
#[test]
fn turning_the_agents_on_lifts_what_held_them() {
    let mut core = listed(r"D:\x", vec![]);
    core.hold_agents();
    assert!(!core.snapshot().settings.values.agents);
    assert!(core.settings().agents);
    // turned off meanwhile, they stay off, and that is written
    assert!(core.apply_setting(SettingChange::Agents(false)).agents);
    assert!(!core.agents_may_connect() && !core.settings().agents);
    assert!(core.apply_setting(SettingChange::Agents(true)).agents);
    assert!(core.agents_may_connect() && core.settings().agents);
    assert!(core.snapshot().settings.values.agents);
}

/// Annuler after turning them on puts back what held them, for this run: nothing is written off.
#[test]
fn undoing_the_switch_holds_the_agents_again() {
    let mut core = listed(r"D:\x", vec![]);
    core.hold_agents();
    core.apply_setting(SettingChange::Agents(true));
    assert!(core.undo_setting().agents);
    assert!(!core.agents_may_connect());
    assert!(core.settings().agents, "not written");
    let last = core.snapshot().settings.last.expect("said");
    assert_eq!(last.change, SettingChange::Agents(false));
    let read = core.settings();
    core.reload_settings(Some(read.clone()), read, Vec::new());
    assert!(core.agents_may_connect(), "a file is read at last");
}

/// While settings.json is broken nothing is written: turned off, they are for this run, whatever the
/// file says once mended.
#[test]
fn agents_are_turned_off_for_this_run_while_the_file_is_broken() {
    let mut core = listed(r"D:\x", vec![]);
    let broken = SettingsFile::Broken {
        reason: "ligne 3".into(),
    };
    core.settings_file_changed(broken);
    assert!(core.apply_setting(SettingChange::Agents(false)).agents);
    assert!(!core.agents_may_connect());
    assert!(core.settings().agents, "not for good");
    let read = core.settings();
    core.settings_file_changed(SettingsFile::Ok);
    core.reload_settings(Some(read.clone()), read, Vec::new());
    assert!(!core.agents_may_connect(), "still off");
    let for_run = |core: &Core| core.snapshot().settings.agents_for_run;
    assert!(for_run(&core), "they come back at the next launch: said");
    assert!(core.undo_setting().agents && core.agents_may_connect());
    assert!(!for_run(&core));
    core.apply_setting(SettingChange::Agents(false));
    assert!(!core.settings().agents, "written again");
    core.apply_setting(SettingChange::Agents(true));
    assert!(core.agents_may_connect());
}

/// Turned on while settings.json is broken, they are for this run: the file mended still says no.
#[test]
fn agents_are_turned_on_for_this_run_while_the_file_is_broken() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::Agents(false));
    core.settings_file_changed(SettingsFile::Broken {
        reason: "ligne 3".into(),
    });
    assert!(core.apply_setting(SettingChange::Agents(true)).agents);
    assert!(core.agents_may_connect());
    assert!(!core.settings().agents, "not for good");
    let read = core.settings();
    core.settings_file_changed(SettingsFile::Ok);
    core.reload_settings(Some(read.clone()), read.clone(), Vec::new());
    assert!(core.agents_may_connect() && !core.settings().agents);
    assert!(core.snapshot().settings.agents_for_run);
    // the switch, the file mended, writes again
    core.apply_setting(SettingChange::Agents(false));
    assert!(!core.agents_may_connect() && !core.snapshot().settings.agents_for_run);
    core.apply_setting(SettingChange::Agents(true));
    assert!(core.settings().agents && !core.snapshot().settings.agents_for_run);
}

/// The same when nothing of the file was read at launch; and `false` written by hand since then
/// turns them off at once.
#[test]
fn a_file_read_at_last_leaves_the_choice_of_the_run() {
    let mut core = listed(r"D:\x", vec![]);
    core.settings_file_changed(SettingsFile::Broken {
        reason: "ligne 3".into(),
    });
    core.hold_agents();
    core.apply_setting(SettingChange::Agents(true));
    core.settings_file_changed(SettingsFile::Ok);
    let with = |core: &Core, agents| Settings {
        agents,
        ..core.settings()
    };
    let off = with(&core, false);
    core.reload_settings(None, off.clone(), Vec::new());
    assert!(core.agents_may_connect() && !core.settings().agents);
    assert!(core.snapshot().settings.agents_for_run);
    let on = with(&core, true);
    core.reload_settings(Some(off.clone()), on.clone(), Vec::new());
    assert!(core.reload_settings(Some(on), off, Vec::new()).agents);
    assert!(!core.agents_may_connect() && !core.snapshot().settings.agents_for_run);
}

/// A file that appears (none before) is read whole.
#[test]
fn a_file_with_nothing_before_is_read_whole() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::FunctionBar(false));
    core.reload_settings(None, Settings::default(), Vec::new());
    assert!(core.settings().function_bar);
}

#[test]
fn a_reload_keeps_the_lists_to_their_length() {
    let mut core = listed(r"D:\x", vec![]);
    let before = core.settings();
    let read = Settings {
        command_history: (0..80).map(|i| format!("cmd {i}")).collect(),
        advanced_names: (0..30).map(|i| format!("n{i}")).collect(),
        ..before.clone()
    };
    core.reload_settings(Some(before), read, Vec::new());
    let s = core.settings();
    assert_eq!(s.command_history.len(), crate::settings::COMMAND_HISTORY);
    assert_eq!(s.advanced_names.len(), crate::settings::ADVANCED_NAMES);
}

#[test]
fn notes_reach_the_snapshot() {
    let settings = Settings {
        keymap: json!([{ "action": "noSuchAction", "keys": ["F1"] }]),
        favorites: json!([{ "name": 3 }]),
        ..Settings::default()
    };
    let core = Core::new(settings, std::path::PathBuf::from(r"D:\x"), Env::plain());
    let notes = core.snapshot().settings.notes;
    assert_eq!(
        notes.iter().map(|n| n.topic).collect::<Vec<_>>(),
        [NoteTopic::Keymap, NoteTopic::Favorites],
        "{notes:?}"
    );
}

#[test]
fn set_aside_file_is_said() {
    let mut core = listed(r"D:\x", vec![]);
    core.set_settings_file(
        SettingsFile::SetAside {
            backup: r"C:\Users\moi\AppData\Roaming\Hold\settings.json.bad-1".into(),
        },
        Vec::new(),
    );
    assert!(matches!(
        core.snapshot().settings.file,
        SettingsFile::SetAside { .. }
    ));
}

#[test]
fn a_change_is_written_key_and_value() {
    assert_eq!(
        serde_json::to_value(SettingChange::Letters(Letters::QuickJump)).unwrap(),
        json!({ "key": "letters", "value": "quickJump" })
    );
    assert_eq!(
        serde_json::from_value::<SettingChange>(json!({ "key": "editor", "value": null })).unwrap(),
        SettingChange::Editor(None)
    );
}

fn failure(kind: SaveFailKind, code: Option<i32>) -> SaveFailure {
    SaveFailure {
        kind,
        code,
        message: "There is not enough space on the disk. (os error 112)".into(),
        path: r"C:\Users\moi\AppData\Roaming\Hold\settings.json".into(),
    }
}

/// « Les réglages ne peuvent pas être enregistrés » (spec 2026-12-24): the state says it as
/// the file's thread tells it, and forgets it at the first save that works; it stands beside
/// the file's own state (a file set aside, read again), whose banners it goes above.
#[test]
fn a_lasting_failed_save_is_said_until_a_save_works() {
    let mut core = listed(r"D:\x", vec![]);
    assert_eq!(core.snapshot().settings.not_saved, None);
    core.set_settings_file(
        SettingsFile::SetAside {
            backup: r"C:\h\settings.json.bad".into(),
        },
        Vec::new(),
    );
    let full = failure(SaveFailKind::DiskFull, Some(112));
    core.settings_save_failed(full.clone());
    let view = core.snapshot().settings;
    assert_eq!(view.not_saved, Some(full));
    assert!(
        matches!(view.file, SettingsFile::SetAside { .. }),
        "kept beside it"
    );
    // a newer failure replaces it
    let held = failure(SaveFailKind::InUse, Some(32));
    core.settings_save_failed(held.clone());
    assert_eq!(core.snapshot().settings.not_saved, Some(held));
    core.settings_saved();
    let view = core.snapshot().settings;
    assert_eq!(view.not_saved, None);
    assert!(matches!(view.file, SettingsFile::SetAside { .. }));
}

/// The broken file's red banner keeps the place: Hold writes nothing then, and the two
/// banners never show together.
#[test]
fn a_broken_file_takes_the_place_of_a_failed_save() {
    let mut core = listed(r"D:\x", vec![]);
    core.settings_save_failed(failure(SaveFailKind::AccessDenied, Some(5)));
    core.settings_file_changed(SettingsFile::Broken { reason: "x".into() });
    assert_eq!(core.snapshot().settings.not_saved, None);
    core.settings_save_failed(failure(SaveFailKind::AccessDenied, Some(5)));
    assert_eq!(core.snapshot().settings.not_saved, None, "not while broken");
}

/// The reason's sort, as the spec's table has it: Windows' code first, then the error's kind.
#[test]
fn a_failed_save_is_sorted_as_the_spec_writes_its_reason() {
    use std::io::ErrorKind as K;
    let of = SaveFailKind::of;
    assert_eq!(of(K::Other, Some(112)), SaveFailKind::DiskFull);
    assert_eq!(of(K::Other, Some(39)), SaveFailKind::DiskFull);
    assert_eq!(of(K::StorageFull, None), SaveFailKind::DiskFull);
    assert_eq!(of(K::Other, Some(19)), SaveFailKind::ReadOnlyMedia);
    assert_eq!(of(K::ReadOnlyFilesystem, None), SaveFailKind::ReadOnlyMedia);
    assert_eq!(of(K::PermissionDenied, Some(5)), SaveFailKind::AccessDenied);
    assert_eq!(of(K::PermissionDenied, None), SaveFailKind::AccessDenied);
    assert_eq!(of(K::Other, Some(32)), SaveFailKind::InUse);
    assert_eq!(of(K::Other, Some(33)), SaveFailKind::InUse);
    assert_eq!(of(K::NotFound, Some(3)), SaveFailKind::FolderMissing);
    assert_eq!(of(K::NotFound, None), SaveFailKind::FolderMissing);
    assert_eq!(of(K::Other, Some(1392)), SaveFailKind::Other);
    assert_eq!(of(K::Other, None), SaveFailKind::Other);
    // (a code Windows gives wins over a kind that says less)
    assert_eq!(of(K::PermissionDenied, Some(32)), SaveFailKind::InUse);
}

/// What the view gets: `{ kind, code, message, path }`, `notSaved` null when all is saved.
#[test]
fn a_failed_save_is_written_for_the_view() {
    let v = serde_json::to_value(failure(SaveFailKind::DiskFull, Some(112))).unwrap();
    assert_eq!(
        v,
        json!({
            "kind": "diskFull",
            "code": 112,
            "message": "There is not enough space on the disk. (os error 112)",
            "path": r"C:\Users\moi\AppData\Roaming\Hold\settings.json",
        })
    );
    let core = listed(r"D:\x", vec![]);
    let view = serde_json::to_value(core.snapshot().settings).unwrap();
    assert_eq!(view["notSaved"], serde_json::Value::Null);
}
