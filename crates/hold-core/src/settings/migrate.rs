// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/src/settings/migrate.rs at fde6d58, adapted for Hold.

//! Upgrades older settings documents to the current schema. Each step moves a document
//! one version forward; this module never touches the disk.

use super::schema::{SETTINGS_VERSION, Settings, SettingsError};

/// Upgrades a settings document written at schema version `from` to the current
/// [`Settings`], clamping out-of-range values.
///
/// # Errors
///
/// [`SettingsError::UnsupportedVersion`] when no migration exists for `from`,
/// [`SettingsError::Json`] when the document does not match the schema.
pub fn migrate(mut value: serde_json::Value, from: u32) -> Result<Settings, SettingsError> {
    if !(1..=SETTINGS_VERSION).contains(&from) {
        return Err(SettingsError::UnsupportedVersion(from));
    }
    value = steps(value, from);
    let mut settings = serde_json::from_value::<Settings>(value)?.clamped();
    settings.version = SETTINGS_VERSION;
    Ok(settings)
}

/// Version 2 adds `session.split`, one pane shown by default: nothing to convert, the
/// fields lot 2 adds take their defaults.
fn v1_to_v2(value: serde_json::Value) -> serde_json::Value {
    value
}

/// Version 3 sends the letters typed in a pane to the quick filter by default. Hold wrote
/// `letters` in every file: `commandLine`, the default until then, is no choice and goes.
fn v2_to_v3(mut value: serde_json::Value) -> serde_json::Value {
    if let Some(document) = value.as_object_mut()
        && document.get("letters") == Some(&serde_json::json!("commandLine"))
    {
        document.remove("letters");
    }
    value
}

/// The document of an older version, as Hold writes it once at launch so that it reads at
/// the current version from then on: `version` and the keys the migration changes differ,
/// nothing else (unknown keys, values and their order stay). `None` when the document is at
/// the current version already, has no `version` (read as the current one) or is not an
/// object. Gives the version it was at.
#[must_use]
pub fn upgraded(document: &serde_json::Value) -> Option<(u32, serde_json::Value)> {
    let from = document.get("version")?.as_u64()?;
    let from = u32::try_from(from)
        .ok()
        .filter(|v| (1..SETTINGS_VERSION).contains(v))?;
    let mut up = steps(document.clone(), from);
    up.as_object_mut()?
        .insert("version".into(), SETTINGS_VERSION.into());
    Some((from, up))
}

