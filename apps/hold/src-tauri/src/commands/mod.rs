//! Tauri commands: each hands an intent to the hub ([`Hub::intent`]) or reads from it, and
//! returns.
//!
//! One that queues an intent is a plain `fn`: Tauri runs it on the window's thread, as it
//! arrives, and the hub only queues it. As an `async fn` it would be a task of its own, and two
//! tasks may run in the other order. The page sends these one at a time (`intent` in
//! `src/lib/intentOrder.ts`), since WebView2 may also swap two requests on their way. Every other
//! command is `async`, off the window's thread: it reads the state, whose lock an intent may hold
//! for long, or waits for the disk. `order.rs` checks both.
//!
//! A new command is written in five places: its function here, `generate_handler!` in
//! `main.rs`, the list of `build.rs`, its `allow-…` line in `capabilities/main.json`, and
//! the method of `intents` (or, from lot 3, an exported function) in `src/lib/ipc.ts`.

pub mod act;
pub mod agents;
pub mod bastions;
pub mod compare;
pub mod compare_files;
pub mod disk_usage;
pub mod dnd;
pub mod drives;
pub mod duplicates;
pub mod favorites;
pub mod groups;
pub mod jumps;
pub mod line;
pub mod links;
pub mod multi_rename;
pub mod navigate;
pub mod ops;
pub mod palette;
pub mod preview;
pub mod remote;
pub mod rows;
pub mod search;
pub mod settings;
pub mod shortcuts;
pub mod tabs;
pub mod tags;
pub mod update;
pub mod whats_new;

#[cfg(test)]
mod allow_list;
#[cfg(test)]
mod order;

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
