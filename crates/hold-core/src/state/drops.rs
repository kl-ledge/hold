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
use crate::listing::TabId;
use crate::messages;
use crate::ops::{Mode, OnConflict, Source, Work};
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
    fn drop_target(&self, tab: TabId, into: Option<&Path>) -> Option<DropTarget> {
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
        // (a folder of an archive's list is in that archive. Hold writes in no archive yet: the
        // archives that can be changed come with their own PR, and turn `writable` on)
        if in_tab && here.inside() {
            return Some(DropTarget::Archive {
                path: dest,
                writable: false,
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

    /// `items` (each with whether it is a folder) dropped onto tab `tab`, or `into`, with `keys`
    /// held: copied or moved into the queue at once, the alert line saying so. A refused drop
    /// does nothing: the drag picture said why. Shortcuts (Alt) are not made yet: they come with
    /// the shortcuts' operation (decision 147).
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
        let mode = match plan.effect {
            DropEffect::Copy => Mode::Copy,
            DropEffect::Move => Mode::Move,
            DropEffect::Link => return fx,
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
        // those already in the folder: a copy makes « x (2) » beside them, a move leaves them
        let (here, elsewhere): (Vec<Source>, Vec<Source>) = sources
            .into_iter()
            .partition(|s| path::parent(&s.path).is_some_and(|p| path::same(&p, &dest)));
        let mut dragged = elsewhere.clone();
        let mut works = Vec::new();
        if !here.is_empty() && mode == Mode::Copy {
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
        if let Some((p, t)) = self.locate(tab) {
            let text = match mode {
                Mode::Copy => messages::DROP_COPY_STARTED,
                Mode::Move => messages::DROP_MOVE_STARTED,
            };
            self.say(p, t, text);
        }
        fx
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
