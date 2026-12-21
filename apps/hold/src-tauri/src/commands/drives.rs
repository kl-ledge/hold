//! The sidebar's drives.

use hold_core::listing::TabId;
use tauri::AppHandle;

use super::hub;

/// A drive of a pane's drives popup: its root in that pane's tab `tab`.
#[tauri::command]
pub async fn drive_open(app: AppHandle, tab: TabId, root: String) {
    hub(&app).intent(move |core| core.drive_open(tab, &root));
}
