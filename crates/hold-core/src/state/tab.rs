//! A tab: its folder and history, its listing, its cursor, its sort and view.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::archive::Place;
use crate::entry::Entry;
use crate::groups::{GroupBy, GroupKey, Grouping, Head, Slot};
use crate::history::History;
use crate::listing::{Changed, Changes, MAX_CHANGED_NAMES, TabId};
use crate::messages::Alert;
use crate::sort::SortSpec;

/// How a tab shows its folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    /// Rows with Name, Ext., Size and Modified (Ctrl F2).
    #[default]
    Details,
    /// A grid of 96 px thumbnails (Ctrl F1).
    Icons,
}

/// Where a tab's listing stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListState {
    /// Never listed: a tab of the session not yet shown.
    Idle,
    /// Entries are coming in.
    Reading,
    /// Every entry is in, sorted.
    Ready,
    /// The folder could not be listed, and there was nothing to go back to.
    Failed,
}

/// What a tab shows of its folder: every entry received, the order of those the filter
/// shows, and the summary's counts of them.
#[derive(Debug, Clone)]
pub(crate) struct Listing {
    pub entries: Arc<[Entry]>,
    pub order: Arc<[u32]>,
    pub state: ListState,
    pub dirs: u64,
    pub files: u64,
    pub bytes: u64,
    /// « Regrouper par » (lot 8): the rows under their groups' headers; `None` when the tab
    /// is not grouped, the rows then being `order` itself.
    pub groups: Option<Arc<Grouping>>,
}

impl Listing {
    fn empty(state: ListState) -> Self {
        Self {
            entries: Arc::from(Vec::new()),
            order: Arc::from(Vec::new()),
            state,
            dirs: 0,
            files: 0,
            bytes: 0,
            groups: None,
        }
    }

    pub fn idle() -> Self {
        Self::empty(ListState::Idle)
    }

    pub fn reading() -> Self {
        Self::empty(ListState::Reading)
    }

    pub fn failed() -> Self {
        Self::empty(ListState::Failed)
    }

    pub fn new(entries: Arc<[Entry]>, order: Arc<[u32]>, done: bool) -> Self {
        let (mut dirs, mut files, mut bytes) = (0, 0, 0);
        for &i in order.iter() {
            let Some(e) = entries.get(i as usize) else {
                continue;
            };
            if e.is_dir() {
                dirs += 1;
            } else {
                files += 1;
                bytes += e.size;
            }
        }
        Self {
            entries,
            order,
            state: if done {
                ListState::Ready
            } else {
                ListState::Reading
            },
            dirs,
            files,
            bytes,
            groups: None,
        }
    }

    /// Rows of the list: the entries shown (and the groups' headers, entries of a folded
    /// group left out), and `..` when `up`.
    pub fn rows(&self, up: bool) -> u32 {
        let shown = match &self.groups {
            Some(g) => g.slots.len(),
            None => self.order.len(),
        };
        shown as u32 + u32::from(up)
    }

    /// The entry at `row` (`None` for `..`, a group's header and past the end).
    pub fn entry_at(&self, row: u32, up: bool) -> Option<&Entry> {
        let at = self.index_at(row, up)?;
        self.entries.get(at as usize)
    }

    /// Whether each row holds the entry it holds in `old`, by its name, the folder being the
    /// same: only sizes, dates and marks changed. A grouped list says no: its headers move the
    /// rows too.
    pub fn same_rows(&self, old: &Listing) -> bool {
        self.groups.is_none()
            && old.groups.is_none()
            && self.order.len() == old.order.len()
            && self.order.iter().zip(old.order.iter()).all(|(&i, &j)| {
                match (self.entries.get(i as usize), old.entries.get(j as usize)) {
                    (Some(a), Some(b)) => a.name == b.name && a.kind == b.kind,
                    _ => false,
                }
            })
    }

    /// The index in `entries` of the entry at `row` (`None` for `..`, a group's header and
    /// past the end).
    pub fn index_at(&self, row: u32, up: bool) -> Option<u32> {
        let i = row.checked_sub(u32::from(up))?;
        match &self.groups {
            Some(g) => match g.slots.get(i as usize)? {
                Slot::Entry(at) => Some(*at),
                Slot::Head(_) => None,
            },
            None => self.order.get(i as usize).copied(),
        }
    }

