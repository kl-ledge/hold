//! Utilisation du disque in the state (Ctrl Maj U, lot 8 PR 7). The measure opens in the place
//! of the inactive pane, as the quick view, which it closes (decision 15). The walk is the
//! engine's ([`DiskUsageJob`]); its news come back through [`Core::on_disk_usage`]. The tree
//! is kept while the pane is open, for the doublons (PR 20, [`super::duplicates`]), and
//! dropped when it closes, with their search.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::duplicates::{Dups, START_MIN};
use serde::{Deserialize, Serialize};

use super::intents::Step;
use super::tab::{Cursor, Target};
use super::{Core, Effects};
use crate::disk_tree::{DiskTree, UsageNews, UsageProgress};
use crate::keymap::Action;
use crate::path;
use crate::snapshot::{DiskUsageView, UsageCellView, UsageRowView};
use crate::sort::natural_cmp;
use crate::treemap::{Rect, squarify};

/// Where Ctrl Maj U measures nothing: in an archive, in search results, on a server.
pub const NO_DISK_USAGE: &str = "Pas de mesure ici.";

/// The most rows the list shows: past it, the smallest are left out of the list (the map's
/// last cell still counts them).
pub const MAX_USAGE_ROWS: usize = 500;

/// Entries under this part of the folder seen share the map's last cell (« 50 autres »), as
/// in the mockup: smaller cells could not be seen nor clicked.
const SMALL_SHARE: f64 = 0.004;

/// A walk to start: the engine measures `root` and answers as `token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskUsageJob {
    /// The news of this walk carry it; others are dropped.
    pub token: u64,
    /// The folder measured.
    pub root: PathBuf,
}

/// What « Ouvrir dans le volet » opens in the measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UsageItem {
    /// The row under the measure's cursor, or the copy under the doublons' (the keys).
    Cursor,
    /// This row of the list, or its cell of the map.
    Row {
        /// Its index in the view's rows.
        row: u32,
    },
    /// This copy of the doublons.
    Copy {
        /// Its group.
        group: u32,
        /// Its place in the group.
        copy: u32,
    },
}

/// An entry of the measure to look for before a pane opens it: the measure may be old. The
/// answer goes to [`Core::on_usage_there`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageThereJob {
    /// The look: a later one makes its answer late.
    pub check: u64,
    /// The entry.
    pub path: PathBuf,
}

/// The entry being looked for, and how it opens once found.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Opening {
    check: u64,
    path: PathBuf,
    dir: bool,
    new_tab: bool,
}

/// An entry the measure still shows, gone from the disk.
fn gone_text(name: &str) -> String {
    format!("« {name} » est introuvable : supprimé, déplacé ou renommé depuis la mesure.")
}

/// The measure open.
#[derive(Debug)]
pub(crate) struct Usage {
    token: u64,
    pub(super) root: PathBuf,
    progress: UsageProgress,
    pub(super) tree: Option<Arc<DiskTree>>,
    gone: bool,
    /// The folder seen, by its id in the tree (0, the one measured, while it is walked).
    at: u32,
    cursor: usize,
    /// The pane has the keyboard (Tab, decision 70).
    pub(crate) keys: bool,
    /// Les doublons searched in it (PR 20), from its tree.
    pub(super) dups: Option<Dups>,
    /// The doublons' minimum size, in bytes.
    pub(super) min: u64,
    /// The entry a pane is about to open, looked for on the disk.
    opening: Option<Opening>,
    /// What went wrong with it, until the next gesture.
    pub(super) say: Option<String>,
}

/// A line, before the view.
struct Line {
    name: String,
    size: u64,
    files: u64,
    dir: bool,
    id: Option<u32>,
}

impl Usage {
    fn running(&self) -> bool {
        self.tree.is_none()
    }

    /// The doublons' search under way, to stop with the measure.
    pub(super) fn stop_dups(&self, fx: &mut Effects) {
        if let Some(d) = self.dups.as_ref().filter(|d| d.running()) {
            fx.stop_duplicates = Some(d.token());
        }
    }

