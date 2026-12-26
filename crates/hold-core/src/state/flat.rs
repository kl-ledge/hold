//! The flat view (Ctrl B; spec `2026-12-26-hold-vue-a-plat-design.md`, plan PR 2): the active
//! pane lists every file of its folder and of all its subfolders, in its own tab.
//!
//! It is a search's results that the tab shows in place of its folder ([`results`](super::results)):
//! the same rows named by their whole path, the same « Dossier » column under the folder it
//! started from, the same report of what Hold changes (F2, F6, F8), the same Ctrl ← → and the
//! same prompt. What is the flat view's own is in [`Flat`]: the folder it started from, where
//! Backspace and Ctrl B come back to, the cursor on the entry that holds the file it was on.
//!
//! A flat view is never kept: in the session the tab is its folder ([`Tab::kept_path`]), and
//! once the tab leaves it, by any way, it is gone; Ctrl B there reads the folder again.
//!
//! The reading itself (the walk of the disk usage's, its rows as they come, Escape, the counts)
//! is PR 3's: here the rows come through [`Core::on_found`], as a search's do.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::intents::Step;
use super::results::{FindJob, FindProgress, Results, ResultsStore, Run};
use super::tab::{Cursor, Listing, Saved, Target};
use super::{Core, Effects, Tab};
use crate::archive::{Place, ResultsPlace, results_id, results_path};
use crate::keymap::Action;
use crate::path;
use crate::search::{Advanced, Places};

/// Ctrl B where there is no folder of the disk: in an archive, a remote source, a results tab,
/// the shares of a server.
pub const NOT_ON_DISK: &str = "La vue à plat marche dans un dossier du disque.";

/// F7 in a flat view.
pub const NO_NEW_FOLDER: &str = "Pas de nouveau dossier dans une vue à plat.";

/// Shift F4 in a flat view.
pub const NO_NEW_FILE: &str = "Pas de nouveau fichier dans une vue à plat.";

/// What a tab's flat view keeps of its own; its rows are its [`Results`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Flat {
    /// The folder it started from: its path line, where it comes back to.
    pub root: PathBuf,
}

impl Tab {
    /// Whether the tab shows its flat view.
    pub(crate) fn shows_flat(&self) -> bool {
        self.flat.is_some() && self.shows_results()
    }

    /// The folder a flat view started from, while the tab shows it.
    pub(crate) fn flat_root(&self) -> Option<&Path> {
        self.flat
            .as_deref()
            .filter(|_| self.shows_results())
            .map(|f| f.root.as_path())
    }

    /// What the tab goes back to when it leaves its flat view for a folder that cannot be
    /// listed: the folder the flat view started from, listed again, the cursor on the entry
    /// that holds the file it was on; not the flat view, whose rows go with it
    /// ([`Core::flat_gone`]).
    pub(crate) fn flat_saved(&self) -> Option<Saved> {
        let root = self.flat_root()?.to_path_buf();
        let on = self
            .list
            .entry_at(self.cursor.row, self.up())
            .and_then(|e| holder_in(&root, Path::new(&*e.name)));
        let mut history = self.history.clone();
        // (the flat view came right after its folder in the history)
        if history
            .back_entries()
            .next()
            .is_some_and(|b| path::same(b, &root))
        {
            history.back();
        } else {
            history.navigate(root);
        }
        history.forget(|at| results_id(at).is_some());
        Some(Saved {
            history,
            place: Place::Disk,
            list: Listing::reading(),
            cursor: Cursor::on(on.map_or(Target::Top, Target::Entry)),
            marks: Default::default(),
            sizes: HashMap::new(),
            filter: None,
        })
    }
}

/// The entry of `root` that holds the file `hit`: the file itself when it is right in `root`,
/// else the subfolder of `root` it is under. `None` for a file not under `root`.
pub(crate) fn holder_in(root: &Path, hit: &Path) -> Option<Arc<str>> {
    let rest = path::below(root, hit)?;
    let first = rest.split(['/', '\\']).next().filter(|s| !s.is_empty())?;
    Some(first.into())
}

impl Core {
    /// Ctrl B: the active tab's folder flat, or, in a flat view, back to its folder.
    pub(super) fn flat_toggle(&mut self, fx: &mut Effects) {
        let (p, t) = self.active();
        if self.tab(p, t).shows_flat() {
            self.flat_leave(p, t, fx);
        } else {
            self.flat_enter(p, t, fx);
        }
    }