    /// The group's header at `row`, when it is one.
    pub fn head_at(&self, row: u32, up: bool) -> Option<&Head> {
        let i = row.checked_sub(u32::from(up))?;
        self.groups.as_ref()?.head_at(i)
    }

    /// The row of the entry named `name`, without `..`; `None` too when its group is folded.
    pub(crate) fn position(&self, name: &str) -> Option<u32> {
        let named = |i: u32| {
            self.entries
                .get(i as usize)
                .is_some_and(|e| &*e.name == name)
        };
        let at = match &self.groups {
            Some(g) => g
                .slots
                .iter()
                .position(|s| matches!(s, Slot::Entry(i) if named(*i))),
            None => self.order.iter().position(|&i| named(i)),
        };
        at.map(|p| p as u32)
    }
}

/// What the cursor is on: an entry by its name, so that it stays on it when batches come
/// in or the order changes; or the top row (`..`, or the first entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// Where the cursor goes on arriving in a folder: the top row, or, at a root, the first
    /// entry (the root's own row is above it).
    Top,
    /// The root's row, gone to by a key or a click.
    Root,
    Entry(Arc<str>),
    /// A group's header (« Regrouper par », lot 8).
    Group(GroupKey),
}

/// A tab's cursor: the entry it is on and the row that entry is at now.
#[derive(Debug, Clone)]
pub(crate) struct Cursor {
    pub target: Target,
    /// The row shown.
    pub row: u32,
    /// The row the cursor was at when its entry went missing from a listing in progress
    /// (a refresh): where it lands if the entry does not come back.
    missing_from: Option<u32>,
}

impl Cursor {
    pub fn on(target: Target) -> Self {
        Self {
            target,
            row: 0,
            missing_from: None,
        }
    }

    /// Finds the cursor's entry in `list` again. While the entry has not come in, the row
    /// shown is the top one; once the listing is done without it, the cursor stays at the
    /// row it had, on whatever entry is there now. `up`: the list has a top row, which is the
    /// root's when `root`.
    pub fn resolve(&mut self, list: &Listing, up: bool, root: bool) {
        let rows = list.rows(up);
        let name = match &self.target {
            Target::Entry(name) => name,
            Target::Group(key) => {
                let head = list.groups.as_ref().and_then(|g| g.head_slot(key));
                match head {
                    Some(i) => {
                        self.row = i + u32::from(up);
                        self.missing_from = None;
                    }
                    // (not laid out yet: a new listing is grouped right after it is taken)
                    None if list.groups.is_none() => {}
                    // (the group is gone)
                    None => self.place(self.row, list, up),
                }
                return;
            }
            Target::Top | Target::Root => {
                let first = self.target == Target::Top && root && rows > 1;
                self.row = u32::from(first);
                self.missing_from = None;
                return;
            }
        };
        match list.position(name) {
            Some(i) => {
                self.row = i + u32::from(up);
                self.missing_from = None;
            }
            None if list.state == ListState::Ready => {
                let row = self.missing_from.unwrap_or(self.row);
                self.place(row, list, up);
            }
            None => {
                if self.missing_from.is_none() {
                    self.missing_from = Some(self.row);
                }
                self.row = 0;
            }
        }
        if rows == 0 {
            self.row = 0;
        }
    }

    /// Puts the cursor on `row` (kept in the list), on the entry that is there.
    pub fn place(&mut self, row: u32, list: &Listing, up: bool) {
        let rows = list.rows(up);
        self.row = row.min(rows.saturating_sub(1));
        self.missing_from = None;
        self.target = match (list.entry_at(self.row, up), list.head_at(self.row, up)) {
            (Some(e), _) => Target::Entry(e.name.clone()),
            (None, Some(h)) => Target::Group(h.key.clone()),
            // (nothing but the top row yet: the entries to come take the cursor)
            (None, None) if rows <= 1 => Target::Top,
            (None, None) => Target::Root,
        };
    }
}

