//! Paramètres › Raccourcis clavier in the state (lot 6, PR 9): a key changed acts at once,
//! the scheme, Rétablir, the export and the import, and what the snapshot says.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::tests::{file, listed};
use super::*;
use crate::keymap::{Action, KeyPress, KeyResolve, KeyScheme, KeyTry, match_key};
use crate::settings::Settings;

fn press(key: &str, code: &str, ctrl: bool, shift: bool) -> KeyPress {
    KeyPress {
        key: key.into(),
        code: code.into(),
        ctrl,
        shift,
        ..KeyPress::default()
    }
}

fn last(core: &Core) -> LastChange {
    core.snapshot().settings.last.expect("a change said")
}

#[test]
fn a_changed_key_acts_at_once() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    assert!(matches!(
        core.keymap_try(Action::Favorites, 0, "Ctrl+Shift+D"),
        KeyTry::Free { .. }
    ));
    core.keymap_set(
        Action::Favorites,
        0,
        Some("Ctrl+Shift+D".into()),
        KeyResolve::Take,
    );
    let snap = core.snapshot();
    assert_eq!(
        match_key(&snap.keymap, &press("D", "KeyD", true, true)),
        Some(Action::Favorites),
        "the files window's next frame"
    );
    assert_eq!(
        match_key(&snap.keymap, &press("d", "KeyD", true, false)),
        None
    );
    assert_eq!(
        core.settings().keymap,
        json!([{ "action": "favorites", "keys": ["Ctrl+Shift+D"] }]),
        "saved in the shape keymap always had"
    );
    let l = last(&core);
    assert!(l.undoable);
    assert_eq!(
        l.change,
        SettingChange::Key(KeyDone::Set {
            action: Action::Favorites,
            label: "Dossiers favoris".into(),
            keys: Some("Ctrl Maj D".into()),
            now: vec!["Ctrl Maj D".into()],
        })
    );
    // the function key bar follows
    core.keymap_set(Action::CopyToOther, 0, Some("F9".into()), KeyResolve::Take);
    let bar = core.snapshot().function_keys;
    let f5 = bar
        .iter()
        .find(|k| k.action == Action::CopyToOther)
        .unwrap();
    assert_eq!(f5.key.as_deref(), Some("F9"));
    // Annuler puts the keys back
    core.undo_setting();
    let bar = core.snapshot().function_keys;
    let f5 = bar
        .iter()
        .find(|k| k.action == Action::CopyToOther)
        .unwrap();
    assert_eq!(f5.key.as_deref(), Some("F5"));
    assert!(last(&core).undone);
    // a refused key changes nothing, and says nothing
    let seq = last(&core).seq;
    core.keymap_set(Action::TabNew, 0, Some("Alt+Tab".into()), KeyResolve::Take);
    assert_eq!(last(&core).seq, seq);
}

#[test]
fn take_says_who_lost_the_key() {
    let mut core = listed(r"D:\x", vec![]);
    core.keymap_set(
        Action::Favorites,
        0,
        Some("Alt+ArrowDown".into()),
        KeyResolve::Take,
    );
    assert_eq!(
        last(&core).change,
        SettingChange::Key(KeyDone::Taken {
            action: Action::Favorites,
            label: "Dossiers favoris".into(),
            keys: "Alt ↓".into(),
            from: vec![KeyLoser {
                action: Action::History,
                label: "Historique des dossiers".into(),
                left: vec![],
            }],
        })
    );
    core.undo_setting();
    core.keymap_set(
        Action::Favorites,
        0,
        Some("Alt+ArrowDown".into()),
        KeyResolve::Swap,
    );
    assert!(matches!(
        last(&core).change,
        SettingChange::Key(KeyDone::Swapped {
            other: Action::History,
            ..
        })
    ));
}

