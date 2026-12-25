//! Clicks on the tab bar and the tab's menu. The keys (Ctrl T, Ctrl W…) go through `act`.

use hold_core::listing::TabId;
use tauri::AppHandle;

use super::hub;

/// A click on a tab.
#[tauri::command]
pub fn tab_select(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.tab_select(tab));
}

/// A folder of the sidebar in a new tab of the pane whose active tab is `tab` (Ctrl clic, clic
/// du milieu, « Ouvrir dans un nouvel onglet »), where « Position » says.
#[tauri::command]
pub fn tab_open(app: AppHandle, tab: TabId, path: String) {
    hub(&app).intent(move |core| core.tab_open(tab, &path));
}

/// A middle click on a tab, or « Fermer l'onglet ».
#[tauri::command]
pub fn tab_close(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.tab_close(tab));
}

/// « Verrouiller l'onglet » / « Déverrouiller l'onglet ».
#[tauri::command]
pub fn tab_lock(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.tab_lock(tab));
}
