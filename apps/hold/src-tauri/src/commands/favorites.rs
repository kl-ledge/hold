//! The favourites menu of a pane (Ctrl D, the path line's star). Opening it is the view's.

use hold_core::listing::TabId;
use tauri::AppHandle;

use super::hub;

/// A favourite chosen in the menu of the pane whose active tab is `tab`: its folder opens
/// there (a locked tab opens it in a new tab).
#[tauri::command]
pub async fn favorite_open(app: AppHandle, tab: TabId, path: String) {
    hub(&app).intent(move |core| core.favorite_open(tab, &path));
}

/// « Ajouter le dossier courant »: tab `tab`'s folder, last of the first level.
#[tauri::command]
pub async fn favorite_add(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.favorite_add(tab));
}

/// « Retirer des favoris »: tab `tab`'s folder, at every level.
#[tauri::command]
pub async fn favorite_remove(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.favorite_remove(tab));
}
