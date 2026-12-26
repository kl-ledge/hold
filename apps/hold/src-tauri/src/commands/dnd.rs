//! Drag and drop (lot 8, PR 14): the drag picture's words while a drag hovers Hold, a drop onto
//! Hold, and a drag out of Hold to another program.
//!
//! Only the page calls these (PR 15). The files window's drop handler is Hold's own (`drop_in`,
//! decision 211): it hands the page the paths or the content, the place and the keys, and does
//! nothing itself, so a drop does nothing until the page asks (decision 146). All are `async`:
//! `drop_hint`, `content_hint`, `drag_paths` and `row_folder` read the state under its lock,
//! `drop_files` reads the disk, `drop_content` takes what the drop kept, `drag_out` waits for the
//! drag to end, `drag_keys` asks Windows.

use std::path::PathBuf;

use hold_core::dnd::{DragKeys, DropEffect, DropKeys};
use hold_core::listing::TabId;
use hold_core::state::DropHint;
use tauri::{AppHandle, Manager, WebviewWindow};

use super::hub;

/// What the drag picture says while `items` hover tab `tab`, or `into` (a folder of its list or
/// of the sidebar), with `keys` held: « Copier dans Projets », or why the drop is refused.
#[tauri::command]
pub async fn drop_hint(
    app: AppHandle,
    tab: TabId,
    into: Option<PathBuf>,
    items: Vec<PathBuf>,
    keys: DropKeys,
) -> DropHint {
    hub(&app).drop_hint(tab, into, &items, keys)
}

/// What the drag picture says while a text or a picture without files (a browser's) hovers tab
/// `tab`, or `into`: « Coller dans Projets », whatever the keys, or why it is refused (decision 213).
#[tauri::command]
pub async fn content_hint(app: AppHandle, tab: TabId, into: Option<PathBuf>) -> DropHint {
    hub(&app).content_hint(tab, into)
}

/// `paths` dropped onto tab `tab`, or `into`, with `keys` held: copied or moved through the copy
/// queue at once, without a window. Which are folders is read on a thread of the hub's.
#[tauri::command]
pub async fn drop_files(
    app: AppHandle,
    tab: TabId,
    into: Option<PathBuf>,
    paths: Vec<PathBuf>,
    keys: DropKeys,
) {
    hub(&app).drop_files(tab, into, paths, keys);
}

/// The text or picture the last drop without files brought (a browser's: decision 212), dropped
/// onto tab `tab`, or `into`: written as Ctrl V writes it. Nothing when it was taken already.
#[tauri::command]
pub async fn drop_content(app: AppHandle, tab: TabId, into: Option<PathBuf>) {
    if let Some(content) = app.state::<crate::drop_in::Dropped>().take() {
        hub(&app).drop_content(tab, into, content);
    }
}

/// Drags `paths` out of the window, the button still held: returns once they are dropped, with
/// what the place dropped on did, or `None` (Échap, a program that refuses them, the button up
/// again). The page asks it once the pointer has gone 4 px from an entry already selected.
#[tauri::command]
pub async fn drag_out(window: WebviewWindow, paths: Vec<PathBuf>) -> Option<DropEffect> {
    let owner = window.hwnd().ok()?.0 as isize;
    let dragged =
        tauri::async_runtime::spawn_blocking(move || hold_win::dnd::drag_out(owner, paths));
    // (a data object the shell would not make: nothing is dragged, as Explorer does nothing)
    dragged.await.ok()?.ok()?
}

/// Ctrl, Shift, Alt and the secondary button as they are held now: the page asks at each step
/// of a drag over Hold, since its own events do not carry them while Windows drags, and keeps
/// the last for the drop (decision 158).
#[tauri::command]
pub async fn drag_keys() -> DragKeys {
    hold_win::dnd::drag_keys()
}

/// The paths a drag pressed on row `row` of tab `tab`'s list drawn at `generation` takes out of
/// Hold: the marked entries when the row is one of them; none for an older generation or a row
/// not taken, and then the page does not drag (decision 156).
#[tauri::command]
pub async fn drag_paths(app: AppHandle, tab: TabId, generation: u64, row: u32) -> Vec<PathBuf> {
    hub(&app).drag_paths(tab, generation, row)
}

/// The folder a drag hovering row `row` of tab `tab`'s list drawn at `generation` drops into:
/// a folder's path, the parent folder for `..`; `None` for a file or an older generation
/// (decision 157).
#[tauri::command]
pub async fn row_folder(app: AppHandle, tab: TabId, generation: u64, row: u32) -> Option<PathBuf> {
    hub(&app).row_folder(tab, generation, row)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// The sources under `folder` (with `ext`) that hold `needle`.
    fn holding(folder: &Path, ext: &[&str], needle: &str, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).expect("a folder of the sources") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                holding(&path, ext, needle, found);
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !ext.iter().any(|e| name.ends_with(e)) || name.contains(".test.") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("source");
            if text.contains(needle) {
                found.push(path.display().to_string());
            }
        }
    }

    /// The page's listener is the only switch (decisions 146, 211): Tauri's drop handler is off
    /// on both windows and nothing listens to its event, in Rust (the window's event of that
    /// name) or in the page (its listener, its `tauri://` events); only `DragDrop` listens to
    /// Hold's own (`drop_in`), so a drop does only what its picture said. Its own tests
    /// (`views/DragDrop.test.tsx`) say what it does.
    #[test]
    fn only_the_page_s_drag_drop_view_listens_to_a_drop() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        // (the words split, or this file would hold them)
        let rust_event = ["Drag", "Drop"].concat();
        let mut found = Vec::new();
        holding(
            &root.join("src"),
            &[".rs"],
            &format!("WindowEvent::{rust_event}"),
            &mut found,
        );
        holding(
            &root.join("src"),
            &[".rs"],
            &format!("{rust_event}Event"),
            &mut found,
        );
        assert!(found.is_empty(), "a listener in Rust: {found:?}");
        let page = root.join("../src");
        holding(&page, &[".ts", ".tsx"], "tauri://drag", &mut found);
        // (and by their constants, `TauriEvent.DRAG_DROP` and its kin)
        holding(&page, &[".ts", ".tsx"], "DRAG_DROP", &mut found);
        holding(&page, &[".ts", ".tsx"], "TauriEvent.DRAG", &mut found);
        assert!(found.is_empty(), "Tauri's drop events by name: {found:?}");
        holding(
            &page,
            &[".ts", ".tsx"],
            &format!("on{rust_event}Event"),
            &mut found,
        );
        assert!(found.is_empty(), "Tauri's drop listener: {found:?}");
        holding(&page, &[".ts", ".tsx"], "\"hold-drop\"", &mut found);
        let listeners: Vec<String> = found
            .iter()
            .map(|f| f.replace('\\', "/"))
            .map(|f| f.rsplit("/src/").next().unwrap_or_default().to_string())
            .collect();
        assert_eq!(listeners, ["views/DragDrop.tsx"], "the page's listeners");
        // the Settings window keeps Tauri's handler off: a drop there never reaches files; the
        // files window too, where Hold's own takes its place
        let settings = include_str!("../settings_window.rs");
        assert!(settings.contains(".disable_drag_drop_handler()"));
        let files = include_str!("../window.rs");
        assert!(files.contains(".disable_drag_drop_handler()"));
        assert!(files.contains("drop_in::listen("));
        assert!(include_str!("../drop_in.rs").contains("pub const EVENT: &str = \"hold-drop\";"));
    }
}