/// A tab's marks: by entry, not by row, so that they stay on their entries when batches come
/// in or the order changes (a batch, a sort: the entries keep their indices). A listing that
/// replaces the entries (Ctrl R, the folder listed again) takes them back by name.
#[derive(Debug, Clone, Default)]
pub(crate) struct Marks {
    /// By index in the listing's entries; past its end, not marked.
    on: Vec<bool>,
    /// The names marked in a listing another one replaces, put back on the new one's entries
    /// as they come in, until it is done.
    carry: Option<HashSet<Arc<str>>>,
    /// A listing of the same folder is under way while the list shown stays (a refresh): its
    /// first entries replace the list, and the marks are carried over by name then.
    pub fresh: bool,
    /// The marks before the last collective change (Ctrl A, a mask, Num*, Alt Num+,
    /// Ctrl Shift A), by name, for Num/.
    before: Option<HashSet<Arc<str>>>,
}

impl Marks {
    pub fn is(&self, index: u32) -> bool {
        self.on.get(index as usize).copied().unwrap_or(false)
    }

    pub fn set(&mut self, index: u32, on: bool) {
        let i = index as usize;
        if i >= self.on.len() {
            if !on {
                return;
            }
            self.on.resize(i + 1, false);
        }
        self.on[i] = on;
    }

    /// The tab is on another folder: no marks, nothing to restore.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The names of the entries marked in `entries`.
    fn names(&self, entries: &[Entry]) -> HashSet<Arc<str>> {
        self.on
            .iter()
            .zip(entries)
            .filter(|(on, _)| **on)
            .map(|(_, e)| e.name.clone())
            .collect()
    }

    /// The entries of `entries` are about to go (the folder is listed again from the start):
    /// their marks are carried by name to the next listing's.
    pub fn detach(&mut self, entries: &[Entry]) {
        let names = self.names(entries);
        self.on.clear();
        self.fresh = false;
        if !names.is_empty() {
            self.carry.get_or_insert_with(HashSet::new).extend(names);
        }
    }

    /// `new` replaces `old` as the tab's entries: the same listing grown, or sorted again (the
    /// indices stay), or another listing (`fresh`), whose entries take the marks by name.
    pub fn follow(&mut self, old: &[Entry], new: &[Entry], done: bool) {
        let from = if self.fresh || new.len() < old.len() {
            self.detach(old);
            0
        } else {
            old.len()
        };
        if let Some(carry) = &self.carry {
            let mut on = std::mem::take(&mut self.on);
            for (i, e) in new.iter().enumerate().skip(from) {
                if carry.contains(&e.name) {
                    if i >= on.len() {
                        on.resize(i + 1, false);
                    }
                    on[i] = true;
                }
            }
            self.on = on;
        }
        if done {
            self.carry = None;
        }
    }

    /// The entries were changed in place (the watch): `moved` gives each old index its new
    /// one, `None` for an entry gone, whose mark goes with it.
    pub fn remap(&mut self, moved: &[Option<u32>]) {
        let on = std::mem::take(&mut self.on);
        for (old, marked) in on.into_iter().enumerate() {
            if let (true, Some(Some(new))) = (marked, moved.get(old)) {
                self.set(*new, true);
            }
        }
    }

    /// Unmarks everything, the names still to carry over included.
    pub fn unmark_all(&mut self) {
        self.on.clear();
        if let Some(carry) = &mut self.carry {
            carry.clear();
        }
    }

    /// Unmarks entry `index` named `name`, and stops carrying its name over.
    pub fn unmark(&mut self, index: u32, name: &str) {
        self.set(index, false);
        if let Some(carry) = &mut self.carry {
            carry.remove(name);
        }
    }

    /// Keeps the marks as they are now for Num/, before a collective change: those of
    /// `entries` and, during a refresh, the names still to come.
    pub fn save(&mut self, entries: &[Entry]) {
        let mut names = self.names(entries);
        if let Some(carry) = &self.carry {
            names.extend(carry.iter().cloned());
        }
        self.before = Some(names);
    }

    /// The marks kept by [`save`](Self::save), on `entries` and, during a refresh, on the
    /// entries still to come; `false` when there are none.
    pub fn restore(&mut self, entries: &[Entry]) -> bool {
        let Some(before) = &self.before else {
            return false;
        };
        self.on = entries.iter().map(|e| before.contains(&e.name)).collect();
        if let Some(carry) = &mut self.carry {
            carry.clone_from(before);
        }
        true
    }
}

/// A folder's size, asked for with Space or Alt Shift Enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirSize {
    /// Being walked: the row shows « … ».
    Computing,
    /// Walked: the row shows it, with « + » when `partial` (a subfolder could not be read).
    Known { bytes: u64, partial: bool },
}

