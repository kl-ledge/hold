//! The quick view and the viewer (lot 4). They open by their keys (`act`); an image and a
//! PDF's pages go through the `hold-view` protocol (`crate::view`).

use hold_core::state::ViewToken;
use tauri::AppHandle;

use super::hub;

/// The text shown under `token`; `null` once another content is shown.
#[tauri::command]
pub async fn preview_text(app: AppHandle, token: ViewToken) -> Option<String> {
    hub(&app).previews()?.text(token)
}

/// « Précédent » (-1), « Suivant » (1): the viewer goes `delta` files down the list, the
/// pane's cursor with it.
#[tauri::command]
pub async fn viewer_step(app: AppHandle, delta: i32) {
    hub(&app).intent(move |core| core.viewer_step(delta));
}

/// « Fermer », a click beside the viewer.
#[tauri::command]
pub async fn viewer_close(app: AppHandle) {
    hub(&app).intent(|core| core.viewer_close());
}

/// « Ouvrir »: the file the viewer is on, with its default program.
#[tauri::command]
pub async fn viewer_open(app: AppHandle) {
    hub(&app).intent(|core| core.viewer_open_file());
}
