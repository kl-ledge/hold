//! La palette de commandes (Ctrl K). Ctrl K itself goes through `act` like the other keys.

use hold_core::keymap::Action;
use hold_core::state::Core;
use tauri::AppHandle;

use super::hub;

/// The palette closes; `ran`: the action chosen in it, that the view runs next.
#[tauri::command]
pub fn palette_close(app: AppHandle, ran: Option<Action>) {
    hub(&app).intent(move |core: &mut Core| core.palette_close(ran));
}
