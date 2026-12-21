//! Hold's main window, created by code with Hold's own frame.

use tauri::{AppHandle, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use hold_win::window::{Backdrop, set_backdrop, set_dark_frame, set_round_corners};

/// Label of Hold's only window; `capabilities/main.json` grants it Hold's commands.
pub const MAIN: &str = "main";

/// The page's URL. `backdrop=mica` tells the views that Mica is behind the window, so
/// that the title bar and the sidebar let it through; without it they stay opaque.
fn page(mica: bool) -> WebviewUrl {
    WebviewUrl::App(
        if mica {
            "index.html?backdrop=mica"
        } else {
            "index.html"
        }
        .into(),
    )
}

/// Creates the main window: no system frame (Hold draws its title bar), transparent so
/// that Mica shows through the title bar and the sidebar, with Windows 11's corners and
/// a frame that follows the theme.
pub fn create_main(app: &AppHandle) -> tauri::Result<()> {
    let mica = hold_win::osver::system_backdrops();
    let window = WebviewWindowBuilder::new(app, MAIN, page(mica))
        .title("Hold")
        .inner_size(1180.0, 760.0)
        .min_inner_size(720.0, 420.0)
        .decorations(false)
        .transparent(true)
        .visible(false)
        .build()?;
    dress(&window, mica);
    window.show()?;
    let follower = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::ThemeChanged(theme) = event {
            frame_theme(&follower, *theme);
        }
    });
    Ok(())
}

/// Puts the corners, the frame's theme and Mica on the window. A failure is logged and
/// leaves the window as Windows draws it; a failed Mica also tells the page, which then
/// paints its chrome opaque.
fn dress(window: &WebviewWindow, mica: bool) {
    let Ok(hwnd) = window.hwnd() else {
        eprintln!("window: no HWND, frame left as is");
        return;
    };
    let hwnd = hwnd.0 as isize;
    if let Err(e) = set_round_corners(hwnd) {
        eprintln!("window: round corners: {e}");
    }
    frame_theme(window, window.theme().unwrap_or(Theme::Dark));
    if mica && let Err(e) = set_backdrop(hwnd, Backdrop::Mica) {
        eprintln!("window: Mica: {e}");
        let _ = window.eval("document.documentElement.dataset.backdrop = 'none'");
    }
}

/// Draws the frame and the Mica tint dark or light, as Windows' app theme is.
fn frame_theme(window: &WebviewWindow, theme: Theme) {
    let Ok(hwnd) = window.hwnd() else { return };
    if let Err(e) = set_dark_frame(hwnd.0 as isize, theme == Theme::Dark) {
        eprintln!("window: dark frame: {e}");
    }
}