    /// The folder seen's entries, the biggest first; same size: by name, as the list shows.
    fn lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = match &self.tree {
            Some(t) => t
                .children(self.at)
                .map(|i| Line {
                    name: t.name(i).to_string(),
                    size: t.size(i),
                    files: u64::from(t.files(i)),
                    dir: t.is_dir(i),
                    id: Some(i),
                })
                .collect(),
            None => self
                .progress
                .top
                .iter()
                .map(|e| Line {
                    name: e.name.clone(),
                    size: e.size,
                    files: u64::from(e.files),
                    dir: e.dir,
                    id: None,
                })
                .collect(),
        };
        lines.sort_by(|a, b| {
            b.size
                .cmp(&a.size)
                .then_with(|| natural_cmp(&a.name, &b.name))
        });
        lines
    }
}

impl Core {
    /// Ctrl Maj U: measures the folder under the cursor (the folder shown on `..` or a file),
    /// or closes the measure open.
    pub fn disk_usage_toggle(&mut self) -> Effects {
        let mut fx = Effects::default();
        if let Some(usage) = self.disk_usage.take() {
            if usage.running() {
                fx.stop_disk_usage = Some(usage.token);
            }
            usage.stop_dups(&mut fx);
            return fx;
        }
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        if self.on_server(p, t) || tab.shows_results() || self.in_archive(p, t) {
            self.say(p, t, NO_DISK_USAGE);
            return fx;
        }
        let tab = self.tab(p, t);
        let here = tab.path().to_path_buf();
        let root = match tab.list.entry_at(tab.cursor.row, tab.up()) {
            Some(e) if e.is_dir() => here.join(&*e.name),
            _ => here,
        };
        self.usage_token += 1;
        let token = self.usage_token;
        self.preview.quick = false;
        self.disk_usage = Some(Usage {
            token,
            root: root.clone(),
            progress: UsageProgress::default(),
            tree: None,
            gone: false,
            at: 0,
            cursor: 0,
            keys: false,
            dups: None,
            min: START_MIN,
            opening: None,
            say: None,
        });
        fx.disk_usage = Some(DiskUsageJob { token, root });
        fx
    }

    /// News of the walk `token`; those of a measure closed or replaced are dropped.
    pub fn on_disk_usage(&mut self, token: u64, news: UsageNews) -> Effects {
        if let Some(usage) = self.disk_usage.as_mut().filter(|u| u.token == token) {
            match news {
                UsageNews::Progress(p) => usage.progress = p,
                UsageNews::Done { tree, gone } => {
                    usage.progress.uncounted = tree.uncounted();
                    usage.tree = Some(tree);
                    usage.gone = gone;
                }
            }
        }
        Effects::default()
    }

    /// Arrêter: the walk ends with what it found.
    pub fn disk_usage_stop(&mut self) -> Effects {
        let mut fx = Effects::default();
        if let Some(usage) = self.disk_usage.as_ref().filter(|u| u.running()) {
            fx.stop_disk_usage = Some(usage.token);
        }
        fx
    }

    /// A click or Entrée on row `row`: into it when it is a folder of the finished tree.
    pub fn disk_usage_enter(&mut self, row: u32) {
        let Some(usage) = self.disk_usage.as_mut() else {
            return;
        };
        usage.say = None;
        let lines = usage.lines();
        if let Some(Line {
            dir: true,
            id: Some(id),
            ..
        }) = lines.get(row as usize)
        {
            usage.at = *id;
            usage.cursor = 0;
        }
    }

    /// Retour arrière: up one folder, never above the one measured. The cursor goes back on
    /// the folder left.
    pub fn disk_usage_up(&mut self) {
        let Some(usage) = self.disk_usage.as_mut() else {
            return;
        };
        usage.say = None;
        let Some(parent) = usage.tree.as_ref().and_then(|t| t.parent(usage.at)) else {
            return;
        };
        let left = usage.at;
        usage.at = parent;
        usage.cursor = usage
            .lines()
            .iter()
            .position(|l| l.id == Some(left))
            .unwrap_or(0);
    }

    /// Moves the pane's cursor by `by` rows, within the list.
    pub fn disk_usage_move(&mut self, by: i64) {
        if let Some(usage) = self.disk_usage.as_mut() {
            let n = usage.lines().len().min(MAX_USAGE_ROWS);
            let to = (usage.cursor as i64 + by).clamp(0, n.saturating_sub(1) as i64);
            usage.cursor = to as usize;
            usage.say = None;
        }
    }

