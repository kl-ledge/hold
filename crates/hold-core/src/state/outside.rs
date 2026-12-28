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
            OpenRequest::Front | OpenRequest::Background => return Effects::default(),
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
            fx.merge(self.search_leave());
            fx.merge(self.viewer_close());
            self.begin();
        }
        match (dir, request) {
            (Some(dir), _) => self.open_outside(dir, name, &mut fx),
            (None, OpenRequest::Folder(text) | OpenRequest::Select(text)) => {
                let (p, t) = self.active();
                self.tab_mut(p, t).alert = Some(messages::invalid_path(&text));
            }
            (None, OpenRequest::Front | OpenRequest::Background) => {}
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
                // (« Position » and the view and sort of a new tab, lot 6)
                let (p, t) = self.active();
                let at = self.new_tab_at(p, t);
                let (sort, view) = self.new_tab_look();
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

    /// The tab shown on `dir`: the active one first, then one of the active pane, then any.
    fn tab_on(&self, dir: &Path) -> Option<(usize, usize)> {
        let on = |(p, t): (usize, usize)| path::same(self.tab(p, t).path(), dir);
        let active = self.active();
        let of = |p: usize| (0..self.panes[p].tabs.len()).map(move |t| (p, t));
        std::iter::once(active)
            .chain(of(active.0))
            .chain((0..self.shown()).flat_map(of))
            .find(|&at| on(at))
    }

    /// Tab `t` of pane `p`, already on `dir`, becomes the active one; read again, its quick
    /// filter dropped, when `again` (an entry just made may not be in its list) or when its
    /// listing failed.
    pub(super) fn take_tab(
        &mut self,
        p: usize,
        t: usize,
        dir: &Path,
        again: bool,
        fx: &mut Effects,
    ) {
        let gone = Missing::Climb {
            alert: Some(dir.to_path_buf()),
        };
        if !self.started {
            self.active_pane = p;
            self.panes[p].active = t;
            self.tab_mut(p, t).missing = gone;
            return;
        }
        let state = self.tab(p, t).list.state;
        self.focus(p, t, fx);
        if state == ListState::Idle {
            self.tab_mut(p, t).missing = gone;
        } else if again || state == ListState::Failed {
            // (not `quick_filter`: it would sort the listing under way again, or start its own,
            // beside the one asked here)
            let tab = self.tab_mut(p, t);
            tab.filter = None;
            tab.filter_first = false;
            tab.unfiltered = None;
            self.refresh(p, t, fx);
        }
    }
}

impl Tab {
    /// The folder is read: the cursor goes on the entry a launch asked for, whatever its case,
    /// unless it was moved meanwhile; an entry gone, or not shown, is said.
    pub(super) fn look_for_asked(&mut self, show_hidden: bool) {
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
            // (or a quick filter typed meanwhile leaves it out: nothing to say)
            if !show_hidden && entries[i].is_hidden() {
                self.alert = Some(messages::file_hidden(&name_there));
            }
        } else if self.cursor.target == Target::Entry(name) {
            self.cursor.target = Target::Entry(name_there);
        }
    }
}
