//! A tab: its folder and history, its listing, its cursor, its sort and view.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::entry::Entry;
use crate::history::History;
use crate::listing::TabId;
use crate::messages::Alert;
use crate::sort::SortSpec;

/// How a tab shows its folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    /// Rows with Name, Ext., Size and Modified (Ctrl F2).
    #[default]
    Details,
    /// A grid of 96 px thumbnails (Ctrl F1).
    Icons,
}

/// Where a tab's listing stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListState {
    /// Never listed: a tab of the session not yet shown.
    Idle,
    /// Entries are coming in.
    Reading,
    /// Every entry is in, sorted.
    Ready,
    /// The folder could not be listed, and there was nothing to go back to.
    Failed,
}

/// What a tab shows of its folder: every entry received, the order of those the filter
/// shows, and the summary's counts of them.
#[derive(Debug, Clone)]
pub(crate) struct Listing {
    pub entries: Arc<[Entry]>,
    pub order: Arc<[u32]>,
    pub state: ListState,
    pub dirs: u64,
    pub files: u64,
    pub bytes: u64,
}

impl Listing {
    fn empty(state: ListState) -> Self {
        Self {
            entries: Arc::from(Vec::new()),
            order: Arc::from(Vec::new()),
            state,
            dirs: 0,
            files: 0,
            bytes: 0,
        }
    }

    pub fn idle() -> Self {
        Self::empty(ListState::Idle)
    }

    pub fn reading() -> Self {
        Self::empty(ListState::Reading)
    }

    pub fn failed() -> Self {
        Self::empty(ListState::Failed)
    }

    pub fn new(entries: Arc<[Entry]>, order: Arc<[u32]>, done: bool) -> Self {
        let (mut dirs, mut files, mut bytes) = (0, 0, 0);
        for &i in order.iter() {
            let Some(e) = entries.get(i as usize) else {
                continue;
            };
            if e.is_dir() {
                dirs += 1;
            } else {
                files += 1;
                bytes += e.size;
            }
        }
        Self {
            entries,
            order,
            state: if done {
                ListState::Ready
            } else {
                ListState::Reading
            },
            dirs,
            files,
            bytes,
        }
    }

    /// Rows of the list: the entries shown, and `..` when `up`.
    pub fn rows(&self, up: bool) -> u32 {
        self.order.len() as u32 + u32::from(up)
    }

    /// The entry at `row` (`None` for `..` and past the end).
    pub fn entry_at(&self, row: u32, up: bool) -> Option<&Entry> {
        let i = row.checked_sub(u32::from(up))?;
        let at = *self.order.get(i as usize)?;
        self.entries.get(at as usize)
    }

    /// The row of the entry named `name`, without `..`.
    fn position(&self, name: &str) -> Option<u32> {
        self.order
            .iter()
            .position(|&i| {
                self.entries
                    .get(i as usize)
                    .is_some_and(|e| &*e.name == name)
            })
            .map(|p| p as u32)
    }
}

/// What the cursor is on: an entry by its name, so that it stays on it when batches come
/// in or the order changes; or the top row (`..`, or the first entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Top,
    Entry(Arc<str>),
}

/// A tab's cursor: the entry it is on and the row that entry is at now.
#[derive(Debug, Clone)]
pub(crate) struct Cursor {
    pub target: Target,
    /// The row shown.
    pub row: u32,
    /// The row the cursor was at when its entry went missing from a listing in progress
    /// (a refresh): where it lands if the entry does not come back.
    missing_from: Option<u32>,
}

impl Cursor {
    pub fn on(target: Target) -> Self {
        Self {
            target,
            row: 0,
            missing_from: None,
        }
    }

    /// Finds the cursor's entry in `list` again. While the entry has not come in, the row
    /// shown is the top one; once the listing is done without it, the cursor stays at the
    /// row it had, on whatever entry is there now.
    pub fn resolve(&mut self, list: &Listing, up: bool) {
        let rows = list.rows(up);
        let Target::Entry(name) = &self.target else {
            self.row = 0;
            self.missing_from = None;
            return;
        };
        match list.position(name) {
            Some(i) => {
                self.row = i + u32::from(up);
                self.missing_from = None;
            }
            None if list.state == ListState::Ready => {
                let row = self.missing_from.unwrap_or(self.row);
                self.place(row, list, up);
            }
            None => {
                if self.missing_from.is_none() {
                    self.missing_from = Some(self.row);
                }
                self.row = 0;
            }
        }
        if rows == 0 {
            self.row = 0;
        }
    }

    /// Puts the cursor on `row` (kept in the list), on the entry that is there.
    pub fn place(&mut self, row: u32, list: &Listing, up: bool) {
        let rows = list.rows(up);
        self.row = row.min(rows.saturating_sub(1));
        self.missing_from = None;
        self.target = match list.entry_at(self.row, up) {
            Some(e) => Target::Entry(e.name.clone()),
            None => Target::Top,
        };
    }
}

/// What a tab goes back to when the folder it was going to cannot be listed.
#[derive(Debug, Clone)]
pub(crate) enum Fallback {
    /// The folder it was on, as it was.
    Restore(Box<Saved>),
    /// The tab was opened for this folder (from a locked tab, Ctrl T, Ctrl ↑): it closes,
    /// and the alert goes to the tab it was opened from.
    Close { origin: TabId },
}

#[derive(Debug, Clone)]
pub(crate) struct Saved {
    pub history: History,
    pub list: Listing,
    pub cursor: Cursor,
}

/// What a listing that finds no folder does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Missing {
    /// Alert, and go back to where the tab was (an ordinary navigation).
    Alert,
    /// Climb to the first parent that exists (a refresh, a folder of the session); with the
    /// alert « n'existe plus » for this folder, or silently.
    Climb { alert: Option<PathBuf> },
}

/// One tab.
#[derive(Debug, Clone)]
pub(crate) struct Tab {
    pub id: TabId,
    pub history: History,
    pub sort: SortSpec,
    pub view: View,
    pub locked: bool,
    pub list: Listing,
    pub cursor: Cursor,
    /// The listing or sort whose results the tab takes; any other is late and dropped. Equal
    /// to `generation` when nothing is under way: the list shown is settled.
    pub awaiting: u64,
    /// The generation of the rows shown: changes with the content or the order.
    pub generation: u64,
    /// The generation of the listing under way, if one is (a sort then sorts it as it goes).
    pub reading: Option<u64>,
    pub fallback: Option<Fallback>,
    pub missing: Missing,
    pub alert: Option<Alert>,
    /// The path line is a field (Ctrl L).
    pub editing: bool,
}

impl Tab {
    pub fn new(id: TabId, path: PathBuf, sort: SortSpec, view: View, locked: bool) -> Self {
        Self {
            id,
            history: History::new(path),
            sort,
            view,
            locked,
            list: Listing::idle(),
            cursor: Cursor::on(Target::Top),
            awaiting: 0,
            generation: 0,
            reading: None,
            fallback: None,
            missing: Missing::Alert,
            alert: None,
            editing: false,
        }
    }

    pub fn path(&self) -> &Path {
        self.history.current()
    }

    /// Whether the list has a `..` row.
    pub fn up(&self) -> bool {
        crate::path::has_parent_row(self.path())
    }

    /// Whether nothing is under way: no listing, no sort.
    pub fn settled(&self) -> bool {
        self.awaiting == self.generation
    }

    pub fn saved(&self) -> Saved {
        Saved {
            history: self.history.clone(),
            list: self.list.clone(),
            cursor: self.cursor.clone(),
        }
    }
}
