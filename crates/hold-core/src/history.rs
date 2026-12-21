// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/history.rs at 00303a5, adapted for Hold.

//! A tab's Back and Forward, over folders only.

use std::path::{Path, PathBuf};

use crate::path;

/// The name to put the cursor on in `to` after leaving `from`: the folder one came out of,
/// when `to` is the folder it is in. That is going up, and going back to the folder one
/// came down from. `None` when `to` is another place, or `from` has no name in it (a
/// drive's root).
pub fn came_from(from: &Path, to: &Path) -> Option<String> {
    let up = path::parent(from)?;
    path::same(&up, to).then(|| path::title(from))
}

/// The most places Back keeps; the oldest go first.
const MAX_BACK: usize = 200;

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

    /// Back entries, most recent first.
    pub fn back_entries(&self) -> impl Iterator<Item = &Path> {
        self.back.iter().rev().map(PathBuf::as_path)
    }

    /// Forward entries, nearest first.
    pub fn forward_entries(&self) -> impl Iterator<Item = &Path> {
        self.forward.iter().rev().map(PathBuf::as_path)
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
