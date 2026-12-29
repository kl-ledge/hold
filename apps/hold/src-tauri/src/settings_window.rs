//! The Settings window (lot 6, decision 2): a second window, one at a time, that renders the
//! same snapshot as the files window (`index.html?window=settings`).
//!
//! 1280 × 800 at its first opening, in the middle of the files window's screen; where it was
//! closed afterwards (`settingsWindow` in `settings.json`). 960 × 640 at least, no maximize
//! button. A second request brings it to the front.

use hold_core::settings::WindowPlace;
use hold_engine::hub::Hub;
use tauri::{
    AppHandle, Manager, PhysicalPosition, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

use crate::window::{MAIN, dress, follow_scale, follow_theme, pane_colour, place_of, put};

/// Label of the Settings window; `capabilities/settings.json` grants it its commands.
pub const SETTINGS: &str = "settings";

/// Its inside at its first opening, at 100 %.
const FIRST_SIZE: (f64, f64) = (1280.0, 800.0);

/// The least its inside is, at 100 %.
pub(crate) const MIN_SIZE: (f64, f64) = (960.0, 640.0);

/// Held from the look for the window to its making: two requests close together (Ctrl ,
/// held down) make one window, the second finding it.
static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Opens the Settings window, or brings it to the front. `theme` is the one Hold wears
/// (`None`: Windows'). Call it off the window's thread: it waits for the window to be made.
pub fn open(app: &AppHandle, theme: Option<Theme>) -> tauri::Result<()> {
    one_window(
        || app.get_webview_window(SETTINGS),
        |window| {
            let _ = window.unminimize();
            window.show()?;
            window.set_focus()
        },
        || make(app, theme),
    )
}

/// One window at a time: under [`OPENING`], the window `find` gives is brought to the
/// `front`, or one is made. Two requests close together make one window and bring it to
/// the front once.
fn one_window<W>(
    find: impl Fn() -> Option<W>,
    front: impl FnOnce(&W) -> tauri::Result<()>,
    make: impl FnOnce() -> tauri::Result<()>,
) -> tauri::Result<()> {
    let _opening = OPENING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match find() {
        Some(window) => front(&window),
        None => make(),
    }
}

/// Makes the Settings window, shows it and follows it.
fn make(app: &AppHandle, theme: Option<Theme>) -> tauri::Result<()> {
    let hub = app.state::<Hub>();
    let kept = hub.settings().settings_window;
    let window = WebviewWindowBuilder::new(
        app,
        SETTINGS,
        WebviewUrl::App("index.html?window=settings".into()),
    )
    .title("Paramètres")
    .inner_size(FIRST_SIZE.0, FIRST_SIZE.1)
    .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
    .maximizable(false)
    .decorations(false)
    .transparent(false)
    .theme(theme)
    .background_color(pane_colour(theme.unwrap_or(Theme::Dark)))
    .visible(false)
    // (as the files window: WebView2's own keys and zoom never act)
    .browser_accelerator_keys(false)
    .zoom_hotkeys_enabled(false)
    // Favoris' rows are dragged with HTML5's drag and drop, which WebView2 only gives once Tauri's own handler is off
    // (this window takes no files dropped from Explorer)
    .disable_drag_drop_handler()
    // (« Quoi de neuf » opened again from À propos)
    .on_web_resource_request(crate::clips::by_range)
    .build()?;
    // (« Taille de l'interface » before it shows, as the files window)
    let zoom = crate::publish::zoom_of(hub.snapshot().theme.ui_scale);
    let _ = window.set_zoom(zoom);
    dress(&window);
    match kept {
        // (it has no maximize button: a place kept maximized by hand opens as it was before)
        Some(place) => put(
            &window,
            Some(WindowPlace {
                maximized: false,
                ..place
            }),
            MIN_SIZE,
        ),
        None => {
            centre_on_files(app, &window);
            put(&window, None, MIN_SIZE);
        }
    }
    follow_scale(&window, MIN_SIZE, zoom);
    window.show()?;
    let _ = window.set_focus();
    let handle = app.clone();
    let follower = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::ThemeChanged(theme) => follow_theme(&follower, *theme),
        // (no disk here: the place goes to the state, which the hub writes on a worker)
        WindowEvent::CloseRequested { .. } => {
            let hub = handle.state::<Hub>();
            let place = place_of(&follower, hub.settings().settings_window);
            hub.intent(move |core| {
                if let Some(place) = place {
                    core.set_settings_window(place);
                }
                core.settings_window_open(false)
            });
        }
        _ => {}
    });
    hub.intent(|core| core.settings_window_open(true));
    Ok(())
}

/// Where the Settings window is now, if it is open: the files window keeps it as it closes.
pub fn place_now(app: &AppHandle, previous: Option<WindowPlace>) -> Option<WindowPlace> {
    app.get_webview_window(SETTINGS)
        .and_then(|w| place_of(&w, previous))
}

/// Brings the files window to the front (« Fichiers » of the Settings window's title bar).
pub fn focus_files(app: &AppHandle) {
    if let Some(main) = app.get_webview_window(MAIN) {
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

/// Puts the hidden window in the middle of what the taskbar leaves of the files window's
/// screen.
fn centre_on_files(app: &AppHandle, window: &WebviewWindow) {
    let screen = app
        .get_webview_window(MAIN)
        .and_then(|m| m.current_monitor().ok().flatten());
    let (Some(screen), Ok(size)) = (screen, window.outer_size()) else {
        return;
    };
    let area = screen.work_area();
    let middle = |from: i32, room: u32, long: u32| {
        from.saturating_add_unsigned(room.saturating_sub(long) / 2)
    };
    let _ = window.set_position(PhysicalPosition::new(
        middle(area.position.x, area.size.width, size.width),
        middle(area.position.y, area.size.height, size.height),
    ));
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::one_window;

    /// A second request to open the Settings window, close behind the first (Ctrl , held
    /// down), makes no second window: the one made is brought to the front (the plan's
    /// `settings_open_twice_focuses`).
    #[test]
    fn settings_open_twice_focuses() {
        let window: Arc<Mutex<Option<u32>>> = Arc::default();
        let made = Arc::new(AtomicUsize::new(0));
        let fronted = Arc::new(AtomicUsize::new(0));
        let open = || {
            let (window, made, fronted) = (window.clone(), made.clone(), fronted.clone());
            move || {
                one_window(
                    || *window.lock().unwrap(),
                    |_| {
                        fronted.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    },
                    || {
                        // (making it takes a while: the second request comes meanwhile)
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        made.fetch_add(1, Ordering::SeqCst);
                        *window.lock().unwrap() = Some(1);
                        Ok(())
                    },
                )
                .unwrap();
            }
        };
        let first = std::thread::spawn(open());
        std::thread::sleep(std::time::Duration::from_millis(20));
        let second = std::thread::spawn(open());
        first.join().unwrap();
        second.join().unwrap();
        assert_eq!(made.load(Ordering::SeqCst), 1, "one window");
        assert_eq!(
            fronted.load(Ordering::SeqCst),
            1,
            "the second brings it to the front"
        );
    }
}
