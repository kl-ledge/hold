//! Ctrl M's window (lot 8): its fields, « Renommer », « Annuler », and its lines by slices.
//! Ctrl M itself goes through `act` like the other keys.

use hold_core::multi_rename::RenameMask;
use hold_core::state::{Core, Effects, RenameLines};
use tauri::AppHandle;

use super::hub;

/// A field changed: the new names of `mask`, in the next snapshot's `multiRename`.
#[tauri::command]
pub fn multi_rename_set(app: AppHandle, id: u64, mask: RenameMask) {
    hub(&app).intent(move |core: &mut Core| {
        core.multi_rename_set(id, mask);
        Effects::default()
    });
}

/// « Renommer »: the names that change are renamed, all of them or none; the window closes.
#[tauri::command]
pub fn multi_rename_confirm(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.multi_rename_confirm(id));
}

/// « Annuler », Échap: the window closes, nothing is renamed.
#[tauri::command]
pub fn multi_rename_cancel(app: AppHandle, id: u64) {
    hub(&app).intent(move |core: &mut Core| {
        core.multi_rename_cancel(id);
        Effects::default()
    });
}

/// `count` lines from `start` of window `id`; `None` once it is closed. Their `version` is
/// that of the mask they are of: older than the snapshot's, the view asks again.
#[tauri::command]
pub async fn multi_rename_lines(
    app: AppHandle,
    id: u64,
    start: u32,
    count: u32,
) -> Option<RenameLines> {
    hub(&app).multi_rename_lines(id, start as usize, count as usize)
}
