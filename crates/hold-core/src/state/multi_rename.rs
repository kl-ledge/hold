//! Ctrl M's window in the state (lot 8): the entries it renames, the mask, the new names and
//! their refusals; « Renommer » starts one operation ([`Work::MultiRename`]), which Ctrl Z
//! undoes whole. The lines are taken by slices ([`Core::multi_rename_lines`]): a snapshot,
//! sent at each change, carries only the window's head.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::ops::Origin;
use super::{Core, Effects};
use crate::entry::Entry;
use crate::listing::TabId;
use crate::multi_rename::{self, Line, Place, RenameItem, RenameMask};
use crate::ops::Work;
use crate::path;

/// Where Ctrl M renames nothing: an archive, a search's results, `..` alone.
pub const NO_MULTI_RENAME: &str = "Pas de renommage multiple ici.";

/// The window, while it is open.
#[derive(Debug)]
pub(crate) struct MultiRenameWin {
    /// Its number: an answer for another window is not for it.
    pub id: u64,
    /// The tab it was opened from.
    pub tab: TabId,
    /// The folder of the entries.
    pub dir: PathBuf,
    /// The entries, in the list's order.
    pub items: Vec<RenameItem>,
    /// The folder's other names.
    pub others: Vec<String>,
    /// The folder's own name (`[P]`).
    pub parent: String,
    /// The fields.
    pub mask: RenameMask,
    /// The new names of the mask.
    pub lines: Vec<Line>,
    /// Grows at each new mask: lines of an older one are not shown.
    pub version: u64,
}

/// Ctrl M's window, as the snapshot carries it (without its lines).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiRenameView {
    /// The window's number, which the answers give back.
    pub id: u64,
    /// The lines of this mask: those [`Core::multi_rename_lines`] gives of another are old.
    pub version: u64,
    /// The fields.
    pub mask: RenameMask,
    /// `Renommer 6 fichiers`.
    pub title: String,
    /// How many lines.
    pub count: usize,
    /// How many are refused.
    pub refused: usize,
    /// The line at the bottom ([`multi_rename::summary`]).
    pub summary: String,
    /// `Renommer 5 fichiers`.
    pub button: String,
    /// The button can be pressed: no refusal, and a name that changes.
    pub can_rename: bool,
}

/// One line of the list, as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameLineView {
    /// The name now.
    pub from: String,
    /// The new one.
    pub to: String,
    /// Why it is refused, in words.
    pub refusal: Option<String>,
    /// The name changes.
    pub changes: bool,
}

/// A slice of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameLines {
    /// The mask they are of.
    pub version: u64,
    /// The first one's place.
    pub start: usize,
    /// The lines.
    pub lines: Vec<RenameLineView>,
}

impl MultiRenameWin {
    fn compute(&mut self, core_tz: &dyn crate::format::LocalOffset) {
        let place = Place {
            parent: &self.parent,
            others: &self.others,
            tz: core_tz,
        };
        self.lines = multi_rename::compute(&self.items, &self.mask, &place);
        self.version += 1;
    }

    fn can_rename(&self) -> bool {
        multi_rename::refused(&self.lines) == 0 && self.lines.iter().any(Line::changes)
    }
}

