//! Utilisation du disque (lot 8): the clicks of the measure's pane. Ctrl Maj U and the keys of
//! the pane (Tab, decision 70) go through `act` like the other keys.

use hold_core::state::{Core, Effects, UsageItem};
use tauri::AppHandle;

use super::hub;

/// A click on row `row` of the list or on its cell of the map: into it when it is a folder of
/// the finished measure.
#[tauri::command]
pub fn disk_usage_enter(app: AppHandle, row: u32) {
    hub(&app).intent(move |core: &mut Core| {
        core.disk_usage_enter(row);
        Effects::default()
    });
}

/// The pane's « remonter »: up one folder, never above the one measured.
#[tauri::command]
pub fn disk_usage_up(app: AppHandle) {
    hub(&app).intent(|core: &mut Core| {
        core.disk_usage_up();
        Effects::default()
    });
}

/// « Ouvrir dans le volet gauche », or « dans un nouvel onglet » when `new_tab`: the pane beside
/// the measure shows the item, looked for on the disk first.
#[tauri::command]
pub fn disk_usage_open(app: AppHandle, item: UsageItem, new_tab: bool) {
    hub(&app).intent(move |core: &mut Core| core.disk_usage_open(item, new_tab));
}

/// « Arrêter »: the walk ends with what it found.
#[tauri::command]
pub fn disk_usage_stop(app: AppHandle) {
    hub(&app).intent(Core::disk_usage_stop);
}
