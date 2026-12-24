//! The Settings window (lot 6): a setting changed is applied and saved at once, and the
//! bottom line's « Annuler » puts back the value it replaced.

use hold_core::state::SettingChange;
use tauri::AppHandle;

use super::hub;

/// One setting changed in the Settings window, `{ key, value }`.
#[tauri::command]
pub async fn settings_apply(app: AppHandle, change: SettingChange) {
    hub(&app).intent(move |core| core.apply_setting(change));
}

/// « Annuler » in the bottom line: the last change undone.
#[tauri::command]
pub async fn settings_undo(app: AppHandle) {
    hub(&app).intent(|core| core.undo_setting());
}