impl Core {
    /// Ctrl M: the window, on the marked entries of the active tab, else the one under the
    /// cursor; in a flat view, each file in its own folder. Refused in an archive, a search's
    /// results, on `..` alone (alert line).
    pub(super) fn multi_rename_open(&mut self) {
        if self.dialog_view().is_some() || self.multi_rename.is_some() {
            return;
        }
        let (p, t) = self.active();
        // (a share's own words)
        if self.on_server(p, t) {
            self.refused_inside(p, t);
            return;
        }
        let sources = self.selection(p, t);
        let tab = self.tab(p, t);
        let flat = tab.flat_root().map(std::path::Path::to_path_buf);
        let elsewhere = (tab.shows_results() && flat.is_none()) || self.in_archive(p, t);
        if elsewhere || sources.is_empty() {
            self.say(p, t, NO_MULTI_RENAME);
            return;
        }
        let dir = flat.clone().unwrap_or_else(|| tab.path().to_path_buf());
        let chosen: HashSet<&str> = sources.iter().map(|s| s.name.as_str()).collect();
        let entries = &tab.list.entries;
        let named: HashMap<&str, &Entry> = (entries.iter())
            .filter(|e| chosen.contains(&*e.name))
            .map(|e| (&*e.name, e))
            .collect();
        // (a flat view's entries are named by their whole path)
        let below = |e: &Entry| match &flat {
            Some(root) => path::below(root, Path::new(&*e.name))
                .unwrap_or_default()
                .replace('/', "\\"),
            None => e.name.to_string(),
        };
        let items: Vec<RenameItem> = (sources.iter())
            .filter_map(|s| named.get(s.name.as_str()))
            .map(|e| {
                let whole = below(e);
                let (folder, name) = whole.rsplit_once('\\').unwrap_or(("", &whole));
                RenameItem {
                    name: name.to_string(),
                    folder: folder.to_string(),
                    is_dir: e.is_dir(),
                    modified_ms: e.modified_ms,
                }
            })
            .collect();
        let others = (entries.iter())
            .filter(|e| !chosen.contains(&*e.name))
            .map(below)
            .collect();
        // (a flat view lists no folder: those its files are in have their names too)
        let mut others: Vec<String> = others;
        if flat.is_some() {
            let mut folders: HashSet<String> = HashSet::new();
            for e in entries.iter() {
                let mut whole = below(e);
                while let Some((up, _)) = whole.rsplit_once('\\') {
                    if !folders.insert(up.to_string()) {
                        break;
                    }
                    whole = up.to_string();
                }
            }
            others.extend(folders);
        }
        let parent = path::file_name(&dir).unwrap_or_default().to_string();
        let tab = tab.id;
        let mut win = MultiRenameWin {
            id: self.next_window(),
            tab,
            dir,
            items,
            others,
            parent,
            mask: RenameMask::default(),
            lines: Vec::new(),
            version: 0,
        };
        win.compute(self.env.tz.as_ref());
        self.multi_rename = Some(win);
    }

    /// A field of the window changed: the new names of `mask`.
    pub fn multi_rename_set(&mut self, id: u64, mask: RenameMask) {
        let tz = self.env.tz.clone();
        if let Some(win) = self.multi_rename.as_mut().filter(|w| w.id == id) {
            win.mask = mask;
            win.compute(tz.as_ref());
        }
    }

    /// `count` lines of the list from `start`, of the mask `version` is; `None`: the window
    /// is closed, or another one.
    pub fn multi_rename_lines(&self, id: u64, start: usize, count: usize) -> Option<RenameLines> {
        let win = self.multi_rename.as_ref().filter(|w| w.id == id)?;
        let lines = (win.lines.iter().skip(start).take(count))
            .map(|l| RenameLineView {
                from: l.from.clone(),
                to: l.to.clone(),
                refusal: l.refusal.as_ref().map(multi_rename::Refusal::text),
                changes: l.changes(),
            })
            .collect();
        Some(RenameLines {
            version: win.version,
            start,
            lines,
        })
    }

    /// « Renommer »: the names that change are renamed, all of them or none; the window
    /// closes. With a refusal, or nothing that changes, nothing is done.
    pub fn multi_rename_confirm(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.multi_rename.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        if !win.can_rename() {
            return fx;
        }
        let names = (win.items.iter().zip(&win.lines))
            .filter(|(_, l)| l.changes())
            .map(|(i, l)| {
                let at = |name| multi_rename::under(i, name);
                (at(&l.from), at(&l.to))
            })
            .collect();
        let (dir, tab) = (win.dir.clone(), win.tab);
        self.multi_rename = None;
        let tab = match self.locate(tab) {
            Some(_) => tab,
            None => self.tab(self.active().0, self.active().1).id,
        };
        self.start_op(
            Work::MultiRename { dir, names },
            tab,
            Origin::New,
            false,
            &mut fx,
        );
        self.follow_preview(&mut fx);
        fx
    }

    /// « Annuler », Escape: the window closes, nothing is renamed.
    pub fn multi_rename_cancel(&mut self, id: u64) {
        if self.multi_rename.as_ref().is_some_and(|w| w.id == id) {
            self.multi_rename = None;
        }
    }

    pub(crate) fn multi_rename_view(&self) -> Option<MultiRenameView> {
        self.multi_rename.as_ref().map(|w| MultiRenameView {
            id: w.id,
            version: w.version,
            mask: w.mask.clone(),
            title: multi_rename::title(w.items.len()),
            count: w.lines.len(),
            refused: multi_rename::refused(&w.lines),
            summary: multi_rename::summary(&w.lines),
            button: multi_rename::button(&w.lines),
            can_rename: w.can_rename(),
        })
    }
}
