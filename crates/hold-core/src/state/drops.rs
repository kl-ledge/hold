//! A drop onto Hold (lot 8, PR 14): files from Hold's own panes or from another program, dropped
//! onto a tab's folder or a folder of its list, a tab, or a drive or favorite of the sidebar.
//!
//! What a drop does follows [`crate::dnd`]. It starts at once in the copy queue, without F5's
//! window (decision 22): « Si un fichier existe » asks, and Ctrl Z undoes it as any copy.
//!
//! Nothing calls these but the window's front (PR 15): the window's drop handler has no listener
//! in Rust, so a drop changes nothing until the front asks (decision 146).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::ops::Origin;
use super::{Core, Effects};
use crate::dnd::{self, DropEffect, DropKeys, DropRefusal, DropTarget};
use crate::entry::Entry;
use crate::links::{self, LinkKind};
use crate::listing::TabId;
use crate::messages;
use crate::ops::{Mode, OnConflict, Source, Work, names};
use crate::path;

/// What the drag picture says while a drag hovers a place of Hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum DropHint {
    /// The drop would do this: « Copier dans Projets ».
    Will {
        /// Copy, move or shortcuts.
        effect: DropEffect,
        /// The picture's words.
        label: String,
    },
    /// The drop is refused: the picture says why, or nothing where Explorer says nothing.
    Refused {
        /// Why.
        refusal: DropRefusal,
        /// The picture's words, if any.
        text: Option<String>,
    },
}

impl Core {
    /// Where a drop onto tab `tab` lands: `into`, a folder of its list or of the sidebar, or the
    /// tab's own folder. `None` for a tab that is no more.
    pub(super) fn drop_target(&self, tab: TabId, into: Option<&Path>) -> Option<DropTarget> {
        let (p, t) = self.locate(tab)?;
        let here = self.tab(p, t);
        let dest = into.map_or_else(|| here.path().to_path_buf(), Path::to_path_buf);
        if let Some(server) = path::server(&dest) {
            let wsl = path::is_wsl(Path::new(&format!(r"\\{server}")));
            return Some(DropTarget::Shares { wsl });
        }
        let in_tab = path::below(here.path(), &dest).is_some();
        if into.is_none() && here.results.is_some() {
            return Some(DropTarget::Results);
        }
        // (a folder of an archive's list is in that archive: one Hold changes takes a copy, lot 8)
        if in_tab && here.inside() {
            let writable = here.place.archive().is_some_and(|a| a.editable);
            return Some(DropTarget::Archive {
                path: dest,
                writable,
            });
        }
        Some(DropTarget::Folder(dest))
    }

    /// What dropping `items` onto tab `tab` (or `into`, see [`drop_target`](Self::drop_target))
    /// with `keys` held would do: the words of the drag picture.
    pub fn drop_hint(
        &self,
        tab: TabId,
        into: Option<PathBuf>,
        items: &[PathBuf],
        keys: DropKeys,
    ) -> DropHint {
        let refused = |refusal: DropRefusal| DropHint::Refused {
            refusal,
            text: refusal.text().map(str::to_string),
        };
        let Some(target) = self.drop_target(tab, into.as_deref()) else {
            return refused(DropRefusal::Nothing);
        };
        match dnd::plan(items, &target, keys) {
            Ok(plan) => DropHint::Will {
                effect: plan.effect,
                label: plan.label(),
            },
            Err(refusal) => refused(refusal),
        }
    }

    /// What dropping a text or a picture without files (a browser's: decisions 184, 212, 213)
    /// onto tab `tab`, or `into`, would do: « Coller dans Projets », whatever the keys, or why
    /// it is refused, as for files ([`on_dropped_content`](Self::on_dropped_content)).
    pub fn content_hint(&self, tab: TabId, into: Option<PathBuf>) -> DropHint {
        let refused = |refusal: DropRefusal| DropHint::Refused {
            refusal,
            text: refusal.text().map(str::to_string),
        };
        match self.drop_target(tab, into.as_deref()) {
            Some(DropTarget::Folder(dest)) => DropHint::Will {
                effect: DropEffect::Copy,
                label: format!("Coller dans {}", path::title(&dest)),
            },
            Some(DropTarget::Results) => refused(DropRefusal::Results),
            Some(DropTarget::Shares { wsl: false }) => refused(DropRefusal::Shares),
            Some(DropTarget::Shares { wsl: true }) => refused(DropRefusal::Distributions),
            Some(DropTarget::Archive { .. }) => refused(DropRefusal::ReadOnlyArchive),
            None => refused(DropRefusal::Nothing),
        }
    }