/// A tab's folder sizes: by folder name, so that they stay on their folders when batches come
/// in, the order changes, or a listing of the same folder replaces the entries (Ctrl R: a
/// walk asked on the list shown meanwhile lands on its folder in the new one). They go when
/// the tab lists its folder again (another folder, Ctrl R), and so does their `epoch`: a walk
/// of an older epoch is late.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sizes {
    pub epoch: u64,
    by_name: HashMap<Arc<str>, DirSize>,
    /// The walks under way, by the number their job carries: the folder each one is for.
    walks: HashMap<u32, Arc<str>>,
    /// Those of `walks` that check a size shown already (a kept one, lot 3): the row keeps it
    /// meanwhile, without « … ».
    checks: HashSet<u32>,
    /// The folders whose kept size is to be checked, one at a time, once no walk asked for
    /// is under way.
    pub to_check: std::collections::VecDeque<Arc<str>>,
    /// The number of the next walk.
    next_walk: u32,
    /// The listing just done was sorted by size without the sizes known: it is to be sorted
    /// again with them ([`Core::size_sort`](super::Core::size_sort)).
    pub sort_pending: bool,
}

impl Sizes {
    /// The size of the folder named `name`.
    pub fn get(&self, name: &str) -> Option<DirSize> {
        self.by_name.get(name).copied()
    }

    /// Whether a walk asked for (Space, Alt Shift Enter, Ctrl R) is under way.
    pub fn computing(&self) -> bool {
        self.walks.len() > self.checks.len()
    }

    /// Whether any walk is under way, a check included.
    pub fn busy(&self) -> bool {
        !self.walks.is_empty()
    }

    /// Whether a size is known or asked for.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// Whether a size is known.
    pub fn any_known(&self) -> bool {
        self.by_name
            .values()
            .any(|s| matches!(s, DirSize::Known { .. }))
    }

    /// The folder named `name` is being walked: the number its walk's job carries.
    pub fn start(&mut self, name: Arc<str>) -> u32 {
        // (an older walk of the same folder is dropped: this one's size is the one wanted)
        let older: Vec<u32> = self
            .walks
            .iter()
            .filter(|(_, n)| **n == name)
            .map(|(w, _)| *w)
            .collect();
        for w in older {
            self.walks.remove(&w);
            self.checks.remove(&w);
        }
        let walk = self.next_walk;
        self.next_walk = self.next_walk.wrapping_add(1);
        self.by_name.insert(name.clone(), DirSize::Computing);
        self.walks.insert(walk, name);
        walk
    }

    /// The folder named `name`, whose size is shown already, is walked again to check it:
    /// the number its walk's job carries. The row keeps its size meanwhile.
    pub fn start_check(&mut self, name: Arc<str>) -> u32 {
        let walk = self.next_walk;
        self.next_walk = self.next_walk.wrapping_add(1);
        self.walks.insert(walk, name);
        self.checks.insert(walk);
        walk
    }

    /// Shows `size` for the folder named `name` (a kept size) and asks for it to be checked.
    pub fn adopt(&mut self, name: Arc<str>, size: DirSize) {
        self.by_name.insert(name.clone(), size);
        if !self.to_check.contains(&name) {
            self.to_check.push_back(name);
        }
    }

    /// Walk `walk` is done: its folder's size is `size`. Returns the folder's name if the
    /// walk was under way and its folder still waits for it (a check: still shows a size).
    pub fn finish(&mut self, walk: u32, size: DirSize) -> Option<Arc<str>> {
        let name = self.walks.remove(&walk)?;
        let check = self.checks.remove(&walk);
        match self.by_name.get(&name) {
            Some(DirSize::Computing) if !check => {}
            Some(DirSize::Known { .. }) if check => {}
            _ => return None,
        }
        self.by_name.insert(name.clone(), size);
        Some(name)
    }

    /// The folder walk `walk` is for, while it is under way.
    pub fn walk_of(&self, walk: u32) -> Option<Arc<str>> {
        self.walks.get(&walk).cloned()
    }

    /// The names of the folders whose size is known or asked for.
    pub fn names(&self) -> Vec<Arc<str>> {
        self.by_name.keys().cloned().collect()
    }

