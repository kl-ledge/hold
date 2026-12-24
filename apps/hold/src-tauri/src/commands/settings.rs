//! The Settings window (lot 6): a setting changed is applied and saved at once, and the
//! bottom line's « Annuler » puts back the value it replaced. `Ctrl ,` and the files
//! window's gear button open it through `act` (`Action::Settings`).

use std::path::PathBuf;

use hold_core::favorites::FavoriteEdit;
use hold_core::keymap::{Action, KeyResolve, KeyScheme, KeyTry};
use hold_core::settings::ColumnId;
use hold_core::state::{SettingChange, SettingsFile, UiScaleStep};
use tauri::AppHandle;

use super::hub;

/// One setting changed in the Settings window, `{ key, value }`.
#[tauri::command]
pub async fn settings_apply(app: AppHandle, change: SettingChange) {
    hub(&app).intent(move |core| core.apply_setting(change));
}

/// A change made in Paramètres › Favoris, `{ op, … }`: saved at once, and Annuler puts the
/// list back.
#[tauri::command]
pub async fn favorite_edit(app: AppHandle, edit: FavoriteEdit) {
    hub(&app).intent(move |core| core.favorite_edit(edit));
}

/// « Annuler » in the bottom line: the last change undone.
#[tauri::command]
pub async fn settings_undo(app: AppHandle) {
    hub(&app).intent(|core| core.undo_setting());
}

/// `Ctrl =`, `Ctrl -` and `Ctrl 0` in the Settings window: « Taille de l'interface » one
/// step from the state's own value, as the files window's `act` does; Annuler undoes it.
#[tauri::command]
pub async fn ui_scale_step(app: AppHandle, step: UiScaleStep) {
    hub(&app).intent(move |core| core.ui_scale_step(step));
}

/// « Fichiers » in the Settings window's title bar: the files window to the front.
#[tauri::command]
pub async fn files_focus(app: AppHandle) {
    crate::settings_window::focus_files(&app);
}

/// « Ouvrir settings.json »: the file opens in F4's editor (`editor`), Notepad when none is
/// set. A failure goes to the log, nothing more: the banner stays as it is.
#[tauri::command]
pub async fn settings_open_file(app: AppHandle) {
    let Some(file) = crate::app::settings_dir().map(|d| d.join("settings.json")) else {
        return;
    };
    let editor = hub(&app).settings().editor;
    let _ = tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = hold_win::launch::edit(editor.as_deref(), &file) {
            let line = format!("settings: settings.json not opened: {}", e.message);
            crate::update::log(&app, &line);
        }
    })
    .await;
}

/// « Ouvrir le dossier »: Explorer opens on the folder of the file set aside, the file
/// selected. The path is the state's (`SettingsFile::SetAside`), never the view's; nothing
/// happens when the file is no longer set aside.
#[tauri::command]
pub async fn settings_show_backup(app: AppHandle) {
    let SettingsFile::SetAside { backup } = hub(&app).snapshot().settings.file else {
        return;
    };
    let _ = tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = hold_win::open::show_in_folder(std::path::Path::new(&backup)) {
            let line = format!("settings: the file set aside not shown: {e}");
            crate::update::log(&app, &line);
        }
    })
    .await;
}

/// Réessayer (« Les réglages ne peuvent pas être enregistrés »): the settings saved now,
/// without waiting for the settings thread's next second. `true` when saved (or nothing
/// left to save): the banner goes with the next snapshot; `false`: it stays, with this
/// failure's reason, and the thread goes on trying each second.
#[tauri::command]
pub async fn settings_save_now(app: AppHandle) -> bool {
    tauri::async_runtime::spawn_blocking(move || hub(&app).settings_save_now())
        .await
        .unwrap_or(false)
}

