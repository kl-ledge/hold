// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! Keeping up, in three steps so that searches go on meanwhile: plan (read the index), read
//! (the disk, no lock), apply (a short write). Gone entries are marked removed, new ones
//! appended (new folders walked), the rest updated; a folder renamed or moved (the same file
//! id under another name or parent) keeps its node, so its contents follow unwalked.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::{DIR, Excluded, Index, IndexDirs, LEFT_OUT, REMOVED, Skip, enters, flags_of};

/// A refresh worked out from a read of the index ([`Index::plan_refresh`]).
pub struct RefreshPlan {
    generation: u64,
    dirs: Vec<PlanDir>,
}

impl RefreshPlan {
    /// Whether there is nothing to read (no changed folder is in the index).
    pub fn is_empty(&self) -> bool {
        self.dirs.is_empty()
    }
}

struct PlanDir {
    node: u32,
    path: PathBuf,
    kids: Vec<Kid>,
}

struct Kid {
    id: u32,
    name: String,
    flags: u8,
    /// The folder's file id (0: a file, or not known).
    frn: u64,
}

/// What reading the folders from the disk found ([`read_refresh`]).
pub struct Refresh {
    generation: u64,
    dirs: Vec<DirDiff>,
}

struct DirDiff {
    node: u32,
    removed: Vec<u32>,
    flags: Vec<(u32, u8)>,
    added: Vec<Added>,
    /// Folders of the index found here under a new name or parent: (node, name, flags).
    moved: Vec<(u32, String, u8)>,
}

/// A name found in a folder and not in the index: name, flags, file id.
type NewEntry = (String, u8, u64);

struct Added {
    name: String,
    flags: u8,
    frn: u64,
    /// A new folder's contents, walked.
    sub: Option<Index>,
}

/// Step 2 of a refresh: lists the planned folders through `dirs` and walks new folders. Needs
/// no access to the index (no lock: searches go on meanwhile).
pub fn read_refresh(
    plan: RefreshPlan,
    dirs: &dyn IndexDirs,
    excluded: &Excluded,
    cancel: &AtomicBool,
) -> Refresh {
    let skip = Skip::new(excluded);
    let mut out = Refresh {
        generation: plan.generation,
        dirs: Vec::new(),
    };
    // (path, the new entries: name, flags, file id) of each folder
    let mut news: Vec<(PathBuf, Vec<NewEntry>)> = Vec::new();
    // folders gone from where the index has them, by file id
    let mut gone: HashMap<u64, u32> = HashMap::new();
    for d in plan.dirs {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        // (unreadable now: gone, or about to be removed by its parent's refresh)
        let mut now: HashMap<String, (u8, u64)> = dirs
            .list(&d.path)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.name != "." && e.name != ".." && !e.name.is_empty())
            .map(|e| (e.name, (flags_of(e.attrs, e.reparse_tag), e.file_id)))
            .collect();
        let mut diff = DirDiff {
            node: d.node,
            removed: Vec::new(),
            flags: Vec::new(),
            added: Vec::new(),
            moved: Vec::new(),
        };
        for kid in d.kids {
            let left = match now.remove(&kid.name) {
                Some((f, frn)) => {
                    // a folder made again under the same name, or a file that became a
                    // folder: the old entry goes, the new one is read whole
                    let replaced = kid.flags & DIR != 0
                        && f & DIR != 0
                        && kid.frn != 0
                        && frn != 0
                        && kid.frn != frn;
                    if replaced || (kid.flags & DIR) != (f & DIR) {
                        now.insert(kid.name, (f, frn));
                        true
                    } else {
                        diff.flags.push((kid.id, f | (kid.flags & LEFT_OUT)));
                        false
                    }
                }
                None => true,
            };
            if left {
                diff.removed.push(kid.id);
                if kid.flags & DIR != 0 && kid.frn != 0 {
                    gone.insert(kid.frn, kid.id);
                }
            }
        }
        news.push((
            d.path,
            now.into_iter().map(|(n, (f, frn))| (n, f, frn)).collect(),
        ));
        out.dirs.push(diff);
    }
    let mut moved_ids = HashSet::new();
    for (diff, (path, new)) in out.dirs.iter_mut().zip(news) {
        for (name, f, frn) in new {
            if f & DIR != 0
                && frn != 0
                && let Some(id) = gone.remove(&frn)
            {
                moved_ids.insert(id);
                diff.moved.push((id, name, f));
                continue;
            }
            let sub_path = path.join(&name);
            let mut flags = f;
            let mut sub = None;
            if enters(f) {
                if skip.skips(&sub_path, &name) {
                    flags |= LEFT_OUT;
                } else if !cancel.load(Ordering::Relaxed) {
                    let s = Index::build(&sub_path, dirs, excluded, cancel, &AtomicUsize::new(0));
                    flags |= s.flags[0] & LEFT_OUT;
                    sub = Some(s);
                }
            }
            diff.added.push(Added {
                name,
                flags,
                frn,
                sub,
            });
        }
    }
    if !moved_ids.is_empty() {
        for diff in &mut out.dirs {
            diff.removed.retain(|id| !moved_ids.contains(id));
        }
    }
    out
}

