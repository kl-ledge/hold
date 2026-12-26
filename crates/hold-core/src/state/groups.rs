//! « Regrouper par » in the state (lot 8): a tab's grouping, its folded groups, and the layout
//! laid again when what the groups are read from changes (the listing, the tags, the Git
//! state, the day).
//!
//! Masked on main until PR 32 (decision 216): only the view sets a grouping
//! ([`Core::group_by`]); a session saved with one brings it back.

use std::sync::Arc;

use crate::groups::{GroupBy, GroupFacts, GroupKey, Grouping, key_of, label};
use crate::listing::TabId;
use crate::path;

use super::tab::Target;
use super::{Core, Effects};

impl Core {
    /// Now, on the wall clock (the agents' one, a test's own), for the groups by date.
    fn wall_ms(&self) -> i64 {
        i64::try_from((self.agents.wall.0)()).unwrap_or(i64::MAX)
    }

    /// The layout of tab `t` of pane `p` by its grouping, as its list stands; `None` when it
    /// is not grouped, and by Git state while that state is not known (decision 217).
    fn grouping(&self, p: usize, t: usize) -> Option<Arc<Grouping>> {
        let tab = self.tab(p, t);
        let by = tab.group_by;
        if by == GroupBy::None || (by == GroupBy::Git && !tab.git.known()) {
            return None;
        }
        let (dir, inside) = (tab.path(), tab.inside());
        let first_tag = |name: &str| match inside {
            true => None,
            false => self
                .tags
                .tags_of(&path::join(dir, name))
                .iter()
                .min()
                .copied(),
        };
        let git_of = |name: &str| tab.git.state_of(name);
        let facts = GroupFacts {
            now_ms: self.wall_ms(),
            tz: &*self.env.tz,
            first_tag: &first_tag,
            git_of: &git_of,
        };
        Some(Arc::new(Grouping::new(
            &tab.list.entries,
            &tab.list.order,
            |e| key_of(by, e, &facts).unwrap_or(GroupKey::Clean),
            |k| label(k, &self.tags),
            |k| tab.folded.contains(k),
        )))
    }

    /// Lays tab `t` of pane `p`'s rows out again by its grouping, the cursor kept on its entry
    /// or header. Does not change the rows' generation: see [`regrouped`](Self::regrouped).
    pub(super) fn regroup(&mut self, p: usize, t: usize) {
        let groups = self.grouping(p, t);
        let tab = self.tab_mut(p, t);
        if groups.is_none() && tab.list.groups.is_none() {
            return;
        }
        tab.list.groups = groups;
        let up = tab.up();
        tab.cursor.resolve(&tab.list, up);
    }

    /// [`regroup`](Self::regroup), and the rows asked again in their new order.
    fn regrouped(&mut self, p: usize, t: usize) {
        self.regroup(p, t);
        self.rows_changed(p, t);
        let tab = self.tab_mut(p, t);
        tab.order_from = tab.generation;
    }

    /// The tabs grouped by `by` are laid out again (their tags, or their Git state, changed).
    pub(super) fn regroup_by(&mut self, by: GroupBy) {
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                if self.tab(p, t).group_by == by {
                    self.regrouped(p, t);
                }
            }
        }
    }

    /// « Regrouper par › … » in tab `tab`'s menu: its list grouped by `by` (« Rien »: not
    /// grouped). The folded groups open again; a cursor on a header goes to the row it is on.
    pub fn group_by(&mut self, tab: TabId, by: GroupBy) -> Effects {
        let Some((p, t)) = self.locate(tab) else {
            return Effects::default();
        };
        let tab = self.tab_mut(p, t);
        if tab.group_by == by {
            return Effects::default();
        }
        tab.group_by = by;
        tab.folded.clear();
        self.regrouped(p, t);
        let tab = self.tab_mut(p, t);
        if matches!(tab.cursor.target, Target::Group(_)) && tab.list.groups.is_none() {
            let (row, up) = (tab.cursor.row, tab.up());
            tab.cursor.place(row, &tab.list, up);
        }
        Effects::default()
    }

    /// A click on the header at `row` of tab `tab` (Entrée on it): its group folds, or opens.
    pub fn group_toggle(&mut self, tab: TabId, row: u32) -> Effects {
        if let Some((p, t)) = self.locate(tab) {
            self.group_fold(p, t, row, None);
        }
        Effects::default()
    }

    /// Whether the cursor of tab `t` of pane `p` is on a group's header.
    pub(super) fn on_group_head(&self, p: usize, t: usize) -> bool {
        let tab = self.tab(p, t);
        tab.list.head_at(tab.cursor.row, tab.up()).is_some()
    }

    /// The group whose header is at `row` folds (`Some(true)`, `←`), opens (`Some(false)`,
    /// `→`) or changes (`None`, a click, Entrée). The cursor goes to its header.
    pub(super) fn group_fold(&mut self, p: usize, t: usize, row: u32, fold: Option<bool>) {
        let tab = self.tab_mut(p, t);
        let Some(head) = tab.list.head_at(row, tab.up()) else {
            return;
        };
        let key = head.key.clone();
        let fold = fold.unwrap_or(!head.folded);
        if fold == head.folded {
            return;
        }
        if fold {
            tab.folded.insert(key.clone());
        } else {
            tab.folded.remove(&key);
        }
        tab.cursor.target = Target::Group(key);
        self.regrouped(p, t);
    }
}
