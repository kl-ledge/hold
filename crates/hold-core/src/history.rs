// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/history.rs at 00303a5, adapted for Hold.

//! A tab's Back and Forward, over folders only.

use std::path::{Path, PathBuf};

use crate::path;

/// The name to put the cursor on in `to` after leaving `from`: the folder one came out of,
/// when `to` is the folder it is in. That is going up, and going back to the folder one
/// came down from. `None` when `to` is another place, or `from` has no name in it (a
/// drive's root). A share is in its server's list.
pub fn came_from(from: &Path, to: &Path) -> Option<String> {
    let up = path::up(from)?;
    // (a share's title is its whole address)
    let name = |title: String| title.rsplit('\\').next().unwrap_or_default().to_string();
    path::same(&up, to).then(|| name(path::title(from)))
}

/// The most places Back keeps; the oldest go first.
const MAX_BACK: usize = 200;

/// The most folders the history popup (Alt ↓) lists.
pub const PLACES: usize = 20;

/// A folder of the history popup: where it is and how far, in steps of Alt ← (negative) or
/// Alt → (positive), from the folder the tab shows (0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The folder.
    pub path: PathBuf,
    /// Steps from the current folder: `-2` is Alt ← twice, `1` Alt → once, `0` here.
    pub step: i32,
}

/// Browser-style back/forward history of a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    back: Vec<PathBuf>,
    current: PathBuf,
    forward: Vec<PathBuf>,
}

impl History {
    /// A history that starts at `start`, with nothing behind or ahead.
    pub fn new(start: PathBuf) -> Self {
        Self {
            back: Vec::new(),
            current: start,
            forward: Vec::new(),
        }
    }

    /// The folder the tab shows.
    pub fn current(&self) -> &Path {
        &self.current
    }

