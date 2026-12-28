//! The toolbar of the shortcuts, under the title bar.

use hold_core::shortcuts::{Program, ShortcutEdit};
use hold_core::state::ShortcutPreview;
use tauri::AppHandle;

use super::hub;

/// A click on the program `at` of list `rev`: launched with what the panes show, or
/// « … est introuvable ».
#[tauri::command]
pub fn shortcut_run(app: AppHandle, rev: u32, at: usize) {
    hub(&app).intent(move |core| core.shortcut_run(rev, at));
}

/// Opens « Ajouter un raccourci », before the entry `before`, on the program `file` dropped on
/// the bar if any; or « Modifier le raccourci » on the program `at`.
#[tauri::command]
pub fn shortcut_form(
    app: AppHandle,
    rev: u32,
    at: Option<usize>,
    before: Option<usize>,
    file: Option<String>,
) {
    hub(&app).intent(move |core| core.shortcut_form(rev, at, before, file));
}

/// « Annuler » or Échap in a window of the shortcuts.
#[tauri::command]
pub fn shortcut_close(app: AppHandle) {
    hub(&app).intent(|core| core.shortcut_close());
}

/// A shortcut added, changed, moved or taken out of list `rev`.
#[tauri::command]
pub fn shortcut_edit(app: AppHandle, rev: u32, edit: ShortcutEdit) {
    hub(&app).intent(move |core| core.shortcut_edit(rev, edit));
}

/// « Icônes et noms » or « Icônes seules ».
#[tauri::command]
pub fn shortcut_names(app: AppHandle, on: bool) {
    hub(&app).intent(move |core| core.shortcut_names(on));
}

/// The command of the program being written, as it would run now.
#[tauri::command]
pub async fn shortcut_preview(app: AppHandle, program: Program) -> ShortcutPreview {
    hub(&app).shortcut_preview(&program)
}
