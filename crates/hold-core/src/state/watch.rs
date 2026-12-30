//! The list follows the disk: which folders are watched, and what their changes do to the
//! tabs (spec of lot 3, « La liste suit le disque »).
//!
//! Each tab of the panes shown whose folder is listed is watched, without its subfolders; a
//! tab of the hidden pane is not, and reads its folder again when shown. The watch service
//! (`hold-engine`) reads the changed names again off the lock and hands them to
//! [`Core::on_changes`]; a packet of a folder the tab has left since is dropped by its epoch.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use super::tab::{DirSize, Target};
use super::{Core, Effects, ListState};
use crate::archive::{Place, same_archive};
use crate::entry::Entry;
use crate::listing::{Changed, Changes, TabId, apply_changes};
use crate::path;

/// A folder to watch for a tab: its changes come back through [`Core::on_changes`] with
/// `epoch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchJob {
    /// The tab.
    pub tab: TabId,
    /// Changes with the folder: a packet of another epoch is late.
    pub epoch: u64,
    /// The folder, without its subfolders.
    pub dir: PathBuf,
}

impl Core {
    /// The folders to watch now: every tab of the panes shown whose folder is listed or being
    /// listed. The watch service keeps those and drops the others; ask after every change of
    /// the state (an intent, a listing's end), it costs a few tabs' paths.
    pub fn watches(&mut self) -> Vec<WatchJob> {
        let mut jobs = Vec::new();
        for p in 0..self.shown() {
            for t in 0..self.panes[p].tabs.len() {
                let tab = self.tab(p, t);
                if !tab.listed || !matches!(tab.list.state, ListState::Reading | ListState::Ready) {
                    continue;
                }
                // (a search's results follow the operations, not a folder)
                if matches!(tab.place, Place::Results(_)) {
                    continue;
                }
                // (an archive changes in its folder)
                let dir = self.disk_folder(p, t);
                let epoch = match &tab.watch {
                    Some((watched, epoch)) if path::same(watched, &dir) => *epoch,
                    _ => {
                        let epoch = self.next_generation();
                        let tab = self.tab_mut(p, t);
                        tab.watch = Some((dir.clone(), epoch));
                        // (what was kept was another folder's: a listing refused, the tab
                        // back on the folder it was on)
                        tab.pending = Default::default();
                        epoch
                    }
                };
                jobs.push(WatchJob {
                    tab: self.tab(p, t).id,
                    epoch,
                    dir,
                });
            }
        }
        jobs
    }

    /// A packet of changes of tab `tab`'s folder, watched at `epoch`: its entries added,
    /// changed and removed, the cursor, the marks and the folder sizes kept on theirs; or
    /// the folder listed again ([`Changes::Rescan`]). Kept for later while a listing or a sort
    /// of the tab is under way; dropped when late (another folder, a hidden pane, the tab
    /// closed).
    pub fn on_changes(&mut self, tab: TabId, epoch: u64, changes: Changes) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        if p >= self.shown()
            || self
                .tab(p, t)
                .watch
                .as_ref()
                .is_none_or(|(_, e)| *e != epoch)
        {
            return fx;
        }
        let changes = match &self.tab(p, t).place {
            Place::Disk => changes,
            Place::Results(_) => return fx,
            // the archive changed, or may have: its table tells. Its folder's other changes do
            // not show here
            Place::Archive(a) => {
                let name = path::file_name(&a.file).unwrap_or_default();
                let about = match &changes {
                    Changes::Rescan => true,
                    Changes::Names { changed, .. } => {
                        changed.iter().any(|c| same_archive(name, &c.name))
                    }
                };
                if !about {
                    return fx;
                }
                Changes::Rescan
            }
        };
        let tab = self.tab_mut(p, t);
        // (what changed may change the Git state: asked once the changes are in)
        tab.git.stale();
        match tab.list.state {
            ListState::Ready if tab.reading.is_none() && tab.settled() => {}
            ListState::Reading | ListState::Ready => {
                tab.pending.add(changes);
                return fx;
            }
            ListState::Idle | ListState::Failed => return fx,
        }
        match changes {
            Changes::Rescan => self.rescan(p, t, &mut fx),
            Changes::Names { changed, renamed } => {
                self.take_changes(p, t, &changed, &renamed);
                // a folder that comes in with a kept size shows it (lot 3)
                self.adopt_kept(p, t, &mut fx);
                self.ask_git(p, t, &mut fx);
            }
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The changes kept while tab `tab`'s listing or sort was under way, applied now that it
    /// is over: call it after a listing's or a sort's last results. Nothing when it is not
    /// over, or nothing was kept.
    pub fn settle_changes(&mut self, tab: TabId) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let tab = self.tab_mut(p, t);
        if tab.pending.is_empty()
            || tab.reading.is_some()
            || !tab.settled()
            || tab.list.state != ListState::Ready
        {
            return fx;
        }
        let pending = std::mem::take(&mut tab.pending);
        if pending.rescan {
            self.rescan(p, t, &mut fx);
        } else {
            self.take_changes(p, t, &pending.changed, &pending.renamed);
        }
        fx
    }

