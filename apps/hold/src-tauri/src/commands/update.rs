//! Hold's own update (ADR 0006): the title bar's « Mise à jour prête » pill, and Paramètres ›
//! À propos, which looks for one on demand and installs it too.

use tauri::AppHandle;

use super::hub;

/// Looks for an update now, beside the periodic check; the snapshot shows what it finds.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) {
    crate::update::check_now(&app);
}

/// A click on « Mise à jour prête »: with operations under way Hold asks first; then it stops them,
/// saves its settings, starts the installer and exits; the installer starts the new version.
#[tauri::command]
pub fn install_update(app: AppHandle) {
    hub(&app).intent(|core| core.install_update());
}
