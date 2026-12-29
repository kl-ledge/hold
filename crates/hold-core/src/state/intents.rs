//! The intents: what keys, clicks and the workers' results do to the state.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::archives::folder_on_disk;
use super::passwords::Waiting;
use super::tab::{Cursor, DirSize, Fallback, ListState, Listing, Marks, Missing, Target};
use super::{
    Core, Effects, ListJob, OpenJob, Pane, ResortJob, SizeJob, SortJob, Tab, TerminalJob, View,
};
use crate::archive::{ArchiveFault, ArchivePlace, Place, opens_on_enter};
use crate::entry::Entry;
use crate::groups::grid_step;
use crate::history::{History, came_from};
use crate::keymap::Action;
use crate::listing::{Changes, FolderSize, ListError, TabId};
use crate::mask::Mask;
use crate::messages::{self, Alert, OpenFailure};
use crate::path;
use crate::sort::{SortKey, SortSpec};

/// How a tab moves in its history.
#[derive(Debug, Clone)]
pub(super) enum Step {
    To(PathBuf),
    /// Into this file, known to be an archive.
    Into(PathBuf),
    Back,
    Forward,
    /// That many places back (negative) or forward (positive): a place of the history popup.
    Jump(i32),
}

impl Core {
    /// Lists the active tab of each pane shown, the first time the state runs; tabs of the
    /// session are listed when they are first shown. A folder of the session that no
    /// longer exists opens its first parent that exists.
    ///
    /// A Hold without its window does not run it before the window comes: a folder that is away
    /// (a drive unplugged) would leave the session with nobody there to see it. Nothing the second
    /// time.
    pub fn start(&mut self) -> Effects {
        if std::mem::replace(&mut self.started, true) {
            return Effects::default();
        }
        let mut fx = Effects::default();
        for p in 0..self.shown() {
            let t = self.panes[p].active;
            self.show(p, t, &mut fx);
        }
        self.check_shortcuts(&mut fx);
        self.whats_new.start();
        fx
    }

    /// Clears the alert of the active tab: the first action after an alert takes it away.
    pub(super) fn begin(&mut self) {
        self.mark_run = None;
        let (p, t) = self.active();
        let tab = self.tab_mut(p, t);
        tab.alert = None;
        // any other action closes the rename field (a click elsewhere)
        tab.rename = None;
    }

    /// A key, a button or a menu, on the active pane. `page_rows` is how many rows the
    /// list shows, for PgUp and PgDn; `columns` how many tiles a line of the Icons view
    /// holds, for ↑ and ↓ there. While the viewer is open, only its own keys act; while Alt
    /// F7's window is, none: it has its own (« Rechercher », « Annuler »). « Comparer les
    /// dossiers » takes none either, but for the viewer F3 opens above it. Nor does anything
    /// while the « Quoi de neuf » page is open, but quitting: the page stays open, for the next
    /// start to show it again.
    pub fn act(&mut self, action: Action, page_rows: u32, columns: u32) -> Effects {
        let compare = self.compare.is_some() && !self.viewing();
        if self.advanced.is_some()
            || self.multi_rename.is_some()
            || compare
            || self.link.is_some()
            || self.shortcut_open()
            || (self.whats_new.view.open.is_some() && action != Action::Quit)
        {
            return Effects::default();
        }
        if action == Action::CommandPalette && !self.viewing() {
            self.palette_toggle();
            return Effects::default();
        }
        self.palette = false;
        if let Some(fx) = self.search_action(action) {
            return fx;
        }
        let mut fx = if self.viewing() {
            self.viewer_action(action)
        } else if let Some(fx) = self.disk_usage_key(action, page_rows) {
            fx
        } else {
            self.pane_action(action, page_rows, columns)
        };
        self.follow_preview(&mut fx);
        fx
    }