    /// Applies names read again to the tab's list, settled: see [`apply_changes`].
    fn take_changes(
        &mut self,
        p: usize,
        t: usize,
        changed: &[Changed],
        renamed: &[(Arc<str>, Arc<str>)],
    ) {
        let filter = self.filter(p, t);
        let viewing = self.viewing_cursor() && self.active() == (p, t);
        let tab = self.tab_mut(p, t);
        let sizes = &tab.sizes;
        let folder_size = |e: &Entry| match sizes.get(&e.name) {
            Some(DirSize::Known { bytes, .. }) => Some(bytes),
            _ => None,
        };
        let Some(applied) = apply_changes(
            &tab.list.entries,
            &tab.list.order,
            changed,
            tab.sort,
            &filter,
            &folder_size,
        ) else {
            return;
        };
        let old = tab.list.entries.clone();
        let new = applied.entries.clone();
        // the names asked for below, found once in each list
        let mut asked: Vec<&str> = renamed
            .iter()
            .flat_map(|(from, to)| [&**from, &**to])
            .collect();
        if let Target::Entry(name) = &tab.cursor.target {
            asked.push(name);
        }
        let in_old = positions(&old, &asked);
        let in_new = positions(&new, &asked);
        let find = |at: &HashMap<String, u32>, name: &str| at.get(&name.to_lowercase()).copied();
        // a mark carried by a rename (taken before the marks move)
        let carried: Vec<u32> = renamed
            .iter()
            .filter_map(|(from, to)| {
                let was = find(&in_old, from)?;
                let gone = applied.moved.get(was as usize).copied().flatten().is_none();
                (gone && tab.marks.is(was))
                    .then(|| find(&in_new, to))
                    .flatten()
            })
            .collect();
        tab.marks.remap(&applied.moved);
        for i in carried {
            tab.marks.set(i, true);
        }
        // the sizes of the folders gone, or whose date changed, go, the kept ones too
        let mut forgotten = Vec::new();
        for (i, e) in old.iter().enumerate() {
            if !e.is_dir() {
                continue;
            }
            let now = applied.moved[i].map(|j| &new[j as usize]);
            if now.is_none_or(|n| !n.is_dir() || n.modified_ms != e.modified_ms) {
                tab.sizes.forget(&e.name);
                forgotten.push(crate::path::join(tab.path(), &e.name));
            }
        }
        // the cursor's entry renamed by its case only: still on it
        if let Target::Entry(name) = &tab.cursor.target
            && let Some(i) = find(&in_old, name)
            && let Some(Some(j)) = applied.moved.get(i as usize)
        {
            tab.cursor.target = Target::Entry(new[*j as usize].name.clone());
        }
        // the file the viewer shows renamed: it stays on it (without the viewer, the cursor
        // takes the row's next entry)
        if viewing
            && let Target::Entry(name) = &tab.cursor.target
            && find(&in_new, name).is_none()
            && let Some((_, to)) = renamed
                .iter()
                .find(|(from, _)| from.to_lowercase() == name.to_lowercase())
            && let Some(j) = find(&in_new, to)
        {
            tab.cursor.target = Target::Entry(new[j as usize].name.clone());
        }
        let list = super::tab::Listing::new(applied.entries, applied.order, true);
        let shown = std::mem::replace(&mut tab.list, list);
        let order_from = tab.order_from;
        tab.find_cursor();
        self.regroup(p, t);
        for gone in &forgotten {
            self.forget_kept(gone);
        }
        let tab = self.tab_mut(p, t);
        // an operation's result came: the cursor goes to it
        if let Some(name) = tab.expect.clone() {
            self.expect(p, t, name);
        }
        // a pasted file came: its rename in place opens
        self.rename_made(p, t);
        self.bump(p, t);
        // the rows did not move: a press on those drawn before is still on its entry (a drag
        // pressed as a subfolder's date changed did nothing)
        let tab = self.tab_mut(p, t);
        if tab.list.same_rows(&shown) {
            tab.order_from = order_from;
        }
    }
}

/// Where each of `names` stands in `entries`, without case: by the name folded.
fn positions(entries: &[Entry], names: &[&str]) -> HashMap<String, u32> {
    if names.is_empty() {
        return HashMap::new();
    }
    let lengths: HashSet<usize> = names.iter().map(|n| n.len()).collect();
    let wanted: HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let mut at = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        if lengths.contains(&e.name.len()) {
            let key = e.name.to_lowercase();
            if wanted.contains(&key) {
                at.insert(key, i as u32);
            }
        }
    }
    at
}
