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
    if from < 2 {
        value = v1_to_v2(value);
    }
    let mut settings = serde_json::from_value::<Settings>(value)?.clamped();
    settings.version = SETTINGS_VERSION;
    Ok(settings)
}

/// Version 2 adds `session.split`, one pane shown by default: nothing to convert, the
/// fields lot 2 adds take their defaults.
fn v1_to_v2(value: serde_json::Value) -> serde_json::Value {
    value
}

#[cfg(test)]
mod tests {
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
        assert_eq!(s.letters, super::super::Letters::CommandLine);
        assert!(s.function_bar);
        assert!(s.command_history.is_empty());
        assert_eq!(s.favorites, serde_json::json!([]));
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
    fn a_v1_document_migrates_to_v2_with_one_pane_shown() {
        let v1 = serde_json::json!({
            "version": 1,
            "showHidden": true,
            "session": {"panes": [{"tabs": [{"path": "D:\\Projets", "locked": true}], "active": 0}], "activePane": 0},
            "window": {"x": 1, "y": 2, "width": 900, "height": 600},
            "keymap": [{"action": "tabNew", "keys": ["Ctrl+N"]}],
        });
        let s = migrate(v1, 1).unwrap();
        assert_eq!(s.version, 2);
        assert!(s.show_hidden);
        assert!(!s.session.split);
        assert_eq!(s.session.panes.len(), 1);
        assert_eq!(s.session.panes[0].tabs[0].path, r"D:\Projets");
        assert!(s.session.panes[0].tabs[0].locked);
        assert_eq!(s.window.unwrap().width, 900);
        assert_eq!(s.keymap[0]["keys"][0], "Ctrl+N");
        let v2 = serde_json::to_value(&s).unwrap();
        assert_eq!(v2["version"], 2);
        assert_eq!(v2["session"]["split"], false);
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
