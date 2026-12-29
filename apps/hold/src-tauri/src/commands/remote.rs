//! The remote connections of the drives' window and the states of their sessions (sources
//! distantes, PR 4).

use hold_core::listing::TabId;
use hold_core::remote::{ConnectionId, Secret};
use hold_core::state::{ConnectionsGo, Effects, FormAnswer, connection_draft, form_is_saved};
use tauri::AppHandle;

use super::hub;

/// A connection of the drives' window: it opens in the pane whose active tab is `tab`, at its
/// start folder.
#[tauri::command]
pub fn connection_open(app: AppHandle, tab: TabId, id: ConnectionId) {
    hub(&app).intent(move |core| core.connection_open(tab, id));
}

/// Ctrl click, the middle button or « Ouvrir dans un nouvel onglet » on a connection of the
/// sidebar: it opens in a new tab after `tab`.
#[tauri::command]
pub fn connection_open_tab(app: AppHandle, tab: TabId, id: ConnectionId) {
    hub(&app).intent(move |core| core.connection_open_tab(tab, id));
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

/// « Se connecter » in the secret's question of connection `id`, drawn for `attempt`: the
/// engine connects again with `secret`, kept once the server takes it when `remember`. It is
/// written nowhere here.
#[tauri::command]
pub fn remote_submit(
    app: AppHandle,
    id: ConnectionId,
    attempt: u64,
    secret: String,
    remember: bool,
) {
    let secret = Secret::new(secret);
    hub(&app).intent(move |core| core.remote_submit(id, attempt, secret, remember));
}

/// The answering button of a key's question of connection `id`, drawn for `attempt`: « Faire
/// confiance et se connecter », « Remplacer l'empreinte… » (which asks to confirm in the same
/// window), then « Remplacer ».
#[tauri::command]
pub fn remote_trust(app: AppHandle, id: ConnectionId, attempt: u64) {
    hub(&app).intent(move |core| core.remote_trust(id, attempt));
}

/// « Mettre en pause et se déconnecter » in `Ctrl Maj F`'s question of connection `id`, drawn
/// for `attempt`.
#[tauri::command]
pub fn remote_leave(app: AppHandle, id: ConnectionId, attempt: u64) {
    hub(&app).intent(move |core| core.remote_leave(id, attempt));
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

/// The AWS profiles of « Profil AWS » in the S3 form: each name with the region the S3 session
/// takes with it, read in `%USERPROFILE%\.aws` (or where `AWS_CONFIG_FILE` and
/// `AWS_SHARED_CREDENTIALS_FILE` say); `AWS_REGION`, then `AWS_DEFAULT_REGION`, before the
/// profile's, as the SDK reads them. No key is read. An unreadable file gives no profile.
#[tauri::command]
pub async fn s3_profiles() -> Vec<hold_core::remote::profiles::AwsProfile> {
    use hold_core::remote::profiles::{aws_files, aws_profiles};
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from);
    let (config, credentials) = aws_files(home.as_deref(), |k| std::env::var(k).ok());
    let read = |p: Option<std::path::PathBuf>| p.and_then(|p| std::fs::read_to_string(p).ok());
    let mut profiles = aws_profiles(read(config).as_deref(), read(credentials).as_deref());
    let set = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    if let Some(region) = set("AWS_REGION").or_else(|| set("AWS_DEFAULT_REGION")) {
        for p in &mut profiles {
            p.region = Some(region.clone());
        }
    }
    profiles
}

/// The region of Amazon bucket `bucket`, for « Région » after `s3://bucket` is pasted under
/// « Amazon S3 » (design-ux's (b')): asked without any account, `None` for any failure, never a
/// text.
#[tauri::command]
pub async fn s3_bucket_region(bucket: String) -> Option<String> {
    let asked = move || hold_remote::region::bucket_region(&bucket);
    tauri::async_runtime::spawn_blocking(asked)
        .await
        .ok()
        .flatten()
}

/// Connection `id` as `settings.json` writes it, for Paramètres › Connexions' form, after the
/// changes already queued; `None` for a connection gone. Never a secret.
#[tauri::command]
pub async fn connection_form(app: AppHandle, id: ConnectionId) -> Option<serde_json::Value> {
    tauri::async_runtime::spawn_blocking(move || hub(&app).connection_form(id))
        .await
        .ok()
        .flatten()
}

/// « Créer »: `form`, a connection as `settings.json` writes it without its `id`, saved, and
/// `password`, typed in the form, kept when « Retenir » is ticked; `settings.json` is written
/// before the answer. `forget_server`: the box « Oublier le mot de passe de nas retenu par
/// Windows » ticked. `None`: the form is not a connection, or the hub went.
#[tauri::command]
pub async fn connection_create(
    app: AppHandle,
    form: serde_json::Value,
    password: Option<String>,
    forget_server: bool,
) -> Option<FormAnswer> {
    let draft = connection_draft(&form)?;
    let password = password.map(Secret::new);
    tauri::async_runtime::spawn_blocking(move || {
        hub(&app).connection_create(draft, password, forget_server)
    })
    .await
    .ok()
    .flatten()
}

/// « Appliquer » on connection `id`: the result line, or the refusals under the fields;
/// `password`, typed in the form, kept when « Retenir » is ticked; `forget_server`, as at
/// « Créer ».
#[tauri::command]
pub async fn connection_apply(
    app: AppHandle,
    id: ConnectionId,
    form: serde_json::Value,
    password: Option<String>,
    forget_server: bool,
) -> Option<FormAnswer> {
    let draft = connection_draft(&form)?;
    let password = password.map(Secret::new);
    tauri::async_runtime::spawn_blocking(move || {
        hub(&app).ask(move |core| core.connection_apply_form(id, draft, password, forget_server))
    })
    .await
    .ok()
    .flatten()
}

/// The account Windows keeps a password for, for the server of `form`'s share: the form's box
/// « Oublier le mot de passe de nas retenu par Windows » shows it (PR 5, A); `None`: no box.
#[tauri::command]
pub async fn connection_server_kept(app: AppHandle, form: serde_json::Value) -> Option<String> {
    let draft = connection_draft(&form)?;
    hub(&app).connection_server_kept(&draft)
}

/// « Dupliquer »: the copy's identifier, `None` for a connection gone.
#[tauri::command]
pub async fn connection_duplicate(app: AppHandle, id: ConnectionId) -> Option<ConnectionId> {
    tauri::async_runtime::spawn_blocking(move || {
        hub(&app).ask(move |core| (core.connection_duplicate(id).ok(), Effects::default()))
    })
    .await
    .ok()
    .flatten()
    .flatten()
}

/// `Alt ↑` (`by` = -1) and `Alt ↓` (1) on connection `id`, within its group.
#[tauri::command]
pub fn connection_move(app: AppHandle, id: ConnectionId, by: i32) {
    hub(&app).intent(move |core| {
        core.connection_move(id, by);
        Effects::default()
    });
}

/// Connection `id` dropped in `group` (`None`: those without one) at `index`.
#[tauri::command]
pub fn connection_place(app: AppHandle, id: ConnectionId, group: Option<String>, index: usize) {
    hub(&app).intent(move |core| {
        core.connection_place(id, group.as_deref(), index);
        Effects::default()
    });
}

/// « Nouveau dossier » in `parent` (`None`: the root): its path, empty if the hub went.
#[tauri::command]
pub async fn connection_folder_create(app: AppHandle, parent: Option<String>) -> String {
    tauri::async_runtime::spawn_blocking(move || {
        hub(&app).ask(move |core| {
            (
                core.connection_folder_create(parent.as_deref()),
                Effects::default(),
            )
        })
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// « Renommer » the folder `path` to `name`: `Ok` with its new path, or the refusal under the
/// field.
#[tauri::command]
pub async fn connection_folder_rename(
    app: AppHandle,
    path: String,
    name: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub(&app).ask(move |core| {
            (
                core.connection_folder_rename(&path, &name),
                Effects::default(),
            )
        })
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| Err(String::new()))
}

/// The folder `path` into `parent` (`None`: the root): its new path, `None` when refused.
#[tauri::command]
pub async fn connection_folder_move(
    app: AppHandle,
    path: String,
    parent: Option<String>,
) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub(&app).ask(move |core| {
            (
                core.connection_folder_move(&path, parent.as_deref()),
                Effects::default(),
            )
        })
    })
    .await
    .ok()
    .flatten()
    .flatten()
}

