//! Hold's main window, created by code with Hold's own frame; shown at once, or later when Hold was
//! started for an agent ([`Stage`]).

use std::sync::atomic::{AtomicU8, Ordering};

use hold_core::settings::WindowPlace;
use hold_engine::hub::Hub;
use tauri::window::Color;
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Theme, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use hold_win::window::{
    flash, is_front, restore, set_dark_frame, set_round_corners, show_minimized,
};

/// Label of the files window; `capabilities/main.json` grants it Hold's commands.
pub const MAIN: &str = "main";

/// The least the files window's inside is, at 100 %.
pub(crate) const MIN_SIZE: (f64, f64) = (720.0, 420.0);

/// The page's background before the page paints, as the theme's `--at-pane`
/// (`styles/tokens.css`): no white flash at start, nor when the theme changes.
pub(crate) fn pane_colour(theme: Theme) -> Color {
    match theme {
        Theme::Light => Color(0xfb, 0xf7, 0xf1, 0xff),
        _ => Color(0x22, 0x1f, 0x1b, 0xff),
    }
}

/// How far the files window has come on the screen. It only goes forward, but from
/// [`Closing`](Self::Closing) back to where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Stage {
    /// It never showed: Hold runs for agents, and closes by itself.
    Hidden,
    /// An agent's question brought it, minimized; the person has not opened it.
    Called,
    /// The person has it.
    Open,
    /// Nobody opened it, and Hold closes by itself: it does not open any more.
    Closing,
}

/// The one place where showing the window and closing by itself are decided: whoever changes it
/// first has it.
static STAGE: AtomicU8 = AtomicU8::new(Stage::Hidden as u8);

fn at(stage: Stage) -> bool {
    STAGE.load(Ordering::SeqCst) == stage as u8
}

/// From `from` to `to`; false when the window is not at `from` any more.
fn moves(from: Stage, to: Stage) -> bool {
    STAGE
        .compare_exchange(from as u8, to as u8, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

/// Whether the person never had the window: hidden, or minimized by a question and left there.
pub fn never_opened() -> bool {
    !at(Stage::Open)
}

/// Hold is to close by itself: where the window was until then, for [`stays`]; `None` if the person
/// has it. From then on it does not open.
pub fn leaves() -> Option<Stage> {
    [Stage::Hidden, Stage::Called]
        .into_iter()
        .find(|stage| moves(*stage, Stage::Closing))
}

/// Hold does not close by itself after all: the window is where it `was`; opened meanwhile from the
/// taskbar, which nothing heard, it goes on from there.
pub fn stays(app: &AppHandle, was: Stage) {
    moves(Stage::Closing, was);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = handle.get_webview_window(MAIN)
            && opened_from_taskbar(&window)
        {
            open_called(&window);
        }
    });
}

/// Whether the window a question called is on the screen, and Hold did not hear of it yet.
fn opened_from_taskbar(window: &WebviewWindow) -> bool {
    at(Stage::Called)
        && window.is_visible().unwrap_or(false)
        && !window.is_minimized().unwrap_or(true)
}