#[test]
fn the_snapshot_has_the_keys_while_the_window_is_open() {
    let mut core = listed(r"D:\x", vec![]);
    assert!(
        core.snapshot().settings.keys.is_none(),
        "light for the files window"
    );
    core.settings_window_open(true);
    let keys = core.snapshot().settings.keys.expect("the window is open");
    assert_eq!(keys.rows.len(), 140);
    assert_eq!(keys.scheme, KeyScheme::Hold);
    assert_eq!(keys.changes, 0);
    let counts: Vec<(String, usize, usize)> = keys
        .categories
        .iter()
        .map(|c| (c.label.clone(), c.count, c.not_yet))
        .collect();
    assert_eq!(counts[0], ("Navigation".into(), 20, 0));
    assert_eq!(counts[10], ("Fenêtre et outils".into(), 9, 4));
    let row = |label: &str| keys.rows.iter().find(|r| r.label == label).unwrap().clone();
    let parent = row("Dossier parent");
    assert_eq!(parent.cells.len(), 2);
    assert_eq!(parent.cells[1].shown.as_deref(), Some("Ctrl PgPréc"));
    assert_eq!(parent.cells[1].keys.as_deref(), Some("Ctrl+PageUp"));
    let page = row("Page précédente / suivante");
    assert_eq!(
        (page.cells[1].action, page.cells[1].slot),
        (Action::PageDown, 0),
        "the second key is another action's"
    );
    let tabs = row("Aller à l’onglet 1 à 9");
    assert_eq!(tabs.parametric, Some(crate::keymap::Parametric::TabGo));
    assert_eq!(tabs.cells.len(), 1);
    assert_eq!(tabs.cells[0].shown.as_deref(), Some("Alt 1…9"));
    assert_eq!(
        row("Saut rapide par nom").cells[0].shown.as_deref(),
        Some("Ctrl Alt lettre")
    );
    let help = row("Aide");
    assert!(help.not_yet);
    assert_eq!(help.cells[0].shown.as_deref(), Some("F1"));
    assert_eq!(keys.scheme_diff.len(), 4);
    // a change: the dot, the count, the section's counter
    core.keymap_set(
        Action::Favorites,
        0,
        Some("Alt+ArrowDown".into()),
        KeyResolve::Take,
    );
    let view = core.snapshot().settings;
    let keys = view.keys.unwrap();
    assert_eq!(
        keys.changes, 2,
        "Favoris, and Historique which lost its key"
    );
    assert!(
        keys.rows
            .iter()
            .find(|r| r.label == "Dossiers favoris")
            .unwrap()
            .changed
    );
    assert_eq!(view.not_default.keys, 2);
    core.settings_window_open(false);
    assert!(core.snapshot().settings.keys.is_none());
}

#[test]
fn reset_one_line_or_all_keeps_the_scheme() {
    let mut core = listed(r"D:\x", vec![]);
    core.keymap_scheme(KeyScheme::Explorer, true);
    core.keymap_set(Action::Refresh, 1, Some("F9".into()), KeyResolve::Take);
    core.keymap_set(Action::TabNew, 1, Some("F12".into()), KeyResolve::Take);
    core.keymap_reset(Some(Action::Refresh));
    assert!(matches!(
        last(&core).change,
        SettingChange::Key(KeyDone::Reset {
            action: Action::Refresh,
            ..
        })
    ));
    assert_eq!(
        core.settings().keymap,
        json!([{ "action": "tabNew", "keys": ["Ctrl+T", "F12"] }])
    );
    core.keymap_reset(None);
    assert_eq!(
        last(&core).change,
        SettingChange::Key(KeyDone::ResetAll { changes: 1 })
    );
    assert_eq!(core.settings().keymap, json!([]));
    assert_eq!(
        core.settings().prefs.key_scheme,
        KeyScheme::Explorer,
        "the scheme stays"
    );
    // nothing left to reset: nothing said
    let seq = last(&core).seq;
    core.keymap_reset(None);
    assert_eq!(last(&core).seq, seq);
}

#[test]
fn the_scheme_changes_the_keys_at_once() {
    let mut core = listed(r"D:\x", vec![]);
    core.keymap_set(
        Action::History,
        0,
        Some("Alt+ArrowUp".into()),
        KeyResolve::Take,
    );
    core.keymap_scheme(KeyScheme::Explorer, true);
    assert_eq!(core.settings().prefs.key_scheme, KeyScheme::Explorer);
    assert_eq!(
        last(&core).change,
        SettingChange::Key(KeyDone::Scheme {
            scheme: KeyScheme::Explorer,
            kept: 2,
            displaced: 1,
        })
    );
    let alt_up = KeyPress {
        key: "ArrowUp".into(),
        code: "ArrowUp".into(),
        alt: true,
        ..KeyPress::default()
    };
    let n = KeyPress {
        key: "N".into(),
        code: "KeyN".into(),
        ctrl: true,
        shift: true,
        ..KeyPress::default()
    };
    let table = core.snapshot().keymap;
    assert_eq!(
        match_key(&table, &alt_up),
        Some(Action::History),
        "the change wins"
    );
    assert_eq!(match_key(&table, &n), Some(Action::NewFolder));
    core.undo_setting();
    assert_eq!(core.settings().prefs.key_scheme, KeyScheme::Hold);
    // given up
    core.keymap_scheme(KeyScheme::Explorer, false);
    assert_eq!(core.settings().keymap, json!([]));
    assert_eq!(
        match_key(&core.snapshot().keymap, &alt_up),
        Some(Action::Parent)
    );
}