    fn pane_action(&mut self, action: Action, page_rows: u32, columns: u32) -> Effects {
        let run = self.mark_run;
        self.begin();
        let mut fx = Effects::default();
        if self.flat_key(action, &mut fx) || self.results_key(action, &mut fx) {
            return fx;
        }
        let (p, t) = self.active();
        let page = page_rows.max(1);
        let icons = self.tab(p, t).view == View::Icons;
        let line = if icons { columns.max(1) } else { 1 };
        // (the Icons view of a grouped list: each group on lines of its own, decision 258)
        let bands = match &self.tab(p, t).list.groups {
            Some(g) if icons => Some(g.head_rows(self.tab(p, t).up())),
            _ => None,
        };
        let step = |row: u32, rows: u32, down: bool, times: u32| {
            let heads = bands.as_deref().unwrap_or_default();
            (0..times.max(1)).fold(row, |r, _| grid_step(r, rows, heads, line, down))
        };
        match action {
            Action::Open => {
                let row = self.tab(p, t).cursor.row;
                self.open_at(p, t, row, &mut fx);
            }
            Action::Parent => {
                if let Some(up) = path::up(self.tab(p, t).path()) {
                    self.go(p, t, Step::To(up), &mut fx);
                }
            }
            Action::EnterArchive => self.enter_cursor(p, t, &mut fx),
            Action::Back => {
                if self.tab(p, t).history.can_back() {
                    self.go(p, t, Step::Back, &mut fx);
                }
            }
            Action::Forward => {
                if self.tab(p, t).history.can_forward() {
                    self.go(p, t, Step::Forward, &mut fx);
                }
            }
            Action::DriveRoot => {
                if let Some(root) = path::root(self.tab(p, t).path())
                    && !path::same(&root, self.tab(p, t).path())
                {
                    self.go(p, t, Step::To(root), &mut fx);
                }
            }
            Action::EditPath => self.tab_mut(p, t).editing = true,
            Action::Refresh => self.refresh(p, t, &mut fx),
            Action::First => self.move_cursor(p, t, |_, _| 0),
            Action::Last => self.move_cursor(p, t, |_, rows| rows.saturating_sub(1)),
            Action::Up => self.move_cursor(p, t, |row, rows| step(row, rows, false, 1)),
            Action::Down => self.move_cursor(p, t, |row, rows| step(row, rows, true, 1)),
            Action::Left if self.on_group_head(p, t) => {
                self.group_fold(p, t, self.tab(p, t).cursor.row, Some(true));
            }
            Action::Right if self.on_group_head(p, t) => {
                self.group_fold(p, t, self.tab(p, t).cursor.row, Some(false));
            }
            Action::Left if icons => self.move_cursor(p, t, |row, _| row.saturating_sub(1)),
            Action::Right if icons => self.move_cursor(p, t, |row, _| row.saturating_add(1)),
            Action::Left | Action::Right => {}
            Action::PageUp if bands.is_some() => {
                self.move_cursor(p, t, |row, rows| step(row, rows, false, page / line))
            }
            Action::PageDown if bands.is_some() => {
                self.move_cursor(p, t, |row, rows| step(row, rows, true, page / line))
            }
            Action::PageUp => self.move_cursor(p, t, |row, _| row.saturating_sub(page)),
            Action::PageDown => self.move_cursor(p, t, |row, _| row.saturating_add(page)),
            Action::TabNew => self.tab_new(p, t, &mut fx),
            Action::TabOpenUnderCursor => self.tab_under_cursor(p, t, &mut fx),
            Action::TabClose => self.close(p, t, &mut fx),
            Action::TabCloseOthers => self.close_others(p, &mut fx),
            Action::TabReopen => self.reopen(p, &mut fx),
            Action::TabNext => {
                let n = self.panes[p].tabs.len();
                self.show(p, (t + 1) % n, &mut fx);
            }
            Action::TabPrev => {
                let n = self.panes[p].tabs.len();
                self.show(p, (t + n - 1) % n, &mut fx);
            }
            Action::TabGo(n) => {
                let len = self.panes[p].tabs.len();
                let to = if n >= 9 {
                    len - 1
                } else {
                    usize::from(n.max(1)) - 1
                };
                if to < len {
                    self.show(p, to, &mut fx);
                }
            }
            Action::TabLock => {
                let tab = self.tab_mut(p, t);
                tab.locked = !tab.locked;
            }
            Action::ViewDetails => self.tab_mut(p, t).view = View::Details,
            Action::ViewIcons => self.tab_mut(p, t).view = View::Icons,
            Action::SortName => self.sort_key(p, t, SortKey::Name, &mut fx),
            Action::SortExt => self.sort_key(p, t, SortKey::Ext, &mut fx),
            Action::SortDate => self.sort_key(p, t, SortKey::Modified, &mut fx),
            Action::SortSize => self.sort_key(p, t, SortKey::Size, &mut fx),
            Action::SortNone => self.sort_key(p, t, SortKey::Unsorted, &mut fx),
            Action::SortReverse => {
                let sort = self.tab(p, t).sort.reversed();
                self.set_sort(p, t, sort, &mut fx);
            }
            Action::ToggleHidden => self.toggle_hidden(&mut fx),
            Action::Quit => self.quit(&mut fx),
            Action::Settings => fx.open_settings = true,
            // (saved, but no change of Paramètres, as Ctrl H is not: its bottom line and
            // Annuler stay with what was changed there)
            Action::ToggleSidebar => self.prefs.sidebar.visible = !self.prefs.sidebar.visible,
            Action::UiScaleUp => fx.merge(self.ui_scale_step(super::UiScaleStep::Up)),
            Action::UiScaleDown => fx.merge(self.ui_scale_step(super::UiScaleStep::Down)),
            Action::UiScaleReset => fx.merge(self.ui_scale_step(super::UiScaleStep::Reset)),
            Action::OpenTerminal => {
                let at = self.tab(p, t);
                let (tab, results) = (at.id, at.results_disk_folder());
                // (a terminal cannot start inside an archive: beside it; nor in results; nor on
                // a server, where SFTP's is `ssh` and the local folder one of the history)
                let (dir, ssh) = match self.remote_terminal(p, t) {
                    Some(Ok(remote)) => remote,
                    // (a bastion chosen that cannot be gone through: no terminal at all)
                    Some(Err(alert)) => {
                        self.tab_mut(p, t).alert = alert;
                        return fx;
                    }
                    None => (results.unwrap_or_else(|| self.disk_folder(p, t)), None),
                };
                let chosen = self.prefs.command_line.terminal.as_ref();
                // (none chosen: the default that is there, without alert; not found yet:
                // the one chosen as it is, or Windows Terminal and PowerShell 7)
                let (terminal, fell_back, missing) = match (&self.terminals, chosen) {
                    (Some(pc), Some(chosen)) => {
                        let (opened, fell_back) = pc.resolve(chosen);
                        (opened, fell_back, pc.missing(chosen))
                    }
                    (Some(pc), None) => (pc.default_terminal(), false, Vec::new()),
                    (None, chosen) => (chosen.cloned().unwrap_or_default(), false, Vec::new()),
                };
                // (the alert line says it once a session)
                if fell_back && !self.terminal_fell_back {
                    self.terminal_fell_back = true;
                    self.tab_mut(p, t).alert =
                        Some(crate::messages::terminal_fell_back(&missing, &terminal));
                }
                fx.terminal = Some(TerminalJob {
                    tab,
                    dir,
                    terminal,
                    fell_back,
                    ssh,
                });
            }
            Action::OtherPane => {
                // (with the quick view open, Tab gives it the keyboard: the view's work)
                if self.shown() == 2 && !self.preview.quick {
                    let o = 1 - p;
                    let ot = self.panes[o].active;
                    self.focus(o, ot, &mut fx);
                }
            }
            Action::TwoPanes => {
                if std::mem::take(&mut self.preview.quick) {
                    // two panes are left
                    if self.shown() == 1 {
                        self.show_right(None, &mut fx);
                    }
                } else if self.shown() == 2 {
                    self.hide_right(&mut fx);
                } else {
                    self.show_right(None, &mut fx);
                }
            }
            // (nothing to swap while the quick view or the measure hides a pane: lot 8, decision 15)
            Action::SwapPanes if self.preview.quick || self.disk_usage.is_some() => {}
            Action::SwapPanes => {
                if self.shown() == 1 {
                    self.show_right(None, &mut fx);
                }
                // the keyboard keeps its side: it is on the other tabs now
                self.panes.swap(0, 1);
            }
            Action::OpenLeft => self.open_in_pane(0, &mut fx),
            Action::OpenRight => self.open_in_pane(1, &mut fx),
            Action::Mark | Action::MarkNoSize => {
                if let Some(i) = self.cursor_index(p, t) {
                    let on = !self.tab(p, t).marks.is(i);
                    self.set_mark(p, t, i, on);
                    // Space on a folder also walks it for its size
                    let tab = self.tab(p, t);
                    if action == Action::Mark
                        && tab
                            .list
                            .entries
                            .get(i as usize)
                            .is_some_and(|e| walkable(e) && tab.sizes.get(&e.name).is_none())
                    {
                        self.walk(p, t, i, &mut fx);
                        self.rows_changed(p, t);
                    }
                }
                // Space leaves the cursor where it is (owner's choice, 2026-12-21); Insert
                // goes on to the next entry, as in Total Commander
                if action == Action::MarkNoSize {
                    self.move_cursor(p, t, |row, _| row.saturating_add(1));
                }
            }
            Action::MarkUp | Action::MarkDown => {
                let index = self.cursor_index(p, t);
                // the first entry decides: from a marked one, the run unmarks
                let on = run.unwrap_or_else(|| !index.is_some_and(|i| self.tab(p, t).marks.is(i)));
                self.mark_run = Some(on);
                if let Some(i) = index {
                    self.set_mark(p, t, i, on);
                }
                if action == Action::MarkUp {
                    self.move_cursor(p, t, |row, _| line_up(row, line));
                } else {
                    self.move_cursor(p, t, |row, rows| line_down(row, rows, line));
                }
            }
            Action::MarkAll => self.mark_where(p, t, true, |_| true),
            Action::UnmarkAll => {
                self.save_marks(p, t);
                self.tab_mut(p, t).marks.unmark_all();
                self.rows_changed(p, t);
            }
            Action::InvertMarks => {
                self.save_marks(p, t);
                let tab = self.tab_mut(p, t);
                let order = tab.list.order.clone();
                for &i in order.iter() {
                    let Some(e) = tab.list.entries.get(i as usize) else {
                        continue;
                    };
                    if !e.is_dir() {
                        if tab.marks.is(i) {
                            let name = e.name.clone();
                            tab.marks.unmark(i, &name);
                        } else {
                            tab.marks.set(i, true);
                        }
                    }
                }
                self.rows_changed(p, t);
            }
            Action::MarkSameExt => {
                let tab = self.tab(p, t);
                let ext = tab
                    .list
                    .entry_at(tab.cursor.row, tab.up())
                    .filter(|e| !e.is_dir())
                    .map(|e| e.ext.clone());
                if let Some(ext) = ext {
                    self.mark_where(p, t, true, |e| !e.is_dir() && e.ext == ext);
                }
            }
            Action::RestoreMarks => {
                let tab = self.tab_mut(p, t);
                let entries = tab.list.entries.clone();
                if tab.marks.restore(&entries) {
                    self.rows_changed(p, t);
                }
            }
            Action::FolderSizes => {
                let tab = self.tab(p, t);
                let walk: Vec<u32> = tab
                    .list
                    .order
                    .iter()
                    .copied()
                    .filter(|&i| {
                        tab.list
                            .entries
                            .get(i as usize)
                            .is_some_and(|e| walkable(e) && tab.sizes.get(&e.name).is_none())
                    })
                    .collect();
                for i in walk {
                    self.walk(p, t, i, &mut fx);
                }
                if !fx.sizes.is_empty() {
                    self.rows_changed(p, t);
                }
            }
            // the popup is the view's; over a hidden pane, the quick view leaves its place (with
            // one pane, both popups are that pane's)
            Action::Disconnect => fx.merge(self.remote_disconnect()),
            Action::DrivesLeft | Action::DrivesRight => {
                if self.shown() == 2 {
                    self.uncover(usize::from(action == Action::DrivesRight), &mut fx);
                }
            }
            // the view's popups, dialogs and command line
            Action::MarkMask
            | Action::UnmarkMask
            | Action::InsertName
            | Action::InsertPath
            | Action::InsertPanePath
            | Action::CommandLine
            | Action::CommandHistory
            | Action::Complete
            | Action::ClearLine
            | Action::Favorites
            | Action::History
            | Action::QuickJump(_)
            | Action::QuickFilter => {}
            Action::QuickView => {
                self.preview.quick = !self.preview.quick;
                if self.preview.quick {
                    self.disk_usage_close(&mut fx);
                }
            }
            Action::DiskUsage => fx = self.disk_usage_toggle(),
            Action::FindDuplicates => fx = self.duplicates_start(),
            Action::View => self.open_viewer(),
            Action::Edit => self.edit_cursor(&mut fx),
            // the viewer's, closed; the zoom, the scroll and who has the keyboard are the view's
            Action::ViewerPrevious
            | Action::ViewerNext
            | Action::ViewerOpen
            | Action::ViewerClose
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::ZoomReset
            | Action::ScrollPageUp
            | Action::ScrollPageDown
            | Action::ScrollTop
            | Action::ScrollBottom
            | Action::MediaPlay
            | Action::MediaBack
            | Action::MediaForward
            | Action::MediaMute
            | Action::FocusPreview => {}
            // « Rechercher partout », taken by `act` (`state/search.rs`)
            Action::SearchEverywhere
            | Action::SearchUp
            | Action::SearchDown
            | Action::SearchPageUp
            | Action::SearchPageDown
            | Action::SearchOpen
            | Action::SearchOpenOther
            | Action::SearchClose
            | Action::SearchLeave
            | Action::SearchScope
            | Action::SearchForget
            | Action::SearchAllToPane => {}
            // the results tab's (`state/results.rs`), taken before
            Action::AdvancedSearch | Action::AdvancedSearchContent | Action::SearchStop => {}
            // the « Agents » panel is the view's
            Action::ShowAgents => {}
            // Ctrl M's window (`state/multi_rename.rs`, lot 8)
            Action::MultiRename => self.multi_rename_open(),
            // « Comparer les dossiers » (`state/compare.rs`, lot 8), Maj F2 and Ctrl Maj S
            Action::CompareFolders | Action::SyncFolders => return self.compare_open(),
            // « Créer un lien » (`state/links.rs`, lot 8)
            Action::CreateLink => return self.link_open(),
            // the flat view (`state/flat.rs`); in a flat view, taken before
            Action::FlatView => self.flat_toggle(&mut fx),
            // announced, not done yet: never in the table the views match (lot 6, decision 15)
            // « Comparer deux fichiers » (`state/compare_files.rs`, lot 8)
            Action::CompareFiles => return self.compare_files_from_panes(),
            Action::TreeView
            | Action::FullScreen
            | Action::CommandPalette
            | Action::NewWindow
            | Action::MainMenu
            | Action::Help => {}
            // lot 8 (decision 256): their rows alone, where the mouse is (the view places them
            // under the cursor's row when it can, through `context_menu`)
            Action::Tag => self.only_menu(p, t, true, &mut fx),
            Action::GroupBy => self.only_menu(p, t, false, &mut fx),
            // lot 3's operations (`state/ops.rs`)
            Action::CopyToOther
            | Action::Compress
            | Action::Unpack
            | Action::CheckArchive
            | Action::MoveToOther
            | Action::NewFolder
            | Action::Delete
            | Action::NewFile
            | Action::Duplicate
            | Action::RenameInPlace
            | Action::DeletePermanent
            | Action::ClipCopy
            | Action::ClipCut
            | Action::ClipPaste
            | Action::CopyPath
            | Action::CopyNames
            | Action::Properties
            | Action::ContextMenu
            | Action::Undo
            | Action::Redo
            | Action::ShowQueue
            | Action::PauseAll
            | Action::CancelCurrent
            | Action::Queue => self.op_action(action, &mut fx),
        }
        fx
    }

