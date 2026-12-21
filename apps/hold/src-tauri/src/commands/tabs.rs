//! Clicks on the tab bar and the tab's menu. The keys (Ctrl T, Ctrl W…) go through `act`.

use hold_core::listing::TabId;
use tauri::AppHandle;

use super::hub;

/// A click on a tab.
#[tauri::command]
pub async fn tab_select(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.tab_select(tab));
}

/// A middle click on a tab, or « Fermer l'onglet ».
#[tauri::command]
pub async fn tab_close(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.tab_close(tab));
}

/// « Verrouiller l'onglet » / « Déverrouiller l'onglet ».
#[tauri::command]
pub async fn tab_lock(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.tab_lock(tab));
}
