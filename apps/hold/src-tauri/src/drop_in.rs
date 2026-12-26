//! A drag over the files window (lot 8, decisions 184, 211, 212): Hold's own drop target
//! (`hold_win::drop_target`) in place of Tauri's, which takes only files. Each step goes to the
//! page as [`EVENT`], in the shape of Tauri's drop events (`type`, `paths`, `position` in the
//! window's physical pixels), plus `content` for a drag that brings no file but a text or a
//! picture: the page then asks [`crate::commands::dnd::drop_content`], which writes what was
//! dropped as Ctrl V writes the clipboard.
//!
//! Nothing in Rust acts on a drop by itself: the page decides, as for files (decision 146).

use std::cell::RefCell;
use std::sync::Mutex;

use hold_core::paste::Pasted;
use hold_win::drop_target::{DropEvent, DropTargets};
use serde_json::{Value, json};
use tauri::{Emitter, EventTarget, Manager, WebviewWindow};

/// The page's event for a drag over the files window (`views/DragDrop.tsx`).
pub const EVENT: &str = "hold-drop";

/// The text or picture of the last drop without files, until the page asks for it
/// (`drop_content`) or another drag comes in.
#[derive(Default)]
pub struct Dropped(Mutex<Option<Pasted>>);

impl Dropped {
    /// What was dropped, once.
    pub fn take(&self) -> Option<Pasted> {
        self.0.lock().map(|mut d| d.take()).unwrap_or_default()
    }

    fn put(&self, content: Option<Pasted>) {
        if let Ok(mut d) = self.0.lock() {
            *d = content;
        }
    }
}

thread_local! {
    // (OLE's targets live on the window's thread, for as long as it lives)
    static TARGETS: RefCell<Option<DropTargets>> = const { RefCell::new(None) };
}

/// Puts Hold's drop target on the files window, made with Tauri's handler off. On the window's
/// thread, once WebView2 is in it (after `build`).
pub fn listen(window: &WebviewWindow) {
    window.manage(Dropped::default());
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let to = window.clone();
    let targets = DropTargets::register(hwnd.0 as isize, Box::new(move |e| tell(&to, e)));
    // (none: WebView2 had no window yet, and no drop would reach Hold, files included)
    hold_win::trace::line(&format!(
        "drop: Hold's target on {} windows",
        targets.count()
    ));
    TARGETS.with(|t| *t.borrow_mut() = Some(targets));
}

/// One step of a drag, to the page; the text or picture of a drop is kept for `drop_content`.
fn tell(window: &WebviewWindow, event: DropEvent) {
    let dropped = window.state::<Dropped>();
    let payload = match event {
        DropEvent::Enter {
            paths,
            content,
            x,
            y,
        } => {
            dropped.put(None);
            json!({ "type": "enter", "paths": paths, "position": at(x, y), "content": content })
        }
        DropEvent::Over { x, y } => json!({ "type": "over", "position": at(x, y) }),
        DropEvent::Drop {
            paths,
            content,
            x,
            y,
        } => {
            let has = content.is_some();
            dropped.put(content);
            json!({ "type": "drop", "paths": paths, "position": at(x, y), "content": has })
        }
        DropEvent::Leave => json!({ "type": "leave" }),
    };
    let _ = window.emit_to(EventTarget::labeled(window.label()), EVENT, payload);
}

fn at(x: i32, y: i32) -> Value {
    json!({ "x": x, "y": y })
}
