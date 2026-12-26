//! The right-click menu and the properties (lot 3, task 8): each menu is shown from a
//! `hold-menu` thread of its own, which waits while it is open (Windows' menu runs on the
//! shell's menu thread, `hold-win`), never on the window's thread nor under the state's lock.
//! What is chosen goes back to the state as an intent.

use std::sync::Arc;

use hold_core::ctxmenu::MenuFor;
use hold_core::state::{MenuChoice, MenuJob, PropertiesJob};

use crate::clip::Clipboard;

/// Where menus are shown: Windows' own on Windows (`hold-win`), a fake in tests.
pub trait MenuSource: Send + Sync + 'static {
    /// Shows `job`'s menu and waits until it closes: what was chosen. A shell command chosen
    /// runs there ([`MenuChoice::Done`]).
    fn show(&self, job: &MenuJob) -> MenuChoice;
    /// Opens Windows' properties of `job`'s target; returns once asked.
    fn properties(&self, job: &PropertiesJob);
}

/// Where a menu's choice goes: the state, in the app. Called on the menu's thread.
pub trait MenuSink: Send + Sync {
    /// Menu `menu` closed with `choice`.
    fn chosen(&self, menu: u64, choice: MenuChoice);
}

/// The menu service.
pub struct Menus {
    source: Arc<dyn MenuSource>,
    sink: Arc<dyn MenuSink>,
    /// The clipboard, for « Coller » greyed or not.
    clipboard: Option<Arc<Clipboard>>,
}

impl Menus {
    /// The service over `source`, its choices to `sink`; `clipboard` says whether a folder's
    /// « Coller » can paste.
    pub fn new(
        source: Arc<dyn MenuSource>,
        sink: Arc<dyn MenuSink>,
        clipboard: Option<Arc<Clipboard>>,
    ) -> Self {
        Self {
            source,
            sink,
            clipboard,
        }
    }

    /// Shows `job`'s menu on a thread of its own; returns at once.
    pub fn show(&self, mut job: MenuJob) {
        let (source, sink, clipboard) = (
            self.source.clone(),
            self.sink.clone(),
            self.clipboard.clone(),
        );
        let _ = std::thread::Builder::new()
            .name("hold-menu".into())
            .spawn(move || {
                if let MenuFor::Background { paste, .. } = &mut job.menu_for {
                    *paste = clipboard.map(|c| c.paste_kind()).unwrap_or_default();
                }
                let choice = source.show(&job);
                sink.chosen(job.menu, choice);
            });
    }

    /// Opens `job`'s properties from a thread of its own; returns at once.
    pub fn properties(&self, job: PropertiesJob) {
        let source = self.source.clone();
        let _ = std::thread::Builder::new()
            .name("hold-properties".into())
            .spawn(move || source.properties(&job));
    }
}