#[test]
fn export_and_import_go_through_a_worker() {
    let mut core = listed(r"D:\x", vec![]);
    core.keymap_set(
        Action::Favorites,
        0,
        Some("Ctrl+Shift+D".into()),
        KeyResolve::Take,
    );
    let path = PathBuf::from(r"D:\Sauvegardes\hold-raccourcis.json");
    let fx = core.keymap_export(path.clone());
    let [KeymapFileJob::Write { path: to, text }] = fx.keymap_files.as_slice() else {
        panic!("one file to write: {:?}", fx.keymap_files);
    };
    assert_eq!(to, &path);
    let text = text.clone();
    core.on_keymap_written(&path, Ok(()));
    assert_eq!(
        last(&core).change,
        SettingChange::Key(KeyDone::Exported {
            path: path.to_string_lossy().into_owned(),
            scheme: KeyScheme::Hold,
            changes: 1,
        })
    );
    assert!(!last(&core).undoable);
    core.on_keymap_written(
        &path,
        Err(FileFault {
            code: Some(5),
            text: "denied".into(),
        }),
    );
    assert!(matches!(
        last(&core).change,
        SettingChange::Key(KeyDone::ExportFailed { ref reason, .. }) if reason == "erreur 5"
    ));
    // the keys back to the defaults, then the file imported
    core.keymap_reset(None);
    core.settings_window_open(true);
    let fx = core.keymap_preview(path.clone());
    let [
        KeymapFileJob::Read {
            seq, import: false, ..
        },
    ] = fx.keymap_files.as_slice()
    else {
        panic!("one file to read");
    };
    let seq = *seq;
    assert!(matches!(
        core.snapshot().settings.keys.unwrap().preview,
        Some(KeymapPreview::Reading { .. })
    ));
    core.on_keymap_read(seq, &path, false, Ok(text.clone().into_bytes()));
    let Some(KeymapPreview::Ready { changes, new, .. }) =
        core.snapshot().settings.keys.unwrap().preview
    else {
        panic!("the preview");
    };
    assert_eq!((changes.len(), new), (1, 1));
    assert_eq!(
        core.settings().keymap,
        json!([]),
        "the preview changes nothing"
    );
    let fx = core.keymap_import(path.clone());
    let [
        KeymapFileJob::Read {
            seq, import: true, ..
        },
    ] = fx.keymap_files.as_slice()
    else {
        panic!("read again");
    };
    let seq = *seq;
    // (an answer to the read before is late)
    core.on_keymap_read(seq - 1, &path, false, Ok(b"{}".to_vec()));
    core.on_keymap_read(seq, &path, true, Ok(text.into_bytes()));
    assert_eq!(
        core.settings().keymap,
        json!([{ "action": "favorites", "keys": ["Ctrl+Shift+D"] }])
    );
    assert_eq!(
        last(&core).change,
        SettingChange::Key(KeyDone::Imported { changes: 1, new: 1 })
    );
    core.undo_setting();
    assert_eq!(core.settings().keymap, json!([]));
    // a file that cannot be read, or is not a keys file
    let fx = core.keymap_preview(PathBuf::from(r"D:\x\wincmd.ini"));
    let [KeymapFileJob::Read { seq, .. }] = fx.keymap_files.as_slice() else {
        panic!("read");
    };
    core.on_keymap_read(
        *seq,
        Path::new(r"D:\x\wincmd.ini"),
        false,
        Ok(b"[Configuration]".to_vec()),
    );
    assert!(matches!(
        core.snapshot().settings.keys.unwrap().preview,
        Some(KeymapPreview::TotalCommander { .. })
    ));
    let fx = core.keymap_import(PathBuf::from(r"D:\x\y.json"));
    let [KeymapFileJob::Read { seq, .. }] = fx.keymap_files.as_slice() else {
        panic!("read");
    };
    core.on_keymap_read(
        *seq,
        Path::new(r"D:\x\y.json"),
        true,
        Err(FileFault {
            code: Some(2),
            text: "not found".into(),
        }),
    );
    assert!(matches!(
        core.snapshot().settings.keys.unwrap().preview,
        Some(KeymapPreview::Unreadable { ref reason, .. }) if reason == "erreur 2"
    ));
    assert_eq!(core.settings().keymap, json!([]));
}

