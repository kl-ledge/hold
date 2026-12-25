//! The « Agents » panel: the answers to agents' questions, and what the person does with their
//! operations. The files window's alone: agents reach none of these.

use hold_core::ops::OpId;
use hold_core::state::Effects;
use tauri::AppHandle;

use super::hub;

/// « Répondre »: the question of operation `id` comes on screen.
#[tauri::command]
pub async fn agent_answer(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| {
        core.agent_question_open(id);
        Effects::default()
    });
}

/// « Plus tard », Escape: the agent's question on screen goes back to waiting, nothing decided.
#[tauri::command]
pub async fn agent_later(app: AppHandle) {
    hub(&app).intent(|core| {
        core.agent_question_close();
        Effects::default()
    });
}

/// « Supprimer définitivement » (`allow`) or « Refuser », on the deletion on screen: nothing
/// happens if it is no longer `id`'s.
#[tauri::command]
pub async fn agent_approve(app: AppHandle, id: OpId, allow: bool) {
    hub(&app).intent(move |core| core.agent_approve(id, allow));
}

/// « Montrer »: a tab shows what operation `id` made, or the folder it works in.
#[tauri::command]
pub async fn agent_show(app: AppHandle, id: OpId) {
    let shown = tauri::async_runtime::spawn_blocking(move || hub(&app).agent_show(id));
    let _ = shown.await;
}

/// « Annuler »: operation `id` is undone, in the queue. Nothing if it no longer can be.
#[tauri::command]
pub async fn agent_undo(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| {
        core.agent_undo(None, id)
            .map(|(_, fx)| fx)
            .unwrap_or_default()
    });
}

/// « Arrêter »: operation `id` stops, or never starts. Nothing if it is over.
#[tauri::command]
pub async fn agent_stop(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| core.agent_cancel(None, id).unwrap_or_default());
}
