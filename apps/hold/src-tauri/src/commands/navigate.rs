//! The path line: a path typed (Ctrl L), a segment clicked, Escape.

use hold_core::listing::TabId;
use tauri::AppHandle;

use super::hub;

/// Goes to `path` in tab `tab`; a text that is not a path gives the alert.
#[tauri::command]
pub async fn navigate(app: AppHandle, tab: TabId, path: String) {
    hub(&app).intent(move |core| core.navigate(tab, &path));
}

/// Escape in the path line: it shows the path again.
#[tauri::command]
pub async fn cancel_edit(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.cancel_edit(tab));
}