#[test]
fn a_scheme_written_by_hand_is_read_again() {
    let mut core = listed(r"D:\x", vec![]);
    let before = core.settings();
    let mut read = Settings::default();
    read.prefs.key_scheme = KeyScheme::Explorer;
    core.reload_settings(Some(before), read, Vec::new());
    assert_eq!(core.settings().prefs.key_scheme, KeyScheme::Explorer);
    let n = KeyPress {
        key: "N".into(),
        code: "KeyN".into(),
        ctrl: true,
        shift: true,
        ..KeyPress::default()
    };
    assert_eq!(
        match_key(&core.snapshot().keymap, &n),
        Some(Action::NewFolder)
    );
    // and a file of 0.5.0, without it, is Hold's
    let s: Settings = serde_json::from_value(json!({ "version": 2 })).unwrap();
    assert_eq!(s.prefs.key_scheme, KeyScheme::Hold);
    let s: Settings =
        serde_json::from_value(json!({ "version": 2, "keyScheme": "dvorak" })).unwrap();
    assert_eq!(
        s.prefs.key_scheme,
        KeyScheme::Hold,
        "a wrong value takes the default"
    );
}

/// The notes of Raccourcis clavier's amber banner, as the snapshot has them.
fn keymap_notes(core: &Core) -> Vec<String> {
    core.snapshot()
        .settings
        .notes
        .into_iter()
        .filter(|n| n.topic == NoteTopic::Keymap)
        .map(|n| n.text)
        .collect()
}

#[test]
fn retirer_ces_entrees_drops_what_was_not_understood_and_keeps_the_rest_as_written() {
    let mut core = listed(r"D:\x", vec![]);
    let written: serde_json::Value = serde_json::from_str(
        r#"[
            { "keys": ["Ctrl+Shift+D"], "action": "favorites", "mine": 1 },
            { "action": "teleport", "keys": ["F1"] },
            { "action": "refresh", "keys": ["Ctrl+Shift+7", "nonsense+++", "Alt+Tab"] },
            "x",
            { "action": "tabNew" },
            { "action": "history", "keys": ["Ctrl+Shift+D", "Ctrl+Shift+H"] },
            { "action": "copyToOther", "keys": ["Ctrl+Shift+1", "Ctrl+Shift+2", "Ctrl+Shift+3"] },
            { "action": "quit", "keys": ["Ctrl+Shift+Q"] }
        ]"#,
    )
    .unwrap();
    core.set_keymap(written.clone());
    let table = core.snapshot().keymap;
    let before = keymap_notes(&core);
    assert_eq!(before.len(), 8, "{before:#?}");
    core.keymap_drop_unread();
    assert_eq!(
        serde_json::to_string(&core.settings().keymap).unwrap(),
        concat!(
            r#"[{"keys":["Ctrl+Shift+D"],"action":"favorites","mine":1},"#,
            r#"{"action":"refresh","keys":["Ctrl+Shift+7"]},"#,
            r#"{"action":"history","keys":["Ctrl+Shift+H"]},"#,
            r#"{"action":"copyToOther","keys":["Ctrl+Shift+1","Ctrl+Shift+2"]},"#,
            r#"{"action":"quit","keys":["Ctrl+Shift+Q"]}]"#,
        ),
        "the rest as written, in its order; Quitter's entry understood, kept"
    );
    assert_eq!(
        keymap_notes(&core),
        ["Alt+F4 added to Quit: {\"action\":\"quit\",\"keys\":[\"Ctrl+Shift+Q\"]}"],
        "only Alt F4's note stays"
    );
    assert_eq!(
        core.snapshot().keymap,
        table,
        "what was dropped was never used"
    );
    let l = last(&core);
    assert!(l.undoable);
    assert_eq!(l.change, SettingChange::Key(KeyDone::Dropped { count: 7 }));
    // Annuler puts them back
    core.undo_setting();
    assert_eq!(
        serde_json::to_string(&core.settings().keymap).unwrap(),
        serde_json::to_string(&written).unwrap()
    );
    assert_eq!(keymap_notes(&core), before);
    assert!(last(&core).undone);
}

#[test]
fn retirer_ces_entrees_empties_a_keymap_that_is_not_a_list() {
    let mut core = listed(r"D:\x", vec![]);
    core.set_keymap(json!({ "a": 1 }));
    assert_eq!(keymap_notes(&core).len(), 1);
    core.keymap_drop_unread();
    assert_eq!(core.settings().keymap, json!([]));
    assert!(keymap_notes(&core).is_empty());
    assert_eq!(
        last(&core).change,
        SettingChange::Key(KeyDone::Dropped { count: 1 })
    );
}

