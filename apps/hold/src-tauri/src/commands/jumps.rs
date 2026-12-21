//! The folder history popup (Alt ↓) and the quick jump (Ctrl Alt lettre). Opening them, the
//! popup's keys and the quick jump's text are the view's.

use hold_core::jump::JumpFrom;
use hold_core::listing::TabId;
use tauri::AppHandle;

use super::hub;

/// A place of tab `tab`'s history popup, `step` places back (negative) or forward
/// (positive): the tab goes there, its history moved as Alt ← or Alt → would.
#[tauri::command]
pub async fn history_go(app: AppHandle, tab: TabId, step: i32) {
    hub(&app).intent(move |core| core.history_go(tab, step));
}

/// The quick jump's text in tab `tab`: the cursor goes to the first name that starts with
/// it (`from` `first`), or the next or previous one (`next`, `previous`).
#[tauri::command]
pub async fn quick_jump(app: AppHandle, tab: TabId, text: String, from: JumpFrom) {
    hub(&app).intent(move |core| core.quick_jump(tab, &text, from));
}
