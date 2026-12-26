//! « Regrouper par » (lot 8): a tab's grouping and its headers that fold. Masked on main until
//! PR 32 (decision 216): only the view calls these.

use hold_core::groups::GroupBy;
use hold_core::listing::TabId;
use tauri::AppHandle;

use super::hub;

/// « Regrouper par › … » in tab `tab`'s menu (« Rien »: `none`).
#[tauri::command]
pub fn group_by(app: AppHandle, tab: TabId, by: GroupBy) {
    hub(&app).intent(move |core| core.group_by(tab, by));
}

/// A click on the group header at `row` of tab `tab`: its group folds, or opens.
#[tauri::command]
pub fn group_toggle(app: AppHandle, tab: TabId, row: u32) {
    hub(&app).intent(move |core| core.group_toggle(tab, row));
}
