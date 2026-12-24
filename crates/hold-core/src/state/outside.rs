//! What a launch of `hold.exe` asks of the state: a folder, or a path shown under the cursor
//! in the folder that holds it, before Hold starts as once it is open.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::tab::{Missing, Target};
use super::*;
use crate::open_request::OpenRequest;
use crate::{messages, path};

impl Core {
    /// Does what a launch of `hold.exe` asks: the folder in a new tab right of the active
    /// pane's, or in a tab shown that is on it already.
    ///
    /// While a window waits for an answer, the request waits too, for
    /// [`take_waiting_requests`](Self::take_waiting_requests). The viewer and the list of
    /// « Rechercher partout » close. Before [`start`](Self::start), the tabs of the session
    /// are not listed: the start does it, for those shown.
    pub fn open_request(&mut self, request: OpenRequest) -> Effects {
        let (dir, name) = match &request {
            OpenRequest::Front => return Effects::default(),
            OpenRequest::Folder(text) => (path::clean(text), None),
            OpenRequest::Select(text) => match path::clean(text) {
                Some(whole) => match (path::parent(&whole), path::file_name(&whole)) {
                    (Some(dir), Some(name)) => (Some(dir), Some(Arc::from(name))),
                    _ => (Some(whole), None),
                },
                None => (None, None),
            },
        };
        if self.waits_for_an_answer() {
            self.waiting_requests.push_back(request);
            return Effects::default();
        }
        let mut fx = Effects::default();
        if self.started {
            self.search_leave();
            fx.merge(self.viewer_close());
            self.begin();
        }
        match (dir, request) {
            (Some(dir), _) => self.open_outside(dir, name, &mut fx),
            (None, OpenRequest::Folder(text) | OpenRequest::Select(text)) => {
                let (p, t) = self.active();
                self.tab_mut(p, t).alert = Some(messages::invalid_path(&text));
            }
            (None, OpenRequest::Front) => {}
        }
        if self.started {
            self.follow_preview(&mut fx);
        }
        fx
    }

    /// The requests that waited for a window's answer, done in their order now that none is
    /// open; nothing while one still is. The hub calls it after every intent.
    pub fn take_waiting_requests(&mut self) -> Effects {
        let mut fx = Effects::default();
        while !self.waits_for_an_answer()
            && let Some(request) = self.waiting_requests.pop_front()
        {
            fx.merge(self.open_request(request));
        }
        fx
    }

    /// Whether a window is open that waits for an answer: an operation's, a password's, an
    /// account's, a conflict's, Alt F7's.
    fn waits_for_an_answer(&self) -> bool {
        self.advanced.is_some() || self.has_question() || self.dialog_view().is_some()
    }

    /// Folder `dir` in its tab, the cursor to go on `name`.
    fn open_outside(&mut self, dir: PathBuf, name: Option<Arc<str>>, fx: &mut Effects) {
        let (p, t) = match self.tab_on(&dir) {
            Some((p, t)) => {
                self.take_tab(p, t, &dir, name.is_some(), fx);
                (p, t)
            }
            None => {
                let (p, t) = self.active();
                let (sort, view) = (self.tab(p, t).sort, self.tab(p, t).view);
                let at = self.panes[p].tabs.len();
                self.open_tab(p, at, dir.clone(), sort, view, Target::Top, None, fx);
                // a folder that does not exist opens its first parent that exists, and says so
                self.tab_mut(p, at).missing = Missing::Climb {
                    alert: Some(dir.clone()),
                };
                (p, at)
            }
        };
        if let Some(name) = name {
            let tab = self.tab_mut(p, t);
            tab.expect = None;
            // (its row comes with the listing)
            tab.cursor.target = Target::Entry(name.clone());
            tab.asked = Some((dir, name));
        }
    }

    /// The tab shown on `dir`.
    fn tab_on(&self, dir: &Path) -> Option<(usize, usize)> {
        let panes = self.panes[..self.shown()].iter().enumerate();
        panes
            .flat_map(|(p, pane)| {
                pane.tabs
                    .iter()
                    .enumerate()
                    .map(move |(t, tab)| (p, t, tab))
            })
            .find(|(_, _, tab)| path::same(tab.path(), dir))
            .map(|(p, t, _)| (p, t))
    }

    /// Tab `t` of pane `p`, already on `dir`, becomes the active one; read again when `again`
    /// (an entry just made may not be in its list), its quick filter dropped.
    fn take_tab(&mut self, p: usize, t: usize, dir: &Path, again: bool, fx: &mut Effects) {
        if !self.started {
            self.active_pane = p;
            self.panes[p].active = t;
            return;
        }
        let unread = self.tab(p, t).list.state == ListState::Idle;
        self.focus(p, t, fx);
        if unread {
            self.tab_mut(p, t).missing = Missing::Climb {
                alert: Some(dir.to_path_buf()),
            };
        } else if again {
            if self.tab(p, t).filter.is_some() {
                let id = self.tab(p, t).id;
                fx.merge(self.quick_filter(id, ""));
            }
            self.refresh(p, t, fx);
        }
    }
}

impl Tab {
    /// The folder is read: the cursor goes on the entry a launch asked for, whatever its case,
    /// unless it was moved meanwhile; an entry gone, or not shown, is said.
    pub(super) fn look_for_asked(&mut self) {
        let Some((dir, name)) = self.asked.take() else {
            return;
        };
        if !path::same(&dir, self.path()) {
            return;
        }
        let wanted = name.to_lowercase();
        let named = |i: &usize| self.list.entries[*i].name.to_lowercase() == wanted;
        // (a folder that tells cases apart may hold both)
        let entries = &self.list.entries;
        let found = (entries.iter().position(|e| e.name == name))
            .or_else(|| (0..entries.len()).find(named));
        let Some(i) = found else {
            let whole = path::join(&dir, &name);
            self.alert = Some(messages::file_gone(&whole.to_string_lossy()));
            return;
        };
        let name_there = entries[i].name.clone();
        if !self.list.order.contains(&(i as u32)) {
            self.alert = Some(messages::file_hidden(&name_there));
        } else if self.cursor.target == Target::Entry(name) {
            self.cursor.target = Target::Entry(name_there);
        }
    }
}
