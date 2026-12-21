//! The sidebar's drives.

use tauri::AppHandle;

use super::hub;

/// A click on a drive: its root in the active tab.
#[tauri::command]
pub async fn drive_open(app: AppHandle, root: String) {
    hub(&app).intent(move |core| core.drive_open(&root));
}
