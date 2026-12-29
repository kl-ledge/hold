//! « Comparer les dossiers » (lot 8): its options, « Comparer », « Arrêter », the click on a
//! line's sign, the filters, « Fermer », « Synchroniser… » and its confirmation, « Marquer dans
//! les volets », F3, and its lines by slices. Maj F2 and Ctrl Maj S
//! themselves go through `act` like the other keys.

use hold_core::compare::Filters;
use hold_core::state::{CompareChoices, CompareLines, SyncPart};
use tauri::AppHandle;

use super::hub;

/// The options changed: « Sous-dossiers », « Par contenu » and « Ignorer la date » compare
/// again; « Asymétrique » only changes the signs.
#[tauri::command]
pub fn compare_set(app: AppHandle, id: u64, choices: CompareChoices) {
    hub(&app).intent(move |core| core.compare_set(id, choices));
}

/// « Comparer »: compares again, the ways chosen by hand forgotten.
#[tauri::command]
pub fn compare_run(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_run(id));
}

/// « Arrêter »: the comparison stops; what it found stays.
#[tauri::command]
pub fn compare_stop(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_stop(id));
}

/// The answer to the download asked before contents are compared (`yes`: download and
/// compare; else compared without the contents).
#[tauri::command]
pub fn compare_download(app: AppHandle, id: u64, yes: bool) {
    hub(&app).intent(move |core| core.compare_download(id, yes));
}

/// A click on the sign of line `index` (its place among all the lines): its way turns.
#[tauri::command]
pub fn compare_way(app: AppHandle, id: u64, index: u32) {
    hub(&app).intent(move |core| core.compare_way(id, index as usize));
}

/// The filters changed: they show or hide lines, they change nothing that will be done.
#[tauri::command]
pub fn compare_filter(app: AppHandle, id: u64, filters: Filters) {
    hub(&app).intent(move |core| core.compare_filter(id, filters));
}

/// « Fermer », Échap: the window closes, its comparison stops.
#[tauri::command]
pub fn compare_close(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_close(id));
}

/// « Synchroniser… »: its confirmation opens, and the recycle bin is asked what it refuses.
#[tauri::command]
pub fn compare_sync(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_sync(id));
}

/// A box of the confirmation is checked (`on`) or unchecked.
#[tauri::command]
pub fn compare_sync_set(app: AppHandle, id: u64, part: SyncPart, on: bool) {
    hub(&app).intent(move |core| core.compare_sync_set(id, part, on));
}

/// « Comparer » with the folders typed in the window's fields: compared from nothing; a path
/// that cannot be a folder is refused in the alert line, the window stays.
#[tauri::command]
pub fn compare_set_paths(app: AppHandle, id: u64, left: String, right: String) {
    hub(&app).intent(move |core| core.compare_set_paths(id, &left, &right));
}

/// « Retour »: the confirmation closes, the window stays.
#[tauri::command]
pub fn compare_sync_back(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_sync_back(id));
}

/// « Synchroniser »: one operation with what is checked, through the queue; the window closes.
#[tauri::command]
pub fn compare_sync_go(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_sync_go(id));
}

/// « Marquer dans les volets »: the window closes, each pane still on its folder marks what
/// would be copied to the other side.
#[tauri::command]
pub fn compare_mark(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.compare_mark(id));
}

/// F3 on line `index` (its place among all the lines): the viewer opens above the window on its
/// left file, or on its right one when the left is missing.
#[tauri::command]
pub fn compare_view(app: AppHandle, id: u64, index: u32) {
    hub(&app).intent(move |core| core.compare_view(id, index as usize));
}

/// `count` lines from `start` of those the filters show in window `id`; `None` once it is
/// closed. Their `version` is that of the state they are of: older than the snapshot's, the
/// view asks again.
#[tauri::command]
pub async fn compare_lines(
    app: AppHandle,
    id: u64,
    start: u32,
    count: u32,
) -> Option<CompareLines> {
    hub(&app).compare_lines(id, start as usize, count as usize)
}
