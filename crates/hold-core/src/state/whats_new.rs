//! « Quoi de neuf » in the state: the page the first start after an update opens, and the
//! version whose news were seen (`lastSeenVersion`). Which notes, and when, is
//! [`at_start`](crate::whats_new::at_start)'s decision.

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::whats_new::{self, Notes, Origin, Version};

/// « Quoi de neuf » as the views render it (`Snapshot.whatsNew`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNewView {
    /// The page open at start; `None` once closed, or when there is nothing to show.
    pub open: Option<WhatsNewOpen>,
    /// The newest notes of this Hold, to show again by hand; `None` without any.
    pub latest: Option<Notes>,
}

/// The page open at start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNewOpen {
    /// The version last seen, when several versions are shown.
    pub from: Option<String>,
    /// Their notes, newest first.
    pub notes: Vec<Notes>,
}

/// What the state holds of it.
#[derive(Debug, Default)]
pub(crate) struct WhatsNew {
    /// The version last seen, kept in the settings.
    pub(super) seen: Option<String>,
    /// The version that runs.
    installed: String,
    pub(crate) view: WhatsNewView,
    /// The notes the first start decides from, with the version seen at that moment: the
    /// settings file may be read again before the window opens. `None` when that start has
    /// nothing to decide.
    pending: Option<Vec<Notes>>,
}

impl WhatsNew {
    /// As the settings have it: nothing opens until [`Core::whats_new_from`].
    pub(super) fn new(seen: Option<String>) -> Self {
        Self {
            seen,
            ..Self::default()
        }
    }

    /// The first [`Core::start`]: a window is there to show the page.
    pub(super) fn start(&mut self) {
        let Some(all) = self.pending.take() else {
            return;
        };
        let at = whats_new::at_start(&all, &self.installed, self.seen.as_deref(), Origin::Kept);
        if !at.show.is_empty() {
            self.view.open = Some(WhatsNewOpen {
                from: at.from,
                notes: at.show,
            });
        }
        if at.seen.is_some() {
            self.seen = at.seen;
        }
    }
}

impl Core {
    /// The release notes `all` of the `installed` Hold, and where its settings come from: to
    /// call before [`start`](Self::start). A first run, or settings set aside, keep the
    /// version at once, so that a Hold that stays hidden keeps it too; anything else waits for
    /// the start, when a window can show it.
    pub fn whats_new_from(&mut self, all: &[Notes], installed: &str, origin: Origin) {
        let state = &mut self.whats_new;
        state.installed = installed.to_string();
        state.view.latest = whats_new::latest(all, installed);
        state.pending = (origin == Origin::Kept).then(|| all.to_vec());
        if matches!(origin, Origin::FirstRun | Origin::SetAside) {
            let at = whats_new::at_start(all, installed, state.seen.as_deref(), origin);
            if at.seen.is_some() {
                state.seen = at.seen;
            }
        }
    }

    /// Leaves the news for the next start: called before [`start`](Self::start), that start
    /// opens no page and keeps no version. After it, nothing changes: a page open stays open.
    pub fn whats_new_wait(&mut self) {
        self.whats_new.pending = None;
    }

    /// Closes the page. `keep` (« Ne plus afficher » checked) keeps the installed version as
    /// seen, never lowering it; without it the page comes back at the next start.
    pub fn whats_new_close(&mut self, keep: bool) -> Effects {
        let state = &mut self.whats_new;
        if state.view.open.take().is_some() && keep {
            let higher =
                state.seen.as_deref().and_then(Version::parse) > Version::parse(&state.installed);
            if !higher {
                state.seen = Some(state.installed.clone());
            }
        }
        Effects::default()
    }
}