    /// The sizes known, without the walks under way: for a new tab, or to come back with a
    /// list.
    pub fn known_by_name(&self) -> HashMap<Arc<str>, DirSize> {
        self.by_name
            .iter()
            .filter(|(_, s)| **s != DirSize::Computing)
            .map(|(n, s)| (n.clone(), *s))
            .collect()
    }

    /// Takes the sizes `known` (no walk among them).
    pub fn extend(&mut self, known: HashMap<Arc<str>, DirSize>) {
        self.by_name.extend(known);
    }

    /// The sizes known of `entries`' folders, by index, for a sort by size.
    pub fn known(&self, entries: &[Entry]) -> HashMap<u32, u64> {
        if !self.any_known() {
            return HashMap::new();
        }
        entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_dir())
            .filter_map(|(i, e)| match self.by_name.get(&e.name) {
                Some(DirSize::Known { bytes, .. }) => Some((i as u32, *bytes)),
                _ => None,
            })
            .collect()
    }

    /// Forgets the size of the folder named `name` (gone, or changed): its row shows
    /// `<DOSSIER>` again; a walk of it under way is dropped when it ends.
    pub fn forget(&mut self, name: &str) {
        self.by_name.remove(name);
        self.to_check.retain(|n| **n != *name);
    }

    /// Drops every size; walks under way become late. Returns whether some were under way.
    pub fn clear(&mut self) -> bool {
        let computing = self.busy();
        self.by_name.clear();
        self.walks.clear();
        self.checks.clear();
        self.to_check.clear();
        self.sort_pending = false;
        self.epoch += 1;
        computing
    }
}

/// The changes of a watched folder that came while its listing or a sort was under way:
/// applied once it is over ([`Core::settle_changes`](super::Core::settle_changes)).
#[derive(Debug, Clone, Default)]
pub(crate) struct Pending {
    pub changed: Vec<Changed>,
    pub renamed: Vec<(Arc<str>, Arc<str>)>,
    /// The folder is to be listed again: the names no longer matter.
    pub rescan: bool,
}

impl Pending {
    pub fn is_empty(&self) -> bool {
        !self.rescan && self.changed.is_empty()
    }

    /// Adds a packet after those kept: a name read later counts over the same name read
    /// before. Too many names make a rescan.
    pub fn add(&mut self, changes: Changes) {
        match changes {
            Changes::Rescan => self.rescan = true,
            Changes::Names { changed, renamed } => {
                if self.rescan {
                    return;
                }
                self.changed.extend(changed);
                self.renamed.extend(renamed);
                if self.changed.len() > MAX_CHANGED_NAMES {
                    self.rescan = true;
                }
            }
        }
        if self.rescan {
            self.changed.clear();
            self.renamed.clear();
        }
    }
}

/// A tab's quick filter (Ctrl S): the list shows only the names that contain its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuickFilter {
    /// The text as typed, for the summary.
    pub text: String,
    /// The text without case or accents, as names are matched.
    pub folded: Arc<str>,
}

/// The order a tab showed before its quick filter, kept to filter again from it without
/// sorting: a shorter text, the filter taken away. It holds while the tab's entries, sort and
/// hidden files are those it was made with.
#[derive(Debug, Clone)]
pub(crate) struct Unfiltered {
    pub order: Arc<[u32]>,
    pub entries: Arc<[Entry]>,
    pub sort: SortSpec,
    pub show_hidden: bool,
}

/// The entry renamed in the list (Shift F6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Renaming {
    /// Its name now.
    pub name: Arc<str>,
    pub is_dir: bool,
    /// Why the name typed last is refused: the bubble under the field.
    pub refusal: Option<String>,
    /// In a results tab, the rename committed whose name is being looked for in the result's
    /// folder ([`RenameCheckJob`](super::ops::RenameCheckJob)).
    pub pending: Option<PendingRename>,
}

/// A rename committed in a results tab, waiting for [`Core::on_rename_check`](super::Core::on_rename_check).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingRename {
    /// The commit: a later one makes the answer late.
    pub check: u64,
    /// The rename to carry out if the name is free: from this path…
    pub from: PathBuf,
    /// … to this one.
    pub to: PathBuf,
    /// Tab was pressed: the next row is renamed then.
    pub next: bool,
}

