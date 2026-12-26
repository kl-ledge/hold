//! The quick filter (Ctrl S): the list of a tab shows only the names that contain a text.
//! The view opens its badge and keeps the text; the state filters the tab's listing off its
//! lock, as it sorts it (ADR 0005).

use std::sync::Arc;

use super::tab::{ListState, QuickFilter, Unfiltered};
use super::{Core, Effects};
use crate::jump;
use crate::listing::TabId;
use crate::sort::SortKey;

impl Core {
    /// The quick filter's text `text` in tab `tab`: its list shows only `..` and the entries
    /// whose name contains it, without case or accents, and the cursor goes to the first of
    /// them once the new order is in. An empty text takes the filter away (the cursor stays on
    /// its entry). The tab's pane becomes the active one.
    ///
    /// The order is made off the state's lock ([`Effects::sort`], or the listing under way):
    /// a text that grows filters the order shown, a shorter one or none the order from before
    /// the filter, without sorting again.
    pub fn quick_filter(&mut self, tab: TabId, text: &str) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let folded = jump::fold(text);
        let new = (!folded.is_empty()).then(|| QuickFilter {
            text: text.to_string(),
            folded: folded.into(),
        });
        let before = self.filter(p, t);
        let tab = self.tab_mut(p, t);
        let same = tab.filter.as_ref().map(|f| &f.folded) == new.as_ref().map(|f| &f.folded);
        tab.filter_first = new.is_some() && !same;
        if !same {
            // (a pasted file the filter hides or brings back opens no late rename: decision 121)
            tab.rename_made = None;
        }
        tab.filter = new;
        if same {
            // the same names: only the summary's text may change
            return fx;
        }
        let after = self.filter(p, t);
        let show_hidden = self.show_hidden;
        let tab = self.tab_mut(p, t);
        let done = tab.reading.is_none() && tab.list.state == ListState::Ready;
        if done && tab.settled() && before.name.is_none() {
            // the order shown is every name's: kept for a shorter text, or none
            tab.unfiltered = Some(Unfiltered {
                order: tab.list.order.clone(),
                entries: tab.list.entries.clone(),
                sort: tab.sort,
                show_hidden,
            });
        }
        let unfiltered = tab.unfiltered.as_ref().filter(|u| {
            Arc::ptr_eq(&u.entries, &tab.list.entries)
                && u.sort == tab.sort
                && u.show_hidden == show_hidden
                // (sorted by size, the folders' sizes may have come in since)
                && tab.sort.key != SortKey::Size
        });
        let within = if !done {
            None
        } else if tab.settled() && after.narrows(&before) {
            // a longer text: the order shown holds every name it keeps
            Some(tab.list.order.clone())
        } else {
            unfiltered.map(|u| u.order.clone())
        };
        if tab.filter.is_none() {
            tab.unfiltered = None;
        }
        self.reorder_within(p, t, within, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }
}
