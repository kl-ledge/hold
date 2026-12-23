//! A pane: its tabs and the tabs it closed. Hold has the left one, and the right one once
//! it has been shown (Ctrl F11).

use std::collections::VecDeque;
use std::path::PathBuf;

use super::tab::{Tab, View};
use crate::sort::SortSpec;

/// How many closed tabs Ctrl Shift T can bring back.
pub const MAX_CLOSED: usize = 10;

/// A tab closed, as Ctrl Shift T reopens it.
#[derive(Debug, Clone)]
pub(crate) struct ClosedTab {
    /// Where it was in the tab bar.
    pub index: usize,
    pub path: PathBuf,
    pub sort: SortSpec,
    pub view: View,
    pub locked: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Pane {
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Most recent last.
    pub closed: VecDeque<ClosedTab>,
}

impl Pane {
    pub fn new(tabs: Vec<Tab>, active: usize) -> Self {
        let active = active.min(tabs.len().saturating_sub(1));
        Self {
            tabs,
            active,
            closed: VecDeque::new(),
        }
    }

    pub fn remember(&mut self, index: usize, tab: &Tab) {
        self.closed.push_back(ClosedTab {
            index,
            path: tab.kept_path().to_path_buf(),
            sort: tab.sort,
            view: tab.view,
            locked: tab.locked,
        });
        while self.closed.len() > MAX_CLOSED {
            self.closed.pop_front();
        }
    }
}
