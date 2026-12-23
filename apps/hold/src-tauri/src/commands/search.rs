//! « Rechercher partout » (Ctrl F, lot 5): the field's text, the list's keys and clicks, the
//! buttons of the index line. Ctrl F itself and the list's keys go through `act` like the
//! others; these are what the view sends from the field and the mouse. Then Alt F7's window:
//! « Rechercher » and « Annuler » (Alt F7 itself, and Échap stopping a search, go through `act`).

use hold_core::search::Advanced;
use hold_core::state::{Core, Effects};
use tauri::AppHandle;

use super::hub;

/// The letter of a drive sent by the view (`"E"`, `"e:"`): its first character.
fn drive_letter(text: &str) -> Option<char> {
    text.chars().next()
}

/// The field's text changed: searched again, the older answer dropped.
#[tauri::command]
pub async fn search_text(app: AppHandle, text: String) {
    hub(&app).intent(move |core| core.search_text(text));
}

/// ↑ ↓ (±1), PgPréc PgSuiv (±12): another row chosen.
#[tauri::command]
pub async fn search_step(app: AppHandle, delta: i32) {
    hub(&app).intent(move |core| core.search_step(delta));
}

/// A click on row `index` among the results: as Entrée on it.
#[tauri::command]
pub async fn search_pick(app: AppHandle, index: usize) {
    hub(&app).intent(move |core| core.search_pick(index));
}

/// Entrée (`other` false), Ctrl Entrée (true): the chosen result's folder, the cursor on it.
#[tauri::command]
pub async fn search_open(app: AppHandle, other: bool) {
    hub(&app).intent(move |core| core.search_open(other));
}

/// Échap: empties the field, then gives the keyboard back to the pane.
#[tauri::command]
pub async fn search_close(app: AppHandle) {
    hub(&app).intent(|core: &mut Core| {
        core.search_close();
        Effects::default()
    });
}

/// Tab, a click outside the field: the keyboard back to the pane, the text kept.
#[tauri::command]
pub async fn search_leave(app: AppHandle) {
    hub(&app).intent(|core: &mut Core| {
        core.search_leave();
        Effects::default()
    });
}

/// The past search of row `index` taken off the list (the field empty).
#[tauri::command]
pub async fn search_forget(app: AppHandle, index: usize) {
    hub(&app).intent(move |core: &mut Core| {
        core.search_forget_at(index);
        Effects::default()
    });
}

/// « Indexer E: (clé USB) »: the drive joins the index, kept in the settings.
#[tauri::command]
pub async fn index_add_drive(app: AppHandle, letter: String) {
    if let Some(l) = drive_letter(&letter) {
        hub(&app).intent(move |core| core.index_add_drive(l));
    }
}

/// « Réessayer »: the failed drive is walked again.
#[tauri::command]
pub async fn index_retry(app: AppHandle, letter: String) {
    if let Some(l) = drive_letter(&letter) {
        hub(&app).intent(move |core| core.index_retry(l));
    }
}

/// Alt F7's « Rechercher »: the search starts in a results tab of the active pane, or the window
/// stays open with the line under the field that is wrong.
#[tauri::command]
pub async fn advanced_start(app: AppHandle, rule: Advanced) {
    hub(&app).intent(move |core| core.advanced_start(rule));
}

/// Alt F7's « Annuler », Échap: the window closes.
#[tauri::command]
pub async fn advanced_stop(app: AppHandle) {
    hub(&app).intent(|core: &mut Core| {
        core.advanced_cancel();
        Effects::default()
    });
}
