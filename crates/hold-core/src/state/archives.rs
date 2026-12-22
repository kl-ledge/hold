//! Inside archives (lot 4): where a tab is, how one is entered, and what is not done there.
//!
//! A tab's place is what its listing says ([`Core::on_place`]). Before that the state keeps what
//! it knows itself: the file it just entered, or an archive a tab is in already.
//!
//! Nothing is written inside an archive, and no path of one is handed to Windows, whose shell
//! would go into a zip and change it. Two guards: [`Core::refused_inside`], asked by every
//! command first, and [`Core::touches_archive`], by [`Core::start_op`] for every operation.

use std::path::{Path, PathBuf};

use super::intents::Step;
use super::tab::{ListState, Target};
use super::{Core, Effects, LookJob};
use crate::archive::{ArchivePlace, Place, opens_on_enter};
use crate::listing::TabId;
use crate::ops::Work;
use crate::path;

impl Core {
    /// Where the folder of tab `tab`'s listing `generation` is: told before the entries, and
    /// again when more is known (an archive's kind, once it is read). Returns whether the state
    /// changed; dropped when late.
    pub fn on_place(&mut self, tab: TabId, generation: u64, mut place: Place) -> bool {
        let Some((p, t)) = self.locate(tab) else {
            return false;
        };
        let tab = self.tab_mut(p, t);
        // (read again: it is still called what it was)
        if let (Place::Archive(new), Some(old)) = (&mut place, tab.place.archive())
            && new.kind.is_empty()
            && path::same(&new.file, &old.file)
        {
            new.kind.clone_from(&old.kind);
        }
        if tab.awaiting != generation || tab.place == place {
            return false;
        }
        tab.place = place;
        true
    }

    /// Whether a tab is inside an archive: the tables read are worth keeping.
    pub fn in_archives(&self) -> bool {
        self.places().any(|p| *p != Place::Disk)
    }

    fn places(&self) -> impl Iterator<Item = &Place> {
        self.panes
            .iter()
            .flat_map(|pane| &pane.tabs)
            .map(|t| &t.place)
    }

    /// Where tab `t`'s folder is, before its listing says: in the archive it is in already, or
    /// one another tab is in.
    pub(super) fn place_known(&self, p: usize, t: usize) -> Place {
        let tab = self.tab(p, t);
        let known: Vec<ArchivePlace> = std::iter::once(&tab.place)
            .chain(self.places())
            .filter_map(|place| place.at(tab.path()))
            .collect();
        // (one whose kind is read, rather)
        let best = known.iter().find(|a| !a.kind.is_empty()).or(known.first());
        best.map_or(Place::Disk, |a| Place::Archive(a.clone()))
    }

    /// Ctrl PgDn: into the folder under the cursor, or the archive; for a file whose name is not
    /// one that Enter enters, its content is looked at first ([`on_looked`](Self::on_looked)).
    pub(super) fn enter_cursor(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let Some(entry) = tab.list.entry_at(tab.cursor.row, tab.up()) else {
            return;
        };
        let at = path::join(tab.path(), &entry.name);
        if entry.is_dir() {
            self.go(p, t, Step::To(at), fx);
        } else if tab.inside() {
            // (an archive in an archive is a file like another)
        } else if opens_on_enter(&entry.name) {
            self.go(p, t, Step::Into(at), fx);
        } else {
            fx.look.push(LookJob {
                tab: tab.id,
                path: at,
            });
        }
    }

    /// The content of the file at `path` was looked at for tab `tab` (Ctrl PgDn): the tab enters
    /// it if it is an archive. Nothing when the cursor has left it since, or the tab is not
    /// shown any more.
    pub fn on_looked(&mut self, tab: TabId, path: PathBuf, is_archive: bool) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab).filter(|&(p, _)| p < self.shown()) else {
            return fx;
        };
        let tab = self.tab(p, t);
        let still = tab.list.state == ListState::Ready
            && matches!(&tab.cursor.target,
                Target::Entry(name) if path::same(&path::join(tab.path(), name), &path));
        if is_archive && still {
            self.go(p, t, Step::Into(path), &mut fx);
            self.follow_preview(&mut fx);
        }
        fx
    }

    /// Whether tab `t` is inside an archive, where the command asked is not done: the archive is
    /// read only. Every command that writes, or hands the entries' paths to Windows, asks this
    /// first. The refusal is silent for now: its text is to be said here (task 10).
    pub(super) fn refused_inside(&mut self, p: usize, t: usize) -> bool {
        self.tab(p, t).inside()
    }

    /// Whether `path` is inside an archive a tab is in; the archive itself is not.
    pub(super) fn in_an_archive(&self, path: &Path) -> bool {
        self.places()
            .filter_map(|place| place.at(path))
            .any(|a| !a.inner.is_empty())
    }

    /// Whether `work` would read or write inside an archive a tab is in: the operations' engine
    /// takes paths of the disk only.
    pub(super) fn touches_archive(&self, work: &Work) -> bool {
        let inside = |p: &PathBuf| self.in_an_archive(p);
        match work {
            Work::Transfer { sources, dest, .. } => {
                self.places().any(|place| place.at(dest).is_some())
                    || sources.iter().any(|s| inside(&s.path))
            }
            Work::Duplicate { sources, .. }
            | Work::Recycle { sources }
            | Work::Delete { sources } => sources.iter().any(|s| inside(&s.path)),
            Work::Rename { from, to } => inside(from) || inside(to),
            Work::NewFolder { path } | Work::NewFile { path } => inside(path),
            // (an undo goes back over paths that were taken when it was done)
            Work::Steps(_) => false,
        }
    }

    /// The folder of the disk tab `t` is in: inside an archive, the archive's.
    pub(super) fn disk_folder(&self, p: usize, t: usize) -> PathBuf {
        let tab = self.tab(p, t);
        tab.place
            .archive()
            .and_then(|a| path::parent(&a.file))
            .unwrap_or_else(|| tab.path().to_path_buf())
    }
}