    /// « Ouvrir dans le volet » (`new_tab`: « dans un nouvel onglet »): the cursor goes on
    /// `item`, which is looked for on the disk first. Nothing on what the lists do not have.
    pub fn disk_usage_open(&mut self, item: UsageItem, new_tab: bool) -> Effects {
        let mut fx = Effects::default();
        self.usage_token += 1;
        let check = self.usage_token;
        let Some(usage) = self.disk_usage.as_mut() else {
            return fx;
        };
        usage.say = None;
        let row = match (item, usage.dups.as_mut()) {
            (UsageItem::Row { row }, _) => Some(row as usize),
            (UsageItem::Cursor, None) => Some(usage.cursor),
            (UsageItem::Cursor, Some(_)) | (UsageItem::Copy { .. }, _) => None,
        };
        let found = match (row, item) {
            (Some(row), _) => {
                let line = (usage.lines().into_iter().take(MAX_USAGE_ROWS)).nth(row);
                line.map(|l| {
                    usage.cursor = row;
                    let seen = usage.tree.as_ref().map(|t| t.path(usage.at));
                    let seen = seen.unwrap_or_else(|| usage.root.clone());
                    (path::join(&seen, &l.name), l.dir)
                })
            }
            (None, item) => usage.dups.as_mut().and_then(|d| {
                if let UsageItem::Copy { group, copy } = item {
                    d.point(group as usize, copy as usize)?;
                }
                Some((d.pointed()?, false))
            }),
        };
        if let Some((path, dir)) = found {
            usage.opening = Some(Opening {
                check,
                path: path.clone(),
                dir,
                new_tab,
            });
            fx.usage_there = Some(UsageThereJob { check, path });
        }
        fx
    }

    /// Whether the entry looked for as `check` is still there: the pane beside the measure
    /// shows it (a folder: its inside; a file: its folder, the cursor on it) and takes the
    /// keyboard, the measure left as it is. Gone: the measure says so, no pane moves.
    pub fn on_usage_there(&mut self, check: u64, there: bool) -> Effects {
        let mut fx = Effects::default();
        let Some(usage) = self.disk_usage.as_mut() else {
            return fx;
        };
        let Some(open) = usage.opening.take_if(|o| o.check == check) else {
            return fx;
        };
        if !there {
            let name = path::file_name(&open.path).unwrap_or_default();
            usage.say = Some(gone_text(name));
            return fx;
        }
        usage.keys = false;
        let (dir, name) = match (open.dir, path::parent(&open.path)) {
            (false, Some(parent)) => {
                let name = path::file_name(&open.path).map(Arc::<str>::from);
                (parent, name)
            }
            _ => (open.path, None),
        };
        self.begin();
        let (p, t) = self.active();
        if open.new_tab {
            self.open_dir_in_new_tab(p, t, dir.clone(), &mut fx);
        } else if path::same(&dir, self.tab(p, t).path()) {
            self.take_tab(p, t, &dir, name.is_some(), &mut fx);
        } else {
            // (a locked tab: in a new one)
            self.go(p, t, Step::To(dir.clone()), &mut fx);
        }
        if let Some(name) = name {
            self.point_at(&dir, name);
        }
        fx
    }

    /// The active tab, going to `dir`, is to have its cursor on `name`, said gone or hidden if
    /// the listing does not show it.
    fn point_at(&mut self, dir: &Path, name: Arc<str>) {
        let (p, t) = self.active();
        let tab = self.tab_mut(p, t);
        let up = tab.up();
        tab.expect = None;
        tab.cursor = Cursor::on(Target::Entry(name.clone()));
        tab.cursor.resolve(&tab.list, up);
        tab.asked = Some((dir.to_path_buf(), name));
    }

