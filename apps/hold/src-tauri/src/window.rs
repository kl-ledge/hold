//! Hold's main window, created by code with Hold's own frame.

use hold_core::settings::WindowPlace;
use tauri::window::Color;
use tauri::{
    AppHandle, PhysicalPosition, PhysicalSize, Theme, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use hold_win::window::{set_dark_frame, set_round_corners};

/// Label of Hold's only window; `capabilities/main.json` grants it Hold's commands.
pub const MAIN: &str = "main";

/// The page's background before the page paints, as the theme's `--at-pane`
/// (`styles/tokens.css`): no white flash at start, nor when the theme changes.
fn pane_colour(theme: Theme) -> Color {
    match theme {
        Theme::Light => Color(0xfb, 0xf7, 0xf1, 0xff),
        _ => Color(0x22, 0x1f, 0x1b, 0xff),
    }
}

/// Creates the main window: opaque, without the system's frame (Hold draws its title bar),
/// with Windows 11's corners and a frame that follows the theme.
///
/// It opens where it was closed (`place`), if that is still on a screen.
pub fn create_main(app: &AppHandle, place: Option<WindowPlace>) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Hold")
        .inner_size(1180.0, 760.0)
        .min_inner_size(720.0, 420.0)
        .decorations(false)
        .transparent(false)
        .background_color(pane_colour(Theme::Dark))
        .visible(false)
        // WebView2's own keys (F5, Ctrl F, Ctrl P, Ctrl R…) and Ctrl +/−/wheel zoom never act:
        // `AreBrowserAcceleratorKeysEnabled` and `IsZoomControlEnabled` off. The page still gets
        // every key, and `keyboard.ts` turns it into Hold's actions.
        .browser_accelerator_keys(false)
        .zoom_hotkeys_enabled(false)
        .build()?;
    dress(&window);
    if let Some(place) = place {
        put(&window, place);
    }
    window.show()?;
    let follower = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::ThemeChanged(theme) = event {
            follow_theme(&follower, *theme);
        }
    });
    Ok(window)
}

/// The most of a window that may lie off every screen for it to come back where it was:
/// at least this much of it must be on one.
const MIN_VISIBLE: i64 = 64;

/// Whether enough of `place` lies on one of `screens` (position and size, physical pixels).
fn on_a_screen(place: &WindowPlace, screens: &[(i32, i32, u32, u32)]) -> bool {
    screens.iter().any(|&(x, y, w, h)| {
        let left = i64::from(place.x).max(i64::from(x));
        let right = (i64::from(place.x) + i64::from(place.width)).min(i64::from(x) + i64::from(w));
        let top = i64::from(place.y).max(i64::from(y));
        let bottom =
            (i64::from(place.y) + i64::from(place.height)).min(i64::from(y) + i64::from(h));
        right - left >= MIN_VISIBLE && bottom - top >= MIN_VISIBLE
    })
}

/// Puts the hidden window back where it was closed, maximized if it was; left where Windows
/// puts it when that place is off every screen now.
fn put(window: &WebviewWindow, place: WindowPlace) {
    let screens: Vec<_> = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            (
                m.position().x,
                m.position().y,
                m.size().width,
                m.size().height,
            )
        })
        .collect();
    if !on_a_screen(&place, &screens) {
        return;
    }
    let _ = window.set_position(PhysicalPosition::new(place.x, place.y));
    let _ = window.set_size(PhysicalSize::new(place.width, place.height));
    if place.maximized {
        let _ = window.maximize();
    }
}

/// Where the window is now, to open there next time. A minimized window keeps `previous`;
/// a maximized one keeps the rectangle it had before, when known.
pub fn place_of(window: &WebviewWindow, previous: Option<WindowPlace>) -> Option<WindowPlace> {
    if window.is_minimized().unwrap_or(false) {
        return previous;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized && let Some(previous) = previous {
        return Some(WindowPlace {
            maximized: true,
            ..previous
        });
    }
    let position = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    Some(WindowPlace {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized,
    })
}

/// Puts the corners and the frame's theme on the window. A failure is logged and leaves the
/// window as Windows draws it.
fn dress(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        eprintln!("window: no HWND, frame left as is");
        return;
    };
    if let Err(e) = set_round_corners(hwnd.0 as isize) {
        eprintln!("window: round corners: {e}");
    }
    follow_theme(window, window.theme().unwrap_or(Theme::Dark));
}

/// Draws the frame dark or light, and the page's background, as Windows' app theme is; the
/// right-click menus opened from then on follow it too.
fn follow_theme(window: &WebviewWindow, theme: Theme) {
    hold_win::menu_theme::set_wanted(Some(theme == Theme::Dark));
    let _ = window.set_background_color(Some(pane_colour(theme)));
    let Ok(hwnd) = window.hwnd() else { return };
    if let Err(e) = set_dark_frame(hwnd.0 as isize, theme == Theme::Dark) {
        eprintln!("window: dark frame: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: i32, y: i32) -> WindowPlace {
        WindowPlace {
            x,
            y,
            width: 1180,
            height: 760,
            maximized: false,
        }
    }

    #[test]
    fn a_window_comes_back_only_onto_a_screen() {
        let screens = [(0, 0, 2560, 1440), (2560, 0, 1920, 1080)];
        assert!(on_a_screen(&place(100, 100), &screens));
        assert!(
            on_a_screen(&place(3000, 200), &screens),
            "the second screen"
        );
        assert!(
            on_a_screen(&place(-1100, 0), &screens),
            "80 px still on the first"
        );
        assert!(!on_a_screen(&place(-1150, 0), &screens), "30 px only");
        assert!(!on_a_screen(&place(5000, 0), &screens), "a screen gone");
        assert!(!on_a_screen(&place(100, 100), &[]));
    }
}
