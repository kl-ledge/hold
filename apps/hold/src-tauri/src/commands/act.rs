//! Keys, clicks on rows and on column headers.

use hold_core::keymap::Action;
use hold_core::listing::TabId;
use hold_core::sort::SortKey;
use tauri::AppHandle;

use super::hub;

/// An action of the key table on the active pane; `page_rows` is how many rows the list
/// shows, for PgUp and PgDn.
#[tauri::command]
pub async fn act(app: AppHandle, action: Action, page_rows: u32) {
    hub(&app).intent(|core| core.act(action, page_rows));
}

/// A click on a row: the cursor goes there.
#[tauri::command]
pub async fn cursor_to(app: AppHandle, tab: TabId, row: u32) {
    hub(&app).intent(|core| core.cursor_to(tab, row));
}

/// A double click on a row: it opens.
#[tauri::command]
pub async fn open_row(app: AppHandle, tab: TabId, row: u32) {
    hub(&app).intent(|core| core.open_row(tab, row));
}

/// A click on a column header.
#[tauri::command]
pub async fn sort_by(app: AppHandle, tab: TabId, column: SortKey) {
    hub(&app).intent(|core| core.sort_by(tab, column));
}
