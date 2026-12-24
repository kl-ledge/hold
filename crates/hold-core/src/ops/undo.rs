//! Undo and redo (Ctrl Z, Ctrl Y; spec, « Annuler et rétablir »). An operation done is kept
//! with what it did ([`Done`], in order); its undo is built on that alone, and never deletes
//! for good: what it takes away goes to the recycle bin. Redoing does the operation again as
//! it was asked, its conflict answers given again. 100 operations, in memory.
//!
//! Hold writes this itself: rustyfiles' undo lives in its app, not copied (spec, « Ce que le
//! lot reprend de rustyfiles »).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::request::{Done, Stamp, Step, Work};

/// How many operations the history keeps.
pub const MAX_UNDO: usize = 100;

/// An operation done, as the history keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// What was asked: done again by a redo.
    pub work: Work,
    /// Its card's title, for its undo's (`Annuler : …`).
    pub title: String,
    /// What it did, in order.
    pub done: Vec<Done>,
    /// What it left at each result ([`Outcome::seen`](super::Outcome::seen)).
    pub seen: Vec<(PathBuf, Stamp)>,
    /// Its place in the list it is on, or was taken from: the history sets it.
    pub order: u64,
}

/// The steps that undo `done`: the last thing done is undone first. A copy goes to the
/// recycle bin before the file it replaced comes back from there. Each step carries what
/// the operation left (`seen`): an item changed since is left alone.
pub fn inverse(done: &[Done], seen: &[(PathBuf, Stamp)]) -> Vec<Step> {
    // (the last one counts; an extraction can leave a great many)
    let seen: HashMap<&Path, Stamp> = seen.iter().map(|(p, s)| (p.as_path(), *s)).collect();
    let at = |p: &Path| seen.get(p).copied();
    done.iter()
        .rev()
        .map(|d| match d {
            Done::Copied { to, .. } => Step::Recycle(to.clone(), at(to)),
            Done::Moved { from, to } => Step::Move {
                from: to.clone(),
                to: from.clone(),
                seen: at(to),
            },
            Done::Renamed { from, to } => Step::Rename {
                from: to.clone(),
                to: from.clone(),
                seen: at(to),
            },
            Done::Binned { from, bin } => Step::Restore {
                bin: bin.clone(),
                to: from.clone(),
            },
            Done::Restored { to, .. } => Step::Recycle(to.clone(), at(to)),
            Done::Created { path } => Step::Recycle(path.clone(), at(path)),
            Done::Unpacked { path, made } => Step::RecycleMade {
                path: path.clone(),
                seen: at(path),
                made: made.clone(),
            },
        })
        .collect()
}

/// What is left to undo of `done` once its undo did `undo`: what that did not bring back (an item
/// changed since, or refused; all that follows a stop). Empty: it is wholly undone.
pub fn left_to_undo(done: &[Done], undo: &[Done]) -> Vec<Done> {
    let (mut binned, mut moved, mut renamed, mut restored) = (
        HashSet::<&Path>::new(),
        HashSet::<&Path>::new(),
        HashSet::<&Path>::new(),
        HashSet::<&Path>::new(),
    );
    for d in undo {
        match d {
            Done::Binned { from, .. } => binned.insert(from),
            Done::Moved { from, .. } => moved.insert(from),
            Done::Renamed { from, .. } => renamed.insert(from),
            Done::Restored { bin, .. } => restored.insert(bin),
            // (no step of an undo copies or creates)
            Done::Copied { .. } | Done::Created { .. } | Done::Unpacked { .. } => false,
        };
    }
    let is_left = |d: &&Done| match d {
        Done::Copied { to, .. } | Done::Restored { to, .. } => !binned.contains(to.as_path()),
        Done::Created { path } | Done::Unpacked { path, .. } => !binned.contains(path.as_path()),
        Done::Moved { to, .. } => !moved.contains(to.as_path()),
        Done::Renamed { to, .. } => !renamed.contains(to.as_path()),
        Done::Binned { bin, .. } => !restored.contains(bin.as_path()),
    };
    done.iter().filter(is_left).cloned().collect()
}

/// What the operations of the session can undo and redo.
#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Record>,
    /// What an undo undid: done again by Ctrl Y.
    redo: Vec<Record>,
    /// How many times what could be redone was forgotten.
    forgotten: u64,
    /// The place of the last record that came on a list: each new one comes after all the others.
    last: u64,
}

/// Puts `record` on `list` at its place, the oldest going when there are too many.
fn place(list: &mut Vec<Record>, record: Record) {
    let at = list.partition_point(|r| r.order < record.order);
    list.insert(at, record);
    if list.len() > MAX_UNDO {
        list.remove(0);
    }
}

impl History {
    /// A new operation starts: what could be redone is forgotten.
    pub fn new_op(&mut self) {
        self.redo.clear();
        self.forgotten += 1;
    }

    /// An operation is done: it can be undone. Nothing is kept for one that did nothing.
    pub fn push(&mut self, mut record: Record) {
        if record.done.is_empty() {
            return;
        }
        self.last += 1;
        record.order = self.last;
        place(&mut self.undo, record);
    }

