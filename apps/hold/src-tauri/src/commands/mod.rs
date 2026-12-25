//! Tauri commands: each hands an intent to the hub ([`Hub::intent`]) or reads from it, and
//! returns. All are `async`, so that they run off the window's thread: an intent may wait
//! for a listing's hand-over to end (see `hold_engine::lister::Lister`).
//!
//! A new command is written in five places: its function here, `generate_handler!` in
//! `main.rs`, the list of `build.rs`, its `allow-…` line in `capabilities/main.json`, and
//! the method of `intents` (or, from lot 3, an exported function) in `src/lib/ipc.ts`.

pub mod act;
pub mod agents;
pub mod drives;
pub mod favorites;
pub mod jumps;
pub mod line;
pub mod navigate;
pub mod ops;
pub mod preview;
pub mod rows;
pub mod search;
pub mod settings;
pub mod tabs;
pub mod update;

#[cfg(test)]
mod allow_list;

use hold_core::snapshot::Snapshot;
use hold_engine::hub::Hub;
use tauri::{AppHandle, Manager, State};

/// The hub, managed by the app since its setup.
pub(crate) fn hub(app: &AppHandle) -> State<'_, Hub> {
    app.state::<Hub>()
}

/// Returns the current snapshot, for the view's first paint.
#[tauri::command]
pub async fn get_snapshot(app: AppHandle) -> Snapshot {
    hub(&app).snapshot()
}
