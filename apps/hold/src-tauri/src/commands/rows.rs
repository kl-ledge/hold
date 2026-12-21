//! The rows the list shows, a page at a time (ADR 0005).

use hold_core::listing::TabId;
use hold_core::rows::RowsPage;
use hold_core::state::Refusal;
use tauri::AppHandle;

use super::hub;

/// Rows `start..start + count` of tab `tab` at `generation`.
///
/// # Errors
///
/// `stale` when the generation is no longer the tab's: the view asks again with the next
/// snapshot's; `unknownTab` for a tab closed.
#[tauri::command]
pub async fn rows(
    app: AppHandle,
    tab: TabId,
    generation: u64,
    start: u32,
    count: u32,
) -> Result<RowsPage, Refusal> {
    hub(&app).rows(tab, generation, start, count)
}