/// Creates the main window: opaque, without the system's frame (Hold draws its title bar),
/// with Windows 11's corners and a frame that follows the theme.
///
/// It opens where it was closed (`place`), whole on a screen ([`fitted`]). When it is not to be
/// `shown`, nothing of it is on the screen nor in the taskbar and the keyboard stays where it is;
/// [`to_front`] or [`call`] shows it later, where it was closed too.
///
/// It wears the theme the state has now (a theme chosen in Paramètres); a later one comes with
/// the snapshots (`publish.rs`, `wear`).
pub fn create_main(
    app: &AppHandle,
    place: Option<WindowPlace>,
    shown: bool,
) -> tauri::Result<WebviewWindow> {
    let look = app.state::<Hub>().snapshot().theme;
    let theme = crate::publish::theme_of(look.theme);
    let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Hold")
        .inner_size(1180.0, 760.0)
        .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
        .decorations(false)
        .transparent(false)
        .theme(theme)
        .background_color(pane_colour(theme.unwrap_or(Theme::Dark)))
        .visible(false)
        .focused(shown)
        // WebView2's own keys (F5, Ctrl F, Ctrl P, Ctrl R…) and Ctrl +/−/wheel zoom never act:
        // `AreBrowserAcceleratorKeysEnabled` and `IsZoomControlEnabled` off. The page still gets
        // every key, and `keyboard.ts` turns it into Hold's actions.
        .browser_accelerator_keys(false)
        .zoom_hotkeys_enabled(false)
        // (Tauri's drop handler takes only files: Hold's own takes its place, `drop_in`)
        .disable_drag_drop_handler()
        // (« Quoi de neuf » at start)
        .on_web_resource_request(crate::clips::by_range)
        .build()?;
    crate::drop_in::listen(&window);
    // (« Taille de l'interface » before it shows; a later one comes with the snapshots)
    let _ = window.set_zoom(crate::publish::zoom_of(look.ui_scale));
    dress(&window);
    if shown {
        STAGE.store(Stage::Open as u8, Ordering::SeqCst);
        settle(&window, place);
        window.show()?;
    }
    let follower = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::ThemeChanged(theme) => follow_theme(&follower, *theme),
        // (called by a question, then opened from the taskbar)
        WindowEvent::Resized(_) | WindowEvent::Focused(true) if opened_from_taskbar(&follower) => {
            open_called(&follower);
        }
        _ => {}
    });
    Ok(window)
}

/// Puts the hidden window at `place`, at the interface's size, maximized if it was: it is seen so
/// once shown.
fn settle(window: &WebviewWindow, place: Option<WindowPlace>) {
    let maximized = place.is_some_and(|p| p.maximized);
    let normal = place.map(|p| WindowPlace {
        maximized: false,
        ..p
    });
    put(window, normal, MIN_SIZE);
    let scale = window.state::<Hub>().snapshot().theme.ui_scale;
    follow_scale(window, MIN_SIZE, crate::publish::zoom_of(scale));
    // (last: a size given to the window ends its being maximized)
    if maximized {
        let _ = window.maximize();
    }
}

/// Where the window was closed last.
fn kept_place(window: &WebviewWindow) -> Option<WindowPlace> {
    window.state::<Hub>().settings().window
}

/// What an ordinary start does and a start for an agent left out: the session's tabs are listed,
/// and updates looked for. From here on Hold is the person's.
fn begin(window: &WebviewWindow) {
    let app = window.app_handle();
    app.state::<Hub>().intent(|core| core.start());
    crate::update::follow(app);
}

/// The window an agent's question called is opened, from the taskbar or by a launch: it goes on as
/// one opened by the start does. On the window's thread.
fn open_called(window: &WebviewWindow) {
    if !moves(Stage::Called, Stage::Open) {
        return;
    }
    // (Tauri did not show it itself, and would hide it at the first change of its style: it is told
    // that the window shows, once it is not minimized any more)
    if window.is_minimized().unwrap_or(false)
        && let Ok(hwnd) = window.hwnd()
    {
        restore(hwnd.0 as isize);
    }
    let _ = window.show();
    if kept_place(window).is_some_and(|p| p.maximized) {
        let _ = window.maximize();
    }
    begin(window);
}

/// An agent asks something: the window's taskbar button flashes, unless the window is in front. One
/// that never showed comes in the taskbar, minimized; the keyboard stays where it is. Returns at once.
pub fn call(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window(MAIN) else {
            return;
        };
        let Ok(hwnd) = window.hwnd().map(|h| h.0 as isize) else {
            return;
        };
        if at(Stage::Hidden) {
            // (its place first, while it is hidden; maximized once opened: minimized, it would
            // forget it)
            let normal = kept_place(&window).map(|p| WindowPlace {
                maximized: false,
                ..p
            });
            settle(&window, normal);
            if moves(Stage::Hidden, Stage::Called) {
                show_minimized(hwnd);
            }
        }
        if !is_front(hwnd) {
            flash(hwnd);
        }
    });
}