    /// Ctrl click on a row of the list drawn at `generation`: the cursor goes there and the
    /// row is marked or unmarked (never `..`). Dropped for an older generation.
    pub fn mark_row(&mut self, tab: TabId, generation: u64, row: u32) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.drawn(tab, generation) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        self.move_cursor(p, t, |_, _| row);
        if let Some(i) = self.cursor_index(p, t) {
            let on = !self.tab(p, t).marks.is(i);
            self.set_mark(p, t, i, on);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// Shift click on a row of the list drawn at `generation`: every row from the cursor's to
    /// that one is marked (never `..`), and the cursor goes there. Dropped for an older
    /// generation.
    pub fn mark_range(&mut self, tab: TabId, generation: u64, row: u32) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.drawn(tab, generation) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let from = self.tab(p, t).cursor.row;
        self.move_cursor(p, t, |_, _| row);
        let to = self.tab(p, t).cursor.row;
        let tab = self.tab_mut(p, t);
        let up = tab.up();
        let mut changed = false;
        for r in from.min(to)..=from.max(to) {
            if let Some(i) = tab.list.index_at(r, up)
                && !tab.marks.is(i)
            {
                tab.marks.set(i, true);
                changed = true;
            }
        }
        if changed {
            self.rows_changed(p, t);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// A drag that selects, on the list drawn at `generation` (decisions 144, 161): pressed on
    /// row `anchor`, now on row `row`. The rows from `anchor` to `row` are marked (never `..`),
    /// on top of the marks before the drag with Ctrl (`add`); without Ctrl, alone (the marks
    /// before are unmarked at its first step, as Ctrl Maj A, for Num /). A row the drag left is
    /// as it was before it: the state keeps those marks, every row's, not only the rows the page
    /// has. The cursor goes to `row`. Dropped, and the drag ended, for an older generation
    /// (another order: the rows hold other entries). `first` is the drag's first step: it starts
    /// from the marks as they are, even when a drag from the same row was left without its end
    /// (the page reloaded under it).
    pub fn drag_mark(
        &mut self,
        tab: TabId,
        generation: u64,
        anchor: u32,
        row: u32,
        add: bool,
        first: bool,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.drawn(tab, generation) else {
            self.drag = None;
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let same = !first
            && self
                .drag
                .as_ref()
                .is_some_and(|d| d.tab == tab && d.anchor == anchor && d.add == add);
        if !same {
            if !add {
                self.save_marks(p, t);
                self.tab_mut(p, t).marks.unmark_all();
                self.rows_changed(p, t);
            }
            self.drag = Some(DragMarks {
                tab,
                anchor,
                add,
                before: self.tab(p, t).marks.clone(),
                reached: anchor,
            });
        }
        self.move_cursor(p, t, |_, _| row);
        let to = self.tab(p, t).cursor.row;
        let Some(drag) = self.drag.as_mut() else {
            return fx;
        };
        let (from, reached) = (drag.anchor, std::mem::replace(&mut drag.reached, to));
        let swept = from.min(to)..=from.max(to);
        let tab = &mut self.panes[p].tabs[t];
        let up = tab.up();
        let mut changed = false;
        // the rows swept now, and those swept before that it no longer covers
        for r in from.min(to).min(reached)..=from.max(to).max(reached) {
            let Some(i) = tab.list.index_at(r, up) else {
                continue;
            };
            let on = swept.contains(&r) || drag.before.is(i);
            if tab.marks.is(i) == on {
                continue;
            }
            if on {
                tab.marks.set(i, true);
            } else if let Some(e) = tab.list.entries.get(i as usize) {
                let name = e.name.clone();
                tab.marks.unmark(i, &name);
            }
            changed = true;
        }
        if changed {
            self.rows_changed(p, t);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The drag that selects is over: the button let go, the window left, Échap.
    pub fn drag_mark_end(&mut self) -> Effects {
        self.drag = None;
        Effects::default()
    }

    /// « Marquer » (`mark`) or « Démarquer » with the masks `text` (see [`Mask`]) on tab
    /// `tab`.
    pub fn mark_mask(&mut self, tab: TabId, text: &str, mark: bool) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let mask = Mask::parse(text);
        self.mark_where(p, t, mark, |e| mask.matches(&e.name, e.is_dir()));
        self.follow_preview(&mut fx);
        fx
    }

    /// Shift let go: the next Shift ↑ or ↓ starts a run of its own.
    pub fn end_mark_run(&mut self) -> Effects {
        self.mark_run = None;
        Effects::default()
    }

    /// A click on a row of the list drawn at `generation`: the cursor goes there, and the
    /// tab and its pane become active. A click on rows of an older generation is dropped: the
    /// row may hold another entry now.
    pub fn cursor_to(&mut self, tab: TabId, generation: u64, row: u32) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.drawn(tab, generation) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        self.move_cursor(p, t, |_, _| row);
        self.follow_preview(&mut fx);
        fx
    }

    /// A double click on a row of the list drawn at `generation`: the cursor goes there and
    /// the row opens. Dropped for an older generation, as [`cursor_to`](Self::cursor_to).
    pub fn open_row(&mut self, tab: TabId, generation: u64, row: u32) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.drawn(tab, generation) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        self.move_cursor(p, t, |_, _| row);
        let row = self.tab(p, t).cursor.row;
        self.open_at(p, t, row, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// A folder typed in the path line, or a segment of it clicked: the tab goes there.
    /// `%NAME%` environment variables are expanded first; `d:` is the drive's root; a file's
    /// path opens its folder with the cursor on the file (see [`on_failed`](Self::on_failed)).
    /// Text that is not an absolute path gives the alert « Ce chemin n'est pas valide », with
    /// the text as typed.
    pub fn navigate(&mut self, tab: TabId, text: &str) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        self.tab_mut(p, t).editing = false;
        // an address typed (`sftp://vps-prod/var/www`), its kind offered (decision 165)
        match self.typed_address(text) {
            Some(super::typed::Typing::To(dir)) => {
                if !path::same(&dir, self.tab(p, t).path()) {
                    self.go(p, t, Step::To(dir), &mut fx);
                }
                self.follow_preview(&mut fx);
                return fx;
            }
            Some(super::typed::Typing::Refused(alert)) => {
                self.tab_mut(p, t).alert = Some(alert);
                return fx;
            }
            // (the list of the candidates is the view's, PR 9)
            Some(super::typed::Typing::Choose) => return fx,
            None => {}
        }
        // a remote folder by its path (`<sftp c1>/var/www`: history, favourites), its kind
        // offered (PR 2c)
        let remote = crate::remote::RemoteLocation::from_path(Path::new(text.trim()))
            .filter(|at| crate::remote::kind::is_offered(self.env.offered, at.kind))
            .and_then(|at| at.to_path());
        if let Some(dir) = remote {
            if !path::same(&dir, self.tab(p, t).path()) {
                self.go(p, t, Step::To(dir), &mut fx);
            }
            self.follow_preview(&mut fx);
            return fx;
        }
        let expanded = self.env.vars.expand(text.trim());
        match path::clean(&expanded) {
            Some(dir) => {
                if !path::same(&dir, self.tab(p, t).path()) {
                    self.go(p, t, Step::To(dir), &mut fx);
                }
            }
            None => self.tab_mut(p, t).alert = Some(messages::invalid_path(text)),
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// Escape in the path line: it shows the path again, nothing else changes.
    pub fn cancel_edit(&mut self, tab: TabId) -> Effects {
        if let Some((p, t)) = self.locate(tab) {
            self.tab_mut(p, t).editing = false;
        }
        Effects::default()
    }

    /// A click on a column header: that column, or the other direction if it is the one.
    pub fn sort_by(&mut self, tab: TabId, key: SortKey) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let sort = self.tab(p, t).sort.clicked(key);
        self.set_sort(p, t, sort, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// A drive of a pane's drives popup: its root in that pane's tab `tab`, which becomes
    /// the active one (a locked tab opens it in a new tab).
    pub fn drive_open(&mut self, tab: TabId, root: &str) -> Effects {
        self.navigate(tab, root)
    }

    /// A folder of the sidebar opened in a new tab (Ctrl clic, clic du milieu, « Ouvrir dans
    /// un nouvel onglet »): it opens in the pane whose active tab is `tab`, in the view and sort
    /// of a new tab, where « Position » says, as Ctrl ↑ does; that pane becomes the active one,
    /// and tab `tab` stays as it is, locked or not. The path is read as the path line reads it;
    /// a folder that is gone gives « Ce dossier n'existe plus : … » in tab `tab`, the new tab
    /// closed.
    pub fn tab_open(&mut self, tab: TabId, text: &str) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let expanded = self.env.vars.expand(text.trim());
        match path::clean(&expanded) {
            Some(dir) => self.open_dir_in_new_tab(p, t, dir, &mut fx),
            None => self.tab_mut(p, t).alert = Some(messages::invalid_path(text)),
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// A click on a tab.
    pub fn tab_select(&mut self, tab: TabId) -> Effects {
        let mut fx = Effects::default();
        if let Some((p, t)) = self.locate(tab) {
            self.begin();
            self.focus(p, t, &mut fx);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// A middle click on a tab, or « Fermer l'onglet » in its menu.
    pub fn tab_close(&mut self, tab: TabId) -> Effects {
        let mut fx = Effects::default();
        if let Some((p, t)) = self.locate(tab) {
            self.begin();
            self.close(p, t, &mut fx);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// « Verrouiller l'onglet » / « Déverrouiller l'onglet » in a tab's menu.
    pub fn tab_lock(&mut self, tab: TabId) -> Effects {
        if let Some((p, t)) = self.locate(tab) {
            self.begin();
            let tab = self.tab_mut(p, t);
            tab.locked = !tab.locked;
        }
        Effects::default()
    }

    /// A listing's results so far (or a sort's): taken if they are the tab's current
    /// listing, dropped if late. Returns whether the state changed. The quick view and the
    /// viewer follow once it is over, with [`on_listed`](Self::on_listed).
    pub fn on_progress(
        &mut self,
        tab: TabId,
        generation: u64,
        entries: Arc<[Entry]>,
        order: Arc<[u32]>,
        done: bool,
    ) -> bool {
        let Some((p, t)) = self.locate(tab) else {
            return false;
        };
        if self.tab(p, t).awaiting != generation {
            return false;
        }
        let rows_generation = self.next_generation();
        let show_hidden = self.show_hidden;
        let tab = self.tab_mut(p, t);
        let read = tab.reading == Some(generation);
        let old = std::mem::replace(&mut tab.list, Listing::new(entries, order, done));
        tab.marks.follow(&old.entries, &tab.list.entries, done);
        tab.generation = rows_generation;
        // (results found again are named by files of several folders: a name says too little)
        let same = done
            && old.state == ListState::Ready
            && !matches!(tab.place, Place::Results(_))
            && tab.list.same_rows(&old);
        if !same {
            tab.order_from = rows_generation;
        }
        // a listing (not a sort) sorted by size as it came in, without the folder sizes
        // known meanwhile: sorted again with them (`size_sort`)
        if done
            && tab.reading == Some(generation)
            && tab.sort.key == SortKey::Size
            && tab.sizes.any_known()
        {
            tab.sizes.sort_pending = true;
        }
        if done {
            tab.awaiting = rows_generation;
            if tab.reading == Some(generation)
                && let Some((dir, said)) = tab.said.take()
                && path::same(&dir, tab.path())
                && tab.alert.as_ref() == Some(&said)
            {
                tab.alert = None;
            }
            tab.reading = None;
            tab.fallback = None;
            tab.missing = Missing::Alert;
        }
        if done && read {
            tab.look_for_asked(show_hidden);
        }
        tab.find_cursor();
        self.regroup(p, t);
        let tab = self.tab_mut(p, t);
        // the quick filter's text changed: the cursor on its first entry, not on `..`
        if tab.filter_first && (done || !tab.list.order.is_empty()) {
            tab.filter_first = false;
            let up = tab.up();
            let first = if tab.list.order.is_empty() {
                0
            } else {
                u32::from(up)
            };
            tab.cursor.place(first, &tab.list, up);
        }
        // a listing again (the watch's rescan, Ctrl R) may bring a pasted file: its rename in
        // place opens (a new listing of the folder has given it up already: `list`)
        if done && read {
            self.rename_made(p, t);
        }
        true
    }

    /// A listing failed. A file's path (typed, passed in) opens its folder instead, the cursor
    /// on the file, in the history's place of the path. Otherwise the tab goes back to the
    /// folder it came from with the alert; after
    /// a refresh, or for a folder of the session, a folder that no longer exists gives its
    /// first parent that exists instead. A late failure is dropped.
    pub fn on_failed(&mut self, tab: TabId, generation: u64, error: ListError) -> Effects {
        let mut fx = self.take_failure(tab, generation, error);
        self.follow_preview(&mut fx);
        fx
    }

    pub(super) fn take_failure(
        &mut self,
        tab: TabId,
        generation: u64,
        error: ListError,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        if self.tab(p, t).awaiting != generation || error == ListError::Cancelled {
            return fx;
        }
        let dir = self.tab(p, t).path().to_path_buf();
        let by_watch = std::mem::take(&mut self.tab_mut(p, t).by_watch);
        // the archive's password is asked for, and the listing waits for it; the watch's reading
        // only says so: no window opens on its own
        if let ListError::Archive(
            fault @ (ArchiveFault::PasswordNeeded | ArchiveFault::PasswordWrong),
        ) = error
            && !by_watch
        {
            let place = &self.tab(p, t).place;
            let archive = place.archive().map_or(dir, |a| a.file.clone());
            let wrong = fault == ArchiveFault::PasswordWrong;
            self.ask_password(archive, wrong, Waiting::Listing { tab, generation });
            return fx;
        }
        // (as for a password)
        if error == ListError::Account && !by_watch && self.ask_account(&dir, tab, generation) {
            return fx;
        }
        // the disk still changes: nothing is said, the folder the tab goes back to is read again
        let tab = self.tab(p, t);
        let again = by_watch
            && !tab.pending.is_empty()
            && match (&tab.fallback, &tab.watch) {
                (Some(Fallback::Restore(back)), Some((watched, _))) => path::same(
                    watched,
                    &folder_on_disk(&back.place, back.history.current()),
                ),
                _ => false,
            };
        if again {
            self.tab_mut(p, t).pending.add(Changes::Rescan);
        }
        if !again
            && error == ListError::NotADirectory
            && let (Some(up), Some(name)) = (path::parent(&dir), path::file_name(&dir))
        {
            let name: Arc<str> = name.into();
            let tab = self.tab_mut(p, t);
            tab.history.replace_current(up);
            tab.cursor = Cursor::on(Target::Entry(name));
            tab.marks.clear();
            self.list(p, t, &mut fx);
            return fx;
        }
        if !again
            && error == ListError::NotFound
            && let Missing::Climb { alert } = self.tab(p, t).missing.clone()
        {
            let os = self.env.os_message.clone();
            let tab = self.tab_mut(p, t);
            if let Some(gone) = &alert {
                tab.alert = messages::list_failed(ListError::NotFound, gone, &*os);
            }
            tab.fallback = None;
            tab.marks.clear();
            tab.filter = None;
            tab.filter_first = false;
            tab.unfiltered = None;
            match path::parent(&dir) {
                Some(up) => {
                    tab.history.replace_current(up);
                    tab.cursor = Cursor::on(Target::Top);
                    self.list(p, t, &mut fx);
                }
                None => {
                    tab.list = Listing::failed();
                    tab.cursor = Cursor::on(Target::Top);
                    self.bump(p, t);
                }
            }
            return fx;
        }
        // (the root of an S3 account that may not list its buckets: a connection limited to
        // one lists it there, so only one with none gets here; recette 5.3)
        let alert = match crate::remote::RemoteLocation::from_path(&dir) {
            Some(at)
                if matches!(error, ListError::AccessDenied)
                    && at.kind == crate::remote::RemoteKind::S3
                    && at.path.trim_matches('/').is_empty() =>
            {
                Some(Alert {
                    before: crate::remote::kind::refusal::BUCKETS_REFUSED.to_string(),
                    subject: String::new(),
                    after: String::new(),
                })
            }
            _ => messages::list_failed(error, &dir, &*self.env.os_message),
        };
        if again {
            // (what was said before stays)
            let tab = self.tab(p, t);
            let (alert, said) = (tab.alert.clone(), tab.said.clone());
            self.go_back(p, t, dir, alert, &mut fx);
            self.tab_mut(p, t).said = said;
        } else if let ListError::Archive(_) = error
            && let Some(archive) = self.stuck_in(p, t, &dir)
        {
            self.leave_archive(p, t, &archive, alert, &mut fx);
        } else if self.goes_back(p, t) {
            self.go_back(p, t, dir, alert, &mut fx);
        } else {
            // nowhere to go back to: the tab stays, failed, with the alert
            let tab = self.tab_mut(p, t);
            tab.fallback = None;
            tab.list = Listing::failed();
            tab.marks.clear();
            tab.missing = Missing::Alert;
            tab.alert = alert;
            tab.find_cursor();
            self.bump(p, t);
        }
        fx
    }

    /// Whether tab `t`, whose folder could not be listed, has somewhere to go back to.
    pub(super) fn goes_back(&self, p: usize, t: usize) -> bool {
        match self.tab(p, t).fallback {
            Some(Fallback::Restore(_)) => true,
            Some(Fallback::Close { origin }) => {
                self.locate(origin).is_some() && self.panes[p].tabs.len() > 1
            }
            None => false,
        }
    }

    /// Tab `t` goes back to where it was, `dir` not having been listed ([`goes_back`](Self::goes_back)
    /// says it can), with `alert`; a tab opened for `dir` closes, and the alert goes to the one it
    /// was opened from.
    pub(super) fn go_back(
        &mut self,
        p: usize,
        t: usize,
        dir: PathBuf,
        alert: Option<Alert>,
        fx: &mut Effects,
    ) {
        match self.tab_mut(p, t).fallback.take() {
            Some(Fallback::Restore(saved)) => {
                let saved = *saved;
                let reading = saved.list.state == ListState::Reading;
                let tab = self.tab_mut(p, t);
                tab.history = saved.history;
                tab.place = saved.place;
                tab.cursor = saved.cursor;
                tab.missing = Missing::Alert;
                // (about the folder shown: a good listing of it takes it back)
                let here = path::same(&dir, tab.path());
                tab.said = alert.clone().filter(|_| here).map(|a| (dir, a));
                tab.alert = alert;
                tab.list = saved.list;
                tab.marks = saved.marks;
                tab.filter = saved.filter;
                tab.filter_first = false;
                let sizes = saved.sizes;
                if reading {
                    // it was itself still coming in: list it again, the cursor and the marks
                    // kept
                    self.list(p, t, fx);
                } else {
                    self.bump(p, t);
                }
                // the sizes known come back with their list
                self.tab_mut(p, t).sizes.extend(sizes);
                self.regroup(p, t);
                // the changes that came meanwhile, unless they are those of the folder left
                let here = self.disk_folder(p, t);
                let tab = self.tab_mut(p, t);
                let its = tab
                    .watch
                    .as_ref()
                    .is_some_and(|(d, _)| path::same(d, &here));
                if !its {
                    tab.pending = Default::default();
                }
                let id = tab.id;
                fx.merge(self.settle_changes(id));
            }
            Some(Fallback::Close { origin }) => {
                self.remove(p, t, false, fx);
                if let Some((op, ot)) = self.locate(origin) {
                    self.focus(op, ot, fx);
                    self.tab_mut(op, ot).alert = alert;
                }
            }
            None => {}
        }
    }

    /// A folder's size, walk `walk` of tab `tab` at `epoch`: shown on its folder's row (and
    /// counted in a sort by size, which runs again off the lock once no walk of the tab is
    /// left). Dropped when late: the tab listed its folder again since, or closed.
    pub fn on_size(&mut self, tab: TabId, epoch: u64, walk: u32, size: FolderSize) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let sizes = &mut self.tab_mut(p, t).sizes;
        let known = DirSize::Known {
            bytes: size.bytes,
            partial: size.partial,
        };
        if sizes.epoch != epoch {
            return fx;
        }
        let was = sizes.walk_of(walk).and_then(|n| sizes.get(&n));
        let Some(name) = sizes.finish(walk, known) else {
            return fx;
        };
        // kept on disk too, for the next lists that show the folder (lot 3)
        self.keep_size(p, t, &name, size);
        if was != Some(known) {
            self.rows_changed(p, t);
        }
        self.pump_checks(p, t, &mut fx);
        if was == Some(known) {
            return fx;
        }
        let tab = self.tab(p, t);
        // one sort for a batch of walks (Alt Shift Enter), not one per folder
        if tab.sort.key == SortKey::Size
            && tab.reading.is_none()
            && tab.list.state == ListState::Ready
            && !tab.sizes.computing()
        {
            self.reorder(p, t, &mut fx);
        }
        fx
    }

    /// The sort the tab's listing, just done, asks for: sorted by size while it came in, it is
    /// sorted again with the folder sizes known meanwhile. `None` when there is nothing to do;
    /// a sort asked once.
    pub fn size_sort(&mut self, tab: TabId) -> Option<SortJob> {
        let (p, t) = self.locate(tab)?;
        let tab = self.tab_mut(p, t);
        if !std::mem::take(&mut tab.sizes.sort_pending) {
            return None;
        }
        let mut fx = Effects::default();
        self.reorder(p, t, &mut fx);
        fx.sort.pop()
    }

    /// A file did not open: the alert goes to the tab it was opened from.
    pub fn on_open_failed(&mut self, tab: TabId, name: &str, failure: &OpenFailure) {
        if let Some((p, t)) = self.locate(tab) {
            self.tab_mut(p, t).alert = Some(messages::open_failed(name, failure));
        }
    }

    /// Tab `tab`, if the rows drawn at `generation` are still in the same order: a mark or a
    /// size since changes the rows' content, not which entry each row holds.
    pub(super) fn drawn(&self, tab: TabId, generation: u64) -> Option<(usize, usize)> {
        self.locate(tab).filter(|&(p, t)| {
            let tab = self.tab(p, t);
            tab.order_from <= generation && generation <= tab.generation
        })
    }

    // ---- moving about ----------------------------------------------------------------

    /// Makes tab `t` of pane `p` the active one, listing it the first time it shows.
    fn show(&mut self, p: usize, t: usize, fx: &mut Effects) {
        self.panes[p].active = t;
        if self.tab(p, t).list.state == ListState::Idle {
            let tab = self.tab_mut(p, t);
            if !tab.listed && tab.missing == Missing::Alert {
                // a folder of the session: gone, it gives its first parent, silently (but one
                // the launch asked for)
                tab.missing = Missing::Climb { alert: None };
            }
            self.list(p, t, fx);
        }
    }

    /// Makes the pane and the tab active. A hidden pane never becomes the active one: nothing
    /// changes then.
    pub(super) fn focus(&mut self, p: usize, t: usize, fx: &mut Effects) {
        if p >= self.shown() {
            return;
        }
        self.uncover(p, fx);
        self.active_pane = p;
        if self.panes[p].active != t || self.tab(p, t).list.state == ListState::Idle {
            self.show(p, t, fx);
        }
    }

    /// Starts listing the tab's folder again: a new generation, an empty list coming in, the
    /// cursor waiting for its entry.
    pub(super) fn list(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let job = self.next_generation();
        let rows = self.next_generation();
        let filter = self.filter(p, t);
        let place = self.place_known(p, t);
        let tab = self.tab_mut(p, t);
        // (a pasted file's rename waits for this folder's watch, not for a later visit: decision 121)
        tab.rename_made = None;
        tab.place = place;
        tab.awaiting = job;
        tab.generation = rows;
        tab.order_from = rows;
        tab.reading = Some(job);
        tab.listed = true;
        tab.by_watch = false;
        // the listing sees every change from now on
        tab.pending = Default::default();
        if tab.sizes.clear() {
            fx.cancel_sizes.push(tab.id);
        }
        tab.git.reset();
        // the same folder listed again: the marks come back on the entries by name
        tab.marks.detach(&tab.list.entries);
        tab.list = Listing::reading();
        tab.find_cursor();
        let job = ListJob {
            tab: tab.id,
            generation: job,
            dir: tab.path().to_path_buf(),
            sort: tab.sort,
            filter,
        };
        self.send_list(job, fx);
    }

    /// Lists the tab's folder again with the list and the cursor kept as they are, until the
    /// first batch of the new listing replaces them. The folder sizes go at once unless
    /// `keep_sizes` (the watch's rescan keeps them on their folders, by name).
    pub(super) fn relist(&mut self, p: usize, t: usize, keep_sizes: bool, fx: &mut Effects) {
        let job = self.next_generation();
        let filter = self.filter(p, t);
        let tab = self.tab_mut(p, t);
        tab.awaiting = job;
        tab.reading = Some(job);
        tab.by_watch = false;
        tab.marks.fresh = true;
        // the listing sees every change from now on
        tab.pending = Default::default();
        tab.git.stale();
        // the folder may have changed: the sizes go at once, from the list shown too
        let had = !keep_sizes && !tab.sizes.is_empty();
        if !keep_sizes && tab.sizes.clear() {
            fx.cancel_sizes.push(tab.id);
        }
        if had {
            let g = self.next_generation();
            self.tab_mut(p, t).generation = g;
        }
        let tab = self.tab(p, t);
        let job = ListJob {
            tab: tab.id,
            generation: job,
            dir: tab.path().to_path_buf(),
            sort: tab.sort,
            filter,
        };
        self.send_list(job, fx);
    }

    /// A new generation for the rows, the content having changed without a listing; nothing
    /// is under way any more.
    pub(super) fn bump(&mut self, p: usize, t: usize) {
        let g = self.next_generation();
        let tab = self.tab_mut(p, t);
        tab.awaiting = g;
        tab.generation = g;
        tab.order_from = g;
        tab.reading = None;
    }

    /// The tab goes to another folder. A locked tab stays where it is: the folder opens in a
    /// new tab right of it.
    pub(super) fn go(&mut self, p: usize, t: usize, step: Step, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let from = tab.path().to_path_buf();
        let known = match &step {
            Step::Into(file) => Some(Place::Archive(ArchivePlace {
                file: file.clone(),
                inner: String::new(),
                kind: String::new(),
                editable: false,
            })),
            _ => None,
        };
        if tab.locked {
            let mut history = tab.history.clone();
            let to = match step {
                Step::To(to) | Step::Into(to) => Some(to),
                Step::Back => history.back().map(Path::to_path_buf),
                Step::Forward => history.forward().map(Path::to_path_buf),
                Step::Jump(n) => history.go(n).map(Path::to_path_buf),
            };
            if let Some(to) = to {
                let target = came_from(&from, &to).map_or(Target::Top, |n| Target::Entry(n.into()));
                let (sort, view, id) = (tab.sort, tab.view, tab.id);
                self.open_tab(
                    p,
                    t + 1,
                    to,
                    sort,
                    view,
                    target,
                    Some(Fallback::Close { origin: id }),
                    fx,
                );
                if let Some(place) = known {
                    self.tab_mut(p, t + 1).place = place;
                }
            }
            return;
        }
        let was = self.tab(p, t).cursor.target.clone();
        let flat = self.tab(p, t).shows_flat();
        let tab = self.tab_mut(p, t);
        // Going on from a folder whose first entries have not come in yet: the place to go
        // back to on failure stays the one before it.
        let unseen = tab.list.state != ListState::Ready && tab.list.entries.is_empty();
        if !(unseen && tab.fallback.is_some()) && tab.list.state != ListState::Idle {
            tab.fallback = Some(Fallback::Restore(Box::new(tab.saved())));
        }
        // (a flat view is not gone back to: its folder is)
        if let Some(back) = tab.flat_saved() {
            tab.fallback = Some(Fallback::Restore(Box::new(back)));
        }
        match step {
            Step::To(to) | Step::Into(to) => tab.history.navigate(to),
            Step::Back => {
                tab.history.back();
            }
            Step::Forward => {
                tab.history.forward();
            }
            Step::Jump(n) => {
                tab.history.go(n);
            }
        }
        let to = tab.path().to_path_buf();
        self.results_went(p, t, &from, &to, &was);
        if flat {
            self.flat_gone(p, t, fx);
        }
        let tab = self.tab_mut(p, t);
        tab.marks.clear();
        // another folder: no quick filter
        tab.filter = None;
        tab.filter_first = false;
        tab.unfiltered = None;
        tab.cursor =
            Cursor::on(came_from(&from, &to).map_or(Target::Top, |n| Target::Entry(n.into())));
        tab.missing = Missing::Alert;
        tab.editing = false;
        if let Some(place) = known {
            tab.place = place;
        }
        self.list(p, t, fx);
    }

    /// Ctrl R: the folder listed again, the cursor kept on its entry. The list shown stays
    /// until the first batch comes in. A folder gone since gives its first parent that exists,
    /// with the alert.
    pub(super) fn refresh(&mut self, p: usize, t: usize, fx: &mut Effects) {
        self.retry_preview();
        // the folder sizes shown or asked for are walked again (lot 3: Ctrl R recomputes
        // them, where lot 2 forgot them)
        let again = self.tab(p, t).sizes.names();
        self.list_again(p, t, fx);
        for name in again {
            self.walk_name(p, t, name, fx);
        }
    }

    /// Ctrl R's listing, the sizes dropped.
    fn list_again(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        if tab.list.state == ListState::Ready {
            tab.fallback = Some(Fallback::Restore(Box::new(tab.saved())));
        }
        tab.missing = Missing::Climb {
            alert: Some(tab.path().to_path_buf()),
        };
        if tab.list.state == ListState::Ready {
            self.relist(p, t, false, fx);
        } else {
            self.list(p, t, fx);
        }
    }

    /// The watch could not tell what changed, or the tab was not watched for a while (its pane
    /// hidden): its folder listed again as Ctrl R does, the list shown kept until the first
    /// batch, the cursor, the marks and the folder sizes kept by name. Only a list shown in
    /// full: a listing under way sees the changes itself.
    pub(super) fn rescan(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        if tab.list.state != ListState::Ready || tab.reading.is_some() {
            return;
        }
        tab.fallback = Some(Fallback::Restore(Box::new(tab.saved())));
        tab.missing = Missing::Climb {
            alert: Some(tab.path().to_path_buf()),
        };
        // (inside an archive the sizes are the table's: asked again of the new one)
        let again = match tab.place {
            Place::Disk | Place::Results(_) => Vec::new(),
            Place::Archive(_) => tab.sizes.names(),
        };
        let keep_sizes = again.is_empty();
        self.relist(p, t, keep_sizes, fx);
        self.tab_mut(p, t).by_watch = true;
        for name in again {
            self.walk_name(p, t, name, fx);
        }
    }

    /// Enter on `row`: into a folder, `..` up, a file opened; the root's row says it is one.
    pub(super) fn open_at(&mut self, p: usize, t: usize, row: u32, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let up = tab.up();
        if row == 0 && tab.root_row() {
            let text = messages::already_the_root(tab.path());
            self.say(p, t, &text);
            return;
        }
        if up && row == 0 {
            if let Some(parent) = path::parent(tab.path()) {
                self.go(p, t, Step::To(parent), fx);
            }
            return;
        }
        if tab.list.head_at(row, up).is_some() {
            self.group_fold(p, t, row, None);
            return;
        }
        let Some(entry) = tab.list.entry_at(row, up) else {
            return;
        };
        let to = path::join(tab.path(), &entry.name);
        if tab.result_member(&entry.name).is_some() {
            self.results_open_member(p, t, row, fx);
        } else if entry.is_dir() {
            self.go(p, t, Step::To(to), fx);
        } else if tab.inside() {
            let entry = entry.clone();
            self.open_member(p, t, &entry, fx);
        } else if crate::remote::RemoteLocation::from_path(&to).is_some() {
            let size = entry.size;
            self.receive_to_open(p, t, to, size, fx);
        } else if opens_on_enter(&entry.name)
            && self.prefs.archives.enter_opens == crate::settings::EnterOpens::Folder
        {
            // (« L'ouvre avec son programme »: as any file; Ctrl PgSuiv still enters it)
            self.go(p, t, Step::Into(to), fx);
        } else {
            fx.open.push(OpenJob {
                tab: tab.id,
                path: to,
                name: entry.name.to_string(),
                from_archive: false,
            });
        }
    }

    /// Enter on the file `file` of a server (SFTP, FTP, S3; SMB goes through Windows): it is
    /// received in a read-only temporary copy, which opens with its program (« Recevoir
    /// index.html pour l'ouvrir »). A program is never run from there, as from an archive:
    /// nothing is received, and the alert line says so.
    pub(super) fn receive_to_open(
        &mut self,
        p: usize,
        t: usize,
        file: PathBuf,
        size: u64,
        fx: &mut Effects,
    ) {
        let name = path::file_name(&file).unwrap_or_default();
        if crate::programs::is_program(name, &self.env.vars.expand("%PATHEXT%")) {
            let at = crate::remote::RemoteLocation::from_path(&file);
            let server = at
                .and_then(|at| self.any_connection(at.connection))
                .map_or_else(String::new, |c| c.name.clone());
            self.say(p, t, &messages::program_on_server(&server));
            return;
        }
        let id = self.tab(p, t).id;
        self.start_once(crate::ops::request::Work::Receive { file, size }, id, fx);
    }

    // ---- marks -------------------------------------------------------------------------

    /// The index of the entry under the cursor (`None` on `..`).
    fn cursor_index(&self, p: usize, t: usize) -> Option<u32> {
        let tab = self.tab(p, t);
        tab.list.index_at(tab.cursor.row, tab.up())
    }

    /// Walks folder `i` of the tab for its size: its row shows « … » until the size comes in
    /// through [`on_size`](Self::on_size). The caller changes the rows' generation.
    fn walk(&mut self, p: usize, t: usize, i: u32, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        let Some(e) = tab.list.entries.get(i as usize) else {
            return;
        };
        let name = e.name.clone();
        let path = path::join(tab.path(), &name);
        let walk = tab.sizes.start(name);
        fx.sizes.push(SizeJob {
            tab: tab.id,
            epoch: tab.sizes.epoch,
            walk,
            path,
        });
    }

    /// Walks the folder named `name` of the tab for its size, as [`walk`](Self::walk) does;
    /// it need not be in the list shown (a listing under way brings it).
    pub(super) fn walk_name(&mut self, p: usize, t: usize, name: Arc<str>, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        let path = path::join(tab.path(), &name);
        let walk = tab.sizes.start(name);
        fx.sizes.push(SizeJob {
            tab: tab.id,
            epoch: tab.sizes.epoch,
            walk,
            path,
        });
    }

    /// Marks or unmarks entry `i`.
    fn set_mark(&mut self, p: usize, t: usize, i: u32, on: bool) {
        let tab = self.tab_mut(p, t);
        if tab.marks.is(i) == on {
            return;
        }
        if on {
            tab.marks.set(i, true);
        } else if let Some(e) = tab.list.entries.get(i as usize) {
            let name = e.name.clone();
            tab.marks.unmark(i, &name);
        }
        self.rows_changed(p, t);
    }

    /// Keeps the marks for Num/, before a collective change.
    fn save_marks(&mut self, p: usize, t: usize) {
        let tab = self.tab_mut(p, t);
        let entries = tab.list.entries.clone();
        tab.marks.save(&entries);
    }

    /// A collective change: every entry shown that `pick` takes is marked (`on`) or unmarked.
    fn mark_where(&mut self, p: usize, t: usize, on: bool, pick: impl Fn(&Entry) -> bool) {
        self.save_marks(p, t);
        let tab = self.tab_mut(p, t);
        let order = tab.list.order.clone();
        let entries = tab.list.entries.clone();
        for &i in order.iter() {
            let Some(e) = entries.get(i as usize) else {
                continue;
            };
            if pick(e) {
                if on {
                    tab.marks.set(i, true);
                } else {
                    tab.marks.unmark(i, &e.name);
                }
            }
        }
        self.rows_changed(p, t);
    }

    /// The marks or the folder sizes changed: the rows carry them, so they get a new
    /// generation, and the view asks for them again; the order stays, so a click on rows
    /// drawn before still lands ([`drawn`](Self::drawn)). A listing or a sort under way keeps
    /// its own.
    pub(super) fn rows_changed(&mut self, p: usize, t: usize) {
        let g = self.next_generation();
        let tab = self.tab_mut(p, t);
        if tab.settled() {
            tab.awaiting = g;
        }
        tab.generation = g;
    }

    pub(super) fn move_cursor(&mut self, p: usize, t: usize, to: impl FnOnce(u32, u32) -> u32) {
        let tab = self.tab_mut(p, t);
        let up = tab.up();
        let rows = tab.list.rows(up);
        let row = to(tab.cursor.row, rows);
        tab.cursor.place(row, &tab.list, up);
    }

    // ---- two panes -------------------------------------------------------------------

    /// Shows the right pane: back on its tabs, or, the first time, on `dir` (the left
    /// pane's folder when `None`). Its active tab is listed if it is not.
    fn show_right(&mut self, dir: Option<PathBuf>, fx: &mut Effects) {
        if self.panes.len() < 2 {
            let mut tab = self.new_right_tab();
            if let Some(dir) = dir {
                tab.history = History::new(dir);
            }
            self.panes.push(Pane::new(vec![tab], 0));
        }
        self.reshow_right(fx);
        let t = self.panes[1].active;
        self.show(1, t, fx);
    }

    /// The right pane is shown: its tabs were not watched while it was hidden, and read
    /// their folders again ([`rescan`](Self::rescan)).
    fn reshow_right(&mut self, fx: &mut Effects) {
        if self.split {
            return;
        }
        self.split = true;
        for t in 0..self.panes[1].tabs.len() {
            self.rescan(1, t, fx);
        }
    }

    /// Hides the right pane: its tabs are kept, their listings under way given up (listed
    /// again when shown), and the keyboard goes to the left pane.
    fn hide_right(&mut self, fx: &mut Effects) {
        self.split = false;
        self.active_pane = 0;
        for t in 0..self.panes[1].tabs.len() {
            if self.tab(1, t).reading.is_none() {
                continue;
            }
            let g = self.next_generation();
            let tab = self.tab_mut(1, t);
            fx.cancel.push(tab.id);
            tab.reading = None;
            if tab.list.state == ListState::Ready {
                // a refresh under way: the list shown stays
                tab.awaiting = tab.generation;
                tab.fallback = None;
                tab.missing = Missing::Alert;
                tab.marks.fresh = false;
            } else {
                // its entries not all in: listed again from the start when shown
                tab.marks.detach(&tab.list.entries);
                tab.list = Listing::idle();
                tab.awaiting = g;
                tab.generation = g;
                tab.order_from = g;
            }
        }
    }

    /// Ctrl ←, Ctrl →: the folder under the cursor of the active pane (its own folder on a
    /// file or `..`) in pane `to`'s active tab, a new tab if that one is locked; the right
    /// pane is shown if it is not. The active pane stays.
    fn open_in_pane(&mut self, to: usize, fx: &mut Effects) {
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let up = tab.up();
        let row = tab.cursor.row;
        let dir = match tab.list.entry_at(row, up) {
            Some(e) if e.is_dir() && !(up && row == 0) => path::join(tab.path(), &e.name),
            _ => tab.path().to_path_buf(),
        };
        self.open_dir_in_pane(to, dir, fx);
    }

    /// Folder `dir` in pane `to`'s active tab, as [`open_in_pane`](Self::open_in_pane)
    /// does (the menu's « Ouvrir dans l'autre volet »).
    pub(super) fn open_dir_in_pane(&mut self, to: usize, dir: PathBuf, fx: &mut Effects) {
        let (p, _) = self.active();
        self.uncover(to, fx);
        if to == 1 && self.shown() == 1 {
            if self.panes.len() < 2 {
                // the first time: the right pane opens on the folder
                self.show_right(Some(dir), fx);
                return;
            }
            self.reshow_right(fx);
        }
        let tt = self.panes[to].active;
        if path::same(&dir, self.tab(to, tt).path()) {
            self.show(to, tt, fx);
        } else {
            self.go(to, tt, Step::To(dir), fx);
        }
        self.active_pane = p;
    }

    // ---- sorting and filtering -------------------------------------------------------

    fn sort_key(&mut self, p: usize, t: usize, key: SortKey, fx: &mut Effects) {
        let sort = self.tab(p, t).sort.with_key(key);
        self.set_sort(p, t, sort, fx);
    }

    fn set_sort(&mut self, p: usize, t: usize, sort: SortSpec, fx: &mut Effects) {
        if self.tab(p, t).sort == sort {
            return;
        }
        self.tab_mut(p, t).sort = sort;
        self.reorder(p, t, fx);
    }

    /// The tab's order changes (sort, hidden files): a listing under way takes the new order
    /// as it goes, without reading the disk again; a listing done is sorted again off the lock.
    pub(super) fn reorder(&mut self, p: usize, t: usize, fx: &mut Effects) {
        self.reorder_within(p, t, None, fx);
    }

    /// [`reorder`](Self::reorder) (sort, hidden files, quick filter); a listing done whose
    /// order shown holds every entry the new filter shows, sorted as it is (`within`), is
    /// only filtered ([`SortJob::within`]).
    pub(super) fn reorder_within(
        &mut self,
        p: usize,
        t: usize,
        within: Option<Arc<[u32]>>,
        fx: &mut Effects,
    ) {
        if let Some(from) = self.tab(p, t).reading {
            let job = self.next_generation();
            let filter = self.filter(p, t);
            let tab = self.tab_mut(p, t);
            tab.awaiting = job;
            tab.reading = Some(job);
            fx.resort.push(ResortJob {
                tab: tab.id,
                from,
                generation: job,
                sort: tab.sort,
                filter,
                dir: tab.path().to_path_buf(),
            });
            return;
        }
        match self.tab(p, t).list.state {
            ListState::Idle | ListState::Failed => {}
            ListState::Reading => self.list(p, t, fx),
            ListState::Ready => {
                let job = self.next_generation();
                let filter = self.filter(p, t);
                let tab = self.tab_mut(p, t);
                tab.awaiting = job;
                fx.sort.push(SortJob {
                    tab: tab.id,
                    generation: job,
                    entries: tab.list.entries.clone(),
                    sort: tab.sort,
                    filter,
                    sizes: Arc::new(tab.sizes.known(&tab.list.entries)),
                    within,
                });
            }
        }
    }

    pub(super) fn toggle_hidden(&mut self, fx: &mut Effects) {
        self.show_hidden = !self.show_hidden;
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                self.reorder(p, t, fx);
            }
        }
    }

    // ---- tabs --------------------------------------------------------------------------

    /// Opens `dir` in a new tab at index `at` of pane `p`, and makes it active.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_tab(
        &mut self,
        p: usize,
        at: usize,
        dir: PathBuf,
        sort: SortSpec,
        view: View,
        target: Target,
        fallback: Option<Fallback>,
        fx: &mut Effects,
    ) {
        let id = self.new_tab_id();
        let mut tab = Tab::new(id, dir, sort, view, false);
        tab.cursor = Cursor::on(target);
        tab.fallback = fallback;
        let at = at.min(self.panes[p].tabs.len());
        self.panes[p].tabs.insert(at, tab);
        self.active_pane = p;
        self.panes[p].active = at;
        self.list(p, at, fx);
    }

    /// Where a new tab opened from tab `t` of pane `p` goes (« Position », lot 6).
    pub(super) fn new_tab_at(&self, p: usize, t: usize) -> usize {
        match self.prefs.panes.new_tab_at {
            crate::settings::NewTabAt::AfterActive => t + 1,
            crate::settings::NewTabAt::End => self.panes[p].tabs.len(),
        }
    }

    /// Ctrl T: a copy of this tab, its folder, sort, view and cursor; or, with « Sur le
    /// dossier personnel », the personal folder in the view and sort of a new tab. Where
    /// « Position » says.
    fn tab_new(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let at = self.new_tab_at(p, t);
        if self.prefs.panes.new_tab_path == crate::settings::NewTabPath::Home {
            let origin = self.tab(p, t).id;
            let (sort, view) = self.new_tab_look();
            let home = self.home.clone();
            self.open_tab(
                p,
                at,
                home,
                sort,
                view,
                Target::Top,
                Some(Fallback::Close { origin }),
                fx,
            );
            return;
        }
        let tab = self.tab(p, t);
        let origin = tab.id;
        let (dir, sort, view) = (tab.path().to_path_buf(), tab.sort, tab.view);
        let (list, cursor, settled) = (tab.list.clone(), tab.cursor.clone(), tab.settled());
        let known = tab.sizes.known_by_name();
        let filter = tab.filter.clone();
        let (group_by, folded) = (tab.group_by, tab.folded.clone());
        self.open_tab(
            p,
            at,
            dir,
            sort,
            view,
            cursor.target.clone(),
            Some(Fallback::Close { origin }),
            fx,
        );
        if list.state == ListState::Ready && settled {
            // a folder listed, no listing or sort under way: the new tab shows the same
            // entries, no listing (filtered the same way)
            fx.list.pop();
            self.bump(p, at);
            let new = self.tab_mut(p, at);
            new.list = list;
            new.cursor = cursor;
            new.filter = filter;
            new.sizes.extend(known);
            new.fallback = None;
            new.missing = Missing::Alert;
        }
        // (grouped as the tab it comes from)
        let new = self.tab_mut(p, at);
        new.group_by = group_by;
        new.folded = folded;
        self.regroup(p, at);
    }

    /// Ctrl ↑: the folder under the cursor (`..`: the parent) in a new tab right of this one.
    fn tab_under_cursor(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let up = tab.up();
        let row = tab.cursor.row;
        let to = if up && row == 0 {
            path::parent(tab.path())
        } else {
            tab.list
                .entry_at(row, up)
                .filter(|e| e.is_dir())
                .map(|e| path::join(tab.path(), &e.name))
        };
        let Some(to) = to else {
            return;
        };
        self.open_dir_in_new_tab(p, t, to, fx);
    }

    /// Folder `to` in a new tab right of tab `t` (Ctrl ↑, the menu's « Ouvrir dans un nouvel
    /// onglet »).
    pub(super) fn open_dir_in_new_tab(
        &mut self,
        p: usize,
        t: usize,
        to: PathBuf,
        fx: &mut Effects,
    ) {
        let tab = self.tab(p, t);
        let target = came_from(tab.path(), &to).map_or(Target::Top, |n| Target::Entry(n.into()));
        let origin = tab.id;
        // (not a copy: the view and sort of a new tab, where « Position » says)
        let (sort, view) = self.new_tab_look();
        let at = self.new_tab_at(p, t);
        self.open_tab(
            p,
            at,
            to,
            sort,
            view,
            target,
            Some(Fallback::Close { origin }),
            fx,
        );
    }

    /// Ctrl W: closes the tab, unless it is locked. The only tab of a pane closes the pane when
    /// two are shown, and stays when one is.
    fn close(&mut self, p: usize, t: usize, fx: &mut Effects) {
        if self.tab(p, t).locked {
            return;
        }
        if self.panes[p].tabs.len() > 1 {
            self.remove(p, t, true, fx);
        } else if self.shown() == 2 && !self.preview.quick {
            self.close_pane(p, fx);
        }
    }

    /// Two panes shown, the only tab of pane `p` closes: the other pane stays, alone, with
    /// the keyboard. Pane `p` hides with its tab, as Ctrl F11 hides the right one, and comes
    /// back on the right.
    fn close_pane(&mut self, p: usize, fx: &mut Effects) {
        if p == 0 {
            self.panes.swap(0, 1);
        }
        self.hide_right(fx);
    }

    /// Ctrl Shift W: closes every tab but the active one and the locked ones.
    fn close_others(&mut self, p: usize, fx: &mut Effects) {
        let active = self.panes[p].tabs[self.panes[p].active].id;
        let doomed: Vec<TabId> = self.panes[p]
            .tabs
            .iter()
            .filter(|tab| tab.id != active && !tab.locked)
            .map(|tab| tab.id)
            .collect();
        for id in doomed {
            if let Some((p, t)) = self.locate(id) {
                self.remove(p, t, true, fx);
            }
        }
        if let Some((p, t)) = self.locate(active) {
            self.show(p, t, fx);
        }
    }

    /// Ctrl Shift T: the last tab closed, back where it was.
    fn reopen(&mut self, p: usize, fx: &mut Effects) {
        let Some(closed) = self.panes[p].closed.pop_back() else {
            return;
        };
        let at = closed.index.min(self.panes[p].tabs.len());
        self.open_tab(
            p,
            at,
            closed.path,
            closed.sort,
            closed.view,
            Target::Top,
            None,
            fx,
        );
        self.tab_mut(p, at).locked = closed.locked;
    }

    /// Takes tab `t` out of pane `p` (remembered for Ctrl Shift T when `remember`), gives up
    /// its listing, and shows the tab that takes its place when it was the active one.
    fn remove(&mut self, p: usize, t: usize, remember: bool, fx: &mut Effects) {
        let pane = &mut self.panes[p];
        if pane.tabs.len() <= 1 {
            return;
        }
        let tab = pane.tabs.remove(t);
        if remember {
            pane.remember(t, &tab);
        }
        self.results_closed(&tab, fx);
        let pane = &mut self.panes[p];
        fx.cancel.push(tab.id);
        if tab.sizes.busy() {
            fx.cancel_sizes.push(tab.id);
        }
        let was_active = pane.active == t;
        if pane.active > t {
            pane.active -= 1;
        }
        let next = pane.active.min(pane.tabs.len() - 1);
        if was_active {
            self.show(p, next, fx);
        } else {
            self.panes[p].active = next;
        }
    }
}

/// Where Ctrl Alt T's terminal of a remote pane starts, and its `ssh` (SFTP).
type RemoteTerminal = (PathBuf, Option<crate::terminal::Ssh>);

impl Core {
    /// Ctrl Alt T on a remote pane: the local folder the terminal starts in (the last local one
    /// of the tab's history, else the other pane's, else none: empty) and, on SFTP, `ssh` on
    /// its server in its folder, through the bastion chosen for it. `None` on a local pane.
    ///
    /// # Errors
    ///
    /// The alert line of a bastion chosen that cannot be gone through: nothing is to open.
    fn remote_terminal(&self, p: usize, t: usize) -> Option<Result<RemoteTerminal, Option<Alert>>> {
        use crate::remote::connection::SftpAuth;
        use crate::remote::{ConnectionSettings, RemoteKind, RemoteLocation};
        let at = RemoteLocation::from_path(self.tab(p, t).path())?;
        let local = |path: &Path| RemoteLocation::from_path(path).is_none();
        let other = (self.panes.len() > 1).then(|| {
            let pane = &self.panes[1 - p.min(1)];
            pane.tabs[pane.active].path().to_path_buf()
        });
        let dir = (self.tab(p, t).history.back_entries())
            .find(|path| local(path))
            .map(Path::to_path_buf)
            .or(other.filter(|path| local(path)))
            .unwrap_or_default();
        let ssh = match (at.kind, self.any_connection(at.connection)) {
            (RemoteKind::Sftp, Some(c)) => {
                let ConnectionSettings::Sftp {
                    host,
                    port,
                    user,
                    auth,
                    key,
                } = &c.settings
                else {
                    return Some(Ok((dir, None)));
                };
                // (none chosen: `~/.ssh/config` is `ssh`'s to follow, not even read here)
                let way = match &c.bastion {
                    Some(_) => match self.route_of(c) {
                        Ok(hop) => (hop.map(crate::terminal::writable).transpose()).map_err(Some),
                        Err(refusal) => Err(crate::remote::session::refusal_alert(&refusal, c)),
                    },
                    None => Ok(None),
                };
                let bastion = match way {
                    Ok(bastion) => bastion,
                    Err(alert) => return Some(Err(alert)),
                };
                Some(crate::terminal::Ssh {
                    host: host.clone(),
                    port: *port,
                    user: user.clone(),
                    key: (*auth == SftpAuth::Key && !key.is_empty()).then(|| key.clone()),
                    dir: at.path.clone(),
                    bastion,
                })
            }
            _ => None,
        };
        Some(Ok((dir, ssh)))
    }
}

/// Whether Space and Alt Shift Enter walk `e` for its size: a folder, not a link or a junction
/// (Space still marks it).
fn walkable(e: &Entry) -> bool {
    e.is_dir() && !e.link
}

/// The row a line above `row` (`line` tiles a line, 1 in Details): the first line stays.
fn line_up(row: u32, line: u32) -> u32 {
    if row >= line { row - line } else { row }
}

/// The row a line below `row` among `rows`: with no tile below, the last one if it is on a
/// line below, else `row`.
fn line_down(row: u32, rows: u32, line: u32) -> u32 {
    let last = rows.saturating_sub(1);
    if row.saturating_add(line) <= last {
        row + line
    } else if row / line < last / line {
        last
    } else {
        row
    }
}

/// A drag that selects under way ([`Core::drag_mark`]).
#[derive(Debug, Clone)]
pub(crate) struct DragMarks {
    tab: TabId,
    /// The row pressed.
    anchor: u32,
    /// With Ctrl: on top of the marks before.
    add: bool,
    /// The tab's marks before the drag (after the unmarking, without Ctrl).
    before: Marks,
    /// The row the last step reached.
    reached: u32,
}