    /// The last operation to undo, taken off the history.
    pub fn take_undo(&mut self) -> Option<Record> {
        self.undo.pop()
    }

    /// The undo of `record` did nothing: it can be asked again, at the place it had, whatever was
    /// done or given back since.
    pub fn give_back_undo(&mut self, record: Record) {
        place(&mut self.undo, record);
    }

    /// An undo of `record` is done: it can be redone.
    pub fn push_redo(&mut self, mut record: Record) {
        self.last += 1;
        record.order = self.last;
        place(&mut self.redo, record);
    }

    /// The last operation undone, to do again, taken off; with what
    /// [`give_back_redo`](Self::give_back_redo) asks for.
    pub fn take_redo(&mut self) -> Option<(Record, u64)> {
        self.redo.pop().map(|record| (record, self.forgotten))
    }

    /// The redo of `record` did nothing: it can be asked again, at the place it had, unless what
    /// could be redone was forgotten since it was taken.
    pub fn give_back_redo(&mut self, record: Record, taken: u64) {
        if taken == self.forgotten {
            place(&mut self.redo, record);
        }
    }

    /// Whether Ctrl Z does something.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether Ctrl Y does something.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// How many operations can be undone.
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// Whether nothing can be undone.
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn inv(done: &[Done]) -> Vec<Step> {
        inverse(done, &[])
    }

    fn record(done: Vec<Done>) -> Record {
        Record {
            seen: Vec::new(),
            work: Work::Steps(Vec::new()),
            title: "x".into(),
            done,
            order: 0,
        }
    }

    #[test]
    fn undo_redo_each_kind() {
        // rename: the old name back
        assert_eq!(
            inv(&[Done::Renamed {
                from: p(r"D:\a.txt"),
                to: p(r"D:\b.txt")
            }]),
            [Step::Rename {
                from: p(r"D:\b.txt"),
                to: p(r"D:\a.txt"),
                seen: None
            }]
        );
        // a new folder, a new file: to the bin
        assert_eq!(
            inv(&[Done::Created {
                path: p(r"D:\neuf")
            }]),
            [Step::Recycle(p(r"D:\neuf"), None)]
        );
        // a copy that replaced a file: the copy to the bin, then the old file back
        assert_eq!(
            inv(&[
                Done::Binned {
                    from: p(r"E:\r.pdf"),
                    bin: p(r"E:\$Recycle.Bin\S\$R1.pdf")
                },
                Done::Copied {
                    from: p(r"D:\r.pdf"),
                    to: p(r"E:\r.pdf")
                },
                Done::Copied {
                    from: p(r"D:\s.pdf"),
                    to: p(r"E:\s.pdf")
                },
            ]),
            [
                Step::Recycle(p(r"E:\s.pdf"), None),
                Step::Recycle(p(r"E:\r.pdf"), None),
                Step::Restore {
                    bin: p(r"E:\$Recycle.Bin\S\$R1.pdf"),
                    to: p(r"E:\r.pdf")
                },
            ]
        );
        // a move: each back where it was
        assert_eq!(
            inv(&[Done::Moved {
                from: p(r"D:\a"),
                to: p(r"E:\a")
            }]),
            [Step::Move {
                from: p(r"E:\a"),
                to: p(r"D:\a"),
                seen: None
            }]
        );
        // the bin: back from it
        assert_eq!(
            inv(&[Done::Binned {
                from: p(r"D:\a"),
                bin: p(r"D:\$R")
            }]),
            [Step::Restore {
                bin: p(r"D:\$R"),
                to: p(r"D:\a")
            }]
        );
        // an undo that restored: the redo of an undo of an undo sends it back
        assert_eq!(
            inv(&[Done::Restored {
                bin: p(r"D:\$R"),
                to: p(r"D:\a")
            }]),
            [Step::Recycle(p(r"D:\a"), None)]
        );
    }

    #[test]
    fn undo_never_permanent() {
        // every kind of thing done is undone by a step that keeps it (Step has no deletion)
        let all = [
            Done::Copied {
                from: p("a"),
                to: p("b"),
            },
            Done::Moved {
                from: p("a"),
                to: p("b"),
            },
            Done::Renamed {
                from: p("a"),
                to: p("b"),
            },
            Done::Binned {
                from: p("a"),
                bin: p("b"),
            },
            Done::Restored {
                bin: p("a"),
                to: p("b"),
            },
            Done::Created { path: p("a") },
            Done::Unpacked {
                path: p("a"),
                made: [].into(),
            },
        ];
        for step in inv(&all) {
            assert!(
                matches!(
                    step,
                    Step::Recycle(..)
                        | Step::RecycleMade { .. }
                        | Step::Restore { .. }
                        | Step::Move { .. }
                        | Step::Rename { .. }
                ),
                "{step:?}"
            );
        }
    }