/// « Supprimer le dossier »: what is inside goes up to its parent. Answers once it is done: the
/// view's folds follow then. The view sends it in its intents' queue, after a connection dropped.
#[tauri::command]
pub async fn connection_folder_remove(app: AppHandle, path: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        hub(&app).ask(move |core| {
            core.connection_folder_remove(&path);
            ((), Effects::default())
        })
    })
    .await;
}

/// « Tester » in the form: `form` tried as it is, with `password` typed, else the secret kept.
/// A form that is not a connection: nothing.
#[tauri::command]
pub fn connection_test(app: AppHandle, form: serde_json::Value, password: Option<String>) {
    let Some(draft) = connection_draft(&form) else {
        return;
    };
    let typed = password.filter(|p| !p.is_empty()).map(Secret::new);
    if form_is_saved(&form) {
        hub(&app).intent(move |core| core.connection_test(draft, typed));
    } else {
        hub(&app).intent(move |core| core.connection_test_new(draft, typed));
    }
}

/// The form closed, or a field changed: « Tester » and its line start again.
#[tauri::command]
pub fn connection_test_clear(app: AppHandle) {
    hub(&app).intent(|core| {
        core.connection_test_clear();
        Effects::default()
    });
}

/// The drives' window's « Nouvelle connexion… » (N), « Gérer les connexions… » (G) or F4:
/// Paramètres opens on Connexions there.
#[tauri::command]
pub fn settings_go_connections(app: AppHandle, to: ConnectionsGo) {
    hub(&app).intent(move |core| core.settings_go_connections(to));
}

/// The Settings window went where it was asked (`seq`).
#[tauri::command]
pub fn settings_went(app: AppHandle, seq: u64) {
    hub(&app).intent(move |core| {
        core.settings_went(seq);
        Effects::default()
    });
}
