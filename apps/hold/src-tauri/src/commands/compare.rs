//! « Comparer les dossiers » (lot 8): its options, « Comparer », « Arrêter », the click on a
//! line's sign, the filters, « Fermer », and its lines by slices. Maj F2 and Ctrl Maj S
//! themselves go through `act` like the other keys.

use hold_core::compare::Filters;
use hold_core::state::{CompareChoices, CompareLines};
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