/// Brings the files window to the front, restored if it was minimized, shown if it never was; if
/// Windows refuses, its taskbar button flashes. Nothing once Hold is quitting: its window is hidden,
/// or about to be. Returns at once: the window's thread does it. Not to be called inside a message of
/// that thread, which would do it there and then.
pub fn to_front(app: &AppHandle) {
    to_front_or(app, |_| {});
}

/// [`to_front`]; once Hold is quitting, `late` instead, on the window's thread.
pub fn to_front_or(app: &AppHandle, late: impl FnOnce(&AppHandle) + Send + 'static) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // (asked here: the window is hidden on this thread too)
        let quitting = (handle.try_state::<Hub>()).is_some_and(|hub| hub.quitting());
        if quitting || at(Stage::Closing) {
            return late(&handle);
        }
        let Some(main) = handle.get_webview_window(MAIN) else {
            return;
        };
        if moves(Stage::Hidden, Stage::Open) {
            settle(&main, kept_place(&main));
            let _ = main.show();
            begin(&main);
        } else if at(Stage::Called) {
            open_called(&main);
        } else if at(Stage::Closing) {
            // (decided since the look above)
            return late(&handle);
        } else if main.is_minimized().unwrap_or(false) {
            let _ = main.unminimize();
        }
        let _ = main.set_focus();
        if let Ok(hwnd) = main.hwnd()
            && !is_front(hwnd.0 as isize)
        {
            flash(hwnd.0 as isize);
        }
    });
}

/// A rectangle of the desktop, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Rect {
    /// How many pixels of it are in `other`.
    fn within(&self, other: &Rect) -> u64 {
        let side = |a: i32, long: u32, b: i32, other: u32| {
            let end = (i64::from(a) + i64::from(long)).min(i64::from(b) + i64::from(other));
            u64::try_from(end - i64::from(a.max(b))).unwrap_or(0)
        };
        side(self.x, self.width, other.x, other.width)
            * side(self.y, self.height, other.y, other.height)
    }
}

/// A screen: what the taskbar leaves of it, and its scaling (1.5 at 150 %).
#[derive(Debug, Clone, Copy)]
struct Screen {
    area: Rect,
    scale: f64,
}

/// The screen that shows most of `of`, `home`'s when none does.
fn main_screen<'a>(of: &Rect, screens: &'a [Screen], home: usize) -> Option<&'a Screen> {
    let shown = |s: &Screen| of.within(&s.area);
    (screens.iter().max_by_key(|s| shown(s)))
        .filter(|s| shown(s) > 0)
        .or(screens.get(home))
        .or(screens.first())
}

/// Where the window's inside goes when `wanted` is asked: there if the screens show all of it, on
/// one or across several; else in the screen that shows most of it (`home`'s when none does), moved
/// and made smaller as far as needed. Never under `min` (at 100 %), but on a screen smaller than
/// that.
fn fitted(wanted: Rect, screens: &[Screen], home: usize, min: (f64, f64)) -> Rect {
    let shown = |s: &Screen| wanted.within(&s.area);
    let all = u64::from(wanted.width) * u64::from(wanted.height);
    if screens.iter().map(shown).sum::<u64>() >= all {
        return wanted;
    }
    let Some(Screen { area, scale }) = main_screen(&wanted, screens, home) else {
        return wanted;
    };
    let side = |long: u32, min: f64, room: u32| long.max((min * scale).round() as u32).min(room);
    let width = side(wanted.width, min.0, area.width);
    let height = side(wanted.height, min.1, area.height);
    let start = |at: i32, long: u32, from: i32, room: u32| {
        at.clamp(from, from.saturating_add_unsigned(room - long))
    };
    Rect {
        x: start(wanted.x, width, area.x, area.width),
        y: start(wanted.y, height, area.y, area.height),
        width,
        height,
    }
}

