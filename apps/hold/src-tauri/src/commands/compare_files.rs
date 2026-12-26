//! « Comparer deux fichiers » (lot 8, PR 34): opening it from a line of « Comparer les
//! dossiers », « ↓ Suivante » and « ↑ Précédente », « Ignorer les espaces et fins de ligne »,
//! « Fermer », the arrows, typing, Ctrl Z and Ctrl Y, « Copier vers… », and its rows by slices
//! (decision 243). From the panes, it opens through `act`
//! (`compareFiles`) like the other actions.

use hold_core::state::{CompareFilesLines, FileSide};
use tauri::AppHandle;

use super::hub;

/// Double click, Entrée or « Comparer les fichiers » on line `index` of « Comparer les
/// dossiers » `compare_id` (decision 234): a file on both sides.
#[tauri::command]
pub fn compare_files_from_compare(app: AppHandle, compare_id: u64, index: u32) {
    hub(&app).intent(move |core| core.compare_files_from_compare(compare_id, index as usize));
}

/// « Fermer », Escape: the reading under way stops.
#[tauri::command]
pub fn compare_files_close(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_files_close(id));
}

/// Alt ↓, « ↓ Suivante »: stops at the last difference.
#[tauri::command]
pub fn compare_files_next(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_files_next(id));
}

/// Alt ↑, « ↑ Précédente »: stops at the first.
#[tauri::command]
pub fn compare_files_prev(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_files_prev(id));
}

/// « Ignorer les espaces et fins de ligne » (decision 233): counts again.
#[tauri::command]
pub fn compare_files_ignore_spaces(app: AppHandle, id: u64, on: bool) {
    hub(&app).intent(move |core| core.compare_files_ignore_spaces(id, on));
}

/// `→` or `←` in the gutter, `Alt →`, `Alt ←` (decision 239): the side `toward` takes
/// difference `diff` from the other.
#[tauri::command]
pub fn compare_files_take(app: AppHandle, id: u64, diff: u32, toward: FileSide) {
    hub(&app).intent(move |core| core.compare_files_take(id, diff as usize, toward));
}

/// Typing, after the view's pause: `text` is the whole side, its lines joined by `\n`.
#[tauri::command]
pub fn compare_files_edit(app: AppHandle, id: u64, side: FileSide, text: String) {
    hub(&app).intent(move |core| core.compare_files_edit(id, side, text));
}

/// Ctrl Z in the screen.
#[tauri::command]
pub fn compare_files_undo(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_files_undo(id));
}

/// Ctrl Y in the screen.
#[tauri::command]
pub fn compare_files_redo(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_files_redo(id));
}

/// « Copier vers la gauche », « Copier vers la droite » (decision 229): `side` is where the
/// file goes; the line's way is set and the screen closes.
#[tauri::command]
pub fn compare_files_copy_to(app: AppHandle, id: u64, side: FileSide) {
    hub(&app).intent(move |core| core.compare_files_copy_to(id, side));
}

/// `count` rows from `start` of screen `id`; `None` once it is closed, or while it reads or
/// shows a verdict. Their `version` older than the snapshot's, the view asks again.
#[tauri::command]
pub async fn compare_files_lines(
    app: AppHandle,
    id: u64,
    start: u32,
    count: u32,
) -> Option<CompareFilesLines> {
    hub(&app).compare_files_lines(id, start as usize, count as usize)
}