/// The steps from version `from` to the current one, on the document.
fn steps(mut value: serde_json::Value, from: u32) -> serde_json::Value {
    if from < 2 {
        value = v1_to_v2(value);
    }
    if from < 3 {
        value = v2_to_v3(value);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::super::Letters;
    use super::*;

    #[test]
    fn unknown_version_has_no_migration() {
        let err = migrate(serde_json::json!({}), 0).unwrap_err();
        assert!(matches!(err, SettingsError::UnsupportedVersion(0)));
    }

    #[test]
    fn a_v1_document_reads_with_defaults_for_what_it_lacks() {
        let s = migrate(serde_json::json!({"version": 1, "showHidden": true}), 1).unwrap();
        assert!(s.show_hidden);
        assert!(s.session.panes.is_empty());
        assert_eq!(s.window, None);
        assert_eq!(s.version, SETTINGS_VERSION);
        // the command line's settings, added without a new version
        assert_eq!(s.letters, super::super::Letters::QuickFilter);
        assert!(s.function_bar);
        assert!(s.command_history.is_empty());
        assert_eq!(s.favorites, serde_json::json!([]));
    }

    /// The `letters` read from a document of version `from` that holds `letters`.
    fn letters(from: u32, letters: &str) -> Letters {
        migrate(
            serde_json::json!({"version": from, "letters": letters}),
            from,
        )
        .unwrap()
        .letters
    }

    #[test]
    fn command_line_letters_become_the_quick_filter_before_version_3() {
        // (Hold always wrote the default: it says nothing of a choice)
        assert_eq!(letters(1, "commandLine"), Letters::QuickFilter);
        assert_eq!(letters(2, "commandLine"), Letters::QuickFilter);
        assert_eq!(letters(2, "quickJump"), Letters::QuickJump);
    }

    #[test]
    fn an_older_document_is_upgraded_with_nothing_else_changed() {
        let v2 = serde_json::json!({
            "version": 2, "showHidden": "oui", "letters": "commandLine", "future": {"x": 1}
        });
        let (from, up) = upgraded(&v2).expect("upgraded");
        assert_eq!(from, 2);
        assert_eq!(
            serde_json::to_string(&up).unwrap(),
            r#"{"version":3,"showHidden":"oui","future":{"x":1}}"#
        );
        let (from, up) =
            upgraded(&serde_json::json!({"version": 1, "letters": "quickJump"})).expect("upgraded");
        assert_eq!(
            (from, up),
            (1, serde_json::json!({"version": 3, "letters": "quickJump"}))
        );
    }

    #[test]
    fn a_current_document_is_not_upgraded() {
        assert_eq!(
            upgraded(&serde_json::json!({"version": 3, "letters": "commandLine"})),
            None
        );
        assert_eq!(
            upgraded(&serde_json::json!({"letters": "commandLine"})),
            None
        );
        assert_eq!(upgraded(&serde_json::json!({"version": "2"})), None);
        assert_eq!(upgraded(&serde_json::json!([2])), None);
    }

    #[test]
    fn command_line_letters_stay_from_version_3() {
        assert_eq!(letters(3, "commandLine"), Letters::CommandLine);
    }

    #[test]
    fn a_keymap_of_any_shape_reads_and_is_kept_as_written() {
        let keymap = serde_json::json!([{"action": "teleport", "keys": 3}, "x"]);
        let s = migrate(serde_json::json!({"version": 1, "keymap": keymap}), 1).unwrap();
        assert_eq!(s.keymap, keymap);
        let s = migrate(serde_json::json!({"version": 1, "keymap": {"a": 1}}), 1).unwrap();
        assert_eq!(s.keymap, serde_json::json!({"a": 1}));
        let written = serde_json::to_value(Settings::default()).unwrap();
        assert!(written.get("keymap").is_none());
    }

    #[test]
    fn a_v1_document_migrates_with_one_pane_shown() {
        let v1 = serde_json::json!({
            "version": 1,
            "showHidden": true,
            "session": {"panes": [{"tabs": [{"path": "D:\\Projets", "locked": true}], "active": 0}], "activePane": 0},
            "window": {"x": 1, "y": 2, "width": 900, "height": 600},
            "keymap": [{"action": "tabNew", "keys": ["Ctrl+N"]}],
        });
        let s = migrate(v1, 1).unwrap();
        assert_eq!(s.version, SETTINGS_VERSION);
        assert!(s.show_hidden);
        assert!(!s.session.split);
        assert_eq!(s.session.panes.len(), 1);
        assert_eq!(s.session.panes[0].tabs[0].path, r"D:\Projets");
        assert!(s.session.panes[0].tabs[0].locked);
        assert_eq!(s.window.unwrap().width, 900);
        assert_eq!(s.keymap[0]["keys"][0], "Ctrl+N");
        let written = serde_json::to_value(&s).unwrap();
        assert_eq!(written["version"], SETTINGS_VERSION);
        assert_eq!(written["session"]["split"], false);
    }

    #[test]
    fn a_v2_document_keeps_its_two_panes() {
        let s = migrate(
            serde_json::json!({"version": 2, "session": {"panes": [
                {"tabs": [{"path": "D:\\a"}]}, {"tabs": [{"path": "E:\\b"}]}
            ], "activePane": 1, "split": true}}),
            2,
        )
        .unwrap();
        assert!(s.session.split);
        assert_eq!(s.session.active_pane, 1);
        assert_eq!(s.session.panes.len(), 2);
    }

    #[test]
    fn a_wrongly_typed_field_is_an_error() {
        assert!(matches!(
            migrate(serde_json::json!({"version": 1, "showHidden": "oui"}), 1),
            Err(SettingsError::Json(_))
        ));
    }
}
