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
    let mut read = Settings {
        letters: Letters::QuickJump,
        keymap: json!([{ "action": "tabNew", "keys": ["Ctrl+N"] }, { "action": "nope", "keys": [] }]),
        editor: Some(r"C:\ed.exe".into()),
        ..Settings::default()
    };
    read.session.split = true;
    core.apply_setting(SettingChange::FunctionBar(false));
    core.reload_settings(read, vec!["functionBar: not a boolean".into()]);
    let s = core.settings();
    assert_eq!(s.letters, Letters::QuickJump);
    assert_eq!(s.editor.as_deref(), Some(r"C:\ed.exe"));
    assert!(s.function_bar, "the file's value");
    assert_eq!(s.session, tabs, "the tabs of the window open prevail");
    assert!(
        core.keymap
            .iter()
            .any(|b| b.action == Action::TabNew && b.keys == "Ctrl+N"),
        "the new key acts at once"
    );
    let view = core.snapshot().settings;
    assert!(matches!(view.file, SettingsFile::Reloaded { .. }));
    assert!(!view.last.unwrap().undoable, "nothing left to undo");
    assert!(view.notes.iter().any(|n| n.topic == NoteTopic::Keymap));
    assert!(view.notes.iter().any(|n| n.topic == NoteTopic::General));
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