    /// The tab's folder flat: a results tab in place, its rows to come, its cursor at the top.
    /// Refused where the tab shows no folder of the disk.
    fn flat_enter(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let on_disk = tab.place == Place::Disk && !tab.shows_results();
        if !on_disk || self.on_server(p, t) {
            self.say(p, t, NOT_ON_DISK);
            return;
        }
        let root = tab.path().to_path_buf();
        let mut rule = Advanced::named("", Places::Folders(vec![root.clone()]));
        rule.hidden = self.show_hidden;
        rule.folders = false;
        let place = ResultsPlace {
            id: self.next_generation(),
            title: path::title(&root),
            line: String::new(),
            rule,
        };
        let run = self.next_generation();
        let results = Results {
            place: place.clone(),
            hits: Vec::new(),
            run,
            state: Run::Running(FindProgress::default()),
            base: Some(root.clone()),
            reached: None,
            back_to: None,
            members: HashMap::new(),
            before: root.clone(),
        };
        let job = FindJob {
            tab: self.tab(p, t).id,
            run,
            rule: place.rule.clone(),
            tz: self.env.tz.clone(),
            flat: true,
        };
        let tab = self.tab_mut(p, t);
        tab.history.navigate(results_path(place.id));
        tab.place = Place::Results(place);
        tab.results = Some(Box::new(results));
        tab.flat = Some(Box::new(Flat { root }));
        tab.marks.clear();
        tab.filter = None;
        tab.filter_first = false;
        tab.unfiltered = None;
        tab.editing = false;
        tab.cursor = Cursor::on(Target::Top);
        fx.results
            .push(tab.results.as_ref().expect("results").store());
        fx.find.push(job);
        self.list(p, t, fx);
    }

    /// Ctrl B again, Backspace: the folder the flat view started from, in its usual view, the
    /// cursor on the entry that holds the file it was on (spec, decision 6). In a locked tab too:
    /// the tab never left that folder.
    fn flat_leave(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let Some(root) = tab.flat_root().map(Path::to_path_buf) else {
            return;
        };
        let on = tab
            .list
            .entry_at(tab.cursor.row, tab.up())
            .and_then(|e| holder_in(&root, Path::new(&*e.name)));
        let locked = std::mem::replace(&mut self.tab_mut(p, t).locked, false);
        // (the flat view came right after its folder in the history)
        let back = self
            .tab(p, t)
            .history
            .back_entries()
            .next()
            .map(Path::to_path_buf);
        let step = match back {
            Some(b) if path::same(&b, &root) => Step::Back,
            _ => Step::To(root),
        };
        self.go(p, t, step, fx);
        let tab = self.tab_mut(p, t);
        tab.locked = locked;
        if let Some(name) = on {
            let up = tab.up();
            tab.cursor = Cursor::on(Target::Entry(name));
            tab.cursor.resolve(&tab.list, up);
        }
    }

    /// The tab, its flat view shown, went to `to`: the flat view is gone, its rows forgotten (a
    /// flat view is not come back to; Ctrl B reads the folder again).
    pub(super) fn flat_gone(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        if tab.flat.take().is_none() {
            return;
        }
        let id = tab.id;
        if let Some(r) = tab.results.take() {
            if matches!(r.state, Run::Running(_)) {
                fx.find_stop.push(id);
            }
            fx.results.push(ResultsStore {
                id: r.place.id,
                entries: None,
            });
        }
    }

    /// The keys that act otherwise in a flat view; `true` when the key was taken here. Before
    /// the results' ([`results_key`](Self::results_key)): those that are not here act as there.
    pub(super) fn flat_key(&mut self, action: Action, fx: &mut Effects) -> bool {
        let (p, t) = self.active();
        if !self.tab(p, t).shows_flat() {
            return false;
        }
        match action {
            Action::FlatView | Action::Parent => self.flat_leave(p, t, fx),
            Action::NewFolder => self.say(p, t, NO_NEW_FOLDER),
            Action::NewFile => self.say(p, t, NO_NEW_FILE),
            // (the reading again is Ctrl B twice, PR 3; not a search run again)
            Action::Refresh => {}
            // (Alt F7 from a flat view: the window filled for its folder, as from the folder)
            Action::AdvancedSearch | Action::AdvancedSearchContent => {
                fx.merge(self.advanced_open(action == Action::AdvancedSearchContent));
            }
            _ => return false,
        }
        true
    }

    /// « Aller au dossier du fichier », in the menu of a file of a flat view: the tab goes to the
    /// file's folder, the cursor on it.
    pub(super) fn flat_to_file(&mut self, p: usize, t: usize, fx: &mut Effects) {
        if !self.tab(p, t).shows_flat() {
            return;
        }
        let row = self.tab(p, t).cursor.row;
        self.results_to_hit_at(p, t, row, None, fx);
    }
}