impl Index {
    /// Step 1 of a refresh (reads the index only): the changed folders' nodes and their
    /// current children. Folders not in the index, or whose contents it leaves out, are
    /// skipped.
    pub fn plan_refresh(&self, changed: &[PathBuf]) -> RefreshPlan {
        let mut nodes: Vec<(u32, PathBuf)> = Vec::new();
        for d in changed {
            if let Some(n) = self.node_of(d)
                && self.alive(n)
                && !self.left_out_at(n)
                && !nodes.iter().any(|(m, _)| *m == n)
            {
                nodes.push((n, self.path(n)));
            }
        }
        let mut plan = RefreshPlan {
            generation: self.generation,
            dirs: Vec::new(),
        };
        if nodes.is_empty() {
            return plan;
        }
        let wanted: HashMap<u32, usize> = nodes
            .iter()
            .enumerate()
            .map(|(k, (n, _))| (*n, k))
            .collect();
        let mut kids: Vec<Vec<u32>> = vec![Vec::new(); nodes.len()];
        for i in 1..self.parent.len() {
            if self.flags[i] & REMOVED != 0 {
                continue;
            }
            if let Some(&k) = wanted.get(&self.parent[i]) {
                kids[k].push(i as u32);
            }
        }
        // the file ids of the child folders (a folder deleted and made again under the same
        // name has a new one: its contents are read anew)
        let child_dirs: HashSet<u32> = kids
            .iter()
            .flatten()
            .copied()
            .filter(|&i| self.flags[i as usize] & DIR != 0)
            .collect();
        let mut frn_of: HashMap<u32, u64> = HashMap::new();
        if !child_dirs.is_empty() {
            for (&frn, &id) in &self.frn {
                if child_dirs.contains(&id) {
                    frn_of.insert(id, frn);
                }
            }
        }
        for ((node, path), ids) in nodes.into_iter().zip(kids) {
            let kids = ids
                .into_iter()
                .map(|i| Kid {
                    id: i,
                    name: self.name(i).to_string(),
                    flags: self.flags[i as usize],
                    frn: frn_of.get(&i).copied().unwrap_or(0),
                })
                .collect();
            plan.dirs.push(PlanDir { node, path, kids });
        }
        plan
    }

    /// Step 3 of a refresh: applies what [`read_refresh`] found, quickly (no disk access).
    /// False when the index was compacted since the plan: nothing is applied, the folders are
    /// read again next time.
    pub fn apply_refresh(&mut self, r: Refresh) -> bool {
        if r.generation != self.generation {
            return false;
        }
        for d in r.dirs {
            for k in d.removed {
                self.mark_removed(k);
            }
            for (k, f) in d.flags {
                if self.flags[k as usize] & REMOVED == 0 {
                    self.flags[k as usize] = f;
                }
            }
            for (id, name, f) in d.moved {
                let f = f | (self.flags[id as usize] & LEFT_OUT);
                if self.flags[id as usize] & REMOVED == 0 && !self.is_ancestor(id, d.node) {
                    self.dir_table_remove(id);
                    self.parent[id as usize] = d.node;
                    self.name_id[id as usize] = self.names.intern(&name);
                    self.flags[id as usize] = f;
                    self.dir_table_insert(id);
                } else {
                    // (cannot follow it: listed, its contents read at its next change)
                    self.push(d.node, &name, f);
                }
            }
            for a in d.added {
                if a.flags & DIR != 0
                    && a.frn != 0
                    && let Some(&old) = self.frn.get(&a.frn)
                    && !self.is_ancestor(old, d.node)
                {
                    // the same folder still listed where it was: it moved here
                    self.mark_removed(old);
                }
                let id = self.push(d.node, &a.name, a.flags);
                if a.flags & DIR != 0 && a.frn != 0 {
                    self.frn.insert(a.frn, id);
                }
                if let Some(sub) = a.sub {
                    self.graft(&sub, id);
                }
            }
        }
        true
    }

    /// Appends `sub`'s entries (not its root) under node `at`.
    fn graft(&mut self, sub: &Index, at: u32) {
        let base = self.parent.len() as u32 - 1;
        for (&frn, &n) in &sub.frn {
            if n != 0 {
                self.frn.insert(frn, base + n);
            }
        }
        for i in 1..sub.parent.len() as u32 {
            let f = sub.flags[i as usize];
            let parent = match sub.parent[i as usize] {
                0 => at,
                p => base + p,
            };
            self.push(parent, sub.name(i), f);
            if f & REMOVED != 0 {
                self.removed += 1;
            }
        }
    }
}
