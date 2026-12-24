// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! Searching: each different name is asked about once, then the entries carrying a matching
//! one are picked, both on all cores; the best `max` are kept.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;

use super::{DIR, HIDDEN, Hit, Index, NONE, NameMatch, REMOVED, Rank};

/// "Not a match" in the table of name ranks.
const NO: u8 = u8::MAX;
/// How often the loops look at `cancel`.
const STRIDE: usize = 4096;

/// A hit's order packed in one number (smaller first): demoted, name rank, file, path length.
fn key(demoted: bool, name: u8, file: bool, path_len: usize) -> u64 {
    ((demoted as u64) << 63)
        | ((name as u64) << 55)
        | ((file as u64) << 54)
        | (path_len as u64).min((1 << 54) - 1)
}

fn unkey(k: u64) -> Rank {
    Rank {
        demoted: k >> 63 != 0,
        name: (k >> 55) as u8,
        file: (k >> 54) & 1 != 0,
        path_len: (k & ((1 << 54) - 1)) as usize,
    }
}

/// Keeps the `max` smallest of `v`.
fn keep_best(v: &mut Vec<(u64, u32)>, max: usize) {
    if v.len() > max {
        v.select_nth_unstable(max);
        v.truncate(max);
    }
}

impl Index {
    /// Entries under `under` (the root when `None`) whose name `m` accepts, the best `max`
    /// first. Hidden entries only with `hidden`, or below an `under` that is itself hidden.
    /// `None` when `under` is not indexed (left out, or not under the root), or when `cancel`
    /// was raised.
    pub fn search(
        &self,
        m: &dyn NameMatch,
        under: Option<&Path>,
        hidden: bool,
        max: usize,
        cancel: &AtomicBool,
    ) -> Option<Vec<Hit>> {
        let under = match under {
            Some(p) => {
                let n = self.node_of(p)?;
                if self.left_out_at(n) {
                    return None;
                }
                Some(n)
            }
            None => None,
        };
        if max == 0 {
            return Some(Vec::new());
        }
        // each different name once
        let mut rank_of = vec![NO; self.names.len()];
        rank_of
            .par_chunks_mut(STRIDE)
            .enumerate()
            .for_each(|(c, out)| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                for (j, r) in out.iter_mut().enumerate() {
                    let name = self.names.str((c * STRIDE + j) as u32);
                    if !name.is_empty() && m.matches(name) {
                        *r = m.name_rank(name).min(NO - 1);
                    }
                }
            });
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if rank_of.iter().all(|&r| r == NO) {
            return Some(Vec::new());
        }
        let n = self.parent.len();
        // the root's folders that go last
        let demoted: HashSet<u32> = (1..n as u32)
            .filter(|&i| {
                self.parent[i as usize] == 0 && self.flags[i as usize] & (DIR | REMOVED) == DIR
            })
            .filter(|&i| m.demoted(&self.path(i)))
            .collect();
        let needs_path = m.needs_path();
        let folders = m.folders();
        // then the entries carrying a matching name
        let mut hits: Vec<(u64, u32)> = (1..n)
            .into_par_iter()
            .chunks(STRIDE * 4)
            .map(|ids| {
                let mut found = Vec::new();
                if cancel.load(Ordering::Relaxed) {
                    return found;
                }
                for i in ids {
                    let f = self.flags[i];
                    if f & REMOVED != 0 || (!folders && f & DIR != 0) {
                        continue;
                    }
                    let r = rank_of[self.name_id[i] as usize];
                    if r == NO {
                        continue;
                    }
                    let Some((path_len, top)) = self.climb(i as u32, hidden, under) else {
                        continue;
                    };
                    if needs_path && !m.matches_path(&self.path(i as u32)) {
                        continue;
                    }
                    let k = key(demoted.contains(&top), r, f & DIR == 0, path_len);
                    found.push((k, i as u32));
                    if found.len() >= 2 * max {
                        keep_best(&mut found, max);
                    }
                }
                keep_best(&mut found, max);
                found
            })
            .reduce(Vec::new, |mut a, b| {
                a.extend(b);
                keep_best(&mut a, max);
                a
            });
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        hits.sort_unstable();
        Some(
            hits.into_iter()
                .map(|(k, i)| Hit {
                    path: self.path(i),
                    is_dir: self.flags[i as usize] & DIR != 0,
                    rank: unkey(k),
                    attrs: super::attrs_of(self.flags[i as usize]),
                })
                .collect(),
        )
    }

    /// When `i` is a hit: every folder above it present (and visible, unless `hidden`, hidden
    /// folders counting below `under` only), and `under` (if given) one of them. Gives the
    /// length of its path below the root and the root's folder it is in.
    fn climb(&self, i: u32, hidden: bool, under: Option<u32>) -> Option<(usize, u32)> {
        let mut inside = under.is_none_or(|u| u == 0);
        let mut above_under = false;
        let (mut len, mut top, mut j) = (0usize, i, i);
        while j != 0 && j != NONE {
            if Some(j) == under {
                inside = true;
                above_under = true;
            }
            let f = self.flags[j as usize];
            if f & REMOVED != 0 || (!hidden && !above_under && f & HIDDEN != 0) {
                return None;
            }
            len += self.name(j).len() + 1;
            top = j;
            j = self.parent[j as usize];
        }
        (inside && j == 0).then_some((len, top))
    }
}