#[test]
fn retirer_ces_entrees_with_nothing_to_drop_changes_nothing() {
    let mut core = listed(r"D:\x", vec![]);
    core.keymap_set(
        Action::Favorites,
        0,
        Some("Ctrl+Shift+D".into()),
        KeyResolve::Take,
    );
    let seq = last(&core).seq;
    let quit = json!([{ "action": "quit", "keys": ["Ctrl+Q"] }]);
    core.set_keymap(quit.clone());
    core.keymap_drop_unread();
    assert_eq!(core.settings().keymap, quit);
    assert_eq!(last(&core).seq, seq, "nothing said");
    core.set_keymap(serde_json::Value::Null);
    core.keymap_drop_unread();
    assert_eq!(core.settings().keymap, serde_json::Value::Null);
    assert_eq!(last(&core).seq, seq);
}

/// The count is the banner's: the entries not understood, each note once; a Quitter entry
/// that loses a key changes its Alt F4 note's text, which is not one of them (review-qa, C4).
#[test]
fn retirer_ces_entrees_counts_as_the_banner_does() {
    let mut core = listed(r"D:\x", vec![]);
    core.set_keymap(json!([{ "action": "quit", "keys": ["Ctrl+Shift+Q", "nonsense+++"] }]));
    let banner: Vec<String> = {
        let mut texts: Vec<String> = core
            .snapshot()
            .settings
            .notes
            .into_iter()
            .filter(|n| n.topic == NoteTopic::Keymap)
            .filter(|n| !matches!(n.kind, NoteKind::QuitGetsAltF4 | NoteKind::Displaced))
            .map(|n| n.text)
            .collect();
        texts.dedup();
        texts
    };
    assert_eq!(banner.len(), 1, "{banner:?}");
    core.keymap_drop_unread();
    assert_eq!(
        core.settings().keymap,
        json!([{ "action": "quit", "keys": ["Ctrl+Shift+Q"] }])
    );
    assert_eq!(
        last(&core).change,
        SettingChange::Key(KeyDone::Dropped { count: 1 })
    );
}

#[test]
fn retirer_ces_entrees_leaves_a_broken_or_newer_file_alone() {
    let unread = json!([{ "action": "teleport", "keys": ["F1"] }]);
    for file in [
        SettingsFile::Broken {
            reason: "expected value at line 1".into(),
        },
        SettingsFile::NotKept,
    ] {
        let mut core = listed(r"D:\x", vec![]);
        core.set_keymap(unread.clone());
        core.set_settings_file(file.clone(), Vec::new());
        core.keymap_drop_unread();
        assert_eq!(core.settings().keymap, unread, "{file:?}");
        assert_eq!(keymap_notes(&core).len(), 1);
        assert!(core.snapshot().settings.last.is_none());
    }
}

/// Each note says what it is (`kind`), for the window to sort them without reading their
/// English text: Raccourcis clavier's banner counts the entries not understood, and says
/// apart Alt F4 given to Quitter and a default key an entry took.
#[test]
fn each_note_says_its_kind() {
    let settings = Settings {
        keymap: json!([
            { "action": "teleport", "keys": ["F1"] },
            { "action": "tabNew" },
            { "action": "refresh", "keys": ["nonsense+++", "Alt+Tab", "Ctrl+Shift+7"] },
            { "action": "favorites", "keys": ["Ctrl+Shift+7"] },
            { "action": "copyToOther", "keys": ["Ctrl+Shift+1", "Ctrl+Shift+2", "Ctrl+Shift+3"] },
            { "action": "quit", "keys": ["Ctrl+Shift+Q"] },
            { "action": "copyPath", "keys": ["Ctrl+Q"] }
        ]),
        favorites: json!([{ "path": r"C:\x" }]),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    core.start();
    core.set_settings_file(
        SettingsFile::Ok,
        vec!["letters: \"jump\" is not a value, default taken".into()],
    );
    let kinds: Vec<(NoteTopic, NoteKind)> = core
        .snapshot()
        .settings
        .notes
        .iter()
        .map(|n| (n.topic, n.kind))
        .collect();
    use NoteKind as K;
    use NoteTopic as T;
    assert_eq!(
        kinds,
        [
            (T::Keymap, K::UnknownAction),
            (T::Keymap, K::NoKeys),
            (T::Keymap, K::InvalidKey),
            (T::Keymap, K::Refused),
            (T::Keymap, K::AlreadyBound),
            (T::Keymap, K::ThirdKey),
            (T::Keymap, K::QuitGetsAltF4),
            (T::Keymap, K::Displaced),
            (T::Favorites, K::Unread),
            (T::General, K::Unread),
        ]
    );
    // as the window reads it
    let json = serde_json::to_value(&core.snapshot().settings.notes[0]).unwrap();
    assert_eq!(json["kind"], "unknownAction");
}
