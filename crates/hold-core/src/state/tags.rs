//! The colour tags in the state (lot 8, « Étiquettes »): the store read from `tags.json` once at
//! start, and written by `hold-engine` when its revision changes ([`Core::set_tags`],
//! [`Core::tags_revision`], [`Core::tags_json`]). What Hold renames or moves keeps its tags
//! ([`Core::tags_follow`]); what goes to the bin or is deleted keeps them too, as orphans
//! (« Les retirer »), so that a file brought back finds its colours again.
//!
//! Masked on main until PR 32 (decision 216): nothing here reaches the snapshot, and the rows
//! carry the tags only once the view asked for them ([`Core::tags_show`]).

use std::path::PathBuf;

use crate::listing::TabId;
use crate::ops::Done;
use crate::path;
use crate::tags::{TagColor, TagStore, Tagged};

use super::{Core, Effects};

impl Core {
    /// The tags read from disk, once at start.
    pub fn set_tags(&mut self, tags: TagStore) {
        self.tags = tags;
        self.tag_rows_changed();
        self.regroup_by(crate::groups::GroupBy::Tag);
    }

    /// The view shows the tags in its rows (PR 32): from now on, the pages of rows carry them
    /// (`RowsPage::tags`) and the lists are asked again when they change.
    pub fn tags_show(&mut self) -> Effects {
        if !self.tags_shown {
            self.tags_shown = true;
            self.tag_rows_changed();
        }
        Effects::default()
    }

    /// `f` changes the tags; when it did, the lists shown are asked again.
    fn tags_edit(&mut self, f: impl FnOnce(&mut TagStore)) {
        let before = self.tags.revision();
        f(&mut self.tags);
        if self.tags.revision() != before {
            self.tag_rows_changed();
            self.regroup_by(crate::groups::GroupBy::Tag);
        }
    }

    /// The tags changed: the lists shown are asked again, when the view shows tags.
    fn tag_rows_changed(&mut self) {
        if !self.tags_shown {
            return;
        }
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                self.rows_changed(p, t);
            }
        }
    }

    /// Changes each time the tags do: the writer compares it.
    pub fn tags_revision(&self) -> u64 {
        self.tags.revision()
    }

    /// What `tags.json` is to hold now.
    pub fn tags_json(&self) -> Vec<u8> {
        self.tags.to_json()
    }

    /// The tags, read only.
    pub fn tags(&self) -> &TagStore {
        &self.tags
    }

    /// What an operation renamed or moved takes its tags along, and what was inside it too.
    /// An undo goes through here as well: its moves bring them back.
    pub(super) fn tags_follow(&mut self, done: &[Done]) {
        if self.tags.is_empty() {
            return;
        }
        self.tags_edit(|tags| {
            for d in done {
                match d {
                    Done::Moved { from, to } | Done::Renamed { from, to } => tags.moved(from, to),
                    Done::RenamedAll { dir, names } => {
                        for (from, to) in names {
                            tags.moved(&path::join(dir, from), &path::join(dir, to));
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    /// « Étiquette › <couleur> » in tab `tab`: on the marked entries, else the one under the
    /// cursor; when every one has it already, it comes off. Nothing in an archive (its paths
    /// are no files of the disk).
    pub fn tag_toggle(&mut self, tab: TabId, color: TagColor) -> Effects {
        let paths = self.tag_targets(tab);
        self.tags_edit(|tags| tags.toggle(&paths, color));
        Effects::default()
    }

    /// What an agent asks: see [`TagStore::change`].
    pub fn agent_tag(
        &mut self,
        paths: &[PathBuf],
        add: &[TagColor],
        remove: &[TagColor],
    ) -> (usize, Vec<Tagged>) {
        let mut before = (0, Vec::new());
        self.tags_edit(|tags| before = tags.change(paths, add, remove));
        before
    }

    /// « Étiquette › Sans étiquette » in tab `tab`: their colours come off.
    pub fn tag_clear(&mut self, tab: TabId) -> Effects {
        let paths = self.tag_targets(tab);
        self.tags_edit(|tags| tags.clear(&paths));
        Effects::default()
    }

    /// Paramètres › Affichage › Étiquettes: `color` is named `text` (empty: its default name).
    pub fn tag_rename(&mut self, color: TagColor, text: &str) -> Effects {
        self.tags.rename(color, text);
        // (a group by colour is headed by its name)
        self.regroup_by(crate::groups::GroupBy::Tag);
        Effects::default()
    }

    /// « Les retirer »: the tags of `paths`, found missing off the state's lock, are forgotten.
    pub fn tags_forget(&mut self, paths: &[PathBuf]) -> Effects {
        self.tags_edit(|tags| tags.forget(paths));
        Effects::default()
    }

    /// « Étiquette › <couleur> » chosen in a right-click menu: on `paths`, the menu's entries.
    pub(super) fn tag_paths(&mut self, paths: &[PathBuf], color: Option<TagColor>) {
        self.tags_edit(|tags| match color {
            Some(color) => tags.toggle(paths, color),
            None => tags.clear(paths),
        });
    }

    /// Each colour, ticked when every one of `paths` has it (none: no tick), for the menu.
    pub(super) fn tag_ticks(&self, paths: &[PathBuf]) -> [bool; 6] {
        TagColor::ALL
            .map(|c| !paths.is_empty() && paths.iter().all(|p| self.tags.tags_of(p).contains(&c)))
    }

    /// The paths an « Étiquette » of tab `tab` acts on.
    fn tag_targets(&self, tab: TabId) -> Vec<PathBuf> {
        match self.locate(tab) {
            Some((p, t)) if !self.in_archive(p, t) => {
                self.selection(p, t).into_iter().map(|s| s.path).collect()
            }
            _ => Vec::new(),
        }
    }
}
