//! The operations (lot 3): the operation windows (Copier, Supprimer, Nouveau dossier…), the
//! rename in the list, the copies window's buttons and the questions' answers. The keys
//! (F5, F8, Ctrl Z…) go through `act`.

use hold_core::listing::TabId;
use hold_core::ops::view::OpsWindow;
use hold_core::ops::{OnConflict, OpId};
use hold_core::state::{ConflictChoice, Effects, RoomChoice};
use tauri::AppHandle;

use super::hub;

/// The main button of the operation window open (Enter): `text` is its field (`""` without
/// one), `on_conflict` « Si un fichier existe », `queued` « File d'attente » (F2). A refusal
/// keeps the window open with its sentence; otherwise the operation starts.
#[tauri::command]
pub async fn dialog_submit(app: AppHandle, text: String, on_conflict: OnConflict, queued: bool) {
    hub(&app).intent(move |core| core.dialog_submit(&text, on_conflict, queued));
}

/// Escape, « Annuler », « Continuer les copies »: the window closes, nothing is done.
#[tauri::command]
pub async fn dialog_cancel(app: AppHandle) {
    hub(&app).intent(|core| {
        core.dialog_cancel();
        Effects::default()
    });
}

/// Enter in tab `tab`'s rename field (`next`: Tab, which then renames the next row).
#[tauri::command]
pub async fn rename_commit(app: AppHandle, tab: TabId, text: String, next: bool) {
    hub(&app).intent(move |core| core.rename_commit(tab, &text, next));
}

/// Escape, a click elsewhere: tab `tab`'s rename field closes, the name stays.
#[tauri::command]
pub async fn rename_cancel(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| {
        core.rename_cancel(tab);
        Effects::default()
    });
}

/// « Pause » on operation `id`'s card.
#[tauri::command]
pub async fn op_pause(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| core.op_pause(id));
}

/// « Reprendre » on operation `id`'s card.
#[tauri::command]
pub async fn op_resume(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| core.op_resume(id));
}

/// « Annuler » on operation `id`'s card: a waiting one leaves the queue, one under way
/// stops, what it did staying.
#[tauri::command]
pub async fn op_cancel(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| core.op_cancel(id));
}

/// « Fermer » on operation `id`'s card in error.
#[tauri::command]
pub async fn op_dismiss(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| {
        core.op_dismiss(id);
        Effects::default()
    });
}

/// « Réduire dans la barre de titre » (`minimized`), Escape in the copies window, a click on
/// the title bar's indicator (`open`).
#[tauri::command]
pub async fn ops_window(app: AppHandle, window: OpsWindow) {
    hub(&app).intent(move |core| {
        core.ops_window(window);
        Effects::default()
    });
}

/// A button of « Ce nom existe déjà » for the conflict shown of operation `op`; `all` is the
/// box « Faire de même pour les … autres conflits ».
#[tauri::command]
pub async fn answer_conflict(app: AppHandle, op: OpId, choice: ConflictChoice, all: bool) {
    hub(&app).intent(move |core| core.answer_conflict(op, choice, all));
}

/// A button of « Pas assez de place » for operation `op`: `None` is « Annuler la copie ».
#[tauri::command]
pub async fn answer_room(app: AppHandle, op: OpId, choice: Option<RoomChoice>) {
    hub(&app).intent(move |core| core.answer_room(op, choice));
}
