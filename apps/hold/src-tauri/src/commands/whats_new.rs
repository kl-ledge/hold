//! « Quoi de neuf », the page the first start after an update opens: closing it.

use tauri::AppHandle;

use super::hub;

/// « Terminer », « Passer », « Fermer » or Échap: the page closes. `keep` is « Ne plus afficher
/// pour cette version », without which it comes back at the next start.
#[tauri::command]
pub fn whats_new_close(app: AppHandle, keep: bool) {
    hub(&app).intent(move |core| core.whats_new_close(keep));
}
