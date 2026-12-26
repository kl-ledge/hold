//! The Git state of a tab's folder (lot 8, PR 30, decision 33): asked of `hold-engine` once
//! the folder is listed and again when the watch brings changes, one run at a time per tab;
//! what comes back gives each row its state ([`crate::rows::RowsPage::git`]) and the pane's
//! line its branch, or « Git trop lent ici » ([`crate::snapshot::TabView::git`]).
//!
//! A folder listed anew (another folder, Ctrl R) starts a new epoch: a run of an older one is
//! late and dropped. Nothing is asked for an archive or a search's results.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::archive::Place;
use crate::git::{FileState, Outcome, Status};
use crate::listing::TabId;

/// Runs `git status` for a tab's folder, off the window's thread and the state's lock; what
/// it finds comes back through [`Core::on_git`] with `tab` and `epoch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitJob {
    /// The tab.
    pub tab: TabId,
    /// The tab's Git epoch when it was asked: another folder or Ctrl R makes it late.
    pub epoch: u64,
    /// The folder listed.
    pub dir: PathBuf,
}

/// What the pane's line says of Git, beside the folder (decision 109).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GitLine {
    /// « main · 2 ↑ 1 ↓ »
    Branch {
        /// The branch, or `HEAD (abc1234)`.
        head: String,
        /// Commits ahead of the branch followed.
        ahead: u32,
        /// Commits behind it.
        behind: u32,
    },
    /// « Git trop lent ici : état non montré »
    Slow,
}

/// A tab's Git state.
#[derive(Debug, Clone, Default)]
pub(crate) struct GitTab {
    /// Changes with each listing of a folder anew: a run of another epoch is late.
    epoch: u64,
    /// A run is under way.
    running: bool,
    /// The state is to be asked (again) once the listing is over and no run is under way.
    want: bool,
    /// What the last run found.
    shown: Shown,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Shown {
    #[default]
    Nothing,
    Slow,
    Repo {
        dir: String,
        status: Arc<Status>,
    },
}

impl GitTab {
    /// The folder is listed anew (another folder, Ctrl R): what was shown goes, a run under
    /// way is late, and the state is asked once the listing is over.
    pub fn reset(&mut self) {
        self.epoch += 1;
        self.running = false;
        self.want = true;
        self.shown = Shown::Nothing;
    }

    /// The folder may have changed: the state is asked again, what is shown stays meanwhile.
    pub fn stale(&mut self) {
        self.want = true;
    }

    /// The state of entry `name` of the folder; `None`: clean, or no repository.
    pub fn state_of(&self, name: &str) -> Option<FileState> {
        match &self.shown {
            Shown::Repo { dir, status } => status.state_of(dir, name),
            _ => None,
        }
    }

    /// The folder is in a repository, and its state is known.
    pub fn known(&self) -> bool {
        matches!(self.shown, Shown::Repo { .. })
    }

    /// What the pane's line says.
    pub fn line(&self) -> Option<GitLine> {
        match &self.shown {
            Shown::Nothing => None,
            Shown::Slow => Some(GitLine::Slow),
            Shown::Repo { status, .. } => status.branch.as_ref().map(|b| GitLine::Branch {
                head: b.head.clone(),
                ahead: b.ahead,
                behind: b.behind,
            }),
        }
    }
}

impl Core {
    /// What `git status` found for tab `tab`'s folder, asked at `epoch`: the rows and the
    /// pane's line take it. Dropped when late (another folder, Ctrl R, the tab closed).
    pub fn on_git(&mut self, tab: TabId, epoch: u64, outcome: Outcome) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let git = &mut self.tab_mut(p, t).git;
        if git.epoch != epoch || !git.running {
            return fx;
        }
        git.running = false;
        let shown = match outcome {
            Outcome::Nothing => Shown::Nothing,
            Outcome::Slow => Shown::Slow,
            Outcome::Repo { dir, status } => Shown::Repo {
                dir,
                status: Arc::new(status),
            },
        };
        if git.shown != shown {
            git.shown = shown;
            self.rows_changed(p, t);
            if self.tab(p, t).group_by == crate::groups::GroupBy::Git {
                self.regroup(p, t);
                let tab = self.tab_mut(p, t);
                tab.order_from = tab.generation;
            }
        }
        self.ask_git(p, t, &mut fx);
        fx
    }

    /// Asks the state of tab `t`'s folder if it is wanted, its listing is over and no run is
    /// under way.
    pub(super) fn ask_git(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        if !tab.git.want || tab.git.running || tab.reading.is_some() {
            return;
        }
        tab.git.want = false;
        if tab.place != Place::Disk {
            if tab.git.shown != Shown::Nothing {
                tab.git.shown = Shown::Nothing;
                self.rows_changed(p, t);
            }
            return;
        }
        tab.git.running = true;
        fx.git.push(GitJob {
            tab: tab.id,
            epoch: tab.git.epoch,
            dir: tab.path().to_path_buf(),
        });
    }
}