    /// The keys of decision 70, before the panes': Tab (to the other pane, where the measure
    /// stands) puts the keyboard in the measure and gives it back; there, ↑ ↓ (PgUp, PgDn,
    /// Début, Fin) move its cursor, Entrée goes in, Retour arrière goes up, Échap or Ctrl Maj U
    /// close it, and every other key does nothing, as in the viewer. `None`: the pane's.
    pub(super) fn disk_usage_key(&mut self, action: Action, page_rows: u32) -> Option<Effects> {
        let usage = self.disk_usage.as_mut()?;
        if !usage.keys {
            if action != Action::OtherPane {
                return None;
            }
            usage.keys = true;
            return Some(Effects::default());
        }
        let page = i64::from(page_rows.max(1));
        if let Some(fx) = self.duplicates_key(action, page) {
            return Some(fx);
        }
        let usage = self.disk_usage.as_mut()?;
        match action {
            Action::OtherPane => usage.keys = false,
            Action::Up => self.disk_usage_move(-1),
            Action::Down => self.disk_usage_move(1),
            Action::PageUp => self.disk_usage_move(-page),
            Action::PageDown => self.disk_usage_move(page),
            Action::First => self.disk_usage_move(i64::MIN / 2),
            Action::Last => self.disk_usage_move(i64::MAX / 2),
            Action::Open => {
                let row = usage.cursor as u32;
                self.disk_usage_enter(row);
            }
            Action::Parent => self.disk_usage_up(),
            Action::TabOpenUnderCursor => {
                return Some(self.disk_usage_open(UsageItem::Cursor, true));
            }
            Action::SearchStop | Action::DiskUsage => return Some(self.disk_usage_toggle()),
            _ => {}
        }
        Some(Effects::default())
    }

    /// Closes the measure without a word: another view takes its place.
    pub(super) fn disk_usage_close(&mut self, fx: &mut Effects) {
        if let Some(usage) = self.disk_usage.take() {
            if usage.running() {
                fx.stop_disk_usage = Some(usage.token);
            }
            usage.stop_dups(fx);
        }
    }

    /// The measure, for the snapshot.
    pub(crate) fn disk_usage_view(&self) -> Option<DiskUsageView> {
        let usage = self.disk_usage.as_ref()?;
        let lines = usage.lines();
        let (total, files, folders, path) = match &usage.tree {
            Some(t) => (
                t.size(usage.at),
                u64::from(t.files(usage.at)),
                u64::from(t.folders(usage.at)),
                t.path(usage.at),
            ),
            None => (
                lines.iter().map(|l| l.size).sum(),
                usage.progress.files,
                0,
                usage.root.clone(),
            ),
        };
        let share = |size: u64| match total {
            0 => 0.0,
            _ => (size as f64 / total as f64) as f32,
        };
        let rows: Vec<UsageRowView> = lines
            .iter()
            .take(MAX_USAGE_ROWS)
            .map(|l| UsageRowView {
                name: l.name.clone(),
                size: l.size,
                share: share(l.size),
                files: l.files,
                dir: l.dir,
            })
            .collect();
        let big = lines
            .iter()
            .take(MAX_USAGE_ROWS)
            .take_while(|l| total > 0 && l.size as f64 / total as f64 >= SMALL_SHARE)
            .count();
        let rest: u64 = lines[big..].iter().map(|l| l.size).sum();
        let mut weights: Vec<u64> = lines[..big].iter().map(|l| l.size).collect();
        let others = lines.len() - big;
        if others > 0 && rest > 0 {
            weights.push(rest);
        }
        let rects = squarify(&weights, Rect::new(0.0, 0.0, 1.0, 1.0));
        let cells = rects
            .into_iter()
            .enumerate()
            .map(|(k, r)| UsageCellView {
                row: (k < big).then_some(k as u32),
                rest: if k < big { 0 } else { others as u32 },
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            })
            .collect();
        let uncounted = usage.progress.uncounted;
        Some(DiskUsageView {
            path: path.to_string_lossy().into_owned(),
            running: usage.running(),
            files_so_far: usage.progress.files,
            total,
            files,
            folders,
            rows,
            cells,
            cursor: usage.cursor as u32,
            keys: usage.keys,
            can_go_up: usage.at != 0,
            unreadable: uncounted.unreadable,
            online_only: uncounted.online_only,
            stopped: usage.tree.as_ref().is_some_and(|t| t.stopped()),
            gone: usage.gone,
            say: usage.say.clone().unwrap_or_default(),
        })
    }
}