/// Where a window kept at `place` opens: its corner, its inside's size, and the scaling of the
/// screen it goes on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Opening {
    corner: (i32, i32),
    size: (u32, u32),
    scale: f64,
}

/// Where the window opens when `place` is asked (its corner and its inside's size): there, to the
/// pixel, if it fits ([`fitted`]). `edge` says how far the inside is from the corner on a screen at
/// some scaling. `None` when no screen is known: Windows puts it.
fn opening(
    place: Rect,
    screens: &[Screen],
    home: usize,
    min: (f64, f64),
    edge: impl Fn(f64) -> (i32, i32),
) -> Option<Opening> {
    let inside = |edge: (i32, i32)| Rect {
        x: place.x + edge.0,
        y: place.y + edge.1,
        ..place
    };
    let on = main_screen(&inside(edge(1.0)), screens, home)?;
    let edge = edge(on.scale);
    let wanted = inside(edge);
    let at = fitted(wanted, screens, home, min);
    Some(Opening {
        corner: (at.x - edge.0, at.y - edge.1),
        size: (at.width, at.height),
        scale: on.scale,
    })
}

/// Puts the hidden window where it was closed, maximized if it was, or leaves it where it is
/// (where Windows puts a first one); whole on a screen either way, never under `min`.
pub(crate) fn put(window: &WebviewWindow, place: Option<WindowPlace>, min: (f64, f64)) {
    let screens = window.available_monitors().unwrap_or_default();
    let here = window.current_monitor().ok().flatten();
    let home = here.and_then(|h| screens.iter().position(|m| m.position() == h.position()));
    let screens: Vec<Screen> = (screens.iter())
        .map(|m| Screen {
            area: Rect {
                x: m.work_area().position.x,
                y: m.work_area().position.y,
                width: m.work_area().size.width,
                height: m.work_area().size.height,
            },
            scale: m.scale_factor(),
        })
        .collect();
    let (Ok(corner), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    let wanted = match place {
        Some(p) => Rect {
            x: p.x,
            y: p.y,
            width: p.width,
            height: p.height,
        },
        None => Rect {
            x: corner.x,
            y: corner.y,
            width: size.width,
            height: size.height,
        },
    };
    // (at the top, Windows 11 alone keeps one, of a pixel or two)
    let top = edge_above(window) > 0;
    let edge = |scale: f64| {
        let above = if top { scale.round() as i32 } else { 0 };
        (hold_win::window::resize_edge(scale), above)
    };
    if let Some(to) = opening(wanted, &screens, home.unwrap_or(0), min, edge)
        && (place.is_some() || to.corner != (corner.x, corner.y) || to.size != size.into())
    {
        let (x, y) = to.corner;
        let least = |min: f64| (min * to.scale).floor() as u32;
        let _ = window.set_position(PhysicalPosition::new(x, y));
        if to.size.0 < least(min.0) || to.size.1 < least(min.1) {
            let _ = window.set_min_size(Some(PhysicalSize::new(to.size.0, to.size.1)));
        }
        let _ = window.set_size(PhysicalSize::new(to.size.0, to.size.1));
        // (a screen at another scaling can have moved it)
        if (window.outer_position()).is_ok_and(|now| (now.x, now.y) != (x, y)) {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
    }
    if place.is_some_and(|p| p.maximized) {
        let _ = window.maximize();
    }
}

/// The least a window's inside is with the page zoomed by `zoom` (« Taille de l'interface »),
/// in logical pixels: `min` at 100 %, grown with the zoom so that the page keeps `min` of its
/// own pixels, but never past `room`, what the screen's taskbar leaves (`None`: not known).
fn scaled_min(min: (f64, f64), zoom: f64, room: Option<(f64, f64)>) -> (f64, f64) {
    let (width, height) = (min.0 * zoom, min.1 * zoom);
    match room {
        Some((w, h)) => (width.min(w), height.min(h)),
        None => (width, height),
    }
}

/// The window's least size follows the page's zoom ([`scaled_min`]), and a window smaller than
/// it grows, whole on its screen; a maximized one stays as it is.
pub(crate) fn follow_scale(window: &WebviewWindow, min: (f64, f64), zoom: f64) {
    let monitor = window.current_monitor().ok().flatten();
    let room = monitor.as_ref().map(|m| {
        let area = m.work_area().size.to_logical::<f64>(m.scale_factor());
        (area.width, area.height)
    });
    let least = scaled_min(min, zoom, room);
    let _ = window.set_min_size(Some(LogicalSize::new(least.0, least.1)));
    if window.is_maximized().unwrap_or(false) {
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    let Ok(now) = window.inner_size().map(|s| s.to_logical::<f64>(scale)) else {
        return;
    };
    if now.width < least.0 || now.height < least.1 {
        let _ = window.set_size(LogicalSize::new(
            now.width.max(least.0),
            now.height.max(least.1),
        ));
        // (grown, it may stick out of its screen)
        put(window, None, least);
    }
}

/// How far below its corner the window's inside begins.
fn edge_above(window: &WebviewWindow) -> i32 {
    match (window.inner_position(), window.outer_position()) {
        (Ok(inner), Ok(outer)) => inner.y - outer.y,
        _ => 0,
    }
}

/// Where the window is now, to open there next time. A minimized window keeps `previous`, and so does
/// one that never showed; a maximized one keeps the rectangle it had before, when known.
pub fn place_of(window: &WebviewWindow, previous: Option<WindowPlace>) -> Option<WindowPlace> {
    if window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true) {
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
pub(crate) fn dress(window: &WebviewWindow) {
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
pub(crate) fn follow_theme(window: &WebviewWindow, theme: Theme) {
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

    /// The lead's decision (2026-12-24): the least size follows « Taille de l'interface »,
    /// within the screen.
    #[test]
    fn the_least_size_follows_the_interface_s_size_within_the_screen() {
        assert_eq!(scaled_min(MIN_SIZE, 1.0, None), (720.0, 420.0));
        assert_eq!(scaled_min(MIN_SIZE, 1.5, None), (1080.0, 630.0));
        assert_eq!(
            scaled_min(MIN_SIZE, 2.0, Some((1920.0, 1032.0))),
            (1440.0, 840.0)
        );
        // (a laptop at 150 %: 1280 × 672 logical pixels left by the taskbar)
        assert_eq!(
            scaled_min(MIN_SIZE, 2.0, Some((1280.0, 672.0))),
            (1280.0, 672.0)
        );
    }

    #[test]
    fn the_window_opens_whole_on_a_screen() {
        type R = (i32, i32, u32, u32);
        let rect = |(x, y, width, height): R| Rect {
            x,
            y,
            width,
            height,
        };
        let screen = |area: R, scale: f64| Screen {
            area: rect(area),
            scale,
        };
        // (a taskbar of 48 px at 100 %)
        let small = [screen((0, 0, 1280, 672), 1.0)];
        let laptop = [screen((0, 0, 1920, 1008), 1.5)];
        let two = [
            screen((0, 0, 2560, 1392), 1.0),
            screen((2560, 0, 1920, 1032), 1.0),
        ];
        let left = [
            screen((0, 0, 1920, 1032), 1.0),
            screen((-1920, 40, 1920, 1040), 1.0),
        ];
        let tiny = [screen((0, 0, 640, 360), 1.0)];
        let cases: [(&str, R, &[Screen], usize, R); 17] = [
            (
                "first start, room",
                (60, 60, 1180, 760),
                &two,
                0,
                (60, 60, 1180, 760),
            ),
            (
                "first start, 1280 x 720",
                (60, 0, 1180, 760),
                &small,
                0,
                (60, 0, 1180, 672),
            ),
            (
                "under the taskbar",
                (60, 100, 1180, 600),
                &small,
                0,
                (60, 72, 1180, 600),
            ),
            (
                "first start, 150 %",
                (78, 78, 1770, 1140),
                &laptop,
                0,
                (78, 0, 1770, 1008),
            ),
            (
                "wider than the screen",
                (0, 0, 2560, 1392),
                &small,
                0,
                (0, 0, 1280, 672),
            ),
            (
                "the second screen",
                (3000, 200, 1180, 760),
                &two,
                0,
                (3000, 200, 1180, 760),
            ),
            (
                "across both",
                (2000, 100, 1180, 760),
                &two,
                0,
                (2000, 100, 1180, 760),
            ),
            (
                "across both, too low",
                (2000, 500, 1180, 760),
                &two,
                0,
                (1380, 500, 1180, 760),
            ),
            (
                "half off the left",
                (-600, 0, 1180, 760),
                &two,
                0,
                (0, 0, 1180, 760),
            ),
            (
                "half off the right",
                (4000, 0, 1180, 760),
                &two,
                0,
                (3300, 0, 1180, 760),
            ),
            (
                "a screen gone",
                (5000, 90, 1180, 760),
                &two[..1],
                0,
                (1380, 90, 1180, 760),
            ),
            (
                "a screen gone, home",
                (9000, 90, 1180, 760),
                &two,
                1,
                (3300, 90, 1180, 760),
            ),
            (
                "left of the first, above",
                (-1800, 0, 1180, 760),
                &left,
                0,
                (-1800, 40, 1180, 760),
            ),
            (
                "too small, off",
                (-50, 0, 200, 100),
                &small,
                0,
                (0, 0, 720, 420),
            ),
            (
                "too small, off, 150 %",
                (-50, 0, 200, 100),
                &laptop,
                0,
                (0, 0, 1080, 630),
            ),
            (
                "less room than the least",
                (0, 0, 1180, 760),
                &tiny,
                0,
                (0, 0, 640, 360),
            ),
            (
                "no screen known",
                (5, 5, 1180, 760),
                &[],
                0,
                (5, 5, 1180, 760),
            ),
        ];
        for (what, wanted, screens, home, want) in cases {
            assert_eq!(
                fitted(rect(wanted), screens, home, MIN_SIZE),
                rect(want),
                "{what}"
            );
        }
    }

    /// A place kept is taken again to the pixel, on a screen at any scaling, start after start;
    /// one that does not fit any more is moved by its inside, with that screen's own edges.
    #[test]
    fn a_place_kept_does_not_drift() {
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let screens = [
            Screen {
                area: rect(0, 0, 1920, 1032),
                scale: 1.0,
            },
            Screen {
                area: rect(1920, 0, 2880, 1728),
                scale: 1.5,
            },
        ];
        // (Windows 11's, measured)
        let edge = |scale: f64| if scale > 1.2 { (11, 2) } else { (8, 1) };
        let open = |place| opening(place, &screens, 0, MIN_SIZE, edge).unwrap();
        for (place, scale) in [
            (rect(100, 100, 1180, 760), 1.0),
            (rect(2500, 300, 1770, 1140), 1.5),
            // snapped to the left, then to the right, of the second screen
            (rect(1920 - 11, -2, 1440, 1728), 1.5),
            (rect(3360 - 11, -2, 1440, 1728), 1.5),
        ] {
            let at = open(place);
            assert_eq!(at.corner, (place.x, place.y), "{place:?}");
            assert_eq!((at.size, at.scale), ((place.width, place.height), scale));
        }
        // out at the right: its inside ends with the screen, and it stays there the next time
        let at = open(rect(4000, 300, 1770, 1140));
        assert_eq!(at.corner, (4800 - 1770 - 11, 300));
        let again = open(rect(at.corner.0, at.corner.1, at.size.0, at.size.1));
        assert_eq!(again, at);
        assert_eq!(opening(rect(5, 5, 1180, 760), &[], 0, MIN_SIZE, edge), None);
    }
}