    /// `items` (each with whether it is a folder) dropped onto tab `tab`, or `into`, with `keys`
    /// held: copied or moved into the queue at once, the alert line saying so. A refused drop
    /// does nothing: the drag picture said why. With Alt, a shortcut of each in one operation
    /// ([`drop_links`](Self::drop_links)).
    pub fn on_drop(
        &mut self,
        tab: TabId,
        into: Option<PathBuf>,
        items: Vec<(PathBuf, bool)>,
        keys: DropKeys,
    ) -> Effects {
        let mut fx = Effects::default();
        let paths: Vec<PathBuf> = items.iter().map(|(at, _)| at.clone()).collect();
        let Some(target) = self.drop_target(tab, into.as_deref()) else {
            return fx;
        };
        let Ok(plan) = dnd::plan(&paths, &target, keys) else {
            return fx;
        };
        let sources: Vec<Source> = items
            .into_iter()
            .filter_map(|(at, is_dir)| {
                let name = path::file_name(&at)?.to_string();
                Some(Source {
                    path: at,
                    name,
                    is_dir,
                })
            })
            .collect();
        let dest = plan.dest;
        if let DropTarget::Archive { .. } = target {
            return self.drop_into_archive(tab, sources, &dest);
        }
        let mode = match plan.effect {
            DropEffect::Copy => Mode::Copy,
            DropEffect::Move => Mode::Move,
            DropEffect::Link => return self.drop_links(tab, sources, dest),
        };
        // those already in the folder: a copy makes « x (2) » beside them, a move leaves them
        let (here, elsewhere): (Vec<Source>, Vec<Source>) = sources
            .into_iter()
            .partition(|s| path::parent(&s.path).is_some_and(|p| path::same(&p, &dest)));
        let mut dragged = elsewhere.clone();
        let mut works = Vec::new();
        // (on SFTP or FTP nothing duplicates: Shift F5's words, the others still copied)
        let refused = (!here.is_empty() && mode == Mode::Copy)
            .then(|| self.duplicate_refusal(&dest))
            .flatten();
        if let Some(text) = &refused
            && let Some((p, t)) = self.locate(tab)
        {
            self.say(p, t, text);
        }
        if refused.is_none() && !here.is_empty() && mode == Mode::Copy {
            dragged.extend(here.iter().cloned());
            works.push(Work::Duplicate {
                sources: here,
                name: None,
            });
        }
        if !elsewhere.is_empty() {
            works.push(Work::Transfer {
                mode,
                sources: elsewhere,
                dest: dest.clone(),
                folder: true,
                on_conflict: OnConflict::Ask,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            });
        }
        if works.is_empty() {
            return fx;
        }
        // (as F5 and F6: the sources' marks go where Hold shows them)
        self.unmark_dragged(&dragged);
        for work in works {
            self.start_op(work, tab, Origin::New, false, &mut fx);
        }
        self.tick_ops();
        if refused.is_none()
            && let Some((p, t)) = self.locate(tab)
        {
            let text = match mode {
                Mode::Copy => messages::DROP_COPY_STARTED,
                Mode::Move => messages::DROP_MOVE_STARTED,
            };
            self.say(p, t, text);
        }
        fx
    }

