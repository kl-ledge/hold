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