    /// Goes to `to`: the current folder goes behind and Forward is cleared. Going to the
    /// folder one is in does nothing.
    pub fn navigate(&mut self, to: PathBuf) {
        if path::same(&to, &self.current) {
            return;
        }
        let prev = std::mem::replace(&mut self.current, to);
        self.back.push(prev);
        if self.back.len() > MAX_BACK {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    /// Puts `to` in the place of the current entry (nothing is cut off): a folder the tab
    /// could not stay on is not left for Back or Forward to land on. When the entry before
    /// is `to` already the two are one.
    pub fn replace_current(&mut self, to: PathBuf) {
        self.current = to;
        if self
            .back
            .last()
            .is_some_and(|b| path::same(b, &self.current))
        {
            self.back.pop();
        }
    }

    /// Whether Back leads somewhere (Alt ←).
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether Forward leads somewhere (Alt →).
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Goes back one step; the new current folder, or `None` with nothing behind.
    pub fn back(&mut self) -> Option<&Path> {
        let prev = self.back.pop()?;
        let cur = std::mem::replace(&mut self.current, prev);
        self.forward.push(cur);
        Some(&self.current)
    }

    /// Goes forward one step; the new current folder, or `None` with nothing ahead.
    pub fn forward(&mut self) -> Option<&Path> {
        let next = self.forward.pop()?;
        let cur = std::mem::replace(&mut self.current, next);
        self.back.push(cur);
        Some(&self.current)
    }

    /// Forgets the places behind and ahead that `gone` says are no place to come back to; the
    /// current one stays.
    pub fn forget(&mut self, gone: impl Fn(&Path) -> bool) {
        self.back.retain(|p| !gone(p));
        self.forward.retain(|p| !gone(p));
    }

    /// Back entries, most recent first.
    pub fn back_entries(&self) -> impl Iterator<Item = &Path> {
        self.back.iter().rev().map(PathBuf::as_path)
    }

    /// Forward entries, nearest first.
    pub fn forward_entries(&self) -> impl Iterator<Item = &Path> {
        self.forward.iter().rev().map(PathBuf::as_path)
    }

    /// The history popup's folders (Alt ↓), the most recent at the top: the places ahead
    /// (the farthest first), the current folder, then the places behind (the nearest
    /// first). A folder met twice shows once, at its place nearest the current folder (the
    /// current folder only at 0). At most `max`: past that, the far ends go, the longer
    /// side first (ahead on a tie), so that the current folder stays in the list.
    pub fn places(&self, max: usize) -> Vec<Place> {
        let mut seen: Vec<&Path> = vec![&self.current];
        let (mut ahead, mut behind) = (Vec::new(), Vec::new());
        // nearest first on each side, so that a folder met twice keeps its nearest place
        let near = self.forward_entries().zip(1..).chain(
            self.back_entries()
                .zip(1..)
                .map(|(p, n): (&Path, i32)| (p, -n)),
        );
        for (p, step) in near {
            if seen.iter().any(|q| path::same(q, p)) {
                continue;
            }
            seen.push(p);
            let place = Place {
                path: p.to_path_buf(),
                step,
            };
            if step > 0 {
                ahead.push(place);
            } else {
                behind.push(place);
            }
        }
        while ahead.len() + behind.len() + 1 > max.max(1) {
            // (a tie keeps the places behind: they are the folders last left)
            if ahead.len() >= behind.len() {
                ahead.pop();
            } else {
                behind.pop();
            }
        }
        ahead.reverse();
        let here = Place {
            path: self.current.clone(),
            step: 0,
        };
        ahead.into_iter().chain([here]).chain(behind).collect()
    }

    /// Goes `step` places back (negative) or forward (positive), as that many Alt ← or
    /// Alt → would; the new current folder, or `None` when the history does not go that far
    /// (or `step` is 0), nothing moved then.
    pub fn go(&mut self, step: i32) -> Option<&Path> {
        let n = step.unsigned_abs() as usize;
        let room = if step < 0 {
            self.back.len()
        } else {
            self.forward.len()
        };
        if step == 0 || n > room {
            return None;
        }
        for _ in 0..n {
            if step < 0 {
                self.back();
            } else {
                self.forward();
            }
        }
        Some(&self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &str) -> PathBuf {
        PathBuf::from(p)
    }

    #[test]
    fn back_forward() {
        let mut h = History::new(at(r"C:\"));
        h.navigate(at(r"C:\Users"));
        h.navigate(at(r"C:\Users\x"));
        assert_eq!(h.back(), Some(at(r"C:\Users").as_path()));
        assert!(h.can_forward());
        h.navigate(at(r"D:\"));
        assert!(!h.can_forward(), "a new place clears Forward");
        assert_eq!(h.back(), Some(at(r"C:\Users").as_path()));
        assert_eq!(h.back(), Some(at(r"C:\").as_path()));
        assert_eq!(h.back(), None);
        assert!(!h.can_back());
        assert_eq!(h.forward(), Some(at(r"C:\Users").as_path()));
        assert_eq!(h.forward(), Some(at(r"D:\").as_path()));
        assert_eq!(h.forward(), None);
    }

    #[test]
    fn going_where_one_is_does_nothing() {
        let mut h = History::new(at(r"D:\Projets"));
        h.navigate(at(r"d:\projets"));
        assert!(!h.can_back());
    }

    #[test]
    fn a_replaced_entry_leaves_no_trace_for_back() {
        let mut h = History::new(at(r"C:\"));
        h.navigate(at(r"C:\A"));
        h.navigate(at(r"C:\A\gone"));
        h.replace_current(at(r"C:\A"));
        assert_eq!(h.current(), at(r"C:\A"));
        assert_eq!(
            h.back(),
            Some(at(r"C:\").as_path()),
            "no C:\\A -> C:\\A step"
        );
        let mut h = History::new(at(r"C:\"));
        h.navigate(at(r"C:\x"));
        h.replace_current(at(r"D:\"));
        assert_eq!(h.back(), Some(at(r"C:\").as_path()));
    }

    #[test]
    fn back_keeps_at_most_two_hundred_places() {
        let mut h = History::new(at(r"C:\0"));
        for i in 1..=250 {
            h.navigate(at(&format!(r"C:\{i}")));
        }
        assert_eq!(h.back_entries().count(), MAX_BACK);
        assert_eq!(h.back_entries().last(), Some(at(r"C:\50").as_path()));
        assert_eq!(h.back_entries().next(), Some(at(r"C:\249").as_path()));
        h.back();
        assert_eq!(h.forward_entries().next(), Some(at(r"C:\250").as_path()));
    }

    fn steps(h: &History) -> Vec<(PathBuf, i32)> {
        h.places(PLACES)
            .into_iter()
            .map(|q| (q.path, q.step))
            .collect()
    }

    #[test]
    fn places_newest_first_the_current_one_at_zero() {
        let mut h = History::new(at(r"C:\"));
        h.navigate(at(r"C:\A"));
        h.navigate(at(r"C:\A\B"));
        h.navigate(at(r"D:\"));
        h.back();
        assert_eq!(
            steps(&h),
            [
                (at(r"D:\"), 1),
                (at(r"C:\A\B"), 0),
                (at(r"C:\A"), -1),
                (at(r"C:\"), -2),
            ]
        );
    }

    #[test]
    fn places_are_distinct_at_their_nearest_step() {
        let mut h = History::new(at(r"C:\A"));
        for p in [r"C:\B", r"C:\A", r"C:\C", r"c:\b", r"C:\D"] {
            h.navigate(at(p));
        }
        // behind D: b (-1), C (-2), A (-3); B (-4) and A (-5) are met already
        assert_eq!(
            steps(&h),
            [
                (at(r"C:\D"), 0),
                (at(r"c:\b"), -1),
                (at(r"C:\C"), -2),
                (at(r"C:\A"), -3),
            ]
        );
        // the current folder met behind too: it shows once, at 0
        let mut h = History::new(at(r"C:\A"));
        h.navigate(at(r"C:\B"));
        h.navigate(at(r"c:\a"));
        assert_eq!(steps(&h), [(at(r"c:\a"), 0), (at(r"C:\B"), -1)]);
    }

    #[test]
    fn places_keep_twenty_the_current_one_in() {
        let mut h = History::new(at(r"C:\0"));
        for i in 1..=30 {
            h.navigate(at(&format!(r"C:\{i}")));
        }
        let all = h.places(PLACES);
        assert_eq!(all.len(), PLACES);
        assert_eq!(all[0].step, 0, "nothing ahead: the current folder on top");
        assert_eq!(all[19].path, at(r"C:\11"));
        // back in the middle: the longer side loses its far end first
        for _ in 0..15 {
            h.back();
        }
        let all = h.places(PLACES);
        assert_eq!(all.len(), PLACES);
        let zero = all.iter().position(|q| q.step == 0).unwrap();
        assert_eq!(zero, 9, "9 ahead, the current one, 10 behind");
        assert_eq!(all[0].step, 9);
        assert_eq!(all[19].step, -10);
    }

    #[test]
    fn go_moves_as_many_alt_arrows_would() {
        let mut h = History::new(at(r"C:\"));
        h.navigate(at(r"C:\A"));
        h.navigate(at(r"C:\B"));
        h.navigate(at(r"C:\C"));
        let mut by_hand = h.clone();
        by_hand.back();
        by_hand.back();
        assert_eq!(h.go(-2), Some(at(r"C:\A").as_path()));
        assert_eq!(h, by_hand, "the same history as Alt ← twice");
        assert_eq!(h.go(2), Some(at(r"C:\C").as_path()));
        assert_eq!(h.go(1), None, "nothing ahead");
        assert_eq!(h.go(-4), None, "not that far back");
        assert_eq!(h.go(0), None);
        assert_eq!(h.current(), at(r"C:\C"));
    }

    #[test]
    fn the_folder_one_came_out_of_is_named_in_the_folder_it_is_in() {
        assert_eq!(
            came_from(&at(r"C:\A\B"), &at(r"C:\A")),
            Some("B".to_string())
        );
        assert_eq!(
            came_from(&at(r"C:\A\B"), &at(r"c:\a")),
            Some("B".to_string()),
            "however the two are spelled"
        );
        assert_eq!(
            came_from(&at(r"C:\A"), &at(r"C:\")),
            Some("A".to_string()),
            "out of a folder in a drive's root"
        );
        assert_eq!(
            came_from(&at(r"\\nas\partage\x"), &at(r"\\NAS\partage")),
            Some("x".to_string()),
            "out of a folder in a share's root"
        );
        // back to another place: nothing to select
        assert_eq!(came_from(&at(r"C:\A\B"), &at(r"C:\X")), None);
        assert_eq!(
            came_from(&at(r"C:\A\B\C"), &at(r"C:\A")),
            None,
            "two levels up is not the folder it is in"
        );
        assert_eq!(
            came_from(&at(r"C:\A"), &at(r"C:\A\B")),
            None,
            "forward into a folder"
        );
        assert_eq!(
            came_from(&at(r"C:\"), &at(r"C:\")),
            None,
            "a drive's root has no name"
        );
        assert_eq!(came_from(&at(r"D:\"), &at(r"C:\")), None);
    }
}
