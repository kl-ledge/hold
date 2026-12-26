//! The colour tags (lot 8, « Étiquettes »): the right-click menu's « Étiquette » and Paramètres ›
//! Affichage. Nothing of them is in the snapshot: the view asks (decision 216, masked on main
//! until PR 32).

use hold_core::listing::TabId;
use hold_core::tags::TagColor;
use tauri::AppHandle;

use super::hub;

/// The view shows the tags in its rows (PR 32): the pages of rows carry them from now on.
#[tauri::command]
pub fn tags_show(app: AppHandle) {
    hub(&app).intent(|core| core.tags_show());
}

/// « Étiquette › <couleur> » in tab `tab`: on the marked entries, else the one under the cursor;
/// off them when every one has it.
#[tauri::command]
pub fn tag_toggle(app: AppHandle, tab: TabId, color: TagColor) {
    hub(&app).intent(move |core| core.tag_toggle(tab, color));
}

/// « Étiquette › Sans étiquette » in tab `tab`.
#[tauri::command]
pub fn tag_clear(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.tag_clear(tab));
}

/// A colour's name changed in Paramètres › Affichage (empty: its default name back).
#[tauri::command]
pub fn tag_rename(app: AppHandle, color: TagColor, name: String) {
    hub(&app).intent(move |core| core.tag_rename(color, &name));
}

/// The six names, in the menu's order.
#[tauri::command]
pub async fn tag_names(app: AppHandle) -> [String; 6] {
    hub(&app).tag_names()
}

/// How many tagged paths are not found: « N étiquettes sur des fichiers introuvables ». Asks
/// the disk, off the window's thread.
#[tauri::command]
pub async fn tag_orphans(app: AppHandle) -> usize {
    let found =
        tauri::async_runtime::spawn_blocking(move || hub(&app).tag_orphans(|p| p.exists()).len());
    found.await.unwrap_or(0)
}

/// « Les retirer »: the tags of the paths not found are forgotten; how many.
#[tauri::command]
pub async fn tag_forget_orphans(app: AppHandle) -> usize {
    let gone =
        tauri::async_runtime::spawn_blocking(move || hub(&app).tag_forget_orphans(|p| p.exists()));
    gone.await.unwrap_or(0)
}
