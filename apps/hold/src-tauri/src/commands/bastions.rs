//! The bastions of Paramètres › Connexions: their form, « Tester » and its questions, and the way
//! a connection goes. Their list is in the snapshot (`connections.bastions`).

use hold_core::remote::{BastionId, Secret};
use hold_core::state::{
    BastionAnswer, BastionDelete, Effects, RouteView, bastion_draft, connection_draft,
};
use tauri::AppHandle;

use super::hub;

/// Which way `form`, a connection's, saved or not, goes: the bastion of its `ProxyJump`, the
/// program of its `ProxyCommand`, or why
/// it has none. `None`: the form is not a connection.
#[tauri::command]
pub async fn connection_route(app: AppHandle, form: serde_json::Value) -> Option<RouteView> {
    let draft = connection_draft(&form)?;
    Some(hub(&app).connection_route(&draft))
}

/// Which way `form`, a bastion's, saved or not, is reached: the program of its `ProxyCommand`,
/// or why it cannot be. `None`: the form is no object.
#[tauri::command]
pub async fn bastion_route(app: AppHandle, form: serde_json::Value) -> Option<RouteView> {
    let draft = bastion_draft(&form)?;
    Some(hub(&app).bastion_route(&draft))
}

/// Bastion `id` for its form; `None` for a bastion gone. Never a secret.
#[tauri::command]
pub async fn bastion_form(app: AppHandle, id: BastionId) -> Option<serde_json::Value> {
    hub(&app).bastion_form(id)
}

/// « Ajouter »: `form`, without its `id`, saved, and `password`, typed in it, kept when
/// « Retenir » is ticked; `settings.json` is written before the answer. `None`: the form is no
/// object, or the hub went.
#[tauri::command]
pub async fn bastion_create(
    app: AppHandle,
    form: serde_json::Value,
    password: Option<String>,
) -> Option<BastionAnswer> {
    let draft = bastion_draft(&form)?;
    let typed = password.map(Secret::new);
    tauri::async_runtime::spawn_blocking(move || hub(&app).bastion_create(draft, typed))
        .await
        .ok()
        .flatten()
}

/// « Créer le bastion… » in a connection's form: a bastion made from `address` alone, with the
/// SSH agent; `settings.json` is written before the answer. `None`: the hub went.
#[tauri::command]
pub async fn bastion_create_from(app: AppHandle, address: String) -> Option<BastionAnswer> {
    tauri::async_runtime::spawn_blocking(move || hub(&app).bastion_create_from(address))
        .await
        .ok()
        .flatten()
}

/// « Appliquer » on bastion `id`: the result line, or the refusals under the fields; `password`
/// as at « Ajouter ».
#[tauri::command]
pub async fn bastion_apply(
    app: AppHandle,
    id: BastionId,
    form: serde_json::Value,
    password: Option<String>,
) -> Option<BastionAnswer> {
    let draft = bastion_draft(&form)?;
    let typed = password.map(Secret::new);
    tauri::async_runtime::spawn_blocking(move || {
        hub(&app).ask(move |core| core.bastion_apply(id, draft, typed))
    })
    .await
    .ok()
    .flatten()
}

/// « Supprimer… » on bastion `id`: the connections that go through it, or the question; `None`
/// for a bastion gone.
#[tauri::command]
pub async fn bastion_delete_question(app: AppHandle, id: BastionId) -> Option<BastionDelete> {
    hub(&app).bastion_delete_question(id)
}

/// « Supprimer », the question answered. Nothing while a connection goes through bastion `id`.
#[tauri::command]
pub fn bastion_delete(app: AppHandle, id: BastionId) {
    hub(&app).intent(move |core| core.bastion_delete(id));
}

/// « Tester »: `form` tried as it is, with `password` typed, else the secret kept. What it says
/// and asks is in the snapshot (`connections.bastionTrial`).
#[tauri::command]
pub fn bastion_test(app: AppHandle, form: serde_json::Value, password: Option<String>) {
    let Some(draft) = bastion_draft(&form) else {
        return;
    };
    let typed = password.map(Secret::new);
    hub(&app).intent(move |core| core.bastion_test(draft, typed));
}

/// The question of the test, drawn for `attempt`: `secret` for « Continuer », `None` for « Faire
/// confiance et continuer ». It is written nowhere here.
#[tauri::command]
pub fn bastion_test_answer(app: AppHandle, attempt: u64, secret: Option<String>) {
    let secret = secret.map(Secret::new);
    hub(&app).intent(move |core| core.bastion_test_answer(attempt, secret));
}

/// The form closed or changed, or « Annuler » in the question of its test: the test is let go.
#[tauri::command]
pub fn bastion_test_clear(app: AppHandle) {
    hub(&app).intent(|core| {
        core.bastion_test_clear();
        Effects::default()
    });
}
