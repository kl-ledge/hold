//! Ctrl Maj F5's window (lot 8, « Créer un lien »): the kind chosen, « Créer », « Annuler ».
//! Ctrl Maj F5 itself goes through `act` like the other keys.

use hold_core::links::LinkKind;
use hold_core::state::{Core, Effects};
use tauri::AppHandle;

use super::hub;

/// A kind chosen, in the next snapshot's `link`; a greyed one is not taken.
#[tauri::command]
pub fn link_set_kind(app: AppHandle, id: u64, kind: LinkKind) {
    hub(&app).intent(move |core: &mut Core| {
        core.link_set_kind(id, kind);
        Effects::default()
    });
}

/// « Créer »: the links, in one operation that Ctrl Z undoes; the window closes.
#[tauri::command]
pub fn link_confirm(app: AppHandle, id: u64) {
    hub(&app).intent(move |core| core.link_confirm(id));
}

/// « Annuler », Échap: the window closes, nothing is made.
#[tauri::command]
pub fn link_cancel(app: AppHandle, id: u64) {
    hub(&app).intent(move |core: &mut Core| {
        core.link_cancel(id);
        Effects::default()
    });
}
