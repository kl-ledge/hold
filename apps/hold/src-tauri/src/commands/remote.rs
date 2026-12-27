//! The remote connections of the drives' window and the states of their sessions (sources
//! distantes, PR 4).

use hold_core::listing::TabId;
use hold_core::remote::ConnectionId;
use tauri::AppHandle;

use super::hub;

/// A connection of the drives' window: it opens in the pane whose active tab is `tab`, at its
/// start folder.
#[tauri::command]
pub fn connection_open(app: AppHandle, tab: TabId, id: ConnectionId) {
    hub(&app).intent(move |core| core.connection_open(tab, id));
}

/// Suppr on a connection of the drives' window: the question asked before removing it
/// (decision 42), `None` for a connection gone.
#[tauri::command]
pub async fn connection_delete_question(app: AppHandle, id: ConnectionId) -> Option<String> {
    hub(&app).connection_delete_question(id)
}

/// The box of the same question for an SMB connection (« Oublier aussi le mot de passe de nas
/// retenu par Windows »); `None` for another kind, or a connection gone.
#[tauri::command]
pub async fn connection_delete_forget(app: AppHandle, id: ConnectionId) -> Option<String> {
    hub(&app).connection_delete_forget(id)
}

/// « Supprimer », the question answered (`forget`: its box ticked): the connection goes, its
/// tabs go back to a local folder. A connection gone meanwhile: nothing.
#[tauri::command]
pub fn connection_delete(app: AppHandle, id: ConnectionId, forget: bool) {
    hub(&app).intent(move |core| core.connection_delete(id, forget).unwrap_or_default());
}

/// « Annuler » (or Échap) while connection `id` connects, or in its question.
#[tauri::command]
pub fn remote_cancel(app: AppHandle, id: ConnectionId) {
    hub(&app).intent(move |core| core.remote_cancel(id));
}

/// « Reconnecter », on a lost session.
#[tauri::command]
pub fn remote_reconnect(app: AppHandle, id: ConnectionId) {
    hub(&app).intent(move |core| core.remote_reconnect(id));
}

/// « Réessayer », at the end of tab `tab`'s alert line, after a connection that did not open.
#[tauri::command]
pub fn alert_retry(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| core.alert_retry(tab));
}
