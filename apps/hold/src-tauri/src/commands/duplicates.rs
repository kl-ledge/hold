//! Les doublons (lot 8, PR 21): the clicks of the list in the measure's pane. Space, F8, the
//! arrows and Échap there go through `act` like the measure's other keys (decision 202).

use hold_core::state::{Core, Effects, KeepCopy};
use tauri::AppHandle;

use super::hub;

/// « Chercher les doublons »: the folder measured is searched, once its measure is done.
#[tauri::command]
pub fn duplicates_start(app: AppHandle) {
    hub(&app).intent(Core::duplicates_start);
}

/// « Arrêter »: the reading ends, with nothing shown.
#[tauri::command]
pub fn duplicates_stop(app: AppHandle) {
    hub(&app).intent(Core::duplicates_stop);
}

/// The second press on « Chercher les doublons »: the list closes and the map is back; a reading
/// under way stops (decision 201).
#[tauri::command]
pub fn duplicates_close(app: AppHandle) {
    hub(&app).intent(Core::duplicates_close);
}

/// The field « Taille minimale »: the text typed, read by Rust (« 500 Ko », « 1,5 Go »,
/// decision 200).
#[tauri::command]
pub fn duplicates_set_min(app: AppHandle, text: String) {
    hub(&app).intent(move |core: &mut Core| core.duplicates_set_min_text(&text));
}

/// A click on a copy: the cursor there, then it is marked or unmarked.
#[tauri::command]
pub fn duplicates_toggle(app: AppHandle, group: u32, copy: u32) {
    hub(&app).intent(move |core: &mut Core| {
        core.duplicates_toggle(group as usize, copy as usize);
        Effects::default()
    });
}

/// « Marquer tous sauf le plus ancien » (`oldest`) or « … sauf le plus récent » (`newest`).
#[tauri::command]
pub fn duplicates_mark_all_but(app: AppHandle, keep: KeepCopy) {
    hub(&app).intent(move |core: &mut Core| {
        core.duplicates_mark_all_but(keep);
        Effects::default()
    });
}
