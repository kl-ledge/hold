//! The command line: a line run (Enter), Tab's names, the « COMMANDES » list.

use tauri::AppHandle;

use super::hub;

/// Enter in the command line: `cd`, a drive, a folder or a program, in the active pane; an
/// empty line opens the entry under the cursor. The line goes into the history.
#[tauri::command]
pub async fn run_command(app: AppHandle, text: String) {
    hub(&app).intent(move |core| core.run_command(&text));
}

/// Tab in the command line: the lines `text` completes to with the names of the active
/// tab's folder, as listed (no disk read), in the list's order.
#[tauri::command]
pub async fn complete(app: AppHandle, text: String) -> Vec<String> {
    hub(&app).complete(&text)
}

/// Ctrl E, Ctrl ↓: the commands run, the most recent first.
#[tauri::command]
pub async fn command_history(app: AppHandle) -> Vec<String> {
    hub(&app).command_history()
}