/// What a tab goes back to when the folder it was going to cannot be listed.
#[derive(Debug, Clone)]
pub(crate) enum Fallback {
    /// The folder it was on, as it was.
    Restore(Box<Saved>),
    /// The tab was opened for this folder (from a locked tab, Ctrl T, Ctrl ↑): it closes,
    /// and the alert goes to the tab it was opened from.
    Close { origin: TabId },
}

#[derive(Debug, Clone)]
pub(crate) struct Saved {
    pub history: History,
    pub place: Place,
    pub list: Listing,
    pub cursor: Cursor,
    pub marks: Marks,
    /// The folder sizes known.
    pub sizes: HashMap<Arc<str>, DirSize>,
    /// The quick filter the list was filtered with.
    pub filter: Option<QuickFilter>,
}

/// What a listing that finds no folder does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Missing {
    /// Alert, and go back to where the tab was (an ordinary navigation).
    Alert,
    /// Climb to the first parent that exists (a refresh, a folder of the session); with the
    /// alert « n'existe plus » for this folder, or silently.
    Climb { alert: Option<PathBuf> },
}

/// One tab.
#[derive(Debug, Clone)]
pub(crate) struct Tab {
    pub id: TabId,
    pub history: History,
    /// Where its folder is, as its listing says ([`Core::on_place`](super::Core::on_place));
    /// until then, as far as the state can tell.
    pub place: Place,
    /// The folder a listing last told to be on the disk: so are those above it.
    pub on_disk: Option<PathBuf>,
    /// The folder of the disk the tab last arrived in, as a recent folder; `None` since it
    /// left the disk (an archive, results). A folder read again is not reached again.
    pub reached: Option<PathBuf>,
    pub sort: SortSpec,
    pub view: View,
    pub locked: bool,
    pub list: Listing,
    pub cursor: Cursor,
    /// The listing or sort whose results the tab takes; any other is late and dropped. Equal
    /// to `generation` when nothing is under way: the list shown is settled.
    pub awaiting: u64,
    /// The generation of the rows shown: changes with the content or the order.
    pub generation: u64,
    /// The first generation of the rows' order as it is: a mark, a size or a
    /// folder read again with the same rows changes the generation, not the order. A click on rows drawn at a generation from this one on is
    /// on the row it was drawn on.
    pub order_from: u64,
    /// The tab has been listed once: a folder of the session not yet shown has not.
    pub listed: bool,
    /// The generation of the listing under way, if one is (a sort then sorts it as it goes).
    pub reading: Option<u64>,
    /// The step that listing reached on its way to an SMB server (« Sonde du serveur »), until
    /// the folder opens.
    pub step: Option<(u64, String)>,
    pub fallback: Option<Fallback>,
    pub missing: Missing,
    pub alert: Option<Alert>,
    /// The listing under way was asked by the watch, not by a person.
    pub by_watch: bool,
    /// The alert left by a folder shown that could not be read again (the watch, Ctrl R), and
    /// that folder: a good listing of it takes it back.
    pub said: Option<(PathBuf, Alert)>,
    /// The remote folder a connection that did not open was for, and the alert it left
    /// (« vps-prod.exemple.fr ne répond pas… »): « Réessayer » goes there again while that
    /// alert shows (sources distantes, PR 4).
    pub retry: Option<(PathBuf, Alert)>,
    /// The path line is a field (Ctrl L).
    pub editing: bool,
    /// The entries marked.
    pub marks: Marks,
    /// The folder sizes asked for.
    pub sizes: Sizes,
    /// The Git state of its folder (lot 8, PR 30).
    pub git: super::git::GitTab,
    /// The folder its watch is for and the watch's epoch, which changes with the folder: a
    /// packet of another epoch is late ([`Core::watches`](super::Core::watches)).
    pub watch: Option<(PathBuf, u64)>,
    /// The changes that came while a listing or a sort was under way.
    pub pending: Pending,
    /// The quick filter (Ctrl S), if one is set.
    pub filter: Option<QuickFilter>,
    /// The quick filter's text changed: the cursor goes to the first entry of the next order
    /// that comes in.
    pub filter_first: bool,
    /// The order before the quick filter, while it holds.
    pub unfiltered: Option<Unfiltered>,
    /// The entry renamed in the list (Shift F6).
    pub rename: Option<Renaming>,
    /// The entry an operation made, renamed or brought back: the cursor goes to it as soon
    /// as the watch brings it.
    pub expect: Option<Arc<str>>,
    /// The file a paste of a text or a picture made here, and its folder: its rename in place
    /// opens as soon as the list shows it (lot 8).
    pub rename_made: Option<(PathBuf, Arc<str>)>,
    /// The entry a launch of `hold.exe` asked to show, and its folder: looked for once the
    /// folder's listing is done ([`look_for_asked`](Self::look_for_asked)).
    pub asked: Option<(PathBuf, Arc<str>)>,
    /// The results of a search, kept as long as the tab is open (lot 5).
    pub results: Option<Box<super::results::Results>>,
    /// What its flat view keeps of its own, while it shows one (Ctrl B): never in the session.
    pub flat: Option<Box<super::flat::Flat>>,
    /// « Regrouper par » (lot 8), kept with the session.
    pub group_by: GroupBy,
    /// The groups folded, until the grouping changes.
    pub folded: HashSet<GroupKey>,
}

