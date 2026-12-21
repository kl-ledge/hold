//! Hold's main window, created by code with Hold's own frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::webview::PageLoadEvent;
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

/// Paints the page's chrome opaque: Mica was asked for in the URL but Windows refused it.
const MICA_REFUSED: &str = "document.documentElement.dataset.backdrop = 'none'";

/// Creates the main window: no system frame (Hold draws its title bar), transparent so
/// that Mica shows through the title bar and the sidebar, with Windows 11's corners and
/// a frame that follows the theme.
///
/// Whether Windows takes Mica is known only once the window exists, after its page was asked
/// for. When it refuses, the page is told at the end of every load (the first one, and any
/// reload), and at once in case the first load has already ended: one of the two always
/// reaches the loaded page.
pub fn create_main(app: &AppHandle) -> tauri::Result<()> {
    let mica = hold_win::osver::system_backdrops();
    let refused = Arc::new(AtomicBool::new(false));
    let refused_there = refused.clone();
    let window = WebviewWindowBuilder::new(app, MAIN, page(mica))
        .title("Hold")
        .inner_size(1180.0, 760.0)
        .min_inner_size(720.0, 420.0)
        .decorations(false)
        .transparent(true)
        .visible(false)
        .on_page_load(move |window, payload| {
            if payload.event() == PageLoadEvent::Finished && refused_there.load(Ordering::SeqCst) {
                let _ = window.eval(MICA_REFUSED);
            }
        })
        .build()?;
    if !dress(&window, mica) {
        refused.store(true, Ordering::SeqCst);
        let _ = window.eval(MICA_REFUSED);
    }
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
/// leaves the window as Windows draws it. False when Mica was asked for and refused: the
/// page must then paint its chrome opaque.
fn dress(window: &WebviewWindow, mica: bool) -> bool {
    let Ok(hwnd) = window.hwnd() else {
        eprintln!("window: no HWND, frame left as is");
        return !mica;
    };
    let hwnd = hwnd.0 as isize;
    if let Err(e) = set_round_corners(hwnd) {
        eprintln!("window: round corners: {e}");
    }
    frame_theme(window, window.theme().unwrap_or(Theme::Dark));
    if !mica {
        return true;
    }
    match set_backdrop(hwnd, Backdrop::Mica) {
        Ok(applied) => applied,
        Err(e) => {
            eprintln!("window: Mica: {e}");
            false
        }
    }
}

/// Draws the frame and the Mica tint dark or light, as Windows' app theme is.
fn frame_theme(window: &WebviewWindow, theme: Theme) {
    let Ok(hwnd) = window.hwnd() else { return };
    if let Err(e) = set_dark_frame(hwnd.0 as isize, theme == Theme::Dark) {
        eprintln!("window: dark frame: {e}");
    }
}
