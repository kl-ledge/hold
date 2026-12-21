//! Hold's main window, created by code with Hold's own frame.

use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};

/// Label of Hold's only window; `capabilities/main.json` grants it Hold's commands.
pub const MAIN: &str = "main";

/// Creates the main window: no system frame (Hold draws its title bar), transparent so
/// that the backdrop shows through the title bar and the sidebar.
pub fn create_main(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Hold")
        .inner_size(1180.0, 760.0)
        .min_inner_size(720.0, 420.0)
        .decorations(false)
        .transparent(true)
        .build()?;
    Ok(())
}
