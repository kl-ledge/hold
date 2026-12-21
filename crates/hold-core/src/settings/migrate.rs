// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/src/settings/migrate.rs at fde6d58, adapted for Hold.

//! Upgrades older settings documents to the current schema. Each step moves a document
//! one version forward; this module never touches the disk.

use super::schema::{SETTINGS_VERSION, Settings, SettingsError};

/// Upgrades a settings document written at schema version `from` to the current
/// [`Settings`], clamping out-of-range values. Version 1 is the first: there is no step yet.
///
/// # Errors
///
/// [`SettingsError::UnsupportedVersion`] when no migration exists for `from`,
/// [`SettingsError::Json`] when the document does not match the schema.
pub fn migrate(value: serde_json::Value, from: u32) -> Result<Settings, SettingsError> {
    match from {
        1..=SETTINGS_VERSION => {
            let mut settings = serde_json::from_value::<Settings>(value)?.clamped();
            settings.version = SETTINGS_VERSION;
            Ok(settings)
        }
        other => Err(SettingsError::UnsupportedVersion(other)),
    }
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
    fn a_wrongly_typed_field_is_an_error() {
        assert!(matches!(
            migrate(serde_json::json!({"version": 1, "showHidden": "oui"}), 1),
            Err(SettingsError::Json(_))
        ));
    }
}