    #[test]
    fn what_an_undo_did_not_bring_back_is_left() {
        let bin = |from: &str, bin: &str| Done::Binned {
            from: p(from),
            bin: p(bin),
        };
        let copied = Done::Copied {
            from: p("a"),
            to: p("b"),
        };
        let moved = |from: &str, to: &str| Done::Moved {
            from: p(from),
            to: p(to),
        };
        let renamed = |from: &str, to: &str| Done::Renamed {
            from: p(from),
            to: p(to),
        };
        let unpacked = Done::Unpacked {
            path: p("u"),
            made: [].into(),
        };
        let restored = Done::Restored {
            bin: p("$1"),
            to: p("b"),
        };
        // a copy that replaced a file, a move, a rename, a folder made
        let done = [
            bin("b", "$1"),
            copied.clone(),
            moved("m", "n"),
            renamed("r", "s"),
            unpacked.clone(),
        ];
        assert_eq!(left_to_undo(&done, &[]), done);
        // the copy gone, the file it replaced not back; a file of the folder gone, not the folder
        let some = [bin("b", "$2"), moved("n", "m"), bin("u/x", "$3")];
        assert_eq!(
            left_to_undo(&done, &some),
            [bin("b", "$1"), renamed("r", "s"), unpacked]
        );
        let all = [
            bin("u", "$4"),
            renamed("s", "r"),
            moved("n", "m"),
            bin("b", "$2"),
            restored,
        ];
        assert_eq!(left_to_undo(&done, &all), []);
    }

    #[test]
    fn new_op_clears_redo() {
        let mut h = History::default();
        h.push(record(vec![Done::Created { path: p("a") }]));
        let r = h.take_undo().unwrap();
        h.push_redo(r);
        assert!(h.can_redo());
        h.new_op();
        assert!(!h.can_redo());
        assert!(!h.can_undo());
    }

    #[test]
    fn undo_keeps_100() {
        let mut h = History::default();
        for i in 0..150 {
            h.push(record(vec![Done::Created {
                path: p(&format!("{i}")),
            }]));
        }
        assert_eq!(h.len(), MAX_UNDO);
        let last = h.take_undo().unwrap();
        assert_eq!(last.done, [Done::Created { path: p("149") }]);
        let mut oldest = None;
        while let Some(r) = h.take_undo() {
            oldest = Some(r);
        }
        assert_eq!(oldest.unwrap().done, [Done::Created { path: p("50") }]);
    }

    #[test]
    fn nothing_done_is_not_kept() {
        let mut h = History::default();
        h.push(record(Vec::new()));
        assert!(h.is_empty());
        assert!(h.take_undo().is_none());
        assert!(h.take_redo().is_none());
    }

    fn stamp(dir: bool, size: u64, modified_ms: i64, id: Option<u128>) -> Stamp {
        Stamp {
            dir,
            size,
            modified_ms,
            id,
        }
    }

    #[test]
    fn each_step_carries_what_the_operation_left() {
        let (copy, moved) = (stamp(false, 4, 10, Some(1)), stamp(true, 0, 20, Some(2)));
        let steps = inverse(
            &[
                Done::Copied {
                    from: p(r"D:\a.txt"),
                    to: p(r"E:\a.txt"),
                },
                Done::Moved {
                    from: p(r"D:\d"),
                    to: p(r"E:\d"),
                },
                Done::Created { path: p(r"E:\n") },
            ],
            &[(p(r"E:\a.txt"), copy), (p(r"E:\d"), moved)],
        );
        assert_eq!(
            steps,
            [
                Step::Recycle(p(r"E:\n"), None),
                Step::Move {
                    from: p(r"E:\d"),
                    to: p(r"D:\d"),
                    seen: Some(moved)
                },
                Step::Recycle(p(r"E:\a.txt"), Some(copy)),
            ]
        );
    }

    #[test]
    fn a_folder_unpacked_is_undone_with_what_was_made_in_it() {
        let (root, file) = (stamp(true, 0, 10, Some(1)), stamp(false, 4, 20, Some(2)));
        let made: super::super::Made = [(p("a.txt"), file)].into();
        let steps = inverse(
            &[Done::Unpacked {
                path: p(r"E:\x"),
                made: made.clone(),
            }],
            &[(p(r"E:\x"), root)],
        );
        assert_eq!(
            steps,
            [Step::RecycleMade {
                path: p(r"E:\x"),
                seen: Some(root),
                made
            }]
        );
    }

    #[test]
    fn an_item_changed_since_is_not_the_one_stamped() {
        let file = stamp(false, 4, 10, Some(1));
        assert!(file.same_item(&file));
        // written to since, or another file under its name
        assert!(!file.same_item(&stamp(false, 5, 10, Some(1))));
        assert!(!file.same_item(&stamp(false, 4, 11, Some(1))));
        assert!(!file.same_item(&stamp(false, 4, 10, Some(9))));
        assert!(!file.same_item(&stamp(true, 4, 10, Some(1))));
        // no number from this file system: size and time alone
        assert!(file.same_item(&stamp(false, 4, 10, None)));
        // a folder's time changes with what it holds: its number alone counts
        let dir = stamp(true, 0, 10, Some(2));
        assert!(dir.same_item(&stamp(true, 0, 99, Some(2))));
        assert!(!dir.same_item(&stamp(true, 0, 10, Some(3))));
    }
}
