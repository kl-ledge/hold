//! The folder history popup (Alt ↓) and the quick jump (Ctrl Alt lettre). The view opens
//! both, keeps the quick jump's text and draws its badge; the state moves the tab.

use super::intents::Step;
use super::{Core, Effects};
use crate::jump::{self, JumpFrom};
use crate::listing::TabId;

impl Core {
    /// A place of tab `tab`'s history popup, `step` places back (negative) or forward
    /// (positive): the tab goes there and its history moves as that many Alt ← or Alt →
    /// would (a locked tab opens it in a new tab). The tab's pane becomes the active one. A
    /// step past the history, or 0, does nothing.
    pub fn history_go(&mut self, tab: TabId, step: i32) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        if self.tab(p, t).history.clone().go(step).is_some() {
            self.go(p, t, Step::Jump(step), &mut fx);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The quick jump's text `text` in tab `tab`: the cursor goes to the first name of the
    /// list that starts with it, without case or accents (`from` [`JumpFrom::First`]), or to
    /// the next or the previous one from the cursor (↓, ↑). With no such name the cursor
    /// stays; `..` is never one.
    pub fn quick_jump(&mut self, tab: TabId, text: &str, from: JumpFrom) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let prefix = jump::fold(text);
        let tab = self.tab(p, t);
        let up = tab.up();
        let rows = tab.list.rows(up);
        let cursor = tab.cursor.row;
        let hit = |row: &u32| {
            tab.list
                .entry_at(*row, up)
                .is_some_and(|e| jump::starts_with(&e.name, &prefix))
        };
        let found = match from {
            JumpFrom::First => (0..rows).find(hit),
            JumpFrom::Next => (cursor.saturating_add(1)..rows).find(hit),
            JumpFrom::Previous => (0..cursor.min(rows)).rev().find(hit),
        };
        if let Some(row) = found {
            self.move_cursor(p, t, |_, _| row);
        }
        self.follow_preview(&mut fx);
        fx
    }
}