/// « Ouvrir le dossier » of the banner of the settings not saved: Explorer opens on
/// `settings.json`'s folder, the file selected; on the folder alone when the file is not
/// there, and on the folder above (`%APPDATA%`) when the folder is gone. The path is the
/// hub's, never the view's; a failure goes to the log only.
#[tauri::command]
pub async fn settings_show_file(app: AppHandle) {
    let Some(file) = hub(&app).settings_path() else {
        return;
    };
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let shown = if file.exists() {
            hold_win::open::show_in_folder(&file)
        } else {
            let folder = file.parent().filter(|d| d.is_dir());
            match folder.or_else(|| file.parent().and_then(std::path::Path::parent)) {
                Some(dir) => hold_win::open::open_with_default(dir).map_err(|e| format!("{e:?}")),
                None => Err("no folder".into()),
            }
        };
        if let Err(e) = shown {
            crate::update::log(&app, &format!("settings: settings.json not shown: {e}"));
        }
    })
    .await;
}

/// A column's width, pulled by its header in the pane: kept and saved, said nowhere.
#[tauri::command]
pub async fn column_width(app: AppHandle, id: ColumnId, width: u32) {
    hub(&app).intent(move |core| core.column_width(id, width));
}

/// Paramètres › Raccourcis clavier: what `keys` given to `action`'s combination `slot` would
/// do (free, taken, refused). Read under the lock; nothing changes.
#[tauri::command]
pub async fn keymap_try(app: AppHandle, action: Action, slot: u8, keys: String) -> KeyTry {
    hub(&app).keymap_try(action, slot, &keys)
}

/// A combination given to `action`'s `slot` (`None`: taken away), saved at once.
#[tauri::command]
pub async fn keymap_set(
    app: AppHandle,
    action: Action,
    slot: u8,
    keys: Option<String>,
    resolve: KeyResolve,
) {
    hub(&app).intent(move |core| core.keymap_set(action, slot, keys, resolve));
}

/// A line back to its scheme's keys, or every change gone (`None`, « Tout rétablir »).
#[tauri::command]
pub async fn keymap_reset(app: AppHandle, action: Option<Action>) {
    hub(&app).intent(move |core| core.keymap_reset(action));
}

/// « Retirer ces entrées »: the entries of `keymap` this Hold did not understand taken out of
/// `settings.json`, the rest kept as written.
#[tauri::command]
pub async fn keymap_drop_unread(app: AppHandle) {
    hub(&app).intent(move |core| core.keymap_drop_unread());
}

/// The scheme chosen, the changes kept or given up.
#[tauri::command]
pub async fn keymap_scheme(app: AppHandle, scheme: KeyScheme, keep: bool) {
    hub(&app).intent(move |core| core.keymap_scheme(scheme, keep));
}

/// « Exporter… »: written to the path chosen in Windows' Save dialog, off the window's
/// thread.
#[tauri::command]
pub async fn keymap_export(app: AppHandle, path: PathBuf) {
    hub(&app).intent(move |core| core.keymap_export(path));
}

/// « Importer… »: the file chosen read off the window's thread, then its preview.
#[tauri::command]
pub async fn keymap_preview(app: AppHandle, path: PathBuf) {
    hub(&app).intent(move |core| core.keymap_preview(path));
}

/// « Importer » in the preview: the file read again, its scheme and changes in place of the
/// user's.
#[tauri::command]
pub async fn keymap_import(app: AppHandle, path: PathBuf) {
    hub(&app).intent(move |core| core.keymap_import(path));
}

#[cfg(test)]
mod tests {
    /// A failure of these commands goes to Hold's log (`update::log`): standard error goes
    /// nowhere in the published build (`windows_subsystem = "windows"`).
    #[test]
    fn failures_go_to_the_log_not_to_standard_error() {
        let source = include_str!("settings.rs");
        let code = &source[..source.find("#[cfg(test)]").expect("tests module")];
        assert!(
            !code.contains(concat!("eprint", "ln!")),
            "a command of settings.rs writes to standard error"
        );
        assert_eq!(code.matches("crate::update::log(").count(), 3);
    }
}