impl Tab {
    pub fn new(id: TabId, path: PathBuf, sort: SortSpec, view: View, locked: bool) -> Self {
        Self {
            id,
            history: History::new(path),
            place: Place::Disk,
            on_disk: None,
            reached: None,
            sort,
            view,
            locked,
            list: Listing::idle(),
            cursor: Cursor::on(Target::Top),
            awaiting: 0,
            generation: 0,
            order_from: 0,
            listed: false,
            reading: None,
            step: None,
            fallback: None,
            missing: Missing::Alert,
            alert: None,
            by_watch: false,
            said: None,
            retry: None,
            editing: false,
            marks: Marks::default(),
            sizes: Sizes::default(),
            git: Default::default(),
            watch: None,
            pending: Pending::default(),
            filter: None,
            filter_first: false,
            unfiltered: None,
            rename: None,
            expect: None,
            rename_made: None,
            asked: None,
            results: None,
            flat: None,
            group_by: GroupBy::None,
            folded: HashSet::new(),
        }
    }

    pub fn path(&self) -> &Path {
        self.history.current()
    }

    /// Whether the list has a row above its entries: `..`, or the root's.
    pub fn up(&self) -> bool {
        crate::path::has_parent_row(self.path()) || self.root_row()
    }

    /// Whether that row is the root's, which stands for the whole drive or share.
    pub fn root_row(&self) -> bool {
        crate::path::is_root(self.path())
    }

    /// Finds the cursor's entry in the list again ([`Cursor::resolve`]).
    pub fn find_cursor(&mut self) {
        let (up, root) = (self.up(), self.root_row());
        self.cursor.resolve(&self.list, up, root);
    }

    /// Whether the tab shows the inside of an archive, or may: a folder being read whose place
    /// was not told yet, under a name that is an archive's. The names down to a folder told to be
    /// on the disk are folders.
    pub fn inside(&self) -> bool {
        use crate::path::below;
        let known = |s: &crate::path::Segment| {
            let told = self.on_disk.as_ref();
            told.is_some_and(|d| below(&s.path, d).is_some())
        };
        matches!(self.place, Place::Archive(_))
            || (self.list.state == ListState::Reading
                && self.list.entries.is_empty()
                && crate::path::breadcrumb(self.path())
                    .iter()
                    .any(|s| crate::archive::opens_on_enter(&s.name) && !known(s)))
    }

    /// Whether nothing is under way: no listing, no sort.
    pub fn settled(&self) -> bool {
        self.awaiting == self.generation
    }

    pub fn saved(&self) -> Saved {
        Saved {
            history: self.history.clone(),
            place: self.place.clone(),
            list: self.list.clone(),
            cursor: self.cursor.clone(),
            marks: self.marks.clone(),
            sizes: self.sizes.known_by_name(),
            filter: self.filter.clone(),
        }
    }

    /// How many entries shown are marked, and what they weigh: the files, and the folders
    /// whose size is known.
    pub fn marked(&self) -> (u64, u64) {
        let (mut count, mut bytes) = (0, 0);
        for &i in self.list.order.iter() {
            if self.marks.is(i)
                && let Some(e) = self.list.entries.get(i as usize)
            {
                count += 1;
                if !e.is_dir() {
                    bytes += e.size;
                } else if let Some(DirSize::Known { bytes: b, .. }) = self.sizes.get(&e.name) {
                    bytes += b;
                }
            }
        }
        (count, bytes)
    }
}