    /// A drop onto a folder `dest` of an archive Hold changes (lot 8): a copy into it, always, as
    /// one « Mise à jour de a.zip »; not undone (decision 32). What comes from that archive itself
    /// does nothing.
    fn drop_into_archive(&mut self, tab: TabId, sources: Vec<Source>, dest: &Path) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let Some(place) = self.tab(p, t).place.at(dest) else {
            return fx;
        };
        let from_it = |s: &Source| path::below(&place.file, &s.path).is_some();
        if sources.is_empty() || sources.iter().any(from_it) {
            return fx;
        }
        self.unmark_dragged(&sources);
        let work = Work::EditArchive {
            edit: crate::ops::ArchiveEdit::Add {
                sources,
                inner: place.inner,
            },
            archive: place.file,
        };
        self.start_op(work, tab, Origin::New, false, &mut fx);
        self.tick_ops();
        self.say(p, t, messages::DROP_INTO_ARCHIVE_STARTED);
        fx
    }

    /// Alt held: a shortcut of each of `sources` in `dest`, all in one operation that Ctrl Z
    /// undoes, as « Créer » of Ctrl Maj F5 (decision 155): it starts at once, outside the copy
    /// queue, and says what it made when done. No window: a name already in `dest`
    /// as a tab lists it, or given to another of these links, takes ` (2)` as Explorer does;
    /// one Hold has not listed fails the link alone, nothing is replaced.
    fn drop_links(&mut self, tab: TabId, sources: Vec<Source>, dest: PathBuf) -> Effects {
        let mut fx = Effects::default();
        if sources.is_empty() {
            return fx;
        }
        let listed: &[Entry] = (self.panes.iter())
            .flat_map(|pane| pane.tabs.iter())
            .find(|t| path::same(t.path(), &dest) && t.results.is_none())
            .map_or(&[], |t| &t.list.entries);
        let mut chosen: Vec<String> = Vec::new();
        let links = (sources.into_iter())
            .map(|s| {
                let name = links::link_name(LinkKind::Shortcut, &s);
                let name = names::free_name(&name, false, |n| {
                    names::exists_here(listed, n, None).is_some()
                        || chosen.iter().any(|c| c.to_lowercase() == n.to_lowercase())
                });
                chosen.push(name.clone());
                (s, name)
            })
            .collect();
        let work = Work::CreateLinks {
            kind: LinkKind::Shortcut,
            dest,
            links,
        };
        self.start_op(work, tab, Origin::New, false, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// What a drag pressed on row `row` of the list drawn at `generation` takes out of Hold
    /// (decision 156): the marked entries the list shows when that row is marked, the row's own
    /// entry when nothing is marked and the cursor is on it, as an operation takes them
    /// ([`selection`](Self::selection)). Nothing for an older generation, a row neither marked
    /// nor under the cursor, `..`, or the inside of an archive (its files are not on the disk
    /// to be dragged).
    pub fn drag_paths(&self, tab: TabId, generation: u64, row: u32) -> Vec<PathBuf> {
        let Some((p, t)) = self.drawn(tab, generation) else {
            return Vec::new();
        };
        let here = self.tab(p, t);
        let Some(i) = here.list.index_at(row, here.up()) else {
            return Vec::new();
        };
        if here.inside() {
            return Vec::new();
        }
        let nothing_marked = !(here.list.order.iter()).any(|&j| here.marks.is(j));
        let taken = here.marks.is(i) || (nothing_marked && here.cursor.row == row);
        match taken {
            true => (self.selection(p, t).into_iter()).map(|s| s.path).collect(),
            false => Vec::new(),
        }
    }

    /// The folder a drag hovering row `row` of the list drawn at `generation` would drop into
    /// (decision 157): a folder's own path (inside an archive, its path in the archive), the
    /// tab's parent folder for `..`. `None` for a file, past the end, or an older generation.
    pub fn row_folder(&self, tab: TabId, generation: u64, row: u32) -> Option<PathBuf> {
        let (p, t) = self.drawn(tab, generation)?;
        let here = self.tab(p, t);
        let up = here.up();
        if up && row == 0 {
            return path::parent(here.path());
        }
        let entry = here.list.entry_at(row, up)?;
        entry
            .is_dir()
            .then(|| Source::new(here.path(), &entry.name, true).path)
    }

    /// The marks of `sources` go in every tab that shows their folder.
    fn unmark_dragged(&mut self, sources: &[Source]) {
        let mut tabs = Vec::new();
        for (p, pane) in self.panes.iter().enumerate() {
            for (t, tab) in pane.tabs.iter().enumerate() {
                let of =
                    |s: &Source| path::parent(&s.path).is_some_and(|d| path::same(&d, tab.path()));
                let theirs: Vec<Source> = sources.iter().filter(|s| of(s)).cloned().collect();
                if !theirs.is_empty() {
                    tabs.push((p, t, theirs));
                }
            }
        }
        for (p, t, theirs) in tabs {
            self.unmark_sources(p, t, &theirs);
        }
    }
}
