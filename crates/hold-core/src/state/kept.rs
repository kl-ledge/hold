//! The folder sizes kept from one launch to the next (lot 3, decision 20): a folder of a list
//! that has a kept size shows it as soon as its listing is done, then it is walked again in
//! the background, one folder at a time per tab and after the walks asked for, without
//! « … »; a size that changed replaces the one shown. Every size walked is kept; operations
//! and the watch forget the sizes they make wrong. The table is read and written by
//! `hold-engine` ([`Core::set_kept`], [`Core::kept_revision`], [`Core::kept_entries`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::tab::{DirSize, ListState};
use super::{Core, Effects, SizeJob};
use crate::archive::Place;
use crate::listing::{FolderSize, TabId};
use crate::path;
use crate::sizes_cache::{Kept, KeptSizes, now_secs};
use crate::sort::SortKey;

impl Core {
    /// The kept sizes read from disk, once at start: the lists already listed show theirs
    /// and check them.
    pub fn set_kept(&mut self, kept: KeptSizes) -> Effects {
        let mut fx = Effects::default();
        self.kept = kept;
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                self.adopt_kept(p, t, &mut fx);
            }
        }
        fx
    }

    /// Changes each time the kept sizes do: the writer compares it.
    pub fn kept_revision(&self) -> u64 {
        self.kept.revision()
    }

    /// The kept sizes, the most recent first, to write.
    pub fn kept_entries(&self) -> Vec<(PathBuf, Kept)> {
        self.kept.entries()
    }

    /// A listing or a sort of tab `tab` gave its last results: the changes kept meanwhile
    /// are applied ([`settle_changes`](Self::settle_changes)), its folders that have a kept
    /// size show it and are checked, the quick view and the viewer follow the cursor.
    pub fn on_listed(&mut self, tab: TabId) -> Effects {
        let mut fx = self.settle_changes(tab);
        self.letter_after(tab, true, &mut fx);
        if let Some((p, t)) = self.locate(tab) {
            self.adopt_kept(p, t, &mut fx);
            self.ask_git(p, t, &mut fx);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The folders of tab `t`'s list shown in full that have a kept size and none shown take
    /// it, and are queued to be checked; the checks start.
    pub(super) fn adopt_kept(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = &self.panes[p].tabs[t];
        // (an archive's folders are never kept: a size of that path is an older real folder's)
        if tab.place != Place::Disk {
            return;
        }
        if self.kept.is_empty() || tab.list.state != ListState::Ready || tab.reading.is_some() {
            return;
        }
        let dir = tab.path().to_path_buf();
        let found: Vec<(Arc<str>, Kept)> = tab
            .list
            .entries
            .iter()
            .filter(|e| e.is_dir() && !e.link && tab.sizes.get(&e.name).is_none())
            .filter_map(|e| {
                self.kept
                    .get(&path::join(&dir, &e.name))
                    .map(|k| (e.name.clone(), k))
            })
            .collect();
        if found.is_empty() {
            self.pump_checks(p, t, fx);
            return;
        }
        let tab = self.tab_mut(p, t);
        for (name, k) in found {
            tab.sizes.adopt(
                name,
                DirSize::Known {
                    bytes: k.bytes,
                    partial: k.partial,
                },
            );
        }
        self.rows_changed(p, t);
        if self.tab(p, t).sort.key == SortKey::Size {
            self.reorder(p, t, fx);
        }
        self.pump_checks(p, t, fx);
    }

    /// Starts the check of the next kept size of tab `t`, when no walk of it is under way
    /// and its list is shown in full: one folder at a time, after the walks asked for.
    pub(super) fn pump_checks(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        if tab.list.state != ListState::Ready || tab.reading.is_some() || tab.sizes.busy() {
            return;
        }
        while let Some(name) = tab.sizes.to_check.pop_front() {
            if !matches!(tab.sizes.get(&name), Some(DirSize::Known { .. })) {
                continue;
            }
            let path = path::join(tab.path(), &name);
            let walk = tab.sizes.start_check(name);
            fx.sizes.push(SizeJob {
                tab: tab.id,
                epoch: tab.sizes.epoch,
                walk,
                path,
            });
            return;
        }
    }

    /// Keeps the size walked of tab `t`'s folder `name`, if the folder is still in its list.
    pub(super) fn keep_size(&mut self, p: usize, t: usize, name: &str, size: FolderSize) {
        let tab = self.tab(p, t);
        if tab.place != Place::Disk {
            return;
        }
        if !tab
            .list
            .entries
            .iter()
            .any(|e| e.is_dir() && *e.name == *name)
        {
            return;
        }
        let at = path::join(tab.path(), name);
        self.kept.keep(&at, size.bytes, size.partial, now_secs());
    }

    /// Forgets the kept size of `path` (the watch saw it change or go).
    pub(super) fn forget_kept(&mut self, path: &Path) {
        self.kept.forget(path);
    }

    /// Forgets the kept sizes of `path` and of every folder above it (an operation wrote,
    /// moved or took away `path`).
    pub(super) fn forget_kept_with_parents(&mut self, path: &Path) {
        self.kept.forget_with_parents(path);
    }
}
