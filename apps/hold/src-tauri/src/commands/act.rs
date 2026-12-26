//! Keys, clicks on rows and on column headers.

use hold_core::keymap::Action;
use hold_core::listing::TabId;
use hold_core::sort::SortKey;
use tauri::AppHandle;

use super::hub;

/// An action of the key table on the active pane; `page_rows` is how many rows the list
/// shows, for PgUp and PgDn; `columns` how many tiles a line of the Icons view holds, for
/// ↑ and ↓ there.
#[tauri::command]
pub fn act(app: AppHandle, action: Action, page_rows: u32, columns: u32) {
    hub(&app).intent(move |core| core.act(action, page_rows, columns));
}

/// A click on a row of the list drawn at `generation`: the cursor goes there (nothing
/// happens if the list changed since).
#[tauri::command]
pub fn cursor_to(app: AppHandle, tab: TabId, generation: u64, row: u32) {
    hub(&app).intent(move |core| core.cursor_to(tab, generation, row));
}

/// A double click on a row of the list drawn at `generation`: it opens (nothing happens if
/// the list changed since).
#[tauri::command]
pub fn open_row(app: AppHandle, tab: TabId, generation: u64, row: u32) {
    hub(&app).intent(move |core| core.open_row(tab, generation, row));
}

/// A click on a column header.
#[tauri::command]
pub fn sort_by(app: AppHandle, tab: TabId, column: SortKey) {
    hub(&app).intent(move |core| core.sort_by(tab, column));
}

/// A Ctrl click on a row of the list drawn at `generation`: the cursor goes there and the
/// row is marked or unmarked (nothing happens if the list changed since).
#[tauri::command]
pub fn mark_row(app: AppHandle, tab: TabId, generation: u64, row: u32) {
    hub(&app).intent(move |core| core.mark_row(tab, generation, row));
}

/// A Shift click on a row of the list drawn at `generation`: the rows from the cursor's to
/// that one are marked (nothing happens if the list changed since).
#[tauri::command]
pub fn mark_range(app: AppHandle, tab: TabId, generation: u64, row: u32) {
    hub(&app).intent(move |core| core.mark_range(tab, generation, row));
}

/// A drag that selects, on the list drawn at `generation`: pressed on `anchor`, now on `row`,
/// with Ctrl (`add`) or not, `first` for its first step; the state keeps the marks from before it
/// (decision 161).
#[tauri::command]
pub fn drag_mark(
    app: AppHandle,
    tab: TabId,
    generation: u64,
    anchor: u32,
    row: u32,
    add: bool,
    first: bool,
) {
    hub(&app).intent(move |core| core.drag_mark(tab, generation, anchor, row, add, first));
}

/// The drag that selects is over.
#[tauri::command]
pub fn drag_mark_end(app: AppHandle) {
    hub(&app).intent(|core| core.drag_mark_end());
}

/// « Marquer » (`mark`) or « Démarquer » in the mask dialog, with the masks typed.
#[tauri::command]
pub fn mark_mask(app: AppHandle, tab: TabId, mask: String, mark: bool) {
    hub(&app).intent(move |core| core.mark_mask(tab, &mask, mark));
}

/// Shift let go: the next Shift ↑ or ↓ starts a run of marks of its own.
#[tauri::command]
pub fn end_mark_run(app: AppHandle) {
    hub(&app).intent(|core| core.end_mark_run());
}
